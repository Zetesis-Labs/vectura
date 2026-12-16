//! Parse and check a rule once, resolving all resource names before execution.
use crate::{Pressure, Resource};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Expr {
    Number(u64),
    Bool(bool),
    Base,
    Time,
    Stock(usize),
    Pressure(usize),
    Not(Box<Expr>),
    Binary(Op, Box<Expr>, Box<Expr>),
    If(Box<Expr>, Box<Expr>, Box<Expr>),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

// A number derived from literals can take a unit from its context or act
// as a scalar. Once a unit is known, it cannot be dropped or converted.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Type<'a> {
    Bool,
    Number(Option<&'a str>),
}

impl<'a> Type<'a> {
    fn common(self, other: Self) -> Result<Self, String> {
        use Type::Number;
        match (self, other) {
            (a, b) if a == b => Ok(a),
            (Number(None), n @ Number(_)) | (n @ Number(_), Number(None)) => Ok(n),
            (Number(Some(a)), Number(Some(b))) => Err(format!("incompatible units {a} and {b}")),
            _ => Err("cannot mix boolean and numeric expressions".into()),
        }
    }

    fn boolean(self) -> Result<Self, String> {
        self.common(Self::Bool)
    }

    fn binary(self, op: Op, rhs: Self) -> Result<Self, String> {
        use Op::*;
        use Type::*;
        match op {
            And | Or => {
                self.boolean()?;
                rhs.boolean()
            }
            Eq | Ne => self.common(rhs).map(|_| Bool),
            _ if self == Bool || rhs == Bool => Err(format!("{op:?} requires numbers")),
            Lt | Le | Gt | Ge => self.common(rhs).map(|_| Bool),
            Add | Sub | Rem => self.common(rhs),
            Mul if self == Number(None) => Ok(rhs),
            Mul | Div if rhs == Number(None) => Ok(self),
            Mul => Err("multiplication requires a scalar factor".into()),
            Div => Err("division requires a scalar divisor".into()),
        }
    }
}

pub(crate) fn parse(
    text: &str,
    output_unit: Option<&str>,
    resources: &[Resource],
    index: &BTreeMap<String, usize>,
) -> Result<Expr, String> {
    if text.len() > 4096 {
        return Err("expression exceeds 4096 bytes".into());
    }
    let mut parser = Parser {
        rest: text,
        output_unit,
        resources,
        index,
        nodes: 0,
    };
    let (expr, ty) = parser.expression(0, 0)?;
    if !parser.rest.is_empty() {
        return Err(format!(
            "unexpected input at byte {}",
            text.len() - parser.rest.len()
        ));
    }
    match output_unit {
        Some(unit) => {
            Type::Number(Some(unit)).common(ty)?;
        }
        None => {
            ty.boolean()?;
        }
    }
    Ok(expr)
}

struct Parser<'a> {
    rest: &'a str,
    output_unit: Option<&'a str>,
    resources: &'a [Resource],
    index: &'a BTreeMap<String, usize>,
    nodes: usize,
}

type Parsed<'a> = Result<(Expr, Type<'a>), String>;

impl<'a> Parser<'a> {
    fn consume(&mut self, token: &str) -> Result<(), String> {
        self.rest = self
            .rest
            .trim_start()
            .strip_prefix(token)
            .ok_or_else(|| format!("expected {token:?}"))?;
        Ok(())
    }

    fn node(&mut self) -> Result<(), String> {
        self.nodes += 1;
        if self.nodes > 128 {
            return Err("expression exceeds 128 nodes".into());
        }
        Ok(())
    }

    // Precedence climbing. Bound recursion separately from the node count:
    // parentheses create no nodes, while a long left fold needs little recursion.
    fn expression(&mut self, min: u8, depth: usize) -> Parsed<'a> {
        if depth >= 32 {
            return Err("expression nesting exceeds 32 levels".into());
        }
        let (mut lhs, mut ty) = self.atom(depth + 1)?;
        let mut compared = false;
        loop {
            self.rest = self.rest.trim_start();
            let Some((token, op, precedence)) = operator(self.rest) else {
                break;
            };
            if precedence < min {
                break;
            }
            if precedence == COMPARISON {
                if compared {
                    return Err("chained comparisons require parentheses".into());
                }
                compared = true;
            }
            self.node()?;
            self.rest = &self.rest[token.len()..];
            let (rhs, right_ty) = self.expression(precedence + 1, depth + 1)?;
            ty = ty.binary(op, right_ty)?;
            lhs = Expr::Binary(op, Box::new(lhs), Box::new(rhs));
        }
        Ok((lhs, ty))
    }

    fn atom(&mut self, depth: usize) -> Parsed<'a> {
        self.rest = self.rest.trim_start();
        if self.rest.starts_with('(') {
            self.consume("(")?;
            let inner = self.expression(0, depth)?;
            self.consume(")")?;
            return Ok(inner);
        }
        self.node()?;
        if self.rest.starts_with('!') {
            self.consume("!")?;
            let (value, ty) = self.expression(6, depth)?;
            return Ok((Expr::Not(Box::new(value)), ty.boolean()?));
        }
        let end = self
            .rest
            .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .unwrap_or(self.rest.len());
        let (word, rest) = self.rest.split_at(end);
        self.rest = rest;
        match word {
            "" => Err("expected expression".into()),
            "true" | "false" => Ok((Expr::Bool(word == "true"), Type::Bool)),
            "base" => {
                let unit = self.output_unit.ok_or("base requires an output formula")?;
                Ok((Expr::Base, Type::Number(Some(unit))))
            }
            "tiempo_s" => Ok((Expr::Time, Type::Number(Some("s")))),
            "stock" | "presion" => self.read_resource(word),
            "if" => {
                let (condition, ty) = self.expression(0, depth)?;
                ty.boolean()?;
                self.consume("{")?;
                let (yes, left) = self.expression(0, depth)?;
                self.consume("}")?;
                self.consume("else")?;
                self.consume("{")?;
                let (no, right) = self.expression(0, depth)?;
                self.consume("}")?;
                Ok((
                    Expr::If(Box::new(condition), Box::new(yes), Box::new(no)),
                    left.common(right)?,
                ))
            }
            _ if word.as_bytes()[0].is_ascii_digit() => {
                let number = word
                    .parse()
                    .map_err(|_| format!("invalid u64 literal {word}"))?;
                Ok((Expr::Number(number), Type::Number(None)))
            }
            _ => Err(format!("unknown name {word}")),
        }
    }

    fn read_resource(&mut self, name: &str) -> Parsed<'a> {
        self.consume("(")?;
        self.consume("\"")?;
        let (id, rest) = self
            .rest
            .split_once('"')
            .ok_or("unterminated resource name")?;
        if id.contains('\\') || id.contains(char::is_control) {
            return Err("resource names cannot contain escapes or control characters".into());
        }
        self.rest = rest;
        self.consume(")")?;
        let &slot = self
            .index
            .get(id)
            .ok_or_else(|| format!("unknown resource {id}"))?;
        let resource = &self.resources[slot];
        if name == "stock" {
            if resource.capacity.is_none() {
                return Err(format!("{id}: stock requires storage"));
            }
            Ok((Expr::Stock(slot), Type::Number(Some(&resource.unit))))
        } else {
            if !matches!(resource.pressure, Pressure::Measured(_)) {
                return Err(format!("{id}: presion requires measured pressure"));
            }
            Ok((Expr::Pressure(slot), Type::Number(Some("bar"))))
        }
    }
}

const COMPARISON: u8 = 3;

fn operator(text: &str) -> Option<(&'static str, Op, u8)> {
    use Op::*;
    [
        ("||", Or, 1),
        ("&&", And, 2),
        ("==", Eq, COMPARISON),
        ("!=", Ne, COMPARISON),
        ("<=", Le, COMPARISON),
        (">=", Ge, COMPARISON),
        ("<", Lt, COMPARISON),
        (">", Gt, COMPARISON),
        ("+", Add, 4),
        ("-", Sub, 4),
        ("*", Mul, 5),
        ("/", Div, 5),
        ("%", Rem, 5),
    ]
    .into_iter()
    .find(|(token, _, _)| text.starts_with(token))
}
