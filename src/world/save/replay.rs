//! An optional journal records successful calls, never simulation outputs.
use super::*;

const ADVANCE: u8 = 1;
const EDIT: u8 = 2;

const LINK: u8 = 0;
const SUPPLY: u8 = 1;
const PRESSURE: u8 = 2;

/// A snapshot and the sequence of accepted operations since it was taken.
pub struct Recording<'a> {
    catalog: &'a Catalog,
    world: World,
    journal: Writer,
}

/// Recomputed events and inventory movements after the starting snapshot.
#[derive(Debug)]
pub struct Replay {
    pub world: World,
    pub events: Vec<Event>,
    pub transfers: Vec<(u64, Transfer)>,
}

impl Catalog {
    /// Start recording at any step boundary. Ordinary worlds do not accumulate a log.
    pub fn record(&self, world: &World) -> Result<Recording<'_>, Error> {
        Ok(Recording {
            catalog: self,
            world: world.clone(),
            journal: self.snapshot(world)?,
        })
    }

    /// Replay from the embedded snapshot. The caller limits total simulated steps,
    /// excluding time already represented in the snapshot.
    pub fn replay(&self, bytes: &[u8], mut max_steps: u64) -> Result<Replay, Error> {
        let mut r = Reader::open(bytes, &self.revision)?;
        let mut world = self.restore(&mut r)?;
        let mut events = Vec::new();
        let mut transfers = Vec::new();
        while !r.done() {
            match r.tag()? {
                ADVANCE => {
                    let until = r.num()?;
                    let elapsed = until
                        .checked_sub(world.state.time)
                        .ok_or_else(|| Error::new("replay runs backwards"))?;
                    max_steps = max_steps
                        .checked_sub(elapsed / self.base.step)
                        .ok_or_else(|| Error::new("replay step budget exceeded"))?;
                    let orders = (0..r.count()?)
                        .map(|_| r.order())
                        .collect::<Result<Vec<_>, _>>()?;
                    let next = world.advance(until, &orders)?;
                    world = next.world;
                    events.extend(next.events);
                }
                EDIT => {
                    let result = world.edit(self.read_edit(&mut r)?)?;
                    world = result.world;
                    transfers.extend(result.transfers.into_iter().map(|t| (result.at, t)));
                }
                _ => return Err(Error::new("unknown journal operation")),
            }
        }
        Ok(Replay {
            world,
            events,
            transfers,
        })
    }
    fn read_edit(&self, r: &mut Reader<'_>) -> Result<Edit, Error> {
        let mut edit = Edit::new();
        for _ in 0..r.count()? {
            edit.add.push(self.read_instance(r)?);
        }
        edit.remove = r.strings()?;
        edit.transfers = r.pairs()?;
        for _ in 0..r.count()? {
            edit.reconnect.push(Reconnect {
                instance: r.string()?,
                port: r.string()?,
                target: r.string()?,
                routes: r.paths()?,
            });
        }
        Ok(edit)
    }
}

impl Recording<'_> {
    pub fn world(&self) -> &World {
        &self.world
    }

    /// Advance the recording and return this interval's events.
    pub fn advance(&mut self, until_seconds: u64, orders: &[Order]) -> Result<Vec<Event>, Error> {
        let next = self.world.advance(until_seconds, orders)?;
        self.journal.tag(ADVANCE);
        self.journal.num(until_seconds);
        self.journal.count(orders.len());
        for order in orders {
            self.journal.order(order);
        }
        self.world = next.world;
        Ok(next.events)
    }

    /// Apply and record the complete edit, or leave both world and journal intact.
    pub fn edit(&mut self, edit: Edit) -> Result<Vec<Transfer>, Error> {
        let mut w = Writer::default();
        w.tag(EDIT);
        w.count(edit.add.len());
        for i in &edit.add {
            self.catalog.write_instance(&mut w, i)?;
        }
        w.strings(&edit.remove);
        w.pairs(&edit.transfers);
        w.count(edit.reconnect.len());
        for re in &edit.reconnect {
            w.string(&re.instance);
            w.string(&re.port);
            w.string(&re.target);
            w.paths(&re.routes);
        }
        let result = self.world.edit(edit)?;
        self.world = result.world;
        self.journal.append(w);
        Ok(result.transfers)
    }
    /// Return the snapshot and journal as one versioned byte stream.
    pub fn finish(self) -> Vec<u8> {
        self.journal.seal()
    }
}

impl Writer {
    fn order(&mut self, order: &Order) {
        self.num(order.at);
        self.string(&order.id);
        match &order.change {
            Change::Link(active) => {
                self.tag(LINK);
                self.flag(*active);
            }
            Change::Supply(q) => {
                self.tag(SUPPLY);
                self.num(q.atoms);
                self.string(&q.unit);
            }
            Change::Pressure(value) => {
                self.tag(PRESSURE);
                self.num(*value);
            }
        }
    }
}
impl Reader<'_> {
    fn order(&mut self) -> Result<Order, Error> {
        let at = self.num()?;
        let id = self.string()?;
        let change = match self.tag()? {
            LINK => Change::Link(self.flag()?),
            SUPPLY => Change::Supply(Quantity {
                atoms: self.num()?,
                unit: self.string()?,
            }),
            PRESSURE => Change::Pressure(self.num()?),
            _ => return Err(Error::new("unknown saved order")),
        };
        Ok(Order { at, id, change })
    }
}
