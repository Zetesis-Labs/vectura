use motor_gestion::{Block, Demand, Link, Node, Order, Plan, Process, Resource, RunOptions};

fn water() -> Resource {
    Resource::stock("agua", 5, 5).at("origen")
}
fn outlet(id: &str) -> Process {
    Process::new(id, 1)
        .at("huerta")
        .repeat()
        .needs(Demand::flow("agua", 1).via(["tubo"]))
}
fn pipe() -> Link {
    Link::new("tubo", "origen", "huerta", "agua", 2).loss_per_cell(1000)
}
fn nodes() -> Vec<Node> {
    vec![Node::new("origen", -1, 0), Node::new("huerta", 0, 1)]
}
#[test]
fn cortes_y_pausas_preservan_las_fracciones_y_el_estado_de_los_tramos() {
    let plan = Plan::prepare_network(
        1,
        vec![water()],
        vec![outlet("riego")],
        nodes(),
        vec![pipe()],
    )
    .unwrap();
    let orders = [Order::link(1, "tubo", false), Order::link(3, "tubo", true)];
    let start = plan.start();
    let all = plan.advance(&start, 6, &orders).unwrap();
    let link = all.state.link("tubo").unwrap();
    assert_eq!((link.sent, link.received, link.lost()), (5, 4, 1));
    assert_eq!(all.state.stock("agua"), Some(0));
    assert_eq!(all.events[0].consumed["agua"], 2);
    for mid in 0..=6 {
        let cut = usize::from(mid > 1) + usize::from(mid > 3);
        let first = plan.advance(&start, mid, &orders[..cut]).unwrap();
        assert_eq!(
            first.state.link("tubo").unwrap().active,
            !(2..=3).contains(&mid)
        );
        let last = plan.advance(&first.state, 6, &orders[cut..]).unwrap();
        assert_eq!(last.state, all.state);
        let events = first
            .events
            .into_iter()
            .chain(last.events)
            .collect::<Vec<_>>();
        assert_eq!(events, all.events);
    }
    assert!(start.link("tubo").unwrap().active);
    assert_eq!(start.stock("agua"), Some(5));
}

#[test]
fn la_bomba_sin_energia_no_gasta_el_redondeo_de_otra_toma() {
    let users = vec![
        outlet("A")
            .when("tiempo_s == 3")
            .needs(Demand::flow("red", 1)),
        outlet("B"),
    ];
    let plan = Plan::prepare_network(
        1,
        vec![water(), Resource::supply("red", 0)],
        users,
        nodes(),
        vec![pipe()],
    )
    .unwrap();
    let run = plan.advance(&plan.start(), 4, &[]).unwrap();
    assert_eq!(run.state.stock("agua"), Some(0));
    assert_eq!(run.state.process("B").unwrap().completed, 4);
    assert_eq!(run.state.process("A").unwrap().completed, 0);
    assert_eq!(run.state.link("tubo").unwrap().lost(), 1);
    assert_eq!(run.events.last().unwrap().consumed["agua"], 1);
    for workers in [2, 4] {
        let other = plan
            .run(
                &plan.start(),
                4,
                &[],
                RunOptions {
                    workers,
                    refresh_all: true,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(run.events, other.events);
        assert_eq!(run.state, other.state);
    }
}

#[test]
fn un_destino_lleno_no_reserva_capacidad_ni_consume_energia() {
    let users = vec![
        outlet("A")
            .produces("producto", 1)
            .needs(Demand::flow("red", 1)),
        outlet("B"),
    ];
    let plan = Plan::prepare_network(
        1,
        vec![
            water(),
            Resource::stock("producto", 1, 1).at("huerta"),
            Resource::supply("red", 1),
        ],
        users,
        nodes(),
        vec![pipe()],
    )
    .unwrap();
    let r = plan.advance(&plan.start(), 1, &[]).unwrap();
    assert!(matches!(r.events[0].block, Some(Block::OutputFull { .. })));
    assert_eq!(r.events[1].deliveries["agua"].amount, 1);
    assert_eq!(r.state.balance("red").unwrap().consumed, 0);
    assert_eq!(r.state.link("tubo").unwrap().sent, 2);
}

#[test]
fn rutas_alternativas_reintentan_con_el_saldo_original_y_sin_dividir_la_demanda() {
    let users = vec![
        Process::new("riego", 1)
            .at("huerta")
            .needs(Demand::flow("agua", 5).via(["larga"]).via(["corta"])),
    ];
    let link = |id: &str, cap| Link::new(id, "origen", "huerta", "agua", cap);
    let links = vec![link("larga", 10).loss_per_cell(1000), link("corta", 5)];
    let plan = Plan::prepare_network(1, vec![water()], users.clone(), nodes(), links).unwrap();
    let run = plan.advance(&plan.start(), 1, &[]).unwrap();
    assert_eq!(run.state.link("larga").unwrap().sent, 0);
    assert_eq!(run.state.link("corta").unwrap().sent, 5);
    let plan = Plan::prepare_network(
        1,
        vec![water()],
        users,
        nodes(),
        vec![link("larga", 4), link("corta", 4)],
    )
    .unwrap();
    let run = plan.advance(&plan.start(), 1, &[]).unwrap();
    assert_eq!(run.state.stock("agua"), Some(5));
    assert!(matches!(
        run.events[0].block,
        Some(Block::LinkCapacity { .. })
    ));
}

#[test]
fn validacion_del_grafo_y_de_las_ordenes_no_depende_de_la_cli() {
    let build =
        |edge| Plan::prepare_network(1, vec![water()], vec![outlet("A")], nodes(), vec![edge]);
    assert!(build(pipe().loss_per_cell(5000)).is_err());
    assert!(build(Link::new("tubo", "huerta", "origen", "agua", 2)).is_err());
    assert!(build(Link::new("tubo", "origen", "huerta", "agua", (2, "mL"))).is_err());
    let p = build(pipe()).unwrap();
    assert!(
        p.validate_orders(
            1,
            &[Order::link(0, "tubo", false), Order::link(0, "tubo", true)]
        )
        .is_err()
    );
    assert!(
        p.validate_orders(1, &[Order::link(1, "tubo", true)])
            .is_err()
    );
    assert!(
        p.validate_orders(1, &[Order::link(0, "desconocido", true)])
            .is_err()
    );
}

#[test]
fn la_capacidad_se_escala_por_segundos_y_el_limite_se_aplica_al_envio_bruto() {
    let plan = Plan::prepare_network(
        2,
        vec![water()],
        vec![outlet("riego")],
        nodes(),
        vec![pipe()],
    )
    .unwrap();
    let r = plan.advance(&plan.start(), 2, &[]).unwrap();
    let t = r.state.link("tubo").unwrap();
    assert_eq!((t.sent, t.received), (3, 2));
    let huge = Resource::supply("agua", u64::MAX).at("origen");
    let user = Process::new("consumo", 1)
        .at("huerta")
        .needs(Demand::flow("agua", u64::MAX).via(["tubo"]));
    let link = Link::new("tubo", "origen", "huerta", "agua", u64::MAX).loss_per_cell(2500);
    let plan = Plan::prepare_network(1, vec![huge], vec![user], nodes(), vec![link]).unwrap();
    let r = plan.advance(&plan.start(), 1, &[]).unwrap();
    assert!(
        matches!(r.events[0].block,Some(Block::LinkCapacity{needed,..}) if needed==u128::from(u64::MAX)*2)
    );
    assert_eq!(r.state.balance("agua").unwrap().consumed, 0);
}

#[test]
fn la_bomba_repone_un_deposito_local_y_el_consumidor_ve_el_agua_al_paso_siguiente() {
    let tank = Resource::stock("cisterna", 0, 2).at("huerta");
    let pump = outlet("bomba")
        .needs(Demand::flow("red", 1))
        .produces("cisterna", 1);
    let user = Process::new("riego", 1)
        .at("huerta")
        .needs(Demand::batch("cisterna", 1));
    let plan = Plan::prepare_network(
        1,
        vec![water(), tank, Resource::supply("red", 1)],
        vec![pump, user],
        nodes(),
        vec![pipe()],
    )
    .unwrap();
    let first = plan.advance(&plan.start(), 1, &[]).unwrap();
    assert_eq!(first.state.stock("cisterna"), Some(1));
    assert_eq!(first.state.process("riego").unwrap().completed, 0);
    let r = plan
        .advance(
            &first.state,
            2,
            &[Order::supply(1, "red", 0), Order::link(1, "tubo", false)],
        )
        .unwrap();
    assert_eq!(r.state.stock("cisterna"), Some(0));
    assert_eq!(r.state.stock("agua"), Some(3));
    assert_eq!(r.state.process("riego").unwrap().completed, 1);
    assert_eq!(r.state.balance("red").unwrap().consumed, 1);
}
