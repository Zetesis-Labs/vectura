use motor_gestion::{Archetype, Demand, Instance, Process, Resource, World};

fn workshop() -> Archetype {
    Archetype::new("workshop")
        .resource(Resource::stock("ore", 2, 2))
        .process(
            Process::new("work", 2)
                .repeat()
                .needs(Demand::batch("ore", 1)),
        )
}

#[test]
fn inserting_an_earlier_id_preserves_a_running_batch_and_does_not_mutate_the_snapshot() {
    let template = workshop();
    let w = World::new(1, vec![])
        .unwrap()
        .change([Instance::new("z", &template)], &[])
        .unwrap();
    let mid = w.advance(1, &[]).unwrap().world;
    let expanded = mid.change([Instance::new("a", &template)], &[]).unwrap();
    let report = expanded.advance(2, &[]).unwrap();
    let state = report.world.state();
    assert_eq!(state.stock("z.ore"), Some(1));
    assert_eq!(state.stock("a.ore"), Some(1));
    assert_eq!(state.process("z.work").unwrap().completed, 1);
    assert_eq!(state.process("a.work").unwrap().completed, 0);
    assert_eq!(state.balance("z.ore").unwrap().consumed, 1);
    assert_eq!(report.events[0].at, 1);
    assert_eq!(mid.state().stock("a.ore"), None);
    assert_eq!(w.state().stock("z.ore"), Some(2));
}

#[test]
fn withdrawal_is_atomic_and_never_recycles_identity_or_discards_inventory_or_work() {
    let template = workshop();
    let w = World::new(1, vec![])
        .unwrap()
        .change([Instance::new("w", &template)], &[])
        .unwrap();
    assert!(w.change([], &["w"]).is_err());
    assert!(w.change([Instance::new("w", &template)], &[]).is_err());
    assert!(w.change([], &["missing"]).is_err());
    let last = w.advance(3, &[]).unwrap().world;
    assert_eq!(last.state().stock("w.ore"), Some(0));
    assert!(last.change([], &["w"]).is_err());
    let done = last.advance(4, &[]).unwrap().world;
    assert!(done.change([], &["w", "w"]).is_err());
    let empty = done.change([], &["w"]).unwrap();
    assert_eq!(empty.state().time(), 4);
    assert_eq!(empty.state().stock("w.ore"), None);
    assert_eq!(empty.instances().len(), 0);
    assert!(empty.change([Instance::new("w", &template)], &[]).is_err());
    assert_eq!(done.state().process("w.work").unwrap().completed, 2);
}

#[test]
fn ports_bind_to_global_or_local_resources_and_only_a_joint_removal_can_drop_a_dependency() {
    let source = Archetype::new("source").resource(Resource::supply("power", 1).unit("J"));
    let user = Archetype::new("consumer").port("grid", "J").process(
        Process::new("run", 1)
            .repeat()
            .needs(Demand::flow("grid", (1, "J"))),
    );
    let plant = Instance::new("plant", &source);
    let load = |id| Instance::new(id, &user).connect("grid", "plant.power");
    let w = World::new(1, vec![Resource::supply("central", 1).unit("J")])
        .unwrap()
        .change(
            [
                load("b"),
                load("a"),
                plant,
                Instance::new("c", &user).connect("grid", "central"),
            ],
            &[],
        )
        .unwrap();
    let w = w.advance(1, &[]).unwrap().world;
    assert_eq!(w.state().process("a.run").unwrap().completed, 1);
    assert_eq!(w.state().process("b.run").unwrap().waiting, 1);
    assert!(w.change([], &["plant"]).is_err());
    let after = w.change([], &["c"]).unwrap().advance(2, &[]).unwrap().world;
    assert_eq!(after.state().process("b.run").unwrap().completed, 1);
    assert_eq!(after.state().balance("central").unwrap().consumed, 1);
    assert_eq!(after.state().balance("plant.power").unwrap().consumed, 2);
    assert!(after.change([], &["plant", "a", "b"]).is_ok());
}

#[test]
fn the_same_rust_functions_read_each_copy_after_reordering_just_like_the_evaluator() {
    use motor_gestion::{Order, Pressure, Read};
    let simulate = |native: bool| {
        let p = Process::new("make", 1)
            .repeat()
            .needs(Demand::flow("raw", 1));
        let p = if native {
            p.when_rust([Read::stock("raw")], |_, [qty]| Ok(qty > 0))
                .produces_rust("done", 1, [Read::pressure("pipe")], |_, base, [bar]| {
                    Ok(if bar >= 3 { base * 2 } else { base })
                })
        } else {
            p.when("stock(\"raw\") > 0").produces_with(
                "done",
                1,
                "if presion(\"pipe\") >= 3 { base * 2 } else { base }",
            )
        };
        let t = Archetype::new("line")
            .resource(Resource::stock("raw", 2, 2))
            .resource(Resource::stock("done", 0, 10))
            .port("pipe", "L")
            .process(p);
        let w = World::new(
            1,
            vec![
                Resource::supply("high", 20)
                    .unit("L")
                    .pressure(Pressure::Measured(4)),
                Resource::supply("low", 20)
                    .unit("L")
                    .pressure(Pressure::Measured(1)),
            ],
        )
        .unwrap();
        let initial = w
            .change([Instance::new("z", &t).connect("pipe", "high")], &[])
            .unwrap();
        let first = initial
            .advance(1, &[Order::pressure(0, "high", 2)])
            .unwrap();
        let w = first
            .world
            .change([Instance::new("a", &t).connect("pipe", "low")], &[])
            .unwrap();
        let r = w.advance(4, &[Order::pressure(2, "low", 3)]).unwrap();
        assert_eq!(r.world.state().stock("z.done"), Some(2));
        assert_eq!(r.world.state().stock("a.done"), Some(3));
        assert_eq!(
            r.world.state().pressure("high"),
            Some(Pressure::Measured(2))
        );
        (first.events, r.events)
    };
    assert_eq!(simulate(true), simulate(false));
}

#[test]
fn invalid_topology_is_rejected_as_a_whole_before_any_new_instance_is_visible() {
    use motor_gestion::Read;
    let world = World::new(
        1,
        vec![
            Resource::supply("power", 1).unit("J"),
            Resource::stock("raw", 2, 2),
        ],
    )
    .unwrap();
    let t = Archetype::new("factory").port("grid", "J");
    let good = Instance::new("b", &t).connect("grid", "power");
    for invalid in [
        Instance::new("a", &t),
        Instance::new("a", &t).connect("grid", "absent"),
        Instance::new("a", &t).connect("grid", "raw"),
        Instance::new("a", &t)
            .connect("grid", "power")
            .connect("grid", "power"),
        Instance::new("a", &t)
            .connect("grid", "power")
            .connect("other", "power"),
        Instance::new("a.x", &t).connect("grid", "power"),
        Instance::new(" ", &t).connect("grid", "power"),
        Instance::new("a", &t.clone().resource(Resource::stock("grid", 0, 1)))
            .connect("grid", "power"),
        Instance::new("a", &t.clone().port("grid", "J")).connect("grid", "power"),
        Instance::new(
            "a",
            &Archetype::new("bad").process(
                Process::new("read", 1).when_rust([Read::stock("raw")], |_, [v]| Ok(v > 0)),
            ),
        ),
        Instance::new(
            "a",
            &Archetype::new("bad").process(Process::new("take", 1).needs(Demand::flow("raw", 1))),
        ),
        Instance::new(
            "a",
            &Archetype::new("bad").resource(Resource::stock("x.z", 1, 1)),
        ),
    ] {
        assert!(
            world.change([good.clone(), invalid.clone()], &[]).is_err(),
            "{invalid:?}"
        );
        assert_eq!(world.instances().len(), 0);
    }
}

#[test]
fn structural_changes_preserve_link_credit_cuts_pressure_and_time() {
    use motor_gestion::{Link, Node, Order, Pressure};
    let world = World::network(
        1,
        vec![
            Resource::stock("water", 10, 10)
                .at("well")
                .hydraulic()
                .pressure(Pressure::Measured(5)),
        ],
        vec![Node::new("well", 0, 0), Node::new("field", 2, 0)],
        vec![
            Link::new("pipe", "well", "field", "water", 5)
                .loss_per_cell(1000)
                .resistance_per_cell(100),
        ],
    )
    .unwrap();
    let t = Archetype::new("garden").port("tap", "unit").process(
        Process::new("grow", 1)
            .repeat()
            .needs(Demand::flow("tap", 1).pressure(3)),
    );
    let garden = |id| {
        Instance::new(id, &t)
            .at("field")
            .connect("tap", "water")
            .via("tap", ["pipe"])
    };
    let world = world.change([garden("z")], &[]).unwrap();
    let cuts = [
        Order::link(1, "pipe", false),
        Order::pressure(1, "water", 4),
    ];
    let paused = world.advance(2, &cuts).unwrap().world;
    let switched = paused.change([garden("a")], &["z"]).unwrap();
    assert!(!switched.state().link("pipe").unwrap().active);
    assert_eq!(switched.state().link("pipe").unwrap().sent, 2);
    let r = switched
        .advance(4, &[Order::link(3, "pipe", true)])
        .unwrap();
    assert!(r.events[0].block.is_some());
    assert_eq!(r.events[1].consumed["water"], 1);
    assert_eq!(r.events[1].deliveries["water"].pressure_mbar, Some(3800));
    assert_eq!(r.world.state().link("pipe").unwrap().sent, 3);
    assert_eq!(r.world.state().stock("water"), Some(7));
    assert!(
        paused
            .change(
                [Instance::new("bad", &t)
                    .at("field")
                    .connect("tap", "water")
                    .via("tap", ["wrong"])],
                &[]
            )
            .is_err()
    );
}

#[test]
fn mixed_edits_preserve_exact_states_across_gaps_and_retire_only_the_requested_ids() {
    use motor_gestion::{Order, RunOptions};
    let t = Archetype::new("sink").port("power", "unit").process(
        Process::new("consume", 1)
            .repeat()
            .needs(Demand::flow("power", 1)),
    );
    let sink = |id| Instance::new(id, &t).connect("power", "utility");
    let base = World::new(1, vec![Resource::supply("utility", 0)])
        .unwrap()
        .change([sink("x"), sink("b"), sink("c"), sink("m")], &[])
        .unwrap();
    let w = base
        .advance(3, &[Order::supply(1, "utility", 1)])
        .unwrap()
        .world;
    let branch = w
        .change([sink("a"), sink("d"), sink("z")], &["b", "m"])
        .unwrap();
    for name in ["c.consume", "x.consume"] {
        assert_eq!(branch.state().process(name), w.state().process(name));
    }
    assert_eq!(branch.state().process("a.consume").unwrap().waiting, 0);
    assert_eq!(branch.state().process("b.consume"), None);
    let all = branch.advance(10, &[]).unwrap();
    assert_eq!(all.world.state().balance("utility").unwrap().consumed, 9);
    let part = branch
        .run(
            6,
            &[],
            RunOptions {
                workers: 3,
                refresh_all: true,
                trace: true,
            },
        )
        .unwrap();
    let rest = part.world.advance(10, &[]).unwrap();
    assert_eq!(all.world.state(), rest.world.state());
    assert!(all.events.iter().eq(part.events.iter().chain(&rest.events)));
}
