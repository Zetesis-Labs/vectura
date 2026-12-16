//! Measures dynamic instance admission and full simulation steps in release mode.
//! Run with: cargo run --release --example measure_world
use motor_gestion::{Archetype, Demand, Instance, Process, Read, Resource, RunOptions, World};
use std::hint::black_box;
use std::time::Instant;

const STEPS: u64 = 20;
const SAMPLES: usize = 21;

fn percentile(sorted: &[f64], percent: usize) -> f64 {
    sorted[(sorted.len() * percent).div_ceil(100) - 1]
}

fn main() {
    let archetype = Archetype::new("taller")
        .port("red", "J")
        .resource(Resource::stock("material", STEPS, STEPS))
        .process(
            Process::new("producir", 1)
                .repeat()
                .needs(Demand::flow("material", 1))
                .needs(Demand::flow("red", (1, "J")))
                .when_rust([Read::stock("material")], |_time, [n]| Ok(n > 0)),
        );

    println!(
        "instances,steps,samples,admit_median_ms,admit_p95_ms,step_median_ms,step_p95_ms,add_one_median_ms,add_one_p95_ms"
    );
    for count in [1_000_usize, 10_000] {
        let ids = (1..=count)
            .map(|i| format!("taller-{i:05}"))
            .collect::<Vec<_>>();
        let removed = ids.iter().map(String::as_str).collect::<Vec<_>>();
        let local_material = ids
            .iter()
            .map(|id| format!("{id}.material"))
            .collect::<Vec<_>>();
        let mut admit_ms = Vec::with_capacity(SAMPLES);
        let mut extra_ms = Vec::with_capacity(SAMPLES);
        let mut step_ms = Vec::with_capacity(SAMPLES);

        // The first complete lifecycle warms the code paths; only the next 21 count.
        for sample in 0..=SAMPLES {
            let instances = ids
                .iter()
                .map(|id| Instance::new(id.as_str(), &archetype).connect("red", "central"))
                .collect::<Vec<_>>();
            let world = World::new(1, vec![Resource::supply("central", 10_000).unit("J")]).unwrap();

            let start = Instant::now();
            let world = black_box(world.change(instances, &[]).unwrap());
            let admitted = start.elapsed().as_secs_f64() * 1_000.0;
            for name in &local_material {
                assert_eq!(world.state().stock(name), Some(STEPS));
            }

            let start = Instant::now();
            let report = black_box(
                world
                    .run(
                        STEPS,
                        &[],
                        RunOptions {
                            trace: false,
                            workers: 1,
                            ..Default::default()
                        },
                    )
                    .unwrap(),
            );
            let per_step = start.elapsed().as_secs_f64() * 1_000.0 / STEPS as f64;
            let world = report.world;
            for name in &local_material {
                assert_eq!(world.state().stock(name), Some(0));
            }
            assert_eq!(
                world.state().balance("central").unwrap().consumed,
                (count as u128) * u128::from(STEPS)
            );

            // Isolate one structural edit on a populated snapshot.
            let extra = Instance::new("extra", &archetype).connect("red", "central");
            let start = Instant::now();
            let expanded = black_box(world.change([extra], &[]).unwrap());
            let edited = start.elapsed().as_secs_f64() * 1_000.0;
            assert_eq!(expanded.state().stock("extra.material"), Some(STEPS));
            assert_eq!(expanded.state().stock("taller-00001.material"), Some(0));
            assert_eq!(expanded.instances().len(), count + 1);
            drop(expanded);

            // All instances have finished consuming their local stock.
            let world = world.change([], &removed).unwrap();
            for name in &local_material {
                assert_eq!(world.state().stock(name), None);
            }

            if sample > 0 {
                admit_ms.push(admitted);
                step_ms.push(per_step);
                extra_ms.push(edited);
            }
        }

        admit_ms.sort_by(f64::total_cmp);
        step_ms.sort_by(f64::total_cmp);
        extra_ms.sort_by(f64::total_cmp);
        println!(
            "{count},{STEPS},{SAMPLES},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4}",
            admit_ms[SAMPLES / 2],
            percentile(&admit_ms, 95),
            step_ms[SAMPLES / 2],
            percentile(&step_ms, 95),
            extra_ms[SAMPLES / 2],
            percentile(&extra_ms, 95)
        );
    }
}
