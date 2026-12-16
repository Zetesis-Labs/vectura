use motor_gestion::{Archetype, Demand, Edit, Instance, Process, Reconnect, Resource, World};

#[test]
fn reconnect_mid_cycle_preserves_paid_batches_and_switches_flows_and_outputs() {
    let line = Archetype::new("line")
        .port("source", "kg")
        .port("grid", "J")
        .port("out", "box")
        .process(
            Process::new("pack", 2)
                .repeat()
                .needs(Demand::batch("source", (3, "kg")))
                .needs(Demand::flow("grid", (2, "J")))
                .produces("out", (1, "box")),
        );
    let w = World::new(
        1,
        vec![
            Resource::stock("a", 6, 6).unit("kg"),
            Resource::stock("b", 6, 6).unit("kg"),
            Resource::supply("old", 2).unit("J"),
            Resource::supply("new", 2).unit("J"),
            Resource::stock("x", 0, 6).unit("box"),
            Resource::stock("y", 0, 6).unit("box"),
        ],
    )
    .unwrap()
    .change(
        [Instance::new("p", &line)
            .connect("source", "a")
            .connect("grid", "old")
            .connect("out", "x")],
        &[],
    )
    .unwrap();
    let mid = w.advance(1, &[]).unwrap().world;
    let edit = Edit::new()
        .reconnect(Reconnect::new("p", "source", "b"))
        .reconnect(Reconnect::new("p", "grid", "new"))
        .reconnect(Reconnect::new("p", "out", "y"));
    let changed = mid.edit(edit).unwrap();
    assert_eq!(changed.at, 1);
    let next = changed.world.advance(2, &[]).unwrap().world;
    assert_eq!(next.state().stock("a"), Some(3));
    assert_eq!(next.state().stock("b"), Some(6));
    assert_eq!(next.state().balance("old").unwrap().consumed, 2);
    assert_eq!(next.state().balance("new").unwrap().consumed, 2);
    assert_eq!(next.state().stock("y"), Some(1));
    assert_eq!(next.state().stock("x"), Some(0));
    assert_eq!(
        next.advance(3, &[]).unwrap().world.state().stock("b"),
        Some(3)
    );
    assert_eq!(
        mid.advance(2, &[]).unwrap().world.state().stock("x"),
        Some(1)
    );
}

fn silo(id: &str, n: u64) -> Instance {
    Instance::new(
        id,
        &Archetype::new("silo").resource(Resource::stock("grain", n, 10).unit("kg")),
    )
}

#[test]
fn two_demolitions_pool_surplus_at_a_new_destination_without_simulating_production() {
    let bakery = Archetype::new("bakery").port("flour", "kg").process(
        Process::new("bake", 1)
            .repeat()
            .needs(Demand::batch("flour", (1, "kg"))),
    );
    let before = World::new(1, vec![])
        .unwrap()
        .change(
            [
                silo("a", 5),
                silo("b", 3),
                Instance::new("oven", &bakery).connect("flour", "a.grain"),
            ],
            &[],
        )
        .unwrap()
        .advance(1, &[])
        .unwrap()
        .world;
    let edit = Edit::new()
        .remove("b")
        .transfer("b.grain", "c.grain")
        .insert(silo("c", 3))
        .reconnect(Reconnect::new("oven", "flour", "c.grain"))
        .transfer("a.grain", "c.grain")
        .remove("a");
    let r = before.edit(edit.clone()).unwrap();
    let reference = before.edit_full(edit).unwrap();
    assert_eq!(r.transfers, reference.transfers);
    assert_eq!(r.world.state(), reference.world.state());
    assert_eq!(r.at, 1);
    assert_eq!(r.transfers.len(), 2);
    assert_eq!(r.transfers[0].from, "a.grain");
    assert_eq!(r.transfers[0].amount, 4);
    assert_eq!(r.transfers[1].amount, 3);
    assert_eq!(r.transfers[1].to, "c.grain");
    assert_eq!(r.transfers[1].unit, "kg");
    let s = r.world.state();
    assert_eq!(s.stock("c.grain"), Some(10));
    assert_eq!(s.balance("c.grain").unwrap().produced, 0);
    assert_eq!(s.stock("a.grain"), None);
    assert_eq!(
        r.world
            .advance(2, &[])
            .unwrap()
            .world
            .state()
            .stock("c.grain"),
        Some(9)
    );
    assert_eq!(before.state().stock("a.grain"), Some(4));
}

#[test]
fn ambiguity_or_an_invalid_transfer_rejects_the_entire_edit() {
    let t = Archetype::new("tap")
        .port("source", "kg")
        .process(Process::new("run", 2).needs(Demand::batch("source", (1, "kg"))));
    let before = World::new(
        1,
        vec![
            Resource::supply("supply", 1).unit("kg"),
            Resource::stock("wrong", 0, 10).unit("L"),
            Resource::stock("full", u64::MAX, u64::MAX).unit("kg"),
        ],
    )
    .unwrap()
    .change(
        [
            silo("a", 5),
            silo("b", 7),
            silo("c", 0),
            Instance::new("t", &t).connect("source", "a.grain"),
        ],
        &[],
    )
    .unwrap()
    .advance(1, &[])
    .unwrap()
    .world;
    let reroute = || Reconnect::new("t", "source", "c.grain");
    let remove = || Edit::new().remove("a").reconnect(reroute());
    for edit in [
        remove()
            .transfer("a.grain", "c.grain")
            .remove("b")
            .transfer("b.grain", "c.grain"),
        remove().transfer("a.grain", "supply"),
        remove().transfer("a.grain", "wrong"),
        remove().transfer("a.grain", "full"),
        remove().transfer("a.grain", "a.grain"),
        remove()
            .transfer("a.grain", "c.grain")
            .transfer("a.grain", "b.grain"),
        Edit::new().transfer("a.grain", "c.grain"),
        Edit::new().remove("a").transfer("a.grain", "c.grain"),
        Edit::new().remove("t"),
        Edit::new().reconnect(Reconnect::new("t", "missing", "b.grain")),
        Edit::new().reconnect(Reconnect::new("t", "source", "wrong")),
        Edit::new().reconnect(reroute()).reconnect(reroute()),
    ] {
        assert!(before.edit(edit.clone()).is_err(), "{edit:?}");
        assert!(before.edit_full(edit.clone()).is_err(), "{edit:?}");
        assert_eq!(before.state().stock("c.grain"), Some(0));
        assert_eq!(before.state().stock("a.grain"), Some(4));
        assert_eq!(before.state().process("t.run").unwrap().steps, 1);
    }
}

#[test]
fn reconnect_replaces_the_ordered_paths_and_rechecks_shared_pressure_after_a_cut() {
    use motor_gestion::{Link, Node, Order, Pressure};
    let crop = Archetype::new("crop").port("tap", "L").process(
        Process::new("grow", 1)
            .repeat()
            .needs(Demand::flow("tap", (5, "L")).pressure(3)),
    );
    let garden = |id, path| {
        Instance::new(id, &crop)
            .connect("tap", "water")
            .at("b")
            .via("tap", [path])
    };
    let pipe = |id| Link::new(id, "a", "b", "water", (10, "L")).resistance_per_cell(200);
    let mid = World::network(
        1,
        vec![
            Resource::supply("water", 15)
                .unit("L")
                .at("a")
                .hydraulic()
                .pressure(Pressure::Measured(4)),
        ],
        vec![Node::new("a", 0, 0), Node::new("b", 1, 0)],
        vec![pipe("left"), pipe("right"), pipe("backup")],
    )
    .unwrap()
    .change([garden("A", "left"), garden("B", "right")], &[])
    .unwrap()
    .advance(1, &[Order::link(0, "right", false)])
    .unwrap()
    .world;
    let reroute = || Reconnect::new("B", "tap", "water");
    assert!(
        mid.edit(Edit::new().reconnect(reroute().via(["missing"])))
            .is_err()
    );
    let w = mid
        .edit(Edit::new().reconnect(reroute().via(["left"]).via(["backup"])))
        .unwrap()
        .world;
    let run = w.advance(2, &[]).unwrap();
    // B waited during the cut, so its first choice gets priority over A.
    assert!(run.events[0].block.is_some());
    assert_eq!(run.events[1].deliveries["water"].route, ["left"]);
    assert!(!run.world.state().link("right").unwrap().active);
    let next = run.world.advance(3, &[]).unwrap();
    assert_eq!(next.events[1].deliveries["water"].route, ["backup"]);
    assert_eq!(next.events[0].deliveries["water"].pressure_mbar, Some(3000));
}

#[test]
fn proportional_rounding_credit_does_not_follow_a_port_to_a_different_pool() {
    let t = Archetype::new("tap").port("source", "unit").process(
        Process::new("share", 1)
            .repeat()
            .proportional()
            .needs(Demand::flow("source", 1)),
    );
    let tap = |id, target| Instance::new(id, &t).connect("source", target);
    let mid = World::new(
        1,
        vec![Resource::supply("first", 1), Resource::supply("second", 1)],
    )
    .unwrap()
    .change(
        [tap("a", "first"), tap("b", "first"), tap("z", "second")],
        &[],
    )
    .unwrap()
    .advance(1, &[])
    .unwrap()
    .world;
    let branch = mid
        .edit(Edit::new().reconnect(Reconnect::new("a", "source", "second")))
        .unwrap()
        .world;
    let r = branch.advance(2, &[]).unwrap();
    assert_eq!(r.events[0].consumed.get("second"), Some(&1));
    assert_eq!(r.world.state().process("a.share").unwrap().steps, 2);
}

#[test]
fn unchanged_native_rules_survive_slot_shifts_and_match_full_preparation() {
    use motor_gestion::{Pressure, Read};
    let t = Archetype::new("line")
        .resource(Resource::stock("ore", 12, 12))
        .resource(Resource::stock("made", 0, 100))
        .port("pipe", "unit")
        .process(
            Process::new("work", 1)
                .repeat()
                .when_rust([Read::stock("ore")], |_, [n]| Ok(n >= 2))
                .needs(Demand::flow("ore", 1))
                .produces_rust("made", 1, [Read::pressure("pipe")], |_, _, [bar]| Ok(bar)),
        );
    let line = |id| Instance::new(id, &t).connect("pipe", "water");
    let w = World::new(
        2,
        vec![
            Resource::supply("water", 5).pressure(Pressure::Measured(3)),
            Resource::supply("reserve", 5).pressure(Pressure::Measured(5)),
        ],
    )
    .unwrap()
    .change([line("m"), line("z")], &[])
    .unwrap()
    .advance(2, &[])
    .unwrap()
    .world;
    let edit = Edit::new()
        .insert(line("a"))
        .reconnect(Reconnect::new("z", "pipe", "reserve"));
    let inc = w.edit(edit.clone()).unwrap();
    let full = w.edit_full(edit).unwrap();
    assert_eq!(inc.reused_processes, 1);
    assert_eq!(full.reused_processes, 0);
    assert_eq!(inc.world.state(), full.world.state());
    let a = inc.world.advance(8, &[]).unwrap();
    let b = full.world.advance(8, &[]).unwrap();
    assert_eq!(a.events, b.events);
    assert_eq!(a.world.state(), b.world.state());
    assert_eq!(a.world.state().stock("m.made"), Some(12));
    assert_eq!(a.world.state().stock("m.ore"), Some(4));
    assert_eq!(a.world.state().stock("z.made"), Some(18));
}

#[test]
fn replacing_a_template_route_affects_only_the_reconnected_copy() {
    use motor_gestion::{Link, Node};
    let crop = Archetype::new("crop")
        .port("tap", "L")
        .process(Process::new("grow", 1).needs(Demand::flow("tap", (1, "L")).via(["main"])));
    let garden = |id| Instance::new(id, &crop).connect("tap", "water").at("b");
    let pipe = |id| Link::new(id, "a", "b", "water", (2, "L"));
    let mid = World::network(
        1,
        vec![Resource::supply("water", 2).unit("L").at("a")],
        vec![Node::new("a", 0, 0), Node::new("b", 1, 0)],
        vec![pipe("main"), pipe("reserve")],
    )
    .unwrap()
    .change([garden("A"), garden("B")], &[])
    .unwrap();
    let edit = Edit::new().reconnect(Reconnect::new("A", "tap", "water").via(["reserve"]));
    let report = mid.edit(edit.clone()).unwrap();
    assert_eq!(report.reused_processes, 0);
    let next = report.world.advance(1, &[]).unwrap();
    let reference = mid.edit_full(edit).unwrap().world.advance(1, &[]).unwrap();
    assert_eq!(next.events, reference.events);
    assert_eq!(next.events[0].deliveries["water"].route, ["reserve"]);
    assert_eq!(next.events[1].deliveries["water"].route, ["main"]);
    assert_eq!(
        mid.advance(1, &[]).unwrap().events[0].deliveries["water"].route,
        ["main"]
    );
}

#[test]
fn both_paths_reject_dangling_unused_ports_and_conflicting_sharing_policies() {
    let line = Archetype::new("line")
        .port("idle", "kg")
        .port("power", "unit")
        .process(Process::new("work", 1).needs(Demand::flow("power", 1)));
    let tap = Archetype::new("tap").port("power", "unit").process(
        Process::new("share", 1)
            .proportional()
            .needs(Demand::flow("power", 1)),
    );
    let world = World::new(1, vec![Resource::supply("a", 1), Resource::supply("b", 1)])
        .unwrap()
        .change(
            [
                silo("s", 0),
                Instance::new("line", &line)
                    .connect("idle", "s.grain")
                    .connect("power", "a"),
                Instance::new("tap", &tap).connect("power", "b"),
            ],
            &[],
        )
        .unwrap();
    for edit in [
        Edit::new().remove("s"),
        Edit::new().reconnect(Reconnect::new("tap", "power", "a")),
        Edit::new().reconnect(Reconnect::new("line", "power", "b")),
    ] {
        assert!(world.edit(edit.clone()).is_err());
        assert!(world.edit_full(edit).is_err());
    }
    let next = world.advance(1, &[]).unwrap();
    assert_eq!(next.events[0].consumed["a"], 1);
    assert_eq!(next.events[1].consumed["b"], 1);
}

#[test]
fn rewiring_a_supply_rechecks_cycles_and_propagates_the_outage() {
    let relay = Archetype::new("relay")
        .port("in", "unit")
        .resource(Resource::supply("out", 1).requires_supply("in"));
    let sink = Archetype::new("sink")
        .port("in", "unit")
        .process(Process::new("use", 1).repeat().needs(Demand::flow("in", 1)));
    let world = World::new(
        1,
        vec![Resource::supply("grid", 1), Resource::supply("off", 0)],
    )
    .unwrap()
    .change(
        [
            Instance::new("a", &relay).connect("in", "grid"),
            Instance::new("b", &relay).connect("in", "a.out"),
            Instance::new("load", &sink).connect("in", "b.out"),
        ],
        &[],
    )
    .unwrap()
    .advance(1, &[])
    .unwrap()
    .world;
    let switch = |source| Edit::new().reconnect(Reconnect::new("a", "in", source));
    assert!(world.edit(switch("b.out")).is_err());
    assert!(world.edit_full(switch("b.out")).is_err());
    let result = world.edit(switch("off")).unwrap();
    assert_eq!(result.reused_processes, 0);
    let next = result.world.advance(2, &[]).unwrap();
    assert!(next.events[0].block.is_some());
    assert_eq!(next.world.state().balance("b.out").unwrap().consumed, 1);
    let reference = world
        .edit_full(switch("off"))
        .unwrap()
        .world
        .advance(2, &[])
        .unwrap();
    assert_eq!(next.events, reference.events);
    assert_eq!(next.world.state(), reference.world.state());
    assert!(world.advance(2, &[]).unwrap().events[0].block.is_none());
}
