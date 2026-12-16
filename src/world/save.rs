//! Persistence for dynamic worlds. The host owns the files and the executable rules.
use super::*;
mod replay;
mod wire;
pub use replay::{Recording, Replay};
mod schema;
use wire::{Reader, Writer};

/// Compiled definitions and rules revision used to save and rebuild a world.
/// Register the same archetypes (or their clones) used to create its instances.
/// Bump the revision when the behavior of any Rust callback changes.
/// Use trusted input. The checksum detects damage but does not authenticate data.
///
/// ```
/// use motor_gestion::{Archetype, Catalog, Instance, Resource, World};
/// # fn main() -> Result<(), motor_gestion::Error> {
/// let base = World::new(1, vec![])?;
/// let silo = Archetype::new("silo").resource(Resource::stock("grain", 7, 10));
/// let catalog = Catalog::new("farm-v1", &base, [silo.clone()])?;
/// let farm = base.change([Instance::new("north", &silo)], &[])?;
/// let checkpoint = catalog.save(&farm)?;
/// let restored = catalog.load(&checkpoint)?;
/// assert_eq!(restored.state().stock("north.grain"), Some(7));
/// let mut recording = catalog.record(&restored)?;
/// recording.advance(2, &[])?;
/// let replay = catalog.replay(&recording.finish(), 2)?;
/// assert_eq!(replay.world.state().time(), 2);
/// # Ok(())
/// # }
/// ```
pub struct Catalog {
    revision: String,
    signature: u64,
    base: Arc<Layout>,
    types: BTreeMap<String, Archetype>,
}

impl Catalog {
    /// The base provides infrastructure only, before any population changes.
    pub fn new(
        revision: &str,
        base: &World,
        types: impl IntoIterator<Item = Archetype>,
    ) -> Result<Self, Error> {
        if revision.trim().is_empty()
            || base.state.time != 0
            || !base.layout.instances.is_empty()
            || !base.layout.retired.is_empty()
        {
            return Err(Error::new(
                "expected a rules revision and an unpopulated initial map",
            ));
        }
        let mut catalog = Self {
            signature: 0,
            revision: revision.into(),
            base: base.layout.clone(),
            types: BTreeMap::new(),
        };
        for t in types {
            check_name(&t.0.name)?;
            if catalog.types.insert(t.0.name.clone(), t).is_some() {
                return Err(Error::new("duplicate archetype in catalog"));
            }
        }
        catalog.signature = schema::signature(&catalog);
        Ok(catalog)
    }
    /// Encode a checkpoint at the current step boundary with no history.
    pub fn save(&self, world: &World) -> Result<Vec<u8>, Error> {
        Ok(self.snapshot(world)?.seal())
    }
    /// Recover a checkpoint without simulating any previous steps.
    pub fn load(&self, bytes: &[u8]) -> Result<World, Error> {
        let mut r = Reader::open(bytes, &self.revision)?;
        let world = self.restore(&mut r)?;
        if !r.done() {
            return Err(Error::new(
                "expected a snapshot without a journal, use replay instead",
            ));
        }
        Ok(world)
    }
    fn write_instance(&self, w: &mut Writer, i: &Instance) -> Result<(), Error> {
        let name = &i.template.0.name;
        if self.types.get(name).is_none_or(|t| t.0 != i.template.0) {
            return Err(Error::new(format!(
                "unregistered or conflicting archetype {name}"
            )));
        }
        w.string(&i.id);
        w.string(name);
        w.node(&i.node);
        w.pairs(&i.connections);
        w.count(i.routes.len());
        for (port, routes) in &i.routes {
            w.string(port);
            w.flag(routes.replace_template);
            w.paths(&routes.paths);
        }
        Ok(())
    }
    fn read_instance(&self, r: &mut Reader<'_>) -> Result<Instance, Error> {
        let id = r.string()?;
        let name = r.string()?;
        let t = self
            .types
            .get(&name)
            .ok_or_else(|| Error::new(format!("missing archetype {name}")))?;
        let mut i = Instance::new(&id, t);
        i.node = r.node()?;
        i.connections = r.pairs()?;
        for _ in 0..r.count()? {
            let port = r.string()?;
            let routes = PortRoutes {
                replace_template: r.flag()?,
                paths: r.paths()?,
            };
            if !t.0.ports.iter().any(|(name, _)| name == &port)
                || i.routes.insert(port, routes).is_some()
            {
                return Err(Error::new("invalid routing port in save"));
            }
        }
        Ok(i)
    }
    fn snapshot(&self, world: &World) -> Result<Writer, Error> {
        let layout = &world.layout;
        if layout.step != self.base.step
            || layout.nodes != self.base.nodes
            || layout.links != self.base.links
            || layout.resources != self.base.resources
        {
            return Err(Error::new("incompatible map"));
        }
        let mut w = Writer::header(&self.revision);
        w.num(self.signature);
        w.count(layout.instances.len());
        for i in layout.instances.values() {
            self.write_instance(&mut w, i)?;
        }
        w.count(layout.retired.len());
        for id in &layout.retired {
            w.string(id);
        }
        world.state.write_snapshot(&mut w);
        Ok(w)
    }
    fn restore(&self, r: &mut Reader<'_>) -> Result<World, Error> {
        if r.num()? != self.signature {
            return Err(Error::new("incompatible map or archetype catalog"));
        }
        let mut layout = (*self.base).clone();
        for _ in 0..r.count()? {
            let i = self.read_instance(r)?;
            if layout.instances.insert(i.id.clone(), Arc::new(i)).is_some() {
                return Err(Error::new("duplicate saved instance"));
            }
        }
        for _ in 0..r.count()? {
            let id = r.string()?;
            check_name(&id)?;
            if layout.instances.contains_key(&id) || !layout.retired.insert(id) {
                return Err(Error::new("invalid retired identity"));
            }
        }
        let mut state = layout.prepare(None)?.start();
        state.read_snapshot(r)?;
        Ok(World {
            layout: Arc::new(layout),
            state,
        })
    }
}

impl State {
    fn write_snapshot(&self, w: &mut Writer) {
        w.num(self.time);
        for (i, total) in self.totals.iter().enumerate() {
            w.num(self.balances[i]);
            if let Pressure::Measured(value) = self.pressure[i] {
                w.num(value);
            }
            w.wide(total.lost);
            w.wide(total.consumed);
            w.wide(total.produced);
        }
        for link in &self.links {
            w.flag(link.active);
            w.wide(link.sent);
            w.wide(link.received);
            w.num(link.credit);
        }
        for p in &self.progress {
            w.num(p.steps);
            w.num(p.completed);
            w.num(p.waiting);
            w.num(p.shortage);
            w.wide(p.credit as u128);
            w.wide(p.denominator as u128);
        }
    }

    fn read_snapshot(&mut self, r: &mut Reader<'_>) -> Result<(), Error> {
        self.time = r.num()?;
        if !self.time.is_multiple_of(self.spec.step) {
            return Err(Error::new("unaligned save time"));
        }
        let ticks = self.time / self.spec.step;
        let max_total = u128::from(ticks) * u128::from(u64::MAX);
        for (i, res) in self.spec.resources.iter().enumerate() {
            self.balances[i] = r.num()?;
            if let Pressure::Measured(value) = &mut self.pressure[i] {
                *value = r.num()?;
            }
            let total = Balance {
                lost: r.wide()?,
                consumed: r.wide()?,
                produced: r.wide()?,
            };
            if res.capacity.is_some_and(|cap| self.balances[i] > cap)
                || total.lost > total.consumed
                || total.consumed > max_total
                || total.produced > max_total
                || (res.capacity.is_none() && total.produced != 0)
            {
                return Err(Error::new(format!("invalid saved balance for {}", res.id)));
            }
            self.totals[i] = total;
        }
        for (link, def) in self.links.iter_mut().zip(&self.spec.network.links) {
            *link = LinkState {
                active: r.flag()?,
                sent: r.wide()?,
                received: r.wide()?,
                credit: r.num()?,
            };
            link.validate(def, ticks)?;
        }
        for (p, def) in self.progress.iter_mut().zip(&self.spec.processes) {
            *p = Progress {
                steps: r.num()?,
                completed: r.num()?,
                waiting: r.num()?,
                shortage: r.num()?,
                credit: r.wide()? as i128,
                denominator: r.wide()? as i128,
            };
            if p.steps > ticks
                || p.shortage > ticks
                || p.completed != p.steps / def.duration
                || (!def.repeat && p.steps > def.duration)
                || p.waiting > def.waiting.saturating_add(ticks)
                || p.denominator < 0
                || (p.denominator == 0 && p.credit != 0)
                || (!def.proportional && p.denominator != 0)
            {
                return Err(Error::new(format!("invalid saved progress for {}", def.id)));
            }
        }
        Ok(())
    }
}
