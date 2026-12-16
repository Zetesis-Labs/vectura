use motor_gestion::{Demand, Link, Node, Order, Plan, Pressure, Process, Resource};

fn source() -> Resource {
    Resource::stock("agua", 100, 100)
        .unit("L")
        .at("a")
        .pressure(Pressure::Measured(4))
        .hydraulic()
}

#[test]
fn hydraulic_links_require_measured_inlet_and_explicit_resistance() {
    let plan = |resource, link| {
        Plan::prepare_network(
            1,
            vec![resource],
            vec![],
            vec![Node::new("a", 0, 0), Node::new("b", 2, 0)],
            vec![link],
        )
    };
    let pipe = Link::new("ab", "a", "b", "agua", (10, "L"));
    assert!(plan(source(), pipe.clone()).is_err());
    let rated = pipe.resistance_per_cell(40);
    assert!(plan(source().pressure(Pressure::Guaranteed(4)), rated.clone()).is_err());
    assert!(
        plan(
            Resource::stock("agua", 100, 100).unit("L").at("a"),
            rated.clone()
        )
        .is_err()
    );
    assert!(plan(source(), rated).is_ok());
}

#[test]
fn pressure_uses_gross_flow_over_the_step_and_reacts_to_orders() {
    // Every two seconds 20 L leave the origin, 16 arrive. The 2-cell pipe
    // drops 2 * 50 * 10 = 1000 mbar, exactly matching the initial margin.
    let plan = Plan::prepare_network(
        2,
        vec![source()],
        vec![
            Process::new("A", 1)
                .repeat()
                .at("b")
                .needs(Demand::flow("agua", (8, "L")).pressure(3).via(["ab"])),
        ],
        vec![Node::new("a", 0, 0), Node::new("b", 2, 0)],
        vec![
            Link::new("ab", "a", "b", "agua", (10, "L"))
                .loss_per_cell(1000)
                .resistance_per_cell(50),
        ],
    )
    .unwrap();
    let r = plan
        .advance(&plan.start(), 4, &[Order::pressure(2, "agua", 3)])
        .unwrap();
    assert_eq!(r.state.stock("agua"), Some(80));
    assert!(r.events[1].block.is_some());
    assert_eq!(r.events[0].deliveries["agua"].pressure_mbar, Some(3000));
}

#[test]
fn a_new_consumer_must_preserve_previous_minima_and_can_take_a_detour() {
    // At 4 bar A requires 3. B would still get 2, but would leave A at 2 too.
    let plan = Plan::prepare_network(
        1,
        vec![source()],
        vec![
            Process::new("A", 1)
                .repeat()
                .at("b")
                .needs(Demand::flow("agua", (5, "L")).pressure(3).via(["ab"])),
            Process::new("B", 1).repeat().at("b").needs(
                Demand::flow("agua", (5, "L"))
                    .pressure(2)
                    .via(["ab"])
                    .via(["alt"]),
            ),
        ],
        vec![Node::new("a", 0, 0), Node::new("b", 2, 0)],
        vec![
            Link::new("ab", "a", "b", "agua", (10, "L")).resistance_per_cell(100),
            Link::new("alt", "a", "b", "agua", (10, "L")).resistance_per_cell(150),
        ],
    )
    .unwrap();
    let r = plan
        .advance(&plan.start(), 2, &[Order::pressure(1, "agua", 5)])
        .unwrap();
    assert_eq!(r.events[1].deliveries["agua"].route, ["alt"]);
    assert_eq!(r.events[1].deliveries["agua"].pressure_mbar, Some(2500));
    assert_eq!(r.events[3].deliveries["agua"].route, ["ab"]);
    assert_eq!(r.events[2].deliveries["agua"].pressure_mbar, Some(3000));
    assert_eq!(r.events[3].deliveries["agua"].pressure_mbar, Some(3000));
}

#[test]
fn shared_pressure_survives_pauses_cuts_and_parallel_proposals() {
    let outlet = |id| {
        Process::new(id, 1)
            .repeat()
            .at("b")
            .needs(Demand::flow("agua", (1, "L")).pressure(3).via(["ab"]))
    };
    let plan = Plan::prepare_network(
        1,
        vec![source()],
        vec![outlet("B"), outlet("A")],
        vec![Node::new("a", 0, 0), Node::new("b", 2, 0)],
        vec![
            Link::new("ab", "a", "b", "agua", (10, "L"))
                .loss_per_cell(1000)
                .resistance_per_cell(200),
        ],
    )
    .unwrap();
    let orders = [
        Order::link(1, "ab", false),
        Order::link(2, "ab", true),
        Order::pressure(3, "agua", 5),
    ];
    let start = plan.start();
    let all = plan.advance(&start, 6, &orders).unwrap();
    assert_eq!(all.events[0].deliveries["agua"].pressure_mbar, Some(3200));
    assert!(all.events[1].block.is_some());
    assert_eq!(all.events[4].deliveries["agua"].pressure_mbar, Some(3200));
    assert_eq!(all.events[5].deliveries["agua"].pressure_mbar, Some(3200));
    for split in 0..=6 {
        let n = usize::from(split > 1) + usize::from(split > 2) + usize::from(split > 3);
        let prefix = plan.advance(&start, split, &orders[..n]).unwrap();
        let suffix = plan
            .run(
                &prefix.state,
                6,
                &orders[n..],
                motor_gestion::RunOptions {
                    workers: 2,
                    refresh_all: true,
                    trace: true,
                },
            )
            .unwrap();
        assert_eq!(suffix.state, all.state);
        assert!(prefix.events.iter().chain(&suffix.events).eq(&all.events));
    }
}

#[test]
fn overlapping_paths_charge_all_shared_drops_and_rollback_failed_reservations() {
    let far = |id, n, min| {
        Process::new(id, 1).at("c").needs(
            Demand::flow("agua", (n, "L"))
                .pressure(min)
                .via(["ab", "bc"]),
        )
    };
    let near = |id, n| {
        Process::new(id, 1)
            .at("b")
            .needs(Demand::flow("agua", (n, "L")).via(["ab"]))
    };
    let plan = Plan::prepare_network(
        1,
        vec![source(), Resource::supply("red", 0)],
        vec![
            far("A", 2, 3),
            far("B", 2, 3).needs(Demand::flow("red", 1)),
            far("C", 4, 2),
            near("D", 3),
            far("E", 1, 2),
            near("F", 1),
        ],
        vec![
            Node::new("a", 0, 0),
            Node::new("b", 1, 0),
            Node::new("c", 2, 0),
        ],
        vec![
            Link::new("ab", "a", "b", "agua", (10, "L")).resistance_per_cell(100),
            Link::new("bc", "b", "c", "agua", (10, "L")).resistance_per_cell(100),
        ],
    )
    .unwrap();
    let r = plan.advance(&plan.start(), 1, &[]).unwrap();
    // B fails after reserving water. C's extra 400 mbar on each of two
    // links jointly exceed A's 600 mbar margin. D, E and F use it exactly.
    assert!(matches!(
        r.events[1].block,
        Some(motor_gestion::Block::Insufficient { .. })
    ));
    assert!(matches!(
        r.events[2].block,
        Some(motor_gestion::Block::DeliveryPressure {
            protected: true,
            ..
        })
    ));
    assert_eq!(r.state.stock("agua"), Some(93));
    assert_eq!(r.events[0].deliveries["agua"].pressure_mbar, Some(3000));
    assert_eq!(r.events[3].deliveries["agua"].pressure_mbar, Some(3300));
}

#[test]
fn fractional_rates_are_rounded_up_once_per_link_even_for_batches() {
    let user = |id| {
        Process::new(id, 1)
            .at("b")
            .needs(Demand::batch("agua", (1, "L")).pressure(3).via(["ab"]))
    };
    let plan = Plan::prepare_network(
        3,
        vec![source()],
        vec![user("A"), user("B"), user("C")],
        vec![Node::new("a", 0, 0), Node::new("b", 1, 0)],
        vec![Link::new("ab", "a", "b", "agua", (10, "L")).resistance_per_cell(1498)],
    )
    .unwrap();
    let r = plan.advance(&plan.start(), 3, &[]).unwrap();
    assert_eq!(r.state.stock("agua"), Some(98));
    assert_eq!(r.events[0].deliveries["agua"].pressure_mbar, Some(3001));
    assert_eq!(r.events[1].deliveries["agua"].pressure_mbar, Some(3001));
}
