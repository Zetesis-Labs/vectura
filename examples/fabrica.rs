//! An entire dynamic game definition, compiled with the Rust standard library.
use motor_gestion::{Archetype, Demand, Error, Instance, Process, Read, Resource, World};

fn horno() -> Archetype {
    Archetype::new("horno")
        .port("energia", "J")
        .resource(Resource::stock("mineral", 2, 2).unit("kg"))
        .resource(Resource::stock("placas", 0, 2).unit("placa"))
        .process(
            Process::new("fundir", 1)
                .repeat()
                .when_rust([Read::stock("mineral")], |_, [kg]| Ok(kg > 0))
                .needs(Demand::batch("mineral", (1, "kg")))
                .needs(Demand::flow("energia", (1, "J")))
                .produces("placas", (1, "placa")),
        )
}

fn torno() -> Archetype {
    Archetype::new("torno")
        .port("entrada", "placa")
        .port("salida", "pieza")
        .process(
            Process::new("cortar", 1)
                .repeat()
                .needs(Demand::batch("entrada", (1, "placa")))
                .produces_rust(
                    "salida",
                    (2, "pieza"),
                    [Read::stock("entrada")],
                    |_, base, [placas]| {
                        base.checked_add(u64::from(placas > 1))
                            .ok_or("desbordamiento")
                    },
                ),
        )
}

fn mostrar(w: &World) {
    let s = w.state();
    println!(
        "{:>3}   {:>9}   {:>12}   {:>12}   {:>6}   {:>7}",
        s.time(),
        w.instances().len(),
        s.stock("norte.placas").unwrap_or(0),
        s.stock("sur.placas").unwrap_or(0),
        s.stock("almacen").unwrap(),
        s.balance("central").unwrap().consumed
    );
}

fn main() -> Result<(), Error> {
    let horno = horno();
    let torno = torno();
    let nuevo_horno = |id| Instance::new(id, &horno).connect("energia", "central");
    let nuevo_torno = |id, origen| {
        Instance::new(id, &torno)
            .connect("entrada", origen)
            .connect("salida", "almacen")
    };
    let world = World::new(
        1,
        vec![
            Resource::supply("central", 1).unit("J"),
            Resource::stock("almacen", 0, 20).unit("pieza"),
        ],
    )?;
    let north = world.change([nuevo_horno("norte")], &[])?;
    println!("  s   entidades   placas norte     placas sur   piezas   julios");
    mostrar(&north);
    let mid = north.advance(1, &[])?.world;
    mostrar(&mid);
    let mut w = mid.change([nuevo_horno("sur")], &[])?;
    w = w.advance(2, &[])?.world;
    mostrar(&w);
    assert!(w.change([], &["norte"]).is_err());
    println!("Retirada de norte rechazada. Aún hay placas en su almacén.");
    w = w.change(
        [
            nuevo_torno("t1", "norte.placas"),
            nuevo_torno("t2", "sur.placas"),
        ],
        &[],
    )?;
    for until in 3..=5 {
        w = w.advance(until, &[])?.world;
        mostrar(&w);
    }
    assert!(w.change([], &["norte"]).is_err());
    println!("El torno t1 todavía depende de norte. Se retiran ambas líneas juntas.");
    let end = w.change([], &["norte", "sur", "t1", "t2"])?;
    mostrar(&end);
    assert_eq!(end.state().stock("almacen"), Some(9));
    assert_eq!(end.state().balance("central").unwrap().consumed, 4);
    Ok(())
}
