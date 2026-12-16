//! Two games built entirely through the public Rust library.
use motor_gestion::{Archetype, Catalog, Demand, Error, Instance, Order, Process, Resource, World};

#[derive(Clone, Copy)]
pub enum Economy {
    Industry,
    Agriculture,
}

impl Economy {
    pub fn build(self, lines: usize) -> Result<(World, Catalog), Error> {
        match self {
            Self::Industry => industry(lines),
            Self::Agriculture => agriculture(lines),
        }
    }

    pub fn orders(self) -> Vec<Order> {
        match self {
            Self::Agriculture => vec![
                Order::link(2, "principal", false),
                Order::link(4, "principal", true),
                Order::pressure(6, "agua", 3),
                Order::pressure(8, "agua", 12),
            ],
            Self::Industry => vec![
                Order::supply(3, "interruptor", 0),
                Order::supply(5, "interruptor", 1),
            ],
        }
    }
}

fn industry(lines: usize) -> Result<(World, Catalog), Error> {
    let count = lines as u64;
    let base = World::new(
        1,
        vec![
            Resource::supply("interruptor", 1),
            Resource::supply("central", 4 * count)
                .unit("J")
                .requires_supply("interruptor"),
            Resource::supply("agua", 2 * count).unit("L"),
        ],
    )?;
    let mine = Archetype::new("mina")
        .port("energia", "J")
        .resource(Resource::stock("mineral", 0, 9).unit("kg"))
        .process(
            Process::new("extraer", 1)
                .repeat()
                .needs(Demand::flow("energia", (1, "J")))
                .produces("mineral", (3, "kg")),
        );
    let furnace = Archetype::new("horno")
        .port("mineral", "kg")
        .port("energia", "J")
        .port("refrigerante", "L")
        .resource(Resource::stock("placas", 0, 3).unit("placa"))
        .process(
            Process::new("fundir", 2)
                .repeat()
                .needs(Demand::batch("mineral", (4, "kg")))
                .needs(Demand::flow("energia", (2, "J")))
                .needs(Demand::flow("refrigerante", (2, "L")))
                .produces("placas", (2, "placa")),
        );
    let workshop = Archetype::new("taller")
        .port("placas", "placa")
        .port("energia", "J")
        .resource(Resource::stock("piezas", 0, 100).unit("pieza"))
        .process(
            Process::new("montar", 1)
                .repeat()
                .needs(Demand::batch("placas", (1, "placa")))
                .needs(Demand::flow("energia", (1, "J")))
                .produces("piezas", (1, "pieza")),
        );
    let instances = (0..lines).flat_map(|i| {
        [
            Instance::new(&format!("mina{i}"), &mine).connect("energia", "central"),
            Instance::new(&format!("horno{i}"), &furnace)
                .connect("mineral", &format!("mina{i}.mineral"))
                .connect("energia", "central")
                .connect("refrigerante", "agua"),
            Instance::new(&format!("taller{i}"), &workshop)
                .connect("placas", &format!("horno{i}.placas"))
                .connect("energia", "central"),
        ]
    });
    let world = base.change(instances, &[])?;
    let catalog = Catalog::new("industria-v1", &base, [mine, furnace, workshop])?;
    Ok((world, catalog))
}

fn agriculture(lines: usize) -> Result<(World, Catalog), Error> {
    use motor_gestion::{Link, Node, Pressure, Read};
    let count = lines as u64;
    let pipe =
        |id| Link::new(id, "pozo", "huerta", "agua", (3 * count, "L")).resistance_per_cell(1);
    let base = World::network(
        1,
        vec![
            Resource::stock("agua", 30 * count, 30 * count)
                .unit("L")
                .at("pozo")
                .hydraulic()
                .pressure(Pressure::Measured(12)),
            Resource::supply("central", 2 * count).unit("J"),
        ],
        vec![Node::new("pozo", 0, 0), Node::new("huerta", 1, 0)],
        vec![pipe("principal"), pipe("reserva").loss_per_cell(2000)],
    )?;
    let orchard = Archetype::new("huerto")
        .port("riego", "L")
        .port("energia", "J")
        .resource(Resource::stock("fruta", 0, 10).unit("kg"))
        .process(
            Process::new("cultivar", 1)
                .repeat()
                .needs(Demand::flow("riego", (2, "L")).pressure(3))
                .needs(Demand::flow("energia", (1, "J")))
                .produces_rust("fruta", (2, "kg"), [], |time, base, []| {
                    // A compressed twelve-second season with six high-yield steps.
                    base.checked_add(u64::from(time % 12 < 6))
                        .ok_or("crop overflow")
                }),
        );
    let packing = Archetype::new("envase")
        .port("fruta", "kg")
        .port("energia", "J")
        .resource(Resource::stock("cajas", 0, 10).unit("caja"))
        .process(
            Process::new("envasar", 1)
                .repeat()
                .needs(Demand::batch("fruta", (2, "kg")))
                .needs(Demand::flow("energia", (1, "J")))
                .produces("cajas", (1, "caja")),
        );
    let market = Archetype::new("puesto")
        .port("mercancia", "caja")
        .resource(Resource::stock("ingresos", 0, 100).unit("moneda"))
        .process(
            Process::new("vender", 3)
                .repeat()
                .needs(Demand::batch("mercancia", (2, "caja")))
                .produces_rust(
                    "ingresos",
                    (5, "moneda"),
                    [Read::stock("mercancia")],
                    |_, base, [stock]| {
                        base.checked_mul(if stock < 4 { 2 } else { 1 })
                            .ok_or("price overflow")
                    },
                ),
        );
    let instances = (0..lines).flat_map(|i| {
        [
            Instance::new(&format!("huerto{i}"), &orchard)
                .at("huerta")
                .connect("riego", "agua")
                .via("riego", ["principal"])
                .via("riego", ["reserva"])
                .connect("energia", "central"),
            Instance::new(&format!("envase{i}"), &packing)
                .at("huerta")
                .connect("fruta", &format!("huerto{i}.fruta"))
                .connect("energia", "central"),
            Instance::new(&format!("puesto{i}"), &market)
                .at("huerta")
                .connect("mercancia", &format!("envase{i}.cajas")),
        ]
    });
    let world = base.change(instances, &[])?;
    let catalog = Catalog::new("huerta-v1", &base, [orchard, packing, market])?;
    Ok((world, catalog))
}
