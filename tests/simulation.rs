use motor_gestion::*;

fn furnace(pressure: Pressure) -> Result<Plan, Error> {
    Plan::prepare(
        1,
        vec![
            Resource::stock("water", 100, 100).pressure(pressure),
            Resource::supply("power", 180).period(10),
        ],
        vec![
            Process::new("kiln", 10)
                .needs(Demand::flow("water", 2).pressure(3))
                .needs(Demand::flow("power", 180)),
        ],
    )
}

#[test]
fn a_cut_preempts_the_regular_review_without_mutating_the_initial_state() {
    let plan = furnace(Pressure::Measured(3)).unwrap();
    let initial = plan.start();
    let interrupted = plan
        .advance(&initial, 10, &[Order::supply(4, "power", 0)])
        .unwrap();
    assert_eq!(interrupted.state.stock("water"), Some(92));
    assert_eq!(interrupted.state.process("kiln").unwrap().steps, 4);
    assert_eq!(interrupted.events[4].at, 4);
    assert!(interrupted.events[4].block.is_some());
    assert_eq!(initial.stock("water"), Some(100));
    let normal = plan.advance(&initial, 10, &[]).unwrap();
    assert_eq!(normal.state.stock("water"), Some(80));
    assert_eq!(normal.state.process("kiln").unwrap().completed, 1);
}

#[test]
fn service_pressure_must_be_known_and_sufficient() {
    let error = furnace(Pressure::Unknown).unwrap_err();
    for word in ["kiln", "water", "pressure"] {
        assert!(error.message.contains(word));
    }
    let low = furnace(Pressure::Measured(2)).unwrap();
    let r = low.advance(&low.start(), 10, &[]).unwrap();
    assert_eq!(r.state.stock("water"), Some(100));
    assert!(
        r.events[0]
            .block
            .as_ref()
            .unwrap()
            .to_string()
            .contains("pressure")
    );
    let guaranteed = furnace(Pressure::Guaranteed(3)).unwrap();
    assert_eq!(
        guaranteed
            .advance(&guaranteed.start(), 10, &[])
            .unwrap()
            .state
            .stock("water"),
        Some(80)
    );
}

#[test]
fn failed_joint_demand_does_not_hold_the_water_connection() {
    let water = Resource::stock("water", 100, 100).limit(2);
    let primary = Process::new("a", 2)
        .needs(Demand::flow("water", 2))
        .needs(Demand::flow("power", 1));
    let backup = Process::new("b", 2).needs(Demand::flow("water", 2));
    let plan = Plan::prepare(
        2,
        vec![water, Resource::supply("power", 1)],
        vec![backup, primary],
    )
    .unwrap();
    let r = plan
        .advance(&plan.start(), 4, &[Order::supply(2, "power", 0)])
        .unwrap();
    assert_eq!(r.state.stock("water"), Some(92));
    assert_eq!(r.state.process("a").unwrap().steps, 1);
    assert_eq!(r.state.process("b").unwrap().steps, 1);
    assert!(r.events[2].consumed.is_empty());
    assert_eq!(r.events[3].consumed["water"], 4);
}

#[test]
fn oldest_bakery_gets_an_indivisible_batch_once_regardless_of_load_order() {
    let a = Process::new("a", 2).needs(Demand::batch("grain", 8));
    let b = Process::new("b", 2)
        .needs(Demand::batch("grain", 8))
        .waiting(3);
    let execute = |ps| {
        let p = Plan::prepare(3, vec![Resource::stock("grain", 10, 10)], ps).unwrap();
        p.advance(&p.start(), 6, &[]).unwrap()
    };
    let r = execute(vec![a.clone(), b.clone()]);
    assert_eq!(r, execute(vec![b, a]));
    assert_eq!(r.state.stock("grain"), Some(2));
    assert_eq!(r.state.process("b").unwrap().completed, 1);
    assert_eq!(r.state.process("a").unwrap().waiting, 2);
}

#[test]
fn water_is_shared_proportionally_with_conservative_rounding() {
    for (stock, a, b) in [(12, 4, 8), (13, 4, 9), (14, 5, 9), (18, 6, 12), (30, 6, 12)] {
        let p = Plan::prepare(
            3600,
            vec![Resource::stock("water", stock * 3600, stock * 3600)],
            vec![
                Process::new("a", 1)
                    .needs(Demand::flow("water", 6))
                    .proportional(),
                Process::new("b", 1)
                    .needs(Demand::flow("water", 12))
                    .proportional(),
            ],
        )
        .unwrap();
        let r = p.advance(&p.start(), 3600, &[]).unwrap();
        assert_eq!(
            r.events[0].consumed["water"] + r.events[1].consumed["water"],
            (a + b) * 3600
        );
        if stock == 12 {
            assert_eq!(r.events[0].consumed["water"], 14400);
        }
        let q = Plan::prepare(
            1,
            vec![Resource::stock("water", stock, stock)],
            vec![
                Process::new("a", 1)
                    .needs(Demand::flow("water", 6))
                    .proportional(),
                Process::new("b", 1)
                    .needs(Demand::flow("water", 12))
                    .proportional(),
            ],
        )
        .unwrap();
        let t = q.advance(&q.start(), 1, &[]).unwrap();
        assert_eq!(
            (t.events[0].consumed["water"], t.events[1].consumed["water"]),
            (a, b)
        );
    }
}

#[test]
fn products_arrive_next_step_and_a_full_output_prevents_spending_inputs() {
    let p = Plan::prepare(
        1,
        vec![
            Resource::stock("ore", 6, 6),
            Resource::stock("plates", 0, 1),
        ],
        vec![
            Process::new("mill", 1)
                .needs(Demand::batch("ore", 2))
                .produces("plates", 1)
                .repeat(),
            Process::new("shop", 1).needs(Demand::batch("plates", 1)),
        ],
    )
    .unwrap();
    let a = p.advance(&p.start(), 1, &[]).unwrap();
    assert_eq!(a.state.stock("plates"), Some(1));
    assert_eq!(a.state.process("shop").unwrap().steps, 0);
    let b = p.advance(&a.state, 2, &[]).unwrap();
    assert_eq!(b.state.stock("plates"), Some(0));
    assert_eq!(b.state.stock("ore"), Some(4));
    let c = p.advance(&b.state, 4, &[]).unwrap();
    assert_eq!(c.state.stock("ore"), Some(2));
    assert_eq!(c.state.process("mill").unwrap().completed, 2);
    assert_eq!(c.state.stock("plates"), Some(1));
}

#[test]
fn loss_of_upstream_power_interrupts_a_slow_supply_and_is_reversible() {
    let p = Plan::prepare(
        1,
        vec![
            Resource::supply("grid", 10).period(10),
            Resource::supply("pump", 2)
                .period(5)
                .requires_supply("grid"),
            Resource::stock("water", 100, 100)
                .requires_supply("pump")
                .period(20),
        ],
        vec![Process::new("kiln", 10).needs(Demand::flow("water", 2))],
    )
    .unwrap();
    let r = p
        .advance(
            &p.start(),
            10,
            &[Order::supply(7, "grid", 10), Order::supply(4, "grid", 0)],
        )
        .unwrap();
    assert_eq!(r.state.stock("water"), Some(86));
    assert_eq!(
        r.events[4].block,
        Some(Block::Unavailable {
            resource: "water".into(),
            cause: "grid".into()
        })
    );
    assert!(r.events[7].block.is_none());
    assert!(r.reviews < 30);
}

#[test]
fn instantaneous_dependencies_report_the_cycle_but_stock_feedback_is_legal() {
    let bad = Plan::prepare(
        1,
        vec![
            Resource::supply("pump", 2).requires_supply("grid"),
            Resource::supply("grid", 10).requires_supply("pump"),
        ],
        vec![],
    )
    .unwrap_err();
    assert!(bad.message.contains("grid -> pump -> grid"));
    let p = Plan::prepare(
        1,
        vec![Resource::stock("a", 1, 2), Resource::stock("b", 0, 2)],
        vec![
            Process::new("one", 1)
                .needs(Demand::batch("a", 1))
                .produces("b", 1),
            Process::new("two", 1)
                .needs(Demand::batch("b", 1))
                .produces("a", 1),
        ],
    )
    .unwrap();
    let r = p.advance(&p.start(), 2, &[]).unwrap();
    assert_eq!(r.state.stock("a"), Some(1));
}

#[test]
fn plan_rejects_bad_references_policy_mixtures_and_intervals() {
    let stock = Resource::stock("w", 10, 10);
    let plant = Process::new("plant", 1)
        .needs(Demand::flow("w", 2))
        .proportional();
    let oven = Process::new("oven", 1).needs(Demand::flow("w", 1));
    assert!(Plan::prepare(1, vec![stock.clone()], vec![plant, oven.clone()]).is_err());
    assert!(Plan::prepare(1, vec![], vec![oven.clone()]).is_err());
    assert!(Plan::prepare(0, vec![], vec![]).is_err());
    assert!(Plan::prepare(1, vec![stock.clone(), stock.clone()], vec![]).is_err());
    assert!(Plan::prepare(1, vec![stock.clone()], vec![oven.clone(), oven.clone()]).is_err());
    let p = Plan::prepare(2, vec![stock], vec![oven]).unwrap();
    assert!(p.advance(&p.start(), 1, &[]).is_err());
    assert!(
        p.advance(&furnace(Pressure::Measured(3)).unwrap().start(), 2, &[])
            .is_err()
    );
}

#[test]
fn changing_measured_pressure_stops_then_resumes_without_losing_progress() {
    let p = furnace(Pressure::Measured(3)).unwrap();
    let r = p
        .advance(
            &p.start(),
            12,
            &[
                Order::pressure(2, "water", 1),
                Order::pressure(4, "water", 3),
            ],
        )
        .unwrap();
    assert_eq!(r.state.stock("water"), Some(80));
    assert_eq!(
        r.events[2].block,
        Some(Block::Pressure {
            resource: "water".into(),
            required: 3,
            actual: 1
        })
    );
    assert_eq!(r.state.process("kiln").unwrap().completed, 1);
    let assumed = furnace(Pressure::Guaranteed(3)).unwrap();
    assert!(
        assumed
            .advance(&assumed.start(), 10, &[Order::pressure(0, "water", 2)])
            .is_err()
    );
}

#[test]
fn parallel_proposals_incremental_updates_and_reference_agree() {
    let processes = (0..35)
        .map(|id| {
            Process::new(&format!("p{id}"), 3)
                .needs(Demand::flow("water", 1).pressure(3))
                .needs(Demand::flow("power", 2))
                .produces("plate", 1)
                .repeat()
        })
        .collect();
    let plan = Plan::prepare(
        1,
        vec![
            Resource::supply("power", 32).period(15),
            Resource::stock("water", 400, 400)
                .pressure(Pressure::Measured(3))
                .period(12),
            Resource::stock("plate", 0, 100),
        ],
        processes,
    )
    .unwrap();
    let orders = [
        Order::supply(3, "power", 0),
        Order::supply(6, "power", 25),
        Order::pressure(7, "water", 1),
        Order::pressure(11, "water", 3),
    ];
    let run = |options| plan.run(&plan.start(), 22, &orders, options).unwrap();
    let reference = run(RunOptions {
        refresh_all: true,
        ..Default::default()
    });
    for workers in [1, 2, 4] {
        let other = run(RunOptions {
            workers,
            ..Default::default()
        });
        assert_eq!(other.events, reference.events);
        assert_eq!(other.state, reference.state);
        assert!(other.reviews < reference.reviews);
    }
    let summary = run(RunOptions {
        trace: false,
        ..Default::default()
    });
    assert_eq!(summary.state, reference.state);
    assert!(summary.events.is_empty());
}

#[test]
fn scarce_indivisible_units_alternate_across_resumes() {
    let p = Plan::prepare(
        1,
        vec![Resource::supply("rain", 1)],
        ["a", "b"]
            .into_iter()
            .map(|id| {
                Process::new(id, 1)
                    .needs(Demand::flow("rain", 1))
                    .proportional()
                    .repeat()
            })
            .collect(),
    )
    .unwrap();
    let mut state = p.start();
    let mut winners = vec![];
    for t in 1..=10 {
        let r = p.advance(&state, t, &[]).unwrap();
        let event = r
            .events
            .iter()
            .find(|e| e.consumed.get("rain") == Some(&1))
            .unwrap();
        winners.push(event.process.clone());
        state = r.state;
    }
    assert_eq!(winners, ["a", "b", "a", "b", "a", "b", "a", "b", "a", "b"]);
    assert_eq!(state, p.advance(&p.start(), 10, &[]).unwrap().state);
}

#[test]
fn quantity_scales_are_checked_for_inputs_outputs_and_orders() {
    let water = Resource::stock("water", 100, 100).unit("L");
    let wrong = Process::new("kiln", 1).needs(Demand::flow("water", (2_000, "mL")));
    let e = Plan::prepare(1, vec![water.clone()], vec![wrong]).unwrap_err();
    assert!(e.message.contains("mL") && e.message.contains("water"));
    assert!(
        Plan::prepare(
            1,
            vec![water.clone()],
            vec![Process::new("p", 1).produces("water", (1, "kg"))]
        )
        .is_err()
    );
    let p = Plan::prepare(
        1,
        vec![water, Resource::supply("power", 100).unit("J")],
        vec![
            Process::new("kiln", 1)
                .needs(Demand::flow("water", (2, "L")))
                .needs(Demand::flow("power", (1, "J"))),
        ],
    )
    .unwrap();
    assert!(
        p.advance(&p.start(), 1, &[Order::supply(0, "power", (1, "kJ"))])
            .is_err()
    );
    let r = p
        .advance(&p.start(), 1, &[Order::supply(0, "power", (2, "J"))])
        .unwrap();
    assert_eq!(r.state.stock("water"), Some(98));
}

#[test]
fn periodic_model_propagates_into_longer_lived_connections_and_resumes_mid_period() {
    fn intermittent(sample: SupplySample) -> Result<u64, &'static str> {
        Ok(if sample.window_start == 2 {
            0
        } else {
            sample.rate
        })
    }
    let p = Plan::prepare(
        1,
        vec![
            Resource::supply("sun", 3).model(intermittent).period(2),
            Resource::supply("grid", 1).period(8),
            Resource::stock("water", 12, 12)
                .period(10)
                .requires_supply("sun")
                .requires_supply("grid"),
        ],
        vec![Process::new("kiln", 6).needs(Demand::flow("water", 2))],
    )
    .unwrap();
    let r = p
        .advance(&p.start(), 6, &[Order::supply(5, "grid", 0)])
        .unwrap();
    assert_eq!(r.state.stock("water"), Some(6));
    let checkpoint = p.advance(&p.start(), 3, &[]).unwrap().state;
    let resumed = p
        .advance(&checkpoint, 6, &[Order::supply(5, "grid", 0)])
        .unwrap();
    assert_eq!(resumed.state, r.state);
    assert_eq!(resumed.events, r.events[3..]);
    assert_eq!(
        resumed.events[0].block,
        Some(Block::Unavailable {
            resource: "water".into(),
            cause: "sun".into()
        })
    );
    let reference = p
        .run(
            &p.start(),
            6,
            &[Order::supply(5, "grid", 0)],
            RunOptions {
                refresh_all: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(reference.events, r.events);
}

#[test]
fn quiet_reports_keep_balances_and_pressure_provenance_without_per_step_events() {
    let p = furnace(Pressure::Guaranteed(3)).unwrap();
    let r = p
        .run(
            &p.start(),
            10,
            &[Order::supply(4, "power", 0)],
            RunOptions {
                trace: false,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(r.state.balance("water").unwrap().consumed, 8);
    assert_eq!(r.state.pressure("water"), Some(Pressure::Guaranteed(3)));
    assert_eq!(r.state.balance("power").unwrap().consumed, 720);
    assert_eq!(r.state.stocks().collect::<Vec<_>>(), vec![("water", 92)]);
    assert_eq!(r.state.processes().next().unwrap().0, "kiln");
}

#[test]
fn distinguishes_transport_capacity_from_empty_stock() {
    let dry = Resource::stock("water", 1, 100).limit(10);
    let narrow = Resource::stock("water", 100, 100).limit(1);
    let run = |water| {
        let p = Plan::prepare(
            1,
            vec![water],
            vec![Process::new("kiln", 1).needs(Demand::flow("water", 2))],
        )
        .unwrap();
        p.advance(&p.start(), 1, &[])
            .unwrap()
            .events
            .remove(0)
            .block
    };
    assert!(matches!(run(dry), Some(Block::Insufficient { .. })));
    assert!(matches!(run(narrow), Some(Block::FlowLimit { .. })));
}
