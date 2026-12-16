use motor_gestion::*;

#[test]
fn definition_and_order_permutations_preserve_the_logical_result() {
    let resources = vec![
        Resource::supply("power", 2),
        Resource::stock("grain", 16, 16),
    ];
    let processes = vec![
        Process::new("b", 2)
            .needs(Demand::batch("grain", 8))
            .needs(Demand::flow("power", 1)),
        Process::new("a", 2)
            .needs(Demand::batch("grain", 8))
            .needs(Demand::flow("power", 1)),
    ];
    let orders = [Order::supply(1, "power", 0), Order::supply(2, "power", 2)];
    let first = Plan::prepare(1, resources.clone(), processes.clone()).unwrap();
    let mut reversed_resources = resources;
    reversed_resources.reverse();
    let mut reversed_processes = processes;
    reversed_processes.reverse();
    let second = Plan::prepare(1, reversed_resources, reversed_processes).unwrap();
    let mut reversed_orders = orders.clone();
    reversed_orders.reverse();
    assert_eq!(
        first.advance(&first.start(), 4, &orders).unwrap(),
        second
            .advance(&second.start(), 4, &reversed_orders)
            .unwrap()
    );
}

#[test]
fn independent_resources_do_not_change_each_others_progress() {
    let a = Process::new("a", 2).needs(Demand::batch("grain", 3));
    let b = Process::new("b", 2).needs(Demand::flow("water", 2));
    let combined = Plan::prepare(
        1,
        vec![
            Resource::stock("grain", 3, 3),
            Resource::stock("water", 4, 4),
        ],
        vec![b.clone(), a.clone()],
    )
    .unwrap();
    let grain = Plan::prepare(1, vec![Resource::stock("grain", 3, 3)], vec![a]).unwrap();
    let water = Plan::prepare(1, vec![Resource::stock("water", 4, 4)], vec![b]).unwrap();
    let both = combined.advance(&combined.start(), 2, &[]).unwrap();
    let only_grain = grain.advance(&grain.start(), 2, &[]).unwrap();
    let only_water = water.advance(&water.start(), 2, &[]).unwrap();
    assert_eq!(both.state.stock("grain"), only_grain.state.stock("grain"));
    assert_eq!(both.state.stock("water"), only_water.state.stock("water"));
    assert_eq!(both.state.process("a"), only_grain.state.process("a"));
    assert_eq!(both.state.process("b"), only_water.state.process("b"));
}

#[test]
fn proportional_shares_conserve_near_u64_limit() {
    let stock = u64::MAX - 1;
    let plan = Plan::prepare(
        1,
        vec![Resource::stock("water", stock, stock)],
        vec![
            Process::new("c", 1)
                .needs(Demand::flow("water", u64::MAX))
                .proportional(),
            Process::new("a", 1)
                .needs(Demand::flow("water", u64::MAX))
                .proportional(),
            Process::new("b", 1)
                .needs(Demand::flow("water", u64::MAX))
                .proportional(),
        ],
    )
    .unwrap();
    let result = plan.advance(&plan.start(), 1, &[]).unwrap();
    let grants: Vec<u64> = result
        .events
        .iter()
        .map(|event| event.consumed["water"])
        .collect();
    assert_eq!(result.state.stock("water"), Some(0));
    assert_eq!(
        grants.iter().map(|&grant| u128::from(grant)).sum::<u128>(),
        u128::from(stock)
    );
    assert!(grants.iter().max().unwrap() - grants.iter().min().unwrap() <= 1);
}

#[test]
fn waiting_overflow_returns_only_the_last_confirmed_state() {
    let plan = Plan::prepare(
        1,
        vec![Resource::stock("grain", 2, 2)],
        vec![
            Process::new("blocked", 1)
                .needs(Demand::batch("grain", 3))
                .waiting(u64::MAX - 1),
            Process::new("consumer", 1)
                .needs(Demand::batch("grain", 1))
                .repeat(),
        ],
    )
    .unwrap();
    let initial = plan.start();
    let confirmed = plan.advance(&initial, 1, &[]).unwrap().state;
    let error = plan.advance(&initial, 2, &[]).unwrap_err();
    assert_eq!(error.last.as_deref(), Some(&confirmed));
    assert_eq!(error.last.as_ref().unwrap().time(), 1);
    assert_eq!(error.last.as_ref().unwrap().stock("grain"), Some(1));
    assert_eq!(initial.stock("grain"), Some(2));
}

#[test]
fn paused_batch_resumes_without_repaying_its_initial_stock() {
    let plan = Plan::prepare(
        1,
        vec![Resource::stock("grain", 8, 8), Resource::supply("power", 1)],
        vec![
            Process::new("bakery", 3)
                .needs(Demand::batch("grain", 8))
                .needs(Demand::flow("power", 1)),
        ],
    )
    .unwrap();
    let initial = plan.start();
    let first = plan.advance(&initial, 2, &[]).unwrap();
    let resumed = plan
        .advance(
            &first.state,
            4,
            &[Order::supply(2, "power", 0), Order::supply(3, "power", 1)],
        )
        .unwrap();
    let whole = plan
        .advance(
            &initial,
            4,
            &[Order::supply(2, "power", 0), Order::supply(3, "power", 1)],
        )
        .unwrap();
    let mut events = first.events;
    events.extend(resumed.events.clone());
    assert_eq!(events, whole.events);
    assert_eq!(resumed.state, whole.state);
    assert_eq!(resumed.state.stock("grain"), Some(0));
    assert_eq!(resumed.state.process("bakery").unwrap().completed, 1);
}

#[test]
fn orders_outside_the_advanced_interval_or_duplicate_are_rejected() {
    let plan = Plan::prepare(
        1,
        vec![Resource::supply("power", 1)],
        vec![Process::new("machine", 2).needs(Demand::flow("power", 1))],
    )
    .unwrap();
    let initial = plan.start();
    for orders in [
        vec![Order::supply(2, "power", 0)],
        vec![Order::supply(1, "power", 0), Order::supply(1, "power", 1)],
    ] {
        assert!(plan.advance(&initial, 2, &orders).is_err());
        assert_eq!(initial.time(), 0);
    }
    let paused = plan.advance(&initial, 1, &[]).unwrap().state;
    assert!(
        plan.advance(&paused, 2, &[Order::supply(0, "power", 0)])
            .is_err()
    );
    assert_eq!(paused.time(), 1);
}

#[test]
fn periodic_model_failure_rolls_back_the_failing_step() {
    fn source(sample: SupplySample) -> Result<u64, &'static str> {
        if sample.window_start == 6 {
            Err("missing measurement")
        } else {
            Ok(sample.rate)
        }
    }
    let p = Plan::prepare(
        2,
        vec![
            Resource::supply("panel", 4).model(source).period(3),
            Resource::stock("water", 12, 12),
        ],
        vec![
            Process::new("kiln", 4)
                .needs(Demand::flow("panel", 2))
                .needs(Demand::flow("water", 1)),
        ],
    )
    .unwrap();
    let err = p.advance(&p.start(), 8, &[]).unwrap_err();
    assert!(err.message.contains("panel") && err.message.contains("missing measurement"));
    let restored = err.last.unwrap();
    assert_eq!(restored.time(), 6);
    assert_eq!(restored.balance("panel").unwrap().consumed, 12);
    assert_eq!(restored.stock("water"), Some(6));
}

#[test]
fn interrupted_production_conserves_materials_across_every_split() {
    let p = Plan::prepare(
        1,
        vec![
            Resource::stock("ore", 12, 12),
            Resource::stock("plates", 0, 6),
            Resource::supply("power", 3).period(6),
        ],
        vec![
            Process::new("mill", 2)
                .needs(Demand::batch("ore", 2))
                .needs(Demand::flow("power", 3))
                .produces("plates", 1)
                .repeat(),
        ],
    )
    .unwrap();
    for cut in 0..10 {
        let orders = [
            Order::supply(cut, "power", 0),
            Order::supply(cut + 2, "power", 3),
        ];
        let whole = p.advance(&p.start(), 12, &orders).unwrap();
        assert_eq!(whole.state.balance("ore").unwrap().consumed, 10);
        assert_eq!(whole.state.balance("plates").unwrap().produced, 5);
        assert_eq!(whole.state.stock("ore"), Some(2));
        for split in 0..=12 {
            let at = usize::from(cut < split) + usize::from(cut + 2 < split);
            let mut first = p.advance(&p.start(), split, &orders[..at]).unwrap();
            let rest = p.advance(&first.state, 12, &orders[at..]).unwrap();
            first.events.extend(rest.events);
            assert_eq!(first.events, whole.events);
            assert_eq!(rest.state, whole.state);
        }
    }
}
