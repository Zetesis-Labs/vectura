//! Full-step benchmark with a shared inlet, a backup and individual branches.
use motor_gestion::{Demand, Link, Node, Order, Plan, Pressure, Process, Resource, RunOptions};
use std::time::Instant;

fn main() {
    let hydraulic = match std::env::args().nth(1).as_deref() {
        None => false,
        Some("--hidraulico") => true,
        Some(arg) => panic!("unknown argument: {arg}"),
    };
    const COUNT: u64 = 10_000;
    const STEPS: u64 = 20;
    const SAMPLES: usize = 21;
    let mut water = Resource::stock("agua", COUNT * 10 * STEPS, COUNT * 10 * STEPS)
        .unit("L")
        .at("origen");
    if hydraulic {
        water = water.hydraulic().pressure(Pressure::Measured(205));
    }
    let resources = vec![
        water,
        Resource::supply("red", COUNT * 3).unit("J").at("origen"),
    ];
    let mut nodes = vec![Node::new("origen", 0, 0), Node::new("union", 2, 0)];
    let trunk = |name| {
        let link =
            Link::new(name, "origen", "union", "agua", (10 * COUNT, "L")).loss_per_cell(1000);
        if hydraulic {
            link.resistance_per_cell(1)
        } else {
            link
        }
    };
    let mut links = vec![trunk("principal"), trunk("reserva")];
    let mut processes = Vec::new();
    for i in 0..COUNT {
        let id = format!("parcela-{i:05}");
        let branch = format!("ramal-{i}");
        let wire = format!("cable-{i}");
        nodes.push(Node::new(&id, 3 + (i % 100) as i64, (i / 100) as i64));
        let water_link = Link::new(&branch, "union", &id, "agua", (8, "L"));
        links.push(if hydraulic {
            water_link.resistance_per_cell(1)
        } else {
            water_link
        });
        links.push(Link::new(&wire, "origen", &id, "red", (3, "J")));
        let mut water_demand = Demand::flow("agua", (8, "L"))
            .via(["principal", &branch])
            .via(["reserva", &branch]);
        if hydraulic {
            water_demand = water_demand.pressure(3);
        }
        processes.push(
            Process::new(&id, 1)
                .at(&id)
                .repeat()
                .needs(water_demand)
                .needs(Demand::flow("red", (3, "J")).via([wire.as_str()])),
        );
    }
    let plan = Plan::prepare_network(1, resources, processes, nodes, links).unwrap();
    let initial = plan.start();
    println!("processes,links,backup_steps,median_ms_per_step,p95_ms_per_step");
    for diverted in [0, 5, 20] {
        let orders = match diverted {
            0 => vec![],
            5 => vec![
                Order::link(10, "principal", false),
                Order::link(15, "principal", true),
            ],
            _ => vec![Order::link(0, "principal", false)],
        };
        let mut times = Vec::new();
        for sample in 0..=SAMPLES {
            let now = Instant::now();
            let report = plan
                .run(
                    &initial,
                    STEPS,
                    &orders,
                    RunOptions {
                        trace: false,
                        ..Default::default()
                    },
                )
                .unwrap();
            let elapsed = now.elapsed().as_secs_f64() * 1000. / STEPS as f64;
            let state = report.state;
            assert_eq!(state.stock("agua"), Some(0));
            assert_eq!(
                state.balance("agua").unwrap().lost,
                u128::from(COUNT * 2 * STEPS)
            );
            assert_eq!(
                state.balance("red").unwrap().consumed,
                u128::from(COUNT * 3 * STEPS)
            );
            assert_eq!(
                state.link("reserva").unwrap().sent,
                u128::from(diverted * COUNT * 10)
            );
            if sample > 0 {
                times.push(elapsed);
            }
        }
        times.sort_by(f64::total_cmp);
        println!(
            "{COUNT},{},{diverted},{:.4},{:.4}",
            initial.links().len(),
            times[SAMPLES / 2],
            times[(SAMPLES * 95).div_ceil(100) - 1]
        );
    }
}
