//! Compares incremental structural edits with full preparation on populated snapshots.
//! Run with: cargo run --release --example measure_edits
use motor_gestion::{
    Archetype, Demand, Edit, Instance, Process, Read, Reconnect, Resource, RunOptions, World,
};
use std::hint::black_box;
use std::time::Instant;

const STEPS: u64 = 20;
const SAMPLES: usize = 21;

fn percentile(sorted: &[f64], percent: usize) -> f64 {
    sorted[(sorted.len() * percent).div_ceil(100) - 1]
}

fn verify(world: &World, edit: &Edit) {
    let result = world.edit(edit.clone()).unwrap();
    assert!(result.reused_processes > 0);
    let incremental = result.world;
    let full = world.edit_full(edit.clone()).unwrap().world;
    assert_eq!(incremental.state(), full.state());
    assert_eq!(
        incremental.instances().collect::<Vec<_>>(),
        full.instances().collect::<Vec<_>>()
    );

    // The following tick exercises the rebound Rust reads as well as tracing.
    let options = RunOptions {
        trace: true,
        workers: 1,
        ..Default::default()
    };
    let left = incremental
        .run(world.state().time() + 1, &[], options)
        .unwrap();
    let right = full.run(world.state().time() + 1, &[], options).unwrap();
    assert_eq!(left.world.state(), right.world.state());
    assert_eq!(left.events, right.events);
    assert_eq!(left.reviews, right.reviews);
}

fn measure(world: &World, edit: &Edit, incremental: bool) -> f64 {
    // Request cloning and result destruction are outside the timed interval.
    let request = edit.clone();
    let start = Instant::now();
    let result = if incremental {
        black_box(world.edit(black_box(request)).unwrap())
    } else {
        black_box(world.edit_full(black_box(request)).unwrap())
    };
    let elapsed = start.elapsed().as_secs_f64() * 1_000.0;
    drop(result);
    elapsed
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
    let temporary = Archetype::new("temporal")
        .resource(Resource::stock("reserva", STEPS / 2, STEPS / 2))
        .process(
            Process::new("gastar", 1)
                .repeat()
                .needs(Demand::flow("reserva", 1)),
        );

    println!(
        "instances,operation,samples,incremental_median_ms,incremental_p95_ms,full_median_ms,full_p95_ms"
    );
    for count in [1_000_usize, 10_000] {
        let instances = (1..count)
            .map(|i| Instance::new(&format!("taller-{i:05}"), &archetype).connect("red", "central"))
            .chain(std::iter::once(Instance::new("m-temporal", &temporary)));
        let world = World::new(
            1,
            vec![
                Resource::supply("central", 10_001).unit("J"),
                Resource::supply("central2", 10_001).unit("J"),
            ],
        )
        .unwrap()
        .change(instances, &[])
        .unwrap()
        .run(
            STEPS / 2,
            &[],
            RunOptions {
                trace: false,
                workers: 1,
                ..Default::default()
            },
        )
        .unwrap()
        .world;
        assert_eq!(
            world.state().stock("taller-00001.material"),
            Some(STEPS / 2)
        );

        let cases = [
            (
                "add",
                Edit::new().insert(Instance::new("a-new", &archetype).connect("red", "central")),
            ),
            (
                "reconnect",
                Edit::new().reconnect(Reconnect::new("taller-00001", "red", "central2")),
            ),
            ("remove", Edit::new().remove("m-temporal")),
        ];
        for (operation, edit) in cases {
            verify(&world, &edit);
            let mut incremental_ms = Vec::with_capacity(SAMPLES);
            let mut full_ms = Vec::with_capacity(SAMPLES);
            // One warmup pair, then 21 pairs with reversed order on alternating samples.
            for sample in 0..=SAMPLES {
                let (incremental, full) = if sample % 2 == 0 {
                    (measure(&world, &edit, true), measure(&world, &edit, false))
                } else {
                    let full = measure(&world, &edit, false);
                    (measure(&world, &edit, true), full)
                };
                if sample > 0 {
                    incremental_ms.push(incremental);
                    full_ms.push(full);
                }
            }
            incremental_ms.sort_by(f64::total_cmp);
            full_ms.sort_by(f64::total_cmp);
            println!(
                "{count},{operation},{SAMPLES},{:.4},{:.4},{:.4},{:.4}",
                incremental_ms[SAMPLES / 2],
                percentile(&incremental_ms, 95),
                full_ms[SAMPLES / 2],
                percentile(&full_ms, 95),
            );
        }
    }
}
