//! End-to-end headless measurement. Run in release mode.
use motor_gestion::{Demand, Order, Plan, Pressure, Process, Resource, RunOptions};
use std::hint::black_box;
use std::time::Instant;

fn main() {
    const N: usize = 10_000;
    const GRID: usize = 100;
    const STEPS: u64 = 20;
    const SAMPLES: usize = 21;
    println!(
        "processes,water_pools,changed_grids_pct,trace,workers,median_ms_per_step,p95_ms_per_step"
    );
    for pools in [1, GRID] {
        let tanks = (0..pools).map(|i| {
            Resource::stock(&format!("w{i}"), 1_000_000, 1_000_000)
                .pressure(Pressure::Measured(3))
                .limit((N / pools) as u64 * 2)
                .period(10)
        });
        let power =
            (0..GRID).map(|i| Resource::supply(&format!("g{i}"), (N / GRID) as u64).period(10));
        let processes = (0..N).map(|i| {
            Process::new(&format!("kiln-{i:05}"), 10)
                .needs(Demand::flow(&format!("w{}", i % pools), 2).pressure(3))
                .needs(Demand::flow(&format!("g{}", i % GRID), 1))
                .repeat()
        });
        let plan = Plan::prepare(1, tanks.chain(power).collect(), processes.collect()).unwrap();
        let initial = plan.start();
        for changed in [1, 10, 100] {
            let orders = (1..STEPS)
                .flat_map(|t| {
                    (0..changed).map(move |g| {
                        Order::supply(t, &format!("g{g}"), if t % 2 == 1 { 50 } else { 100 })
                    })
                })
                .collect::<Vec<_>>();
            let reference = plan
                .run(
                    &initial,
                    STEPS,
                    &orders,
                    RunOptions {
                        trace: false,
                        refresh_all: true,
                        workers: 1,
                    },
                )
                .unwrap()
                .state;
            for (trace, workers) in [(false, 1), (false, 4), (true, 1)] {
                let opts = RunOptions {
                    trace,
                    workers,
                    ..Default::default()
                };
                let mut times = Vec::new();
                for _ in 0..SAMPLES {
                    let t = Instant::now();
                    let run = black_box(plan.run(&initial, STEPS, &orders, opts).unwrap());
                    let elapsed = t.elapsed();
                    assert_eq!(run.state, reference);
                    times.push(elapsed.as_secs_f64() * 1000.0 / STEPS as f64);
                }
                times.sort_by(f64::total_cmp);
                println!(
                    "{N},{pools},{changed},{trace},{workers},{:.4},{:.4}",
                    times[SAMPLES / 2],
                    times[(SAMPLES * 95).div_ceil(100) - 1]
                );
            }
        }
    }
}
