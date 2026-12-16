#[path = "../examples/economias/mod.rs"]
mod economias;
use economias::Economy;

#[test]
fn industry_keeps_paid_ore_during_the_outage_and_accounts_for_every_plate() {
    let (world, _) = Economy::Industry.build(1).unwrap();
    let run = world.advance(12, &Economy::Industry.orders()).unwrap();
    let state = run.world.state();
    let ore = state.balance("mina0.mineral").unwrap();
    let plates = state.balance("horno0.placas").unwrap();
    assert_eq!(
        (ore.produced, ore.consumed, state.stock("mina0.mineral")),
        (24, 16, Some(8))
    );
    assert_eq!(
        (
            plates.produced,
            plates.consumed,
            state.stock("horno0.placas")
        ),
        (8, 6, Some(2))
    );
    assert_eq!(state.stock("taller0.piezas"), Some(6));
    assert_eq!(state.balance("central").unwrap().consumed, 30);
    assert_eq!(state.balance("agua").unwrap().consumed, 16);
    let furnace = |at| {
        run.events
            .iter()
            .find(|e| e.process == "horno0.fundir" && e.at == at)
            .unwrap()
    };
    assert_eq!(furnace(2).consumed["mina0.mineral"], 4);
    for at in [3, 4] {
        assert!(furnace(at).block.is_some());
        assert!(furnace(at).consumed.is_empty());
    }
    assert_eq!(furnace(5).produced["horno0.placas"], 2);
    assert!(!furnace(5).consumed.contains_key("mina0.mineral"));
}

#[test]
fn orchard_reroutes_water_pauses_in_low_pressure_and_sells_at_two_prices() {
    let (world, _) = Economy::Agriculture.build(1).unwrap();
    let run = world.advance(12, &Economy::Agriculture.orders()).unwrap();
    let state = run.world.state();
    let water = state.balance("agua").unwrap();
    assert_eq!(
        (water.consumed, water.lost, state.stock("agua")),
        (21, 1, Some(9))
    );
    assert_eq!(state.link("reserva").unwrap().received, 4);
    assert_eq!(state.balance("central").unwrap().consumed, 21);
    let fruit = state.balance("huerto0.fruta").unwrap();
    assert_eq!(
        (fruit.produced, fruit.consumed, state.stock("huerto0.fruta")),
        (26, 22, Some(4))
    );
    assert_eq!(state.stock("envase0.cajas"), Some(5));
    let income: Vec<_> = run
        .events
        .iter()
        .filter_map(|e| e.produced.get("puesto0.ingresos").map(|n| (e.at, *n)))
        .collect();
    assert_eq!(income, [(5, 10), (8, 10), (11, 5)]);
    assert_eq!(state.stock("puesto0.ingresos"), Some(25));
    let crop = |at| {
        run.events
            .iter()
            .find(|e| e.process == "huerto0.cultivar" && e.at == at)
            .unwrap()
    };
    assert_eq!(crop(2).deliveries["agua"].route, ["reserva"]);
    assert_eq!(crop(4).deliveries["agua"].route, ["principal"]);
    for at in [6, 7] {
        assert!(crop(at).block.is_some());
        assert!(crop(at).consumed.is_empty());
    }
}

#[test]
fn both_economies_resume_during_disruption_and_match_parallel_and_untraced_runs() {
    use motor_gestion::RunOptions;
    for economy in [Economy::Industry, Economy::Agriculture] {
        let (world, catalog) = economy.build(8).unwrap();
        let orders = economy.orders();
        let direct = world.advance(12, &orders).unwrap();
        assert_eq!(direct.events.len(), 12 * 24);
        let parallel = world
            .run(
                12,
                &orders,
                RunOptions {
                    workers: 3,
                    refresh_all: true,
                    trace: true,
                },
            )
            .unwrap();
        assert_eq!(parallel.events, direct.events);
        assert_eq!(parallel.world.state(), direct.world.state());
        let silent = world
            .run(
                12,
                &orders,
                RunOptions {
                    trace: false,
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(silent.events.is_empty());
        assert_eq!(silent.world.state(), direct.world.state());

        // The first order cuts power or the main pipe. The next order is at t >= 4.
        let interrupted = world.advance(4, &orders[..1]).unwrap();
        let bytes = catalog.save(&interrupted.world).unwrap();
        let (other, fresh) = economy.build(8).unwrap();
        let restored = fresh.load(&bytes).unwrap();
        assert_eq!(bytes, fresh.save(&restored).unwrap());
        let mut log = fresh.record(&restored).unwrap();
        let tail = log.advance(12, &orders[1..]).unwrap();
        assert!(interrupted.events.iter().chain(&tail).eq(&direct.events));
        let replay = fresh.replay(&log.finish(), 8).unwrap();
        assert_eq!(replay.events, tail);
        assert_eq!(
            fresh.save(&replay.world).unwrap(),
            catalog.save(&direct.world).unwrap()
        );
        assert_eq!(other.state().time(), 0);
    }
}
