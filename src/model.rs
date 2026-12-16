use crate::Rule;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Inlet pressure in whole bar. A guarantee is a lower bound, not a sensor value.
pub enum Pressure {
    Unknown,
    Measured(u64),
    Guaranteed(u64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quantity {
    pub(crate) atoms: u64,
    pub(crate) unit: String,
}
impl From<u64> for Quantity {
    fn from(atoms: u64) -> Self {
        Self {
            atoms,
            unit: "unit".into(),
        }
    }
}
impl From<(u64, &str)> for Quantity {
    fn from((atoms, unit): (u64, &str)) -> Self {
        Self {
            atoms,
            unit: unit.into(),
        }
    }
}

/// Immutable inputs to a stateless supply rule. Time is aligned to the model's period.
#[derive(Clone, Copy, Debug)]
pub struct SupplySample {
    pub window_start: u64,
    pub rate: u64,
}
pub type SupplyFn = fn(SupplySample) -> Result<u64, &'static str>;

#[derive(Clone, Debug)]
pub(crate) struct Model(std::sync::Arc<SupplyFn>);
impl Model {
    pub fn evaluate(&self, input: SupplySample) -> Result<u64, &'static str> {
        (self.0)(input)
    }
}
// Two independently installed callbacks are not interchangeable for resuming a state.
impl PartialEq for Model {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for Model {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resource {
    pub(crate) hydraulic: bool,
    pub(crate) node: Option<String>,
    pub(crate) unit: String,
    pub(crate) id: String,
    pub(crate) initial: u64,
    pub(crate) capacity: Option<u64>,
    pub(crate) pressure: Pressure,
    pub(crate) period: u64,
    pub(crate) limit: Option<u64>,
    pub(crate) upstream: Vec<String>,
    pub(crate) model: Option<Model>,
}
impl Resource {
    /// Compute delivery pressure from the measured source and shared inlet flows.
    pub fn hydraulic(mut self) -> Self {
        self.hydraulic = true;
        self
    }
    /// Locate this store or supply at a network node.
    pub fn at(mut self, node: &str) -> Self {
        self.node = Some(node.into());
        self
    }
    /// Initial amount and storage ceiling in the resource's own scale.
    pub fn stock(id: &str, initial: u64, capacity: u64) -> Self {
        Self {
            id: id.into(),
            initial,
            unit: "unit".into(),
            capacity: Some(capacity),
            pressure: Pressure::Unknown,
            hydraulic: false,
            period: 1,
            limit: None,
            upstream: Vec::new(),
            model: None,
            node: None,
        }
    }
    /// A non-storable supply. Unused service expires at the end of each step.
    pub fn supply(id: &str, rate: u64) -> Self {
        Self {
            id: id.into(),
            initial: rate,
            unit: "unit".into(),
            capacity: None,
            pressure: Pressure::Unknown,
            hydraulic: false,
            period: 1,
            limit: None,
            upstream: Vec::new(),
            model: None,
            node: None,
        }
    }
    /// One atom of stock. Rates and flow limits are in these atoms per second.
    pub fn unit(mut self, unit: &str) -> Self {
        self.unit = unit.into();
        self
    }
    pub(crate) fn check(&self, q: &Quantity, owner: &str) -> Result<(), crate::Error> {
        if self.unit != q.unit {
            return Err(crate::Error::new(format!(
                "{owner}: {} expects {}, got {}",
                self.id, self.unit, q.unit
            )));
        }
        Ok(())
    }
    /// Require a live upstream supply, without drawing from it.
    pub fn requires_supply(mut self, id: &str) -> Self {
        self.upstream.push(id.into());
        self
    }
    /// Replace the constant rate with a trusted, deterministic function of the sample.
    pub fn model(mut self, compute: SupplyFn) -> Self {
        self.model = Some(Model(std::sync::Arc::new(compute)));
        self
    }
    pub fn limit(mut self, per_second: u64) -> Self {
        self.limit = Some(per_second);
        self
    }
    /// Scheduled review period in steps. Changed inputs interrupt the window.
    pub fn period(mut self, steps: u64) -> Self {
        self.period = steps;
        self
    }
    pub fn pressure(mut self, value: Pressure) -> Self {
        self.pressure = value;
        self
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Routes {
    pub declared: Vec<Vec<String>>,
    pub resolved: Vec<Path>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Path {
    pub links: Vec<usize>,
    pub group: Option<usize>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Demand {
    pub(crate) routes: Option<Box<Routes>>,
    pub(crate) id: String,
    pub(crate) amount: Quantity,
    pub(crate) batch: bool,
    pub(crate) slot: usize,
    pub(crate) pressure: Option<u64>,
}
impl Demand {
    pub(crate) fn paths(&self) -> &[Path] {
        self.routes.as_ref().map_or(&[], |r| &r.resolved)
    }
    /// Append one ordered, directed route. Earlier routes have priority.
    pub fn via<'a>(mut self, path: impl IntoIterator<Item = &'a str>) -> Self {
        self.routes
            .get_or_insert_with(|| {
                Box::new(Routes {
                    declared: vec![],
                    resolved: vec![],
                })
            })
            .declared
            .push(path.into_iter().map(String::from).collect());
        self
    }
    /// Charge once on the first successful step of each cycle.
    pub fn batch(id: &str, amount: impl Into<Quantity>) -> Self {
        Self {
            id: id.into(),
            amount: amount.into(),
            batch: true,
            slot: 0,
            pressure: None,
            routes: None,
        }
    }
    /// Require this many atoms per second for each operating step.
    pub fn flow(id: &str, per_second: impl Into<Quantity>) -> Self {
        Self {
            id: id.into(),
            amount: per_second.into(),
            batch: false,
            slot: 0,
            pressure: None,
            routes: None,
        }
    }
    pub fn pressure(mut self, min: u64) -> Self {
        self.pressure = Some(min);
        self
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Output {
    pub(crate) formula: Option<Box<Rule>>,
    pub id: String,
    pub quantity: Quantity,
    pub slot: usize,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Process {
    pub(crate) scope: Option<std::sync::Arc<std::collections::BTreeMap<String, String>>>,
    pub(crate) node: Option<String>,
    pub(crate) id: String,
    pub(crate) duration: u64,
    pub(crate) waiting: u64,
    pub(crate) proportional: bool,
    pub(crate) inputs: Vec<Demand>,
    pub(crate) outputs: Vec<Output>,
    pub(crate) dynamic: bool,
    pub(crate) condition: Option<Box<Rule>>,
    pub(crate) repeat: bool,
}
impl Process {
    /// Deliver incoming flows to this node.
    pub fn at(mut self, node: &str) -> Self {
        self.node = Some(node.into());
        self
    }
    pub fn new(id: &str, duration_steps: u64) -> Self {
        Self {
            id: id.into(),
            duration: duration_steps,
            scope: None,
            node: None,
            waiting: 0,
            proportional: false,
            inputs: vec![],
            outputs: vec![],
            dynamic: false,
            condition: None,
            repeat: false,
        }
    }
    pub fn produces(mut self, id: &str, amount: impl Into<Quantity>) -> Self {
        self.outputs.push(Output {
            formula: None,
            id: id.into(),
            quantity: amount.into(),
            slot: 0,
        });
        self
    }
    /// Compute an output from the snapshot on the last working step of a cycle.
    pub fn produces_with(mut self, id: &str, base: impl Into<Quantity>, formula: &str) -> Self {
        self.dynamic = true;
        self.outputs.push(Output {
            formula: Some(Rule::new(formula)),
            id: id.into(),
            quantity: base.into(),
            slot: 0,
        });
        self
    }
    /// Require a pure predicate on every working step.
    pub fn when(mut self, condition: &str) -> Self {
        self.condition = Some(Rule::new(condition));
        self
    }
    pub fn repeat(mut self) -> Self {
        self.repeat = true;
        self
    }
    /// A divisible observation window. One unconditional flow, no outputs.
    pub fn proportional(mut self) -> Self {
        self.proportional = true;
        self
    }
    pub fn waiting(mut self, steps: u64) -> Self {
        self.waiting = steps;
        self
    }
    pub fn needs(mut self, demand: Demand) -> Self {
        self.inputs.push(demand);
        self
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    Link(bool),
    Supply(Quantity),
    Pressure(u64),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    pub(crate) at: u64,
    pub(crate) id: String,
    pub(crate) change: Change,
}
impl Order {
    /// Switch one transport link at the beginning of a step.
    pub fn link(at_seconds: u64, id: &str, active: bool) -> Self {
        Self {
            at: at_seconds,
            id: id.into(),
            change: Change::Link(active),
        }
    }
    pub fn supply(at_seconds: u64, id: &str, rate: impl Into<Quantity>) -> Self {
        Self {
            at: at_seconds,
            id: id.into(),
            change: Change::Supply(rate.into()),
        }
    }
    pub fn pressure(at_seconds: u64, id: &str, value: u64) -> Self {
        Self {
            at: at_seconds,
            id: id.into(),
            change: Change::Pressure(value),
        }
    }
}
