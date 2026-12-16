//! Measures binary snapshot saving and loading for populated Rust-rule worlds.
//! Run with: cargo run --release --example measure_save
use motor_gestion::{
    Archetype, Catalog, Demand, Instance, Process, Read, Resource, RunOptions, World,
};
use std::hint::black_box;
use std::time::Instant;

const STEPS: u64 = 20;
const SAMPLES: usize = 21;

fn percentile(sorted: &[f64], percent: usize) -> f64 {
    sorted[(sorted.len() * percent).div_ceil(100) - 1]
}

fn measure_save(catalog: &Catalog, world: &World) -> (Vec<u8>, f64) {
    let start = Instant::now();
    let bytes = black_box(catalog.save(black_box(world)).unwrap());
    let elapsed = start.elapsed().as_secs_f64() * 1_000.0;
    (bytes, elapsed)
}

fn measure_load(catalog: &Catalog, bytes: &[u8]) -> (World, f64) {
    let start = Instant::now();
    let world = black_box(catalog.load(black_box(bytes)).unwrap());
    let elapsed = start.elapsed().as_secs_f64() * 1_000.0;
    (world, elapsed)
}

fn verify(world: &World, resumed: &World) {
    assert_eq!(world.state(), resumed.state());
    assert_eq!(
        world.instances().collect::<Vec<_>>(),
        resumed.instances().collect::<Vec<_>>()
    );

    // Rust reads must still be bound to each instance after restoring its state.
    let options = RunOptions {
        trace: true,
        workers: 1,
        ..Default::default()
    };
    let until = world.state().time() + 1;
    let reference = world.run(until, &[], options).unwrap();
    let restored = resumed.run(until, &[], options).unwrap();
    assert_eq!(reference.world.state(), restored.world.state());
    assert_eq!(reference.events, restored.events);
    assert_eq!(reference.reviews, restored.reviews);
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
        .resource(Resource::stock("reserva", STEPS, STEPS))
        .process(
            Process::new("gastar", 1)
                .repeat()
                .needs(Demand::flow("reserva", 1)),
        );
    let base = World::new(1, vec![Resource::supply("central", 10_001).unit("J")]).unwrap();
    let catalog = Catalog::new("demo-v1", &base, [archetype.clone(), temporary.clone()]).unwrap();

    println!("instances,samples,bytes,save_median_ms,save_p95_ms,load_median_ms,load_p95_ms");
    for count in [1_000_usize, 10_000] {
        let instances = (1..count)
            .map(|i| Instance::new(&format!("taller-{i:05}"), &archetype).connect("red", "central"))
            .chain(std::iter::once(Instance::new("m-temporal", &temporary)));
        let world = base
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
        assert_eq!(world.instances().len(), count);
        assert_eq!(
            world.state().stock("taller-00001.material"),
            Some(STEPS / 2)
        );

        let reference_bytes = catalog.save(&world).unwrap();
        let resumed = catalog.load(&reference_bytes).unwrap();
        verify(&world, &resumed);
        let mut save_ms = Vec::with_capacity(SAMPLES);
        let mut load_ms = Vec::with_capacity(SAMPLES);
        // One warmup pair, then 21 pairs with reversed order on alternating samples.
        for sample in 0..=SAMPLES {
            let (bytes, saved, loaded, load) = if sample % 2 == 0 {
                let (bytes, saved) = measure_save(&catalog, &world);
                let (loaded, load) = measure_load(&catalog, &reference_bytes);
                (bytes, saved, loaded, load)
            } else {
                let (loaded, load) = measure_load(&catalog, &reference_bytes);
                let (bytes, saved) = measure_save(&catalog, &world);
                (bytes, saved, loaded, load)
            };
            assert_eq!(bytes, reference_bytes);
            drop((bytes, loaded));
            if sample > 0 {
                save_ms.push(saved);
                load_ms.push(load);
            }
        }
        save_ms.sort_by(f64::total_cmp);
        load_ms.sort_by(f64::total_cmp);
        println!(
            "{count},{SAMPLES},{},{:.4},{:.4},{:.4},{:.4}",
            reference_bytes.len(),
            save_ms[SAMPLES / 2],
            percentile(&save_ms, 95),
            load_ms[SAMPLES / 2],
            percentile(&load_ms, 95),
        );
    }
}
