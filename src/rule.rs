//! Pure expressions read the same snapshot used for joint allocation.
use super::{
    Error, Pressure, Resource,
    expression::{self, Expr, Op},
};
use std::collections::BTreeMap;

/// A named value captured from the snapshot before a process is evaluated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Read {
    Stock(String),
    Pressure(String),
}
impl Read {
    pub fn stock(id: &str) -> Self {
        Self::Stock(id.into())
    }
    pub fn pressure(id: &str) -> Self {
        Self::Pressure(id.into())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    Stock(usize),
    Pressure(usize),
}
impl Slot {
    fn value(self, input: RuleInput<'_>) -> Result<u64, &'static str> {
        match self {
            Self::Stock(i) => input.stock(i),
            Self::Pressure(i) => input.pressure(i),
        }
    }
}
// The callback and declared readings are shared by all copies of an archetype.
// Only these resolved slots vary with the instance and the current layout.
type Callback = dyn Fn(RuleInput<'_>, &[Slot]) -> Result<u64, &'static str> + Send + Sync;
#[derive(Clone)]
struct RustRule {
    reads: std::sync::Arc<[Read]>,
    source: std::sync::Arc<Callback>,
    slots: Box<[Slot]>,
}
impl Read {
    fn resolve(
        &self,
        resources: &[Resource],
        index: &BTreeMap<String, usize>,
    ) -> Result<Slot, String> {
        let id = match self {
            Self::Stock(id) | Self::Pressure(id) => id,
        };
        let i = *index
            .get(id)
            .ok_or_else(|| format!("unknown rule reference {id}"))?;
        match self {
            Self::Stock(_) if resources[i].capacity.is_some() => Ok(Slot::Stock(i)),
            Self::Stock(_) => Err(format!("{id}: rule stock requires a stock resource")),
            Self::Pressure(_) if matches!(resources[i].pressure, Pressure::Measured(_)) => {
                Ok(Slot::Pressure(i))
            }
            Self::Pressure(_) => Err(format!("{id}: rule pressure requires a measured pressure")),
        }
    }
}
impl std::fmt::Debug for RustRule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RustRule")
    }
}
impl PartialEq for RustRule {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.source, &other.source) && self.slots == other.slots
    }
}
impl Eq for RustRule {}

#[derive(Clone, Copy)]
pub struct RuleInput<'a> {
    pub time: u64,
    pub base: u64,
    pub(crate) balances: &'a [u64],
    pub(crate) pressures: &'a [Pressure],
}

impl RuleInput<'_> {
    pub fn stock(self, i: usize) -> Result<u64, &'static str> {
        self.balances.get(i).copied().ok_or("invalid stock slot")
    }
    pub fn pressure(self, i: usize) -> Result<u64, &'static str> {
        match self.pressures.get(i) {
            Some(Pressure::Measured(value)) => Ok(*value),
            _ => Err("missing pressure"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Rule {
    text: String,
    expr: Option<Expr>,
    native: Option<Native>,
    rust: Option<RustRule>,
}

impl Rule {
    pub fn new(text: &str) -> Box<Self> {
        Box::new(Self {
            text: text.to_owned(),
            expr: None,
            native: None,
            rust: None,
        })
    }
    fn from_rust<const N: usize>(
        reads: [Read; N],
        f: impl Fn(u64, u64, [u64; N]) -> Result<u64, &'static str> + Send + Sync + 'static,
    ) -> Box<Self> {
        let source = std::sync::Arc::new(move |input: RuleInput<'_>, slots: &[Slot]| {
            let mut values = [0; N];
            for (value, slot) in values.iter_mut().zip(slots) {
                *value = slot.value(input)?;
            }
            f(input.time, input.base, values)
        });
        Box::new(Self {
            text: String::new(),
            expr: None,
            native: None,
            rust: Some(RustRule {
                source,
                reads: reads.into(),
                slots: Box::default(),
            }),
        })
    }
    pub fn prepare(
        &mut self,
        unit: Option<&str>,
        resources: &[Resource],
        index: &BTreeMap<String, usize>,
        owner: &str,
    ) -> Result<(), Error> {
        if let Some(rust) = &mut self.rust {
            rust.slots = rust
                .reads
                .iter()
                .map(|read| read.resolve(resources, index))
                .collect::<Result<_, _>>()
                .map_err(|why| Error::new(format!("{owner}: {why}")))?;
            return Ok(());
        }
        let expr = expression::parse(&self.text, unit, resources, index)
            .map_err(|why| Error::new(format!("{owner}: {why}")))?;
        self.expr = Some(expr);
        Ok(())
    }
    pub(crate) fn declaration(&self) -> (&str, Option<&[Read]>) {
        (
            &self.text,
            self.rust.as_ref().map(|rust| rust.reads.as_ref()),
        )
    }
    pub(crate) fn is_rust(&self) -> bool {
        self.rust.is_some()
    }

    pub(crate) fn reindex(&mut self, positions: &[Option<usize>]) -> Result<(), Error> {
        let rust = self.rust.as_mut().expect("only reusable Rust rules");
        for slot in &mut rust.slots {
            let (Slot::Stock(i) | Slot::Pressure(i)) = slot;
            *i = positions[*i].ok_or_else(|| Error::new("removed rule dependency"))?;
        }
        Ok(())
    }

    pub fn eval(&self, v: RuleInput<'_>) -> Result<u64, &'static str> {
        if let Some(rust) = &self.rust {
            return (rust.source)(v, &rust.slots);
        }
        if let Some(native) = &self.native {
            return (native.0)(v);
        }
        evaluate(self.expr.as_ref().ok_or("unprepared rule")?, v)
    }
}

impl crate::Process {
    /// Trusted, pure predicate receiving time in seconds and values in declaration
    /// order. Return an error to abort the step. Never read a clock or global state.
    pub fn when_rust<const N: usize>(
        mut self,
        reads: [Read; N],
        predicate: fn(u64, [u64; N]) -> Result<bool, &'static str>,
    ) -> Self {
        self.condition = Some(Rule::from_rust(reads, move |time, _, values| {
            predicate(time, values).map(u64::from)
        }));
        self
    }
    /// Trusted, pure output function receiving time in seconds, base amount and
    /// readings in declaration order. Use checked arithmetic and propagate errors.
    pub fn produces_rust<const N: usize>(
        mut self,
        id: &str,
        amount: impl Into<crate::Quantity>,
        reads: [Read; N],
        formula: fn(u64, u64, [u64; N]) -> Result<u64, &'static str>,
    ) -> Self {
        self.dynamic = true;
        self.outputs.push(crate::model::Output {
            formula: Some(Rule::from_rust(reads, formula)),
            id: id.into(),
            quantity: amount.into(),
            slot: 0,
        });
        self
    }
}

fn evaluate(e: &Expr, v: RuleInput<'_>) -> Result<u64, &'static str> {
    Ok(match e {
        Expr::Number(n) => *n,
        Expr::Bool(b) => u64::from(*b),
        Expr::Base => v.base,
        Expr::Time => v.time,
        Expr::Stock(i) => v.stock(*i)?,
        Expr::Pressure(i) => v.pressure(*i)?,
        Expr::Not(x) => u64::from(evaluate(x, v)? == 0),
        Expr::If(c, x, y) => evaluate(if evaluate(c, v)? != 0 { x } else { y }, v)?,
        Expr::Binary(op, x, y) => {
            let a = evaluate(x, v)?;
            if matches!(op, Op::And) && a == 0 {
                return Ok(0);
            }
            if matches!(op, Op::Or) && a != 0 {
                return Ok(1);
            }
            let b = evaluate(y, v)?;
            match op {
                Op::Add => a.checked_add(b).ok_or("addition overflow")?,
                Op::Sub => a.checked_sub(b).ok_or("subtraction underflow")?,
                Op::Mul => a.checked_mul(b).ok_or("multiplication overflow")?,
                Op::Div => a.checked_div(b).ok_or("division by zero")?,
                Op::Rem => a.checked_rem(b).ok_or("remainder by zero")?,
                Op::Eq => u64::from(a == b),
                Op::Ne => u64::from(a != b),
                Op::Lt => u64::from(a < b),
                Op::Le => u64::from(a <= b),
                Op::Gt => u64::from(a > b),
                Op::Ge => u64::from(a >= b),
                Op::And | Op::Or => b,
            }
        }
    })
}

/// Only the postbuild compiler supplies functions. Never load code from definitions.
pub type NativeRule = fn(RuleInput<'_>) -> Result<u64, &'static str>;

#[derive(Debug, Clone)]
struct Native(std::sync::Arc<NativeRule>);
impl PartialEq for Native {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for Native {}

// Construct Rust exclusively from checked operations, numeric values and slots.
// Keep boolean short-circuiting and the evaluator's checked arithmetic.
fn emit(e: &Expr) -> String {
    match e {
        Expr::Number(n) => format!("{n}u64"),
        Expr::Bool(b) => format!("{}u64", u64::from(*b)),
        Expr::Stock(i) => format!("v.stock({i})?"),
        Expr::Pressure(i) => format!("v.pressure({i})?"),
        Expr::Time => "v.time".into(),
        Expr::Base => "v.base".into(),
        Expr::Not(x) => format!("u64::from(({}) == 0)", emit(x)),
        Expr::If(c, x, y) => format!(
            "(if ({}) != 0 {{ {} }} else {{ {} }})",
            emit(c),
            emit(x),
            emit(y)
        ),
        Expr::Binary(op, x, y) => {
            let a = emit(x);
            let b = emit(y);
            let checked =
                |name: &str, why: &str| format!("({a}).checked_{name}({b}).ok_or({why:?})?");
            let cmp = |operator: &str| format!("u64::from(({a}) {operator} ({b}))");
            match op {
                Op::Add => checked("add", "addition overflow"),
                Op::Sub => checked("sub", "subtraction underflow"),
                Op::Mul => checked("mul", "multiplication overflow"),
                Op::Div => checked("div", "division by zero"),
                Op::Rem => checked("rem", "remainder by zero"),
                Op::Eq => cmp("=="),
                Op::Ne => cmp("!="),
                Op::Lt => cmp("<"),
                Op::Le => cmp("<="),
                Op::Gt => cmp(">"),
                Op::Ge => cmp(">="),
                Op::And => format!("u64::from(({a}) != 0 && ({b}) != 0)"),
                Op::Or => format!("u64::from(({a}) != 0 || ({b}) != 0)"),
            }
        }
    }
}

impl Rule {
    fn source(&self) -> String {
        emit(self.expr.as_ref().expect("prepared plan"))
    }
}
impl super::Plan {
    /// Deduplicate identical functions after resolving all resource references.
    pub fn native_expressions(&self) -> std::collections::BTreeSet<String> {
        self.0
            .processes
            .iter()
            .flat_map(|p| {
                p.condition
                    .iter()
                    .chain(p.outputs.iter().filter_map(|o| o.formula.as_ref()))
            })
            .filter(|rule| rule.rust.is_none())
            .map(|rule| rule.source())
            .collect()
    }
    /// Bind trusted functions generated by the same version of the postbuild tool.
    /// A missing function is a build error, never a fallback to interpretation.
    pub fn with_native_rules(mut self, table: &[(&str, NativeRule)]) -> Result<Self, Error> {
        let entries: BTreeMap<_, _> = table
            .iter()
            .map(|&(s, f)| (s, Native(std::sync::Arc::new(f))))
            .collect();
        if entries.len() != table.len() {
            return Err(Error::new("duplicate native rule"));
        }
        for p in &mut std::sync::Arc::make_mut(&mut self.0).processes {
            for rule in p
                .condition
                .iter_mut()
                .chain(p.outputs.iter_mut().filter_map(|o| o.formula.as_mut()))
            {
                if rule.rust.is_some() {
                    continue;
                }
                let source = rule.source();
                let native = entries
                    .get(source.as_str())
                    .ok_or_else(|| Error::new(format!("{}: missing native rule", p.id)))?;
                rule.native = Some(native.clone());
            }
        }
        Ok(self)
    }
}
