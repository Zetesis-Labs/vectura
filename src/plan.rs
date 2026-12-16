use super::*;
#[derive(Eq, PartialEq, Ord, PartialOrd)]
enum Property {
    Supply,
    Pressure,
    Link,
}
type Agenda<'a> = BTreeMap<(u64, usize, Property), &'a Change>;

impl Demand {
    pub(super) fn check_policy(
        &self,
        policies: &mut [Option<bool>],
        proportional: bool,
    ) -> Result<(), Error> {
        if policies[self.slot]
            .replace(proportional)
            .is_some_and(|old| old != proportional)
        {
            return Err(Error::new(format!(
                "{}: mixed allocation policies",
                self.id
            )));
        }
        Ok(())
    }
}

impl Plan {
    /// Validate declarations, resolve resource names and schedule dependencies.
    pub fn prepare(
        step_seconds: u64,
        resources: Vec<Resource>,
        processes: Vec<Process>,
    ) -> Result<Self, Error> {
        Self::prepare_network(step_seconds, resources, processes, Vec::new(), Vec::new())
    }

    /// Resolve declared routes once. Each flow uses one complete path.
    pub fn prepare_network(
        step_seconds: u64,
        mut resources: Vec<Resource>,
        mut processes: Vec<Process>,
        nodes: Vec<Node>,
        links: Vec<Link>,
    ) -> Result<Self, Error> {
        if step_seconds == 0 {
            return Err(Error::new("zero step"));
        }
        resources.sort_by(|a, b| a.id.cmp(&b.id));
        processes.sort_by(|a, b| a.id.cmp(&b.id));
        let mut index = BTreeMap::new();
        for (i, r) in resources.iter_mut().enumerate() {
            if r.capacity.is_some() && r.model.is_some() {
                return Err(Error::new(format!("{}: model requires a supply", r.id)));
            }
            r.upstream.sort();
            r.upstream.dedup();
            if let Some(rate) = r.limit {
                r.limit = Some(
                    rate.checked_mul(step_seconds)
                        .ok_or_else(|| Error::new(format!("{}: limit overflow", r.id)))?,
                );
            }
            if r.id.trim().is_empty()
                || r.unit.trim().is_empty()
                || index.insert(r.id.clone(), i).is_some()
                || r.period == 0
                || r.capacity.is_some_and(|c| r.initial > c)
            {
                return Err(Error::new(format!(
                    "invalid or duplicate resource {}",
                    r.id
                )));
            }
        }
        let mut network =
            network::Network::prepare(step_seconds, nodes, links, &resources, &index)?;
        let mut policies = vec![None; resources.len()];
        for p in &mut processes {
            if p.proportional
                && (p.condition.is_some()
                    || !p.outputs.is_empty()
                    || p.inputs.len() != 1
                    || p.inputs[0].batch
                    || p.inputs[0].pressure.is_some())
            {
                return Err(Error::new(format!(
                    "{}: proportional demand needs one unconditional flow",
                    p.id
                )));
            }
            if p.id.trim().is_empty() || p.duration == 0 {
                return Err(Error::new(format!("invalid process {}", p.id)));
            }
            // Only declared locals and connected ports are visible to instance rules.
            // Both native callbacks and expressions resolve to dense slots once.
            let scope = p.scope.take().map(|names| {
                names
                    .iter()
                    .map(|(alias, target)| (alias.clone(), index[target]))
                    .collect()
            });
            let readings = scope.as_ref().unwrap_or(&index);
            if let Some(rule) = &mut p.condition {
                rule.prepare(None, &resources, readings, &format!("{}: cuando", p.id))
                    .map_err(|e| e.at_rule(&p.id, None))?;
            }
            let mut used = std::collections::BTreeSet::new();
            for (n, output) in p.outputs.iter_mut().enumerate() {
                let id = &output.id;
                let amount = &output.quantity.atoms;
                let cap = index.get(id).and_then(|&i| resources[i].capacity);
                if *amount == 0
                    || cap.is_none_or(|c| output.formula.is_none() && c < *amount)
                    || !used.insert(id.clone())
                {
                    return Err(Error::new(format!("{}: invalid output {id}", p.id)));
                }
                if let Some(rule) = &mut output.formula {
                    rule.prepare(
                        Some(&output.quantity.unit),
                        &resources,
                        readings,
                        &format!("{}: formula {id}", p.id),
                    )
                    .map_err(|e| e.at_rule(&p.id, Some(n)))?;
                }
                output.slot = index[id];
                resources[output.slot].check(&output.quantity, &p.id)?;
            }
            for d in &mut p.inputs {
                if !index.contains_key(&d.id) || !used.insert(d.id.clone()) || d.amount.atoms == 0 {
                    return Err(Error::new(format!(
                        "{}: unknown, duplicate or empty input {}",
                        p.id, d.id
                    )));
                }
                d.slot = index[&d.id];
                resources[d.slot].check(&d.amount, &p.id)?;
                d.check_policy(&mut policies, p.proportional)?;
                if let Some(min) = d.pressure {
                    match resources[index[&d.id]].pressure {
                        Pressure::Unknown => {
                            return Err(Error::new(format!("{}: {} pressure unknown", p.id, d.id)));
                        }
                        Pressure::Guaranteed(level) if level < min => {
                            return Err(Error::new(format!(
                                "{}: {} pressure guarantee below {min}",
                                p.id, d.id
                            )));
                        }
                        _ => (),
                    }
                }
                if d.batch {
                    if resources[index[&d.id]].capacity.is_none() {
                        return Err(Error::new(format!("{}: batch requires a stock", p.id)));
                    }
                    continue;
                }
                d.amount.atoms = d
                    .amount
                    .atoms
                    .checked_mul(step_seconds)
                    .ok_or_else(|| Error::new(format!("{}: flow overflow", p.id)))?;
            }
            network.bind(p, &resources)?;
        }
        if processes.windows(2).any(|p| p[0].id == p[1].id) {
            return Err(Error::new("duplicate process"));
        }
        network.prepare_pressure_groups(&mut processes);
        let schedule = supply::Schedule::prepare(&resources, &index)?;
        Ok(Self(Arc::new(Spec {
            schedule,
            network,
            step: step_seconds,
            resources,
            index,
            processes,
        })))
    }
    /// Create an independent initial state at time zero.
    pub fn start(&self) -> State {
        State {
            spec: self.0.clone(),
            links: self.0.network.start(),
            time: 0,
            totals: vec![Balance::default(); self.0.resources.len()],
            pressure: self.0.resources.iter().map(|r| r.pressure).collect(),
            balances: self.0.resources.iter().map(|r| r.initial).collect(),
            progress: self
                .0
                .processes
                .iter()
                .map(|p| Progress {
                    waiting: p.waiting,
                    ..Progress::default()
                })
                .collect(),
        }
    }
    /// Advance over [state.time(), until_seconds) with a per-process trace.
    pub fn advance(
        &self,
        state: &State,
        until_seconds: u64,
        orders: &[Order],
    ) -> Result<Report, Error> {
        self.run(state, until_seconds, orders, RunOptions::default())
    }
    /// Check the initial execution window and its orders without advancing time.
    pub fn validate_orders(&self, until_seconds: u64, orders: &[Order]) -> Result<(), Error> {
        self.agenda(0, until_seconds, orders).map(|_| ())
    }

    fn agenda<'a>(
        &self,
        start: u64,
        until_seconds: u64,
        orders: &'a [Order],
    ) -> Result<Agenda<'a>, Error> {
        let plan = &self.0;
        if until_seconds < start || !until_seconds.is_multiple_of(plan.step) {
            return Err(Error::new("invalid end time"));
        }
        let mut agenda = BTreeMap::new();
        for order in orders {
            let (i, kind, allowed) = match &order.change {
                Change::Link(_) => {
                    let &slot = plan
                        .network
                        .index
                        .get(&order.id)
                        .ok_or_else(|| Error::new(format!("unknown link {}", order.id)))?;
                    (slot, Property::Link, true)
                }
                Change::Supply(q) => {
                    let i = plan.resource_slot(&order.id)?;
                    let r = &plan.resources[i];
                    r.check(q, "supply order")?;
                    (i, Property::Supply, r.capacity.is_none())
                }
                Change::Pressure(_) => {
                    let i = plan.resource_slot(&order.id)?;
                    (
                        i,
                        Property::Pressure,
                        matches!(plan.resources[i].pressure, Pressure::Measured(_)),
                    )
                }
            };
            let key = (order.at, i, kind);
            if order.at < start
                || order.at >= until_seconds
                || !order.at.is_multiple_of(plan.step)
                || !allowed
                || agenda.insert(key, &order.change).is_some()
            {
                return Err(Error::new(format!(
                    "invalid order for {} at {}",
                    order.id, order.at
                )));
            }
        }
        Ok(agenda)
    }

    /// Orders must be aligned to step boundaries and inside the requested interval.
    /// A runtime failure returns the state before the failed step in Error::last.
    pub fn run(
        &self,
        state: &State,
        until_seconds: u64,
        orders: &[Order],
        options: RunOptions,
    ) -> Result<Report, Error> {
        let plan = &self.0;
        if options.workers == 0 {
            return Err(Error::new("zero workers"));
        }
        if !Arc::ptr_eq(plan, &state.spec) && plan != &state.spec {
            return Err(Error::new("incompatible plan"));
        }
        let agenda = self.agenda(state.time, until_seconds, orders)?;
        let mut cache = supply::Cache::new(plan.resources.len());
        let mut report = Report {
            state: state.clone(),
            events: vec![],
            reviews: 0,
        };
        while report.state.time < until_seconds {
            let t = report.state.time;
            let changes = agenda
                .range((t, 0, Property::Supply)..=(t, usize::MAX, Property::Link))
                .map(|(&(_, i, _), &v)| (i, v.clone()));
            let result = match (!plan.network.links.is_empty(), options.trace) {
                (false, false) => {
                    plan.tick::<false, false>(&mut report, changes, &mut cache, options)
                }
                (false, true) => {
                    plan.tick::<false, true>(&mut report, changes, &mut cache, options)
                }
                (true, false) => {
                    plan.tick::<true, false>(&mut report, changes, &mut cache, options)
                }
                (true, true) => plan.tick::<true, true>(&mut report, changes, &mut cache, options),
            };
            if let Err(mut e) = result {
                e.last = Some(Box::new(report.state));
                return Err(e);
            }
        }
        Ok(report)
    }
}

impl Spec {
    fn resource_slot(&self, id: &str) -> Result<usize, Error> {
        self.index
            .get(id)
            .copied()
            .ok_or_else(|| Error::new(format!("unknown resource {id}")))
    }
}
