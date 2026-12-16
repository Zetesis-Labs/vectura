//! Runtime composition. Only structural edits rebind a plan. Ordinary steps
//! use the same dense storage and allocation loop as a fixed scenario.
use super::*;
mod edit;
mod reuse;
mod save;
pub use edit::{Edit, EditReport, Reconnect, Transfer};
pub use save::{Catalog, Recording, Replay};
use std::collections::BTreeSet;

fn check_name(id: &str) -> Result<(), Error> {
    if id.trim().is_empty() || id.contains('.') {
        return Err(Error::new(format!(
            "invalid name {id:?}: expected a nonempty name without dots"
        )));
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Template {
    name: String,
    ports: Vec<(String, String)>,
    resources: Vec<Resource>,
    processes: Vec<Process>,
}

/// A reusable Rust definition. Clones share their declarations.
#[derive(Clone, Debug)]
pub struct Archetype(Arc<Template>);
impl Archetype {
    pub fn new(name: &str) -> Self {
        Self(Arc::new(Template {
            name: name.into(),
            ports: vec![],
            resources: vec![],
            processes: vec![],
        }))
    }
    /// Declare an external resource by its name inside the template and its unit.
    pub fn port(mut self, name: &str, unit: &str) -> Self {
        Arc::make_mut(&mut self.0)
            .ports
            .push((name.into(), unit.into()));
        self
    }
    pub fn resource(mut self, resource: Resource) -> Self {
        Arc::make_mut(&mut self.0).resources.push(resource);
        self
    }
    pub fn process(mut self, process: Process) -> Self {
        Arc::make_mut(&mut self.0).processes.push(process);
        self
    }
}

/// One named copy of a template.
#[derive(Clone, Debug)]
pub struct Instance {
    id: String,
    template: Archetype,
    connections: Vec<(String, String)>,
    node: Option<String>,
    routes: BTreeMap<String, PortRoutes>,
}

#[derive(Clone, Debug, Default)]
struct PortRoutes {
    paths: Vec<Vec<String>>,
    replace_template: bool,
}
impl Instance {
    pub fn new(id: &str, template: &Archetype) -> Self {
        Self {
            id: id.into(),
            template: template.clone(),
            connections: vec![],
            node: None,
            routes: BTreeMap::new(),
        }
    }
    /// Bind one port to a global id or to another instance's qualified resource id.
    pub fn connect(mut self, port: &str, target: &str) -> Self {
        self.connections.push((port.into(), target.into()));
        self
    }
    /// Locate the instance's resources and processes at one existing node.
    pub fn at(mut self, node: &str) -> Self {
        self.node = Some(node.into());
        self
    }
    /// Add a preferred path to an incoming port, in declaration order.
    pub fn via<'a>(mut self, port: &str, path: impl IntoIterator<Item = &'a str>) -> Self {
        self.routes
            .entry(port.into())
            .or_default()
            .paths
            .push(path.into_iter().map(String::from).collect());
        self
    }
    fn locate(&self, location: &mut Option<String>) -> Result<(), Error> {
        if let Some(node) = &self.node {
            if location.as_ref().is_some_and(|id| id != node) {
                return Err(Error::new(format!(
                    "{}: conflicting location {node}",
                    self.id
                )));
            }
            *location = Some(node.clone());
        }
        Ok(())
    }
    fn local(&self, name: &str) -> String {
        format!("{}.{name}", self.id)
    }

    fn bindings(
        &self,
        catalog: &BTreeMap<String, &str>,
    ) -> Result<BTreeMap<String, String>, Error> {
        let template = &self.template.0;
        check_name(&self.id)?;
        check_name(&template.name)?;
        let mut names = BTreeMap::new();
        for r in &template.resources {
            check_name(&r.id)?;
            names.insert(r.id.clone(), self.local(&r.id));
        }
        for (port, routes) in &self.routes {
            if routes.paths.is_empty() {
                continue;
            }
            if !template.ports.iter().any(|(name, _)| name == port)
                || !template
                    .processes
                    .iter()
                    .any(|p| p.inputs.iter().any(|d| &d.id == port))
            {
                return Err(Error::new(format!(
                    "{}: route requires an input port {port}",
                    self.id
                )));
            }
        }
        let mut connections = BTreeMap::new();
        for (port, target) in &self.connections {
            if connections.insert(port, target).is_some() {
                return Err(Error::new(format!(
                    "{}: duplicate connection {port}",
                    self.id
                )));
            }
        }
        for (port, unit) in &template.ports {
            check_name(port)?;
            let target = connections
                .remove(port)
                .ok_or_else(|| Error::new(format!("{}: missing connection {port}", self.id)))?;
            if catalog.get(target).copied() != Some(unit.as_str()) {
                return Err(Error::new(format!(
                    "{}: port {port} requires {unit}, invalid target {target}",
                    self.id
                )));
            }
            if names.insert(port.clone(), target.clone()).is_some() {
                return Err(Error::new(format!(
                    "{}: duplicate local name {port}",
                    self.id
                )));
            }
        }
        if let Some(port) = connections.keys().next() {
            return Err(Error::new(format!("{}: unknown port {port}", self.id)));
        }
        Ok(names)
    }

    fn expand(
        &self,
        catalog: &BTreeMap<String, &str>,
        resources: &mut Vec<Resource>,
        processes: &mut Vec<Process>,
    ) -> Result<(), Error> {
        let names = Arc::new(self.bindings(catalog)?);
        let resolve = |name: &str| {
            names.get(name).cloned().ok_or_else(|| {
                Error::new(format!(
                    "{}: unknown local resource or port {name}",
                    self.id
                ))
            })
        };
        for mut r in self.template.0.resources.iter().cloned() {
            for parent in &mut r.upstream {
                *parent = resolve(parent)?;
            }
            self.locate(&mut r.node)?;
            r.id = self.local(&r.id);
            resources.push(r);
        }
        for mut p in self.template.0.processes.iter().cloned() {
            check_name(&p.id)?;
            p.id = self.local(&p.id);
            if p.condition.is_some() || p.dynamic {
                p.scope = Some(names.clone());
            }
            self.locate(&mut p.node)?;
            for d in &mut p.inputs {
                if let Some(routes) = self.routes.get(&d.id) {
                    if d.routes.is_some() && !routes.replace_template {
                        return Err(Error::new(format!(
                            "{}: conflicting routes for {}",
                            p.id, d.id
                        )));
                    }
                    d.routes = (!routes.paths.is_empty()).then(|| {
                        Box::new(Routes {
                            declared: routes.paths.clone(),
                            resolved: vec![],
                        })
                    });
                }
                d.id = resolve(&d.id)?;
            }
            for o in &mut p.outputs {
                o.id = resolve(&o.id)?;
            }
            processes.push(p);
        }

        Ok(())
    }
}

// Both plans are sorted by stable id. A merge joins surviving slots in linear time.
fn survivors<'a>(
    old: impl Iterator<Item = &'a str> + 'a,
    new: impl Iterator<Item = &'a str> + 'a,
) -> impl Iterator<Item = (usize, usize)> + 'a {
    let mut previous = old.enumerate().peekable();
    new.enumerate().filter_map(move |(i, id)| {
        while previous.next_if(|&(_, prior)| prior < id).is_some() {}
        previous
            .next_if(|&(_, prior)| prior == id)
            .map(|(j, _)| (i, j))
    })
}

fn migrate(old: &State, plan: Plan) -> State {
    let mut state = plan.start();
    state.time = old.time;
    // The shared graph is fixed, and links are always sorted by id.
    state.links.clone_from(&old.links);
    for (i, j) in survivors(
        old.spec.resources.iter().map(|r| r.id.as_str()),
        state.spec.resources.iter().map(|r| r.id.as_str()),
    ) {
        state.balances[i] = old.balances[j];
        state.totals[i] = old.totals[j];
        state.pressure[i] = old.pressure[j];
    }
    for (i, j) in survivors(
        old.spec.processes.iter().map(|p| p.id.as_str()),
        state.spec.processes.iter().map(|p| p.id.as_str()),
    ) {
        state.progress[i] = old.progress[j].clone();
        let process = &state.spec.processes[i];
        if process.proportional && process.inputs[0].id != old.spec.processes[j].inputs[0].id {
            // Entitlement fractions belong to the previous input pool.
            state.progress[i].credit = 0;
            state.progress[i].denominator = 0;
        }
    }

    state
}

#[derive(Clone, Debug)]
struct Layout {
    step: u64,
    nodes: Vec<Node>,
    links: Vec<Link>,
    resources: Vec<Resource>,
    instances: BTreeMap<String, Arc<Instance>>,
    retired: BTreeSet<String>,
}
impl Layout {
    fn catalog(&self) -> Result<BTreeMap<String, &str>, Error> {
        let mut catalog: BTreeMap<String, &str> = self
            .resources
            .iter()
            .map(|r| (r.id.clone(), r.unit.as_str()))
            .collect();
        let nodes: BTreeSet<_> = self.nodes.iter().map(|n| &n.id).collect();
        for m in self.instances.values() {
            if let Some(id) = &m.node
                && !nodes.contains(id)
            {
                return Err(Error::new(format!("{}: unknown node {id}", m.id)));
            }
            for r in &m.template.0.resources {
                catalog.insert(m.local(&r.id), &r.unit);
            }
        }
        Ok(catalog)
    }
    fn prepare(&self, changed: Option<&BTreeSet<String>>) -> Result<Plan, Error> {
        let catalog = self.catalog()?;
        let mut resources = self.resources.clone();
        let mut processes = Vec::new();
        for instance in self.instances.values() {
            if changed.is_some_and(|ids| !ids.contains(&instance.id)) {
                instance.retain_resources(&catalog, &mut resources)?;
            } else {
                instance.expand(&catalog, &mut resources, &mut processes)?;
            }
        }
        Plan::prepare_network(
            self.step,
            resources,
            processes,
            self.nodes.clone(),
            self.links.clone(),
        )
    }
}

/// Immutable simulation snapshot including its current topology.
#[derive(Clone, Debug)]
pub struct World {
    layout: Arc<Layout>,
    state: State,
}

/// A successor snapshot and the events for this interval only.
#[derive(Clone, Debug)]
pub struct WorldReport {
    pub world: World,
    pub events: Vec<Event>,
    pub reviews: u128,
}
impl World {
    pub fn new(step_seconds: u64, resources: Vec<Resource>) -> Result<Self, Error> {
        Self::network(step_seconds, resources, vec![], vec![])
    }
    /// Declare shared infrastructure before connecting dynamic consumers.
    pub fn network(
        step_seconds: u64,
        resources: Vec<Resource>,
        nodes: Vec<Node>,
        links: Vec<Link>,
    ) -> Result<Self, Error> {
        for r in &resources {
            check_name(&r.id)?;
        }
        let layout = Arc::new(Layout {
            step: step_seconds,
            resources,
            nodes,
            links,
            instances: BTreeMap::new(),
            retired: BTreeSet::new(),
        });
        let state = layout.prepare(None)?.start();
        Ok(Self { layout, state })
    }
    pub fn state(&self) -> &State {
        &self.state
    }
    /// Stable instance id and archetype name, in id order.
    pub fn instances(&self) -> impl ExactSizeIterator<Item = (&str, &str)> {
        self.layout
            .instances
            .values()
            .map(|i| (i.id.as_str(), i.template.0.name.as_str()))
    }
    pub fn advance(&self, until_seconds: u64, orders: &[Order]) -> Result<WorldReport, Error> {
        self.run(until_seconds, orders, RunOptions::default())
    }
    pub fn run(
        &self,
        until_seconds: u64,
        orders: &[Order],
        options: RunOptions,
    ) -> Result<WorldReport, Error> {
        let result =
            Plan(self.state.spec.clone()).run(&self.state, until_seconds, orders, options)?;
        Ok(WorldReport {
            world: Self {
                layout: self.layout.clone(),
                state: result.state,
            },
            events: result.events,
            reviews: result.reviews,
        })
    }
}
