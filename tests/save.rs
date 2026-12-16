use motor_gestion::{Archetype, Catalog, Demand, Instance, Order, Process, Read, Resource, World};

#[test]
fn resume_mid_batch_after_a_power_cut_with_a_fresh_catalog() {
    fn setup() -> (World, Catalog) {
        let line = Archetype::new("line")
            .port("power", "J")
            .resource(Resource::stock("ore", 5, 5))
            .resource(Resource::stock("bars", 0, 5))
            .process(
                Process::new("work", 2)
                    .repeat()
                    .when_rust([Read::stock("ore")], |_, [n]| Ok(n > 0))
                    .needs(Demand::batch("ore", 2))
                    .needs(Demand::flow("power", (1, "J")))
                    .produces("bars", 1),
            );
        let base = World::new(1, vec![Resource::supply("grid", 1).unit("J")]).unwrap();
        let catalog = Catalog::new("v1", &base, [line.clone()]).unwrap();
        let world = base
            .change([Instance::new("a", &line).connect("power", "grid")], &[])
            .unwrap();
        (world, catalog)
    }
    let (world, catalog) = setup();
    let mid = world
        .advance(2, &[Order::supply(1, "grid", (0, "J"))])
        .unwrap()
        .world;
    let bytes = catalog.save(&mid).unwrap();
    let (_, fresh) = setup();
    let resumed = fresh.load(&bytes).unwrap();
    assert_eq!(resumed.state().time(), 2);
    assert_eq!(resumed.state().process("a.work").unwrap().waiting, 1);
    let orders = [Order::supply(3, "grid", (1, "J"))];
    let actual = resumed.advance(4, &orders).unwrap();
    let expected = mid.advance(4, &orders).unwrap();
    assert_eq!(actual.events, expected.events);
    assert_eq!(actual.world.state().stock("a.ore"), Some(3));
    assert_eq!(actual.world.state().stock("a.bars"), Some(1));
    assert_eq!(actual.world.state().balance("grid").unwrap().consumed, 2);
    assert_eq!(
        fresh.save(&actual.world).unwrap(),
        catalog.save(&expected.world).unwrap()
    );
}

#[test]
fn hydraulic_route_override_cut_and_fractional_loss_survive_loading() {
    use motor_gestion::{Edit, Link, Node, Pressure, Reconnect};
    let crop = Archetype::new("crop").port("tap", "unit").process(
        Process::new("grow", 1)
            .repeat()
            .needs(Demand::flow("tap", 1).pressure(2).via(["main"])),
    );
    let pipe = |id| {
        Link::new(id, "a", "b", "well", 3)
            .loss_per_cell(1000)
            .resistance_per_cell(100)
    };
    let base = World::network(
        1,
        vec![
            Resource::stock("well", 30, 30)
                .at("a")
                .hydraulic()
                .pressure(Pressure::Measured(5)),
        ],
        vec![Node::new("a", 0, 0), Node::new("b", 1, 0)],
        vec![pipe("main"), pipe("reserve")],
    )
    .unwrap();
    let catalog = Catalog::new("v1", &base, [crop.clone()]).unwrap();
    let mid = base
        .change(
            [Instance::new("field", &crop).connect("tap", "well").at("b")],
            &[],
        )
        .unwrap()
        .edit(Edit::new().reconnect(Reconnect::new("field", "tap", "well").via(["reserve"])))
        .unwrap()
        .world
        .advance(
            2,
            &[
                Order::pressure(0, "well", 4),
                Order::link(1, "reserve", false),
            ],
        )
        .unwrap()
        .world;
    let restored = catalog.load(&catalog.save(&mid).unwrap()).unwrap();
    assert_eq!(restored.state(), mid.state());
    let orders = [
        Order::link(3, "reserve", true),
        Order::pressure(3, "well", 3),
    ];
    let actual = restored.advance(4, &orders).unwrap();
    let expected = mid.advance(4, &orders).unwrap();
    assert_eq!(actual.events, expected.events);
    assert!(actual.events[0].block.is_some());
    assert_eq!(actual.events[1].deliveries["well"].route, ["reserve"]);
    assert_eq!(actual.world.state().stock("well"), Some(27));
    assert_eq!(
        actual.events[1].deliveries["well"].pressure_mbar,
        Some(2900)
    );
    let mut rec = catalog.record(&mid).unwrap();
    rec.advance(4, &orders).unwrap();
    rec.edit(Edit::new().reconnect(Reconnect::new("field", "tap", "well").via(["main"])))
        .unwrap();
    rec.advance(5, &[]).unwrap();
    let final_state = rec.world().state().clone();
    let replay = catalog.replay(&rec.finish(), 3).unwrap();
    assert_eq!(replay.world.state(), &final_state);
    assert_eq!(replay.events[..2], expected.events);
    assert_eq!(replay.events[2].deliveries["well"].route, ["main"]);
    assert_eq!(actual.world.state(), expected.world.state());
}

#[test]
fn incompatible_map_archetype_and_rule_revision_do_not_silently_change_the_game() {
    let map = |rate| World::new(1, vec![Resource::supply("power", rate)]).unwrap();
    let base = map(1);
    let plant = |duration| Archetype::new("plant").process(Process::new("use", duration).repeat());
    let saved = Catalog::new("v1", &base, [plant(2)])
        .unwrap()
        .save(&base.change([Instance::new("p", &plant(2))], &[]).unwrap())
        .unwrap();
    for catalog in [
        Catalog::new("v2", &base, [plant(2)]).unwrap(),
        Catalog::new("v1", &map(2), [plant(2)]).unwrap(),
        Catalog::new("v1", &base, [plant(3)]).unwrap(),
        Catalog::new("v1", &base, []).unwrap(),
    ] {
        let err = catalog.load(&saved).unwrap_err();
        assert!(err.message.contains("incompatible"), "{err}");
    }
    assert!(Catalog::new("v1", &base, [plant(1), plant(2)]).is_err());
    let catalog = Catalog::new("v1", &base, [plant(2)]).unwrap();
    assert!(
        catalog
            .save(&base.change([Instance::new("p", &plant(1))], &[]).unwrap())
            .is_err()
    );
    assert!(catalog.save(&map(2)).is_err());
}

#[test]
fn truncated_damaged_and_unknown_save_formats_are_rejected() {
    let world = World::new(1, vec![Resource::stock("grain", 3, 5)]).unwrap();
    let catalog = Catalog::new("v1", &world, []).unwrap();
    let bytes = catalog.save(&world).unwrap();
    for n in 0..bytes.len() {
        assert!(catalog.load(&bytes[..n]).is_err());
        let mut changed = bytes.clone();
        changed[n] ^= 0x80;
        assert!(catalog.load(&changed).is_err());
    }
    assert_eq!(catalog.load(&bytes).unwrap().state(), world.state());
}

#[test]
fn journal_replays_only_committed_edits_and_orders_including_same_time_edits() {
    use motor_gestion::{Edit, Reconnect, Transfer};
    let storage = Archetype::new("storage").resource(Resource::stock("ore", 4, 10));
    let line = Archetype::new("line")
        .port("source", "unit")
        .port("power", "unit")
        .process(
            Process::new("use", 2)
                .repeat()
                .needs(Demand::batch("source", 2))
                .needs(Demand::flow("power", 1)),
        );
    let base = World::new(1, vec![Resource::supply("grid", 1)]).unwrap();
    let catalog = Catalog::new("v1", &base, [storage.clone(), line.clone()]).unwrap();
    let stock = |id| Instance::new(id, &storage);
    let at_one = base
        .change(
            [
                stock("s"),
                Instance::new("a", &line)
                    .connect("source", "s.ore")
                    .connect("power", "grid"),
            ],
            &[],
        )
        .unwrap()
        .advance(1, &[])
        .unwrap()
        .world;
    let add = Edit::new().insert(stock("t"));
    let move_stock = Edit::new()
        .remove("s")
        .transfer("s.ore", "t.ore")
        .reconnect(Reconnect::new("a", "source", "t.ore"));
    let orders = [Order::supply(1, "grid", 0), Order::supply(2, "grid", 1)];
    let reference = at_one
        .edit(add.clone())
        .unwrap()
        .world
        .edit(move_stock.clone())
        .unwrap()
        .world
        .advance(4, &orders)
        .unwrap();
    let mut rec = catalog.record(&at_one).unwrap();
    assert!(rec.edit(move_stock.clone()).is_err());
    assert!(rec.advance(3, &[Order::supply(0, "grid", 1)]).is_err());
    rec.edit(add).unwrap();
    rec.edit(move_stock).unwrap();
    assert_eq!(rec.advance(4, &orders).unwrap(), reference.events);
    assert_eq!(rec.world().state(), reference.world.state());
    let bytes = rec.finish();
    assert!(catalog.load(&bytes).is_err());
    assert!(catalog.replay(&bytes, 2).is_err());
    let result = catalog.replay(&bytes, 3).unwrap();
    assert_eq!(result.events, reference.events);
    assert_eq!(
        result.transfers,
        [(
            1,
            Transfer {
                from: "s.ore".into(),
                to: "t.ore".into(),
                amount: 2,
                unit: "unit".into()
            }
        )]
    );
    assert_eq!(result.world.state(), reference.world.state());
    assert_eq!(result.world.state().stock("t.ore"), Some(4));
    let saved = catalog.save(&result.world).unwrap();
    assert!(
        catalog
            .load(&saved)
            .unwrap()
            .change([stock("s")], &[])
            .is_err()
    );
}

#[test]
fn proportional_credits_and_waiting_priority_survive_a_split_without_trace() {
    use motor_gestion::RunOptions;
    let tap = Archetype::new("tap").port("source", "unit").process(
        Process::new("share", 1)
            .repeat()
            .proportional()
            .needs(Demand::flow("source", 1)),
    );
    let oven = Archetype::new("oven").port("source", "unit").process(
        Process::new("bake", 1)
            .repeat()
            .needs(Demand::flow("source", 1)),
    );
    let base = World::new(
        1,
        vec![
            Resource::supply("water", 1).period(4).model(|s| Ok(s.rate)),
            Resource::supply("power", 1),
        ],
    )
    .unwrap();
    let catalog = Catalog::new("v1", &base, [tap.clone(), oven.clone()]).unwrap();
    let world = base
        .change(
            [
                Instance::new("a", &tap).connect("source", "water"),
                Instance::new("b", &tap).connect("source", "water"),
                Instance::new("c", &oven).connect("source", "power"),
                Instance::new("d", &oven).connect("source", "power"),
            ],
            &[],
        )
        .unwrap();
    let reference = world.advance(8, &[]).unwrap();
    let mid = world
        .run(
            1,
            &[],
            RunOptions {
                trace: false,
                ..Default::default()
            },
        )
        .unwrap()
        .world;
    let restored = catalog.load(&catalog.save(&mid).unwrap()).unwrap();
    let rest = restored.advance(8, &[]).unwrap();
    assert_eq!(rest.events[1].consumed["water"], 1);
    assert_eq!(rest.events[3].consumed["power"], 1);
    assert_eq!(rest.events, reference.events[4..]);
    assert_eq!(rest.world.state(), reference.world.state());
}

#[test]
fn budget_is_shared_by_all_intervals_and_counts_steps_not_seconds() {
    let base = World::new(5, vec![Resource::supply("grid", 1)]).unwrap();
    let catalog = Catalog::new("v1", &base, []).unwrap();
    let mut rec = catalog
        .record(&base.advance(50, &[]).unwrap().world)
        .unwrap();
    rec.advance(55, &[]).unwrap();
    rec.advance(65, &[Order::supply(55, "grid", 2)]).unwrap();
    let log = rec.finish();
    assert!(catalog.replay(&log, 2).is_err());
    assert_eq!(catalog.replay(&log, 3).unwrap().world.state().time(), 65);
    let mut broken = log.clone();
    let last = broken.len() - 10;
    broken[last] ^= 1;
    assert!(catalog.replay(&broken, 3).is_err());
}
