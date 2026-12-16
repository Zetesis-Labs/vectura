//! A deterministic fixed-step simulation. Plans are reusable and runs preserve
//! their input state. All timestamps are in whole simulated seconds.
//!
//! ```
//! use motor_gestion::{Demand, Order, Plan, Pressure, Process, Resource};
//! # fn main() -> Result<(), motor_gestion::Error> {
//! let water = Resource::stock("water", 100, 100).unit("L").pressure(Pressure::Measured(3));
//! let grid = Resource::supply("power", 180).unit("J").period(10);
//! let kiln = Process::new("kiln", 10)
//!     .needs(Demand::flow("water", (2, "L")).pressure(3))
//!     .needs(Demand::flow("power", (180, "J")));
//! let plan = Plan::prepare(1, vec![water, grid], vec![kiln])?;
//! let initial = plan.start();
//! let outage = Order::supply(4, "power", (0, "J"));
//! let run = plan.advance(&initial, 10, &[outage])?;
//! assert_eq!(run.state.stock("water"), Some(92));
//! assert_eq!(plan.advance(&initial, 10, &[])?.state.stock("water"), Some(80));
//! # Ok(())
//! # }
//! ```
use std::{collections::BTreeMap, fmt, sync::Arc};
mod allocation;
mod expression;
mod rule;
use rule::Rule;
pub use rule::{NativeRule, Read, RuleInput};
mod model;
mod network;
pub use network::{Link, LinkState, Node};
mod plan;
mod step;
mod supply;
mod world;
pub use world::{
    Archetype, Catalog, Edit, EditReport, Instance, Reconnect, Recording, Replay, Transfer, World,
    WorldReport,
};

/// Overrides used to compare execution strategies on the same logical plan.
#[derive(Clone, Copy, Debug)]
pub struct RunOptions {
    /// Retain per-step explanations and resource movements.
    pub trace: bool,
    /// Recompute all service limits on every step, even while valid.
    pub refresh_all: bool,
    /// Number of workers for read-only proposal evaluation. Settlement is ordered.
    pub workers: usize,
}
impl Default for RunOptions {
    fn default() -> Self {
        Self {
            trace: true,
            refresh_all: false,
            workers: 1,
        }
    }
}
pub use model::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleLocation {
    pub process: String,
    /// Index in the process outputs, or None for its activation condition.
    pub output: Option<usize>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteLocation {
    pub process: String,
    pub input: usize,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub route: Option<Box<RouteLocation>>,
    pub rule: Option<RuleLocation>,
    pub message: String,
    /// Present on runtime failure, before the rejected step.
    pub last: Option<Box<State>>,
}
impl Error {
    fn at_rule(mut self, process: &str, output: Option<usize>) -> Self {
        self.rule = Some(RuleLocation {
            process: process.into(),
            output,
        });
        self
    }
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            last: None,
            rule: None,
            route: None,
        }
    }
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for Error {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    LinkClosed {
        link: String,
    },
    LinkCapacity {
        link: String,
        needed: u128,
        available: u64,
    },
    ConditionFalse,
    FlowLimit {
        resource: String,
        needed: u64,
        available: u64,
    },
    Unavailable {
        resource: String,
        cause: String,
    },
    OutputFull {
        resource: String,
        required: u64,
        free: u64,
    },
    /// Lower bound on the pressure deficit for this route or an earlier delivery.
    DeliveryPressure {
        resource: String,
        deficit_mbar: u128,
        protected: bool,
    },
    Pressure {
        resource: String,
        required: u64,
        actual: u64,
    },
    Insufficient {
        resource: String,
        needed: u64,
        available: u64,
    },
}
impl fmt::Display for Block {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LinkClosed { link } => write!(f, "link {link} is closed"),
            Self::LinkCapacity {
                link,
                needed,
                available,
            } => write!(f, "link {link} needs {needed}, available {available}"),
            Self::ConditionFalse => write!(f, "condition false"),
            Self::FlowLimit {
                resource,
                needed,
                available,
            } => write!(
                f,
                "flow limit for {resource}: need {needed}, available {available} per step"
            ),
            Self::Unavailable { resource, cause } => {
                write!(f, "{resource} unavailable due to {cause}")
            }
            Self::OutputFull {
                resource,
                required,
                free,
            } => write!(f, "output full {resource}: need {required}, free {free}"),
            Self::DeliveryPressure {
                resource,
                deficit_mbar,
                protected,
            } => {
                let target = if *protected {
                    "prior delivery"
                } else {
                    "delivery"
                };
                write!(
                    f,
                    "low pressure for {resource}: {target} short by at least {deficit_mbar} mbar"
                )
            }
            Self::Pressure {
                resource,
                required,
                actual,
            } => write!(
                f,
                "low pressure for {resource}: need {required}, measured {actual}"
            ),
            Self::Insufficient {
                resource,
                needed,
                available,
            } => write!(
                f,
                "insufficient {resource}: need {needed}, available {available}"
            ),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    /// Net deliveries and accepted paths, only for transported inputs.
    pub deliveries: BTreeMap<String, Delivery>,
    pub at: u64,
    pub process: String,
    pub block: Option<Block>,
    pub consumed: BTreeMap<String, u64>,
    pub produced: BTreeMap<String, u64>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub state: State,
    pub events: Vec<Event>,
    pub reviews: u128,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub steps: u64,
    pub completed: u64,
    pub waiting: u64,
    pub shortage: u64,
    credit: i128,
    denominator: i128,
}
/// Cumulative movements since start, including steps run without trace.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Balance {
    /// Part of gross consumption lost in transport.
    pub lost: u128,
    pub consumed: u128,
    pub produced: u128,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    links: Vec<LinkState>,
    totals: Vec<Balance>,
    spec: Arc<Spec>,
    time: u64,
    balances: Vec<u64>,
    pressure: Vec<Pressure>,
    progress: Vec<Progress>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delivery {
    /// Final pressure at the destination, for hydraulic routes only.
    pub pressure_mbar: Option<u128>,
    pub amount: u64,
    pub route: Vec<String>,
}

impl State {
    pub fn link(&self, id: &str) -> Option<&LinkState> {
        self.links.get(*self.spec.network.index.get(id)?)
    }
    /// Link identifier, resource, distance and current cumulative balance.
    pub fn links(&self) -> impl ExactSizeIterator<Item = (&str, &str, u64, &LinkState)> {
        self.spec
            .network
            .links
            .iter()
            .zip(&self.links)
            .map(|(e, s)| (e.id.as_str(), e.resource.as_str(), e.length, s))
    }

    pub fn time(&self) -> u64 {
        self.time
    }
    pub fn balance(&self, id: &str) -> Option<Balance> {
        Some(self.totals[*self.spec.index.get(id)?])
    }
    pub fn pressure(&self, id: &str) -> Option<Pressure> {
        Some(self.pressure[*self.spec.index.get(id)?])
    }
    pub fn stocks(&self) -> impl Iterator<Item = (&str, u64)> {
        self.spec
            .resources
            .iter()
            .zip(&self.balances)
            .filter_map(|(r, &v)| r.capacity.map(|_| (r.id.as_str(), v)))
    }
    pub fn balances(&self) -> impl Iterator<Item = (&str, &str, Balance)> {
        self.spec
            .resources
            .iter()
            .zip(&self.totals)
            .map(|(r, &b)| (r.id.as_str(), r.unit.as_str(), b))
    }
    pub fn processes(&self) -> impl Iterator<Item = (&str, &Progress)> {
        self.spec
            .processes
            .iter()
            .zip(&self.progress)
            .map(|(p, pr)| (p.id.as_str(), pr))
    }
    pub fn stock(&self, id: &str) -> Option<u64> {
        let i = *self.spec.index.get(id)?;
        self.spec.resources[i].capacity.map(|_| self.balances[i])
    }
    pub fn process(&self, id: &str) -> Option<&Progress> {
        let i = self
            .spec
            .processes
            .binary_search_by(|p| p.id.as_str().cmp(id))
            .ok()?;
        Some(&self.progress[i])
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Spec {
    network: network::Network,
    schedule: supply::Schedule,
    step: u64,
    resources: Vec<Resource>,
    index: BTreeMap<String, usize>,
    processes: Vec<Process>,
}
#[derive(Clone, Debug)]
pub struct Plan(Arc<Spec>);
