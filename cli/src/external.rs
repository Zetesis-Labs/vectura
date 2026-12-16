//! File and stdin adapter for the two definition commands.
use super::definition::{self, Scenario, error};
use motor_gestion::{NativeRule, Plan, RunOptions};
use serde_json::{Value, json};
use std::fmt::Write;
use std::io::{self, Read};

fn trace_option(execute: bool, mut args: impl Iterator<Item = String>) -> Result<bool, Value> {
    Ok(match args.next() {
        None => true,
        Some(flag) if execute && flag == "--resumen" && args.next().is_none() => false,
        Some(flag) => {
            return Err(error(
                "argument",
                "",
                format!("opción inválida o repetida {flag}"),
            ));
        }
    })
}

pub(super) fn command(mode: &str, mut args: impl Iterator<Item = String>) -> Result<String, Value> {
    let path = args
        .next()
        .ok_or_else(|| error("argument", "", "falta el fichero o -"))?;
    let trace = trace_option(mode == "ejecutar", args)?;
    let mut input: Box<dyn Read> = if path == "-" {
        Box::new(io::stdin())
    } else {
        Box::new(std::fs::File::open(&path).map_err(|e| error("io", &path, e))?)
    };
    let mut bytes = Vec::new();
    input
        .read_to_end(&mut bytes)
        .map_err(|e| error("io", &path, e))?;
    let scenario = definition::load(&bytes)?;
    if mode == "ejecutar" {
        return execute(scenario, trace);
    }
    scenario
        .plan
        .validate_orders(scenario.until, &scenario.orders)
        .map_err(|e| error("invalid_order", "$.ordenes", e))?;
    if mode == "generar" {
        return Ok(generate(&scenario.plan));
    }
    Ok(json!({"valido":true,"escenario":scenario.name,"version":scenario.version}).to_string())
}

fn generate(plan: &Plan) -> String {
    let mut source = String::from(
        r#"#![forbid(unsafe_code)]
#![allow(unused_parens,unused_variables)]
fn main(){
motor_gestion_cli::run_native(include_bytes!("scenario.json"), &[
"#,
    );
    for expression in plan.native_expressions() {
        writeln!(source, "({expression:?}, |v| Ok({expression})),").unwrap();
    }
    source.push_str("]);\n}");
    source
}

/// Entry point linked into an executable by the postbuild compiler.
pub fn run_native(bytes: &[u8], table: &[(&str, NativeRule)]) {
    let result = definition::load(bytes).and_then(|mut scenario| {
        let mut args = std::env::args().skip(1).peekable();
        if args.peek().is_some_and(|s| s == "--medir") && args.len() == 1 {
            let native = scenario
                .plan
                .clone()
                .with_native_rules(table)
                .map_err(|e| error("native", "$", e))?;
            return super::measure::compare(&scenario, &native);
        }
        let trace = trace_option(true, args)?;
        scenario.plan = scenario
            .plan
            .with_native_rules(table)
            .map_err(|e| error("native", "$", e))?;
        execute(scenario, trace)
    });
    match result {
        Ok(output) => println!("{output}"),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2)
        }
    }
}

fn execute(scenario: Scenario, trace: bool) -> Result<String, Value> {
    let Scenario {
        name,
        plan,
        orders,
        until,
        ..
    } = scenario;
    let report = plan
        .run(
            &plan.start(),
            until,
            &orders,
            RunOptions {
                trace,
                ..Default::default()
            },
        )
        .map_err(|e| {
            if let (Some(rule),Some(last))=(&e.rule,&e.last) {
                json!({"codigo":"rule_evaluation","error":e.message,"tiempo":last.time(),"proceso":rule.process,"salida":rule.output})
            }else if e.last.is_some() {
                error("simulation", "$", e)
            } else {
                error("invalid_order", "$.ordenes", e)
            }
        })?;
    Ok(super::render(&name, &report))
}
