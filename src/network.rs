//! Directed transport is independent of the supply-model dependency graph.
use super::*;
use std::collections::BTreeSet;

const SCALE: u64 = 10_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub id: String,
    pub x: i64,
    pub y: i64,
}
impl Node {
    pub fn new(id: &str, x: i64, y: i64) -> Self {
        Self {
            id: id.into(),
            x,
            y,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub(crate) id: String,
    pub(crate) from: String,
    pub(crate) to: String,
    pub(crate) resource: String,
    pub(crate) capacity: Quantity,
    pub(crate) loss: u64,
    pub(crate) resistance: Option<u64>,
    pub(crate) enabled: bool,
    pub(crate) length: u64,
    efficiency: u64,
}
impl Link {
    /// Capacity is measured at the inlet in resource units per second.
    pub fn new(
        id: &str,
        from: &str,
        to: &str,
        resource: &str,
        capacity: impl Into<Quantity>,
    ) -> Self {
        Self {
            id: id.into(),
            from: from.into(),
            to: to.into(),
            resource: resource.into(),
            capacity: capacity.into(),
            loss: 0,
            resistance: None,
            enabled: true,
            length: 0,
            efficiency: SCALE,
        }
    }
    /// Loss in basis points per grid cell (Manhattan distance).
    pub fn loss_per_cell(mut self, basis_points: u64) -> Self {
        self.loss = basis_points;
        self
    }
    /// Millibar lost per cell for each unit per second entering the link.
    pub fn resistance_per_cell(mut self, mbar: u64) -> Self {
        self.resistance = Some(mbar);
        self
    }
    pub fn active(mut self, value: bool) -> Self {
        self.enabled = value;
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkState {
    pub active: bool,
    pub sent: u128,
    pub received: u128,
    pub(crate) credit: u64,
}
impl LinkState {
    pub(crate) fn validate(&self, link: &Link, ticks: u64) -> Result<(), Error> {
        // Divide before multiplying so long-running worlds cannot overflow u128.
        let scale = u128::from(SCALE);
        let efficiency = u128::from(link.efficiency);
        let fraction = (self.sent % scale) * efficiency;
        let delivered = (self.sent / scale) * efficiency + fraction / scale;
        if self.received != delivered
            || self.sent > u128::from(ticks) * u128::from(link.capacity.atoms)
            || self.credit >= link.efficiency
            || fraction % scale != u128::from(self.credit)
        {
            return Err(Error::new(format!("invalid link balance for {}", link.id)));
        }
        Ok(())
    }
    pub fn lost(&self) -> u128 {
        self.sent - self.received
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Network {
    nodes: BTreeMap<String, Node>,
    pub links: Vec<Link>,
    pub index: BTreeMap<String, usize>,
    groups_by_link: Vec<Vec<usize>>,
    groups: usize,
}

impl Network {
    pub fn prepare(
        step: u64,
        locations: Vec<Node>,
        mut links: Vec<Link>,
        resources: &[Resource],
        index: &BTreeMap<String, usize>,
    ) -> Result<Self, Error> {
        let mut nodes = BTreeMap::new();
        for n in locations {
            if n.id.trim().is_empty() || nodes.contains_key(&n.id) {
                return Err(Error::new(format!("invalid or duplicate node {}", n.id)));
            }
            nodes.insert(n.id.clone(), n);
        }
        for r in resources {
            if r.hydraulic && (r.node.is_none() || !matches!(r.pressure, Pressure::Measured(_))) {
                return Err(Error::new(format!(
                    "{}: hydraulic model requires an origin and measured pressure",
                    r.id
                )));
            }
            if let Some(node) = &r.node
                && !nodes.contains_key(node)
            {
                return Err(Error::new(format!("{}: unknown node {node}", r.id)));
            }
        }
        links.sort_by(|a, b| a.id.cmp(&b.id));
        let mut edge_index = BTreeMap::new();
        for (i, e) in links.iter_mut().enumerate() {
            let id = &e.id;
            if id.trim().is_empty() || edge_index.insert(id.clone(), i).is_some() {
                return Err(Error::new(format!("invalid or duplicate link {id}")));
            }
            let a = nodes
                .get(&e.from)
                .ok_or_else(|| Error::new(format!("{id}: unknown origin {}", e.from)))?;
            let b = nodes
                .get(&e.to)
                .ok_or_else(|| Error::new(format!("{id}: unknown destination {}", e.to)))?;
            if a.id == b.id {
                return Err(Error::new(format!("{id}: self link")));
            }
            let r = index
                .get(&e.resource)
                .map(|&j| &resources[j])
                .ok_or_else(|| Error::new(format!("{id}: unknown resource {}", e.resource)))?;
            if r.node.is_none() {
                return Err(Error::new(format!("{id}: {} has no origin", r.id)));
            }
            r.check(&e.capacity, id)?;
            e.capacity.atoms = e
                .capacity
                .atoms
                .checked_mul(step)
                .filter(|v| *v != 0)
                .ok_or_else(|| Error::new(format!("{id}: invalid link capacity")))?;
            e.length =
                a.x.abs_diff(b.x)
                    .checked_add(a.y.abs_diff(b.y))
                    .ok_or_else(|| Error::new(format!("{id}: distance overflow")))?;
            let loss = e
                .length
                .checked_mul(e.loss)
                .filter(|&v| v < SCALE && e.loss < SCALE)
                .ok_or_else(|| Error::new(format!("{id}: total loss must be below 100%")))?;
            e.efficiency = SCALE - loss;
            if e.resistance.is_some() != r.hydraulic {
                return Err(Error::new(format!(
                    "{id}: declare resistance exactly for hydraulic links"
                )));
            }
            if let Some(k) = &mut e.resistance {
                *k = k
                    .checked_mul(e.length)
                    .ok_or_else(|| Error::new(format!("{id}: resistance overflow")))?;
            }
        }
        Ok(Self {
            nodes,
            links,
            index: edge_index,
            groups_by_link: Vec::new(),
            groups: 0,
        })
    }

    pub fn bind(&self, p: &mut Process, resources: &[Resource]) -> Result<(), Error> {
        if let Some(node) = &p.node
            && !self.nodes.contains_key(node)
        {
            return Err(Error::new(format!("{}: unknown node {node}", p.id)));
        }
        for out in &p.outputs {
            let target = &resources[out.slot].node;
            if target.is_some() && target != &p.node {
                return Err(Error::new(format!(
                    "{}: output {} must be local",
                    p.id, out.id
                )));
            }
        }
        for (input, d) in p.inputs.iter_mut().enumerate() {
            let origin = &resources[d.slot].node;
            let invalid = |why: &str| {
                let mut error = Error::new(format!("{}: route {}: {why}", p.id, d.id));
                error.route = Some(Box::new(RouteLocation {
                    process: p.id.clone(),
                    input,
                }));
                error
            };
            let Some(routes) = &mut d.routes else {
                if origin.is_some() && origin != &p.node {
                    return Err(invalid("missing route"));
                }
                continue;
            };
            if p.proportional {
                return Err(invalid("proportional transport is unsupported"));
            }
            let origin = origin.as_deref().ok_or_else(|| invalid("missing origin"))?;
            let target = p
                .node
                .as_deref()
                .ok_or_else(|| invalid("missing destination"))?;
            let mut seen = BTreeSet::new();
            for route in std::mem::take(&mut routes.declared) {
                let mut path = Vec::new();
                let mut node = origin;
                let mut visited = BTreeSet::from([origin]);
                for id in route {
                    let &i = self
                        .index
                        .get(&id)
                        .ok_or_else(|| invalid(&format!("unknown link {id}")))?;
                    let link = &self.links[i];
                    if link.from != node || link.resource != d.id || !visited.insert(&link.to) {
                        return Err(invalid(&format!(
                            "disconnected, cyclic or incompatible link {id}"
                        )));
                    }
                    node = &link.to;
                    path.push(i);
                }
                if path.is_empty() || node != target || !seen.insert(path.clone()) {
                    return Err(invalid("empty, duplicate or wrong destination"));
                }
                routes.resolved.push(Path {
                    links: path,
                    group: None,
                });
            }
        }
        Ok(())
    }

    // A private branch never changes after admission. Routes sharing exactly
    // the same set of variable drops can therefore share one minimum margin.
    pub fn prepare_pressure_groups(&mut self, processes: &mut [Process]) {
        if !self.links.iter().any(|e| e.resistance.is_some()) {
            return;
        }
        self.groups_by_link = vec![vec![]; self.links.len()];
        let mut first_user = vec![None; self.links.len()];
        let mut shared = vec![false; self.links.len()];
        for (i, p) in processes.iter().enumerate() {
            for path in p.inputs.iter().flat_map(Demand::paths) {
                for &j in &path.links {
                    if self.links[j].resistance.unwrap_or(0) > 0
                        && *first_user[j].get_or_insert(i) != i
                    {
                        shared[j] = true;
                    }
                }
            }
        }
        let mut groups = BTreeMap::new();
        for d in processes.iter_mut().flat_map(|p| &mut p.inputs) {
            let Some(routes) = &mut d.routes else {
                continue;
            };
            for path in &mut routes.resolved {
                let mut key: Vec<_> = path.links.iter().copied().filter(|&j| shared[j]).collect();
                if key.is_empty() {
                    continue;
                }
                key.sort_unstable();
                let next = groups.len();
                path.group = Some(*groups.entry(key).or_insert(next));
            }
        }
        self.groups = groups.len();
        for (key, group) in groups {
            for j in key {
                self.groups_by_link[j].push(group)
            }
        }
    }

    pub fn start(&self) -> Vec<LinkState> {
        self.links
            .iter()
            .map(|link| LinkState {
                active: link.enabled,
                sent: 0,
                received: 0,
                credit: 0,
            })
            .collect()
    }
}

struct Hop {
    slot: usize,
    sent: u64,
    received: u64,
    credit: u64,
}

// Reservations are tentative until the whole process, including its outputs,
// succeeds. The undo log also handles multiple shared links in a single path.
struct Margins {
    values: Vec<u128>,
    undo: Vec<(usize, u128)>,
}
impl Margins {
    fn new(count: usize) -> Self {
        Self {
            values: vec![u128::MAX; count],
            undo: Vec::new(),
        }
    }
    fn set(&mut self, group: usize, margin: u128) {
        self.undo.push((group, self.values[group]));
        self.values[group] = margin;
    }
    fn rollback(&mut self, mark: usize) {
        for (group, old) in self.undo.drain(mark..).rev() {
            self.values[group] = old
        }
    }
}

// A proposal never uses the same resource twice. Each link carries exactly one
// resource, and a valid path visits a node at most once. Thus all hops of the
// chosen inputs are distinct, and can be debited together after all checks.
pub(super) struct Transport<'a> {
    network: &'a Network,
    pressure: &'a [Pressure],
    step: u64,
    remaining: Vec<u64>,
    pending: Vec<Hop>,
    margins: Margins,
    selected: Vec<(usize, u64)>,
}

impl<'a> Transport<'a> {
    pub fn new(network: &'a Network, pressure: &'a [Pressure], step: u64) -> Self {
        Self {
            network,
            pressure,
            step,
            remaining: network
                .links
                .iter()
                .map(|link| link.capacity.atoms)
                .collect(),
            pending: Vec::new(),
            margins: Margins::new(network.groups),
            selected: Vec::new(),
        }
    }

    pub fn begin(&mut self) {
        self.margins.rollback(0);
        self.pending.clear();
        self.selected.clear();
    }

    // Work backwards from the net delivery. The credit is the fractional
    // overpayment on this link in ten-thousandths of one delivered unit.
    fn quote(
        &mut self,
        path: &[usize],
        states: &[LinkState],
        mut needed: u64,
    ) -> Result<u64, Block> {
        for &slot in path.iter().rev() {
            let e = &self.network.links[slot];
            let state = &states[slot];
            if !state.active {
                return Err(Block::LinkClosed { link: e.id.clone() });
            }
            let numerator = u128::from(needed) * u128::from(SCALE) - u128::from(state.credit);
            let efficiency = u128::from(e.efficiency);
            let gross = numerator.div_ceil(efficiency);
            if gross > u128::from(self.remaining[slot]) {
                return Err(Block::LinkCapacity {
                    link: e.id.clone(),
                    needed: gross,
                    available: self.remaining[slot],
                });
            }
            self.pending.push(Hop {
                slot,
                sent: gross as u64,
                received: needed,
                credit: (gross * efficiency - numerator) as u64,
            });
            needed = gross as u64;
        }
        Ok(needed)
    }

    fn drop_mbar(&self, slot: usize, extra: u64) -> u128 {
        let link = &self.network.links[slot];
        let volume = link.capacity.atoms - self.remaining[slot] + extra;
        (u128::from(volume) * u128::from(link.resistance.unwrap())).div_ceil(u128::from(self.step))
    }

    fn inlet_mbar(&self, slot: usize) -> u128 {
        let Pressure::Measured(bar) = self.pressure[slot] else {
            unreachable!("validated hydraulic source")
        };
        u128::from(bar) * 1000
    }

    fn check_pressure(&mut self, d: &Demand, path: &Path, mark: usize) -> Result<(), Block> {
        if self.network.links[path.links[0]].resistance.is_none() {
            return Ok(());
        }
        let mut available = self.inlet_mbar(d.slot) - u128::from(d.pressure.unwrap_or(0)) * 1000;
        for hop in &self.pending[mark..] {
            let drop = self.drop_mbar(hop.slot, hop.sent);
            available = available
                .checked_sub(drop)
                .ok_or_else(|| Block::DeliveryPressure {
                    resource: d.id.clone(),
                    deficit_mbar: drop - available,
                    protected: false,
                })?;
            let groups = &self.network.groups_by_link[hop.slot];
            if groups.is_empty() {
                continue;
            }
            // Round the total flow once, then charge only the change in drop.
            let delta = drop - self.drop_mbar(hop.slot, 0);
            for &group in groups {
                let old = self.margins.values[group];
                if old == u128::MAX {
                    continue;
                }
                let next = old
                    .checked_sub(delta)
                    .ok_or_else(|| Block::DeliveryPressure {
                        resource: d.id.clone(),
                        deficit_mbar: delta - old,
                        protected: true,
                    })?;
                self.margins.set(group, next);
            }
        }
        if let Some(group) = path.group {
            self.margins
                .set(group, available.min(self.margins.values[group]));
        }
        Ok(())
    }

    pub fn choose(
        &mut self,
        d: &Demand,
        states: &[LinkState],
        available: u64,
        limited: bool,
    ) -> Result<(), Block> {
        let mark = self.pending.len();
        let checkpoint = self.margins.undo.len();
        let mut first = None;
        for (i, path) in d.paths().iter().enumerate() {
            let failure = match self
                .quote(&path.links, states, d.amount.atoms)
                .and_then(|gross| {
                    self.check_pressure(d, path, mark)?;
                    Ok(gross)
                }) {
                Ok(gross) if gross <= available => {
                    self.selected.push((i, gross));
                    return Ok(());
                }
                Ok(gross) => d.shortfall(gross, available, limited),
                Err(block) => block,
            };
            self.margins.rollback(checkpoint);
            self.pending.truncate(mark);
            first.get_or_insert(failure);
        }
        Err(first.expect("at least one declared route"))
    }
    pub fn commit(&mut self, states: &mut [LinkState]) {
        self.margins.undo.clear();
        for hop in &self.pending {
            let state = &mut states[hop.slot];
            state.sent += u128::from(hop.sent);
            state.received += u128::from(hop.received);
            state.credit = hop.credit;
            self.remaining[hop.slot] -= hop.sent;
        }
    }
    // Later admissions may lower the pressure of an earlier delivery.
    pub fn finish_trace(&self, events: &mut [Event], spec: &Spec) {
        if self.network.groups_by_link.is_empty() {
            return;
        }
        for e in events {
            for (resource, delivery) in &mut e.deliveries {
                let slot = spec.index[resource];
                if spec.resources[slot].hydraulic {
                    delivery.pressure_mbar =
                        Some(delivery.route.iter().fold(self.inlet_mbar(slot), |p, id| {
                            p - self.drop_mbar(self.network.index[id], 0)
                        }));
                }
            }
        }
    }
    pub fn delivery(
        &self,
        n: usize,
        d: &Demand,
        trace: bool,
        deliveries: &mut BTreeMap<String, Delivery>,
    ) -> u64 {
        let (choice, gross) = self.selected[n];
        if trace {
            let route = d.paths()[choice]
                .links
                .iter()
                .map(|&i| self.network.links[i].id.clone())
                .collect();
            deliveries.insert(
                d.id.clone(),
                Delivery {
                    pressure_mbar: None,
                    amount: d.amount.atoms,
                    route,
                },
            );
        }
        gross
    }
}

impl Demand {
    pub(super) fn shortfall(&self, needed: u64, available: u64, limited: bool) -> Block {
        let resource = self.id.clone();
        if limited {
            Block::FlowLimit {
                resource,
                needed,
                available,
            }
        } else {
            Block::Insufficient {
                resource,
                needed,
                available,
            }
        }
    }
}
