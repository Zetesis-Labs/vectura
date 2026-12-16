//! Compare complete steps in the same process, excluding compilation and I/O.
use super::definition::{Scenario, error};
use motor_gestion::{Plan, RunOptions};
use serde_json::{Value, json};
use std::time::Instant;

pub(super) fn compare(s: &Scenario, native: &Plan) -> Result<String, Value> {
    const N: usize = 21;
    let plans = [&s.plan, native];
    let starts = plans.map(Plan::start);
    let mut samples = [[0.; N]; 2];
    let mut expected = None;
    // One warmup pair, then alternate which implementation runs first.
    for round in 0..=N {
        for i in [round % 2, 1 - round % 2] {
            let now = Instant::now();
            let report = plans[i]
                .run(
                    &starts[i],
                    s.until,
                    &s.orders,
                    RunOptions {
                        trace: false,
                        ..Default::default()
                    },
                )
                .map_err(|e| error("simulation", "$", e))?;
            let elapsed = now.elapsed().as_secs_f64() * 1000. / s.steps as f64;
            if round == 0 {
                let summary = super::render(&s.name, &report);
                if expected.as_ref().is_some_and(|value| value != &summary) {
                    return Err(error(
                        "mismatch",
                        "$",
                        "los balances y el progreso difieren",
                    ));
                }
                expected = Some(summary);
            } else {
                samples[i][round - 1] = elapsed;
            }
        }
    }
    let [reference, compiled] = samples.map(|mut timings| {
        timings.sort_by(f64::total_cmp);
        json!({"mediana":timings[N/2],"p95":timings[(N*95).div_ceil(100)-1]})
    });
    Ok(json!({
        "escenario":s.name,"procesos":starts[0].processes().count(),"pasos":s.steps,"muestras":N,
        "unidad":"ms/paso","evaluador":reference,"nativo":compiled
    })
    .to_string())
}
