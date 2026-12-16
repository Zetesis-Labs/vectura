//! Relevo de un almacén mientras un taller termina un lote ya pagado.
use motor_gestion::{
    Archetype, Demand, Edit, Error, Instance, Process, Reconnect, Resource, World,
};

fn mostrar(etapa: &str, mundo: &World) {
    let estado = mundo.state();
    let lote = estado.process("taller.fabricar").unwrap();
    let kg = |id| {
        estado
            .stock(id)
            .map_or_else(|| "—".into(), |n| n.to_string())
    };
    println!(
        "{:>3}   {:<22} {:>8} {:>8} {:>7} {:>6} {:>6}",
        estado.time(),
        etapa,
        kg("viejo.stock"),
        kg("nuevo.stock"),
        estado.stock("piezas").unwrap(),
        lote.steps,
        lote.completed
    );
}

fn main() -> Result<(), Error> {
    let viejo = Archetype::new("almacen").resource(Resource::stock("stock", 7, 7).unit("kg"));
    let pequeno = Archetype::new("almacen").resource(Resource::stock("stock", 0, 3).unit("kg"));
    let nuevo = Archetype::new("almacen").resource(Resource::stock("stock", 0, 6).unit("kg"));
    let taller = Archetype::new("taller")
        .port("entrada", "kg")
        .port("salida", "pieza")
        .process(
            Process::new("fabricar", 2)
                .needs(Demand::batch("entrada", (3, "kg")))
                .produces("salida", (1, "pieza")),
        );
    let mundo = World::new(1, vec![Resource::stock("piezas", 0, 2).unit("pieza")])?.change(
        [
            Instance::new("viejo", &viejo),
            Instance::new("taller", &taller)
                .connect("entrada", "viejo.stock")
                .connect("salida", "piezas"),
        ],
        &[],
    )?;
    println!("  s   etapa                     viejo    nuevo  piezas  pasos  lotes");
    mostrar("inicio", &mundo);

    let en_curso = mundo.advance(1, &[])?.world;
    mostrar("lote en curso", &en_curso);
    assert_eq!(en_curso.state().stock("viejo.stock"), Some(4));
    assert_eq!(
        en_curso.state().process("taller.fabricar").unwrap().steps,
        1
    );

    // Los 4 kg sobrantes no caben en un almacén de 3 kg y falla todo el cambio.
    let intento = Edit::new()
        .insert(Instance::new("nuevo", &pequeno))
        .transfer("viejo.stock", "nuevo.stock")
        .reconnect(Reconnect::new("taller", "entrada", "nuevo.stock"))
        .remove("viejo");
    assert!(en_curso.edit(intento).is_err());
    mostrar("tras el rechazo", &en_curso);
    assert_eq!(
        en_curso.instances().map(|(id, _)| id).collect::<Vec<_>>(),
        vec!["taller", "viejo"]
    );
    assert_eq!(en_curso.state().stock("viejo.stock"), Some(4));
    assert_eq!(en_curso.state().stock("nuevo.stock"), None);
    assert_eq!(en_curso.state().time(), 1);
    assert_eq!(
        en_curso.state().process("taller.fabricar").unwrap().steps,
        1
    );

    let relevo = Edit::new()
        .insert(Instance::new("nuevo", &nuevo))
        .transfer("viejo.stock", "nuevo.stock")
        .reconnect(Reconnect::new("taller", "entrada", "nuevo.stock"))
        .remove("viejo");
    let resultado = en_curso.edit(relevo)?;
    assert_eq!(resultado.at, 1); // La edición ocurre entre pasos y no avanza el reloj.
    assert_eq!(resultado.transfers.len(), 1);
    let traslado = &resultado.transfers[0];
    assert_eq!(traslado.from, "viejo.stock");
    assert_eq!(traslado.to, "nuevo.stock");
    assert_eq!(traslado.unit, "kg");
    assert_eq!(traslado.amount, 4);
    println!(
        "Se trasladan {} {} de {} a {}.",
        traslado.amount, traslado.unit, traslado.from, traslado.to
    );
    let cambiado = resultado.world;
    mostrar("relevo", &cambiado);
    assert_eq!(cambiado.state().stock("viejo.stock"), None);
    assert_eq!(cambiado.state().stock("nuevo.stock"), Some(4));
    assert_eq!(
        cambiado.state().process("taller.fabricar").unwrap().steps,
        1
    );

    let terminado = cambiado.advance(2, &[])?.world;
    mostrar("lote terminado", &terminado);
    assert_eq!(terminado.state().stock("nuevo.stock"), Some(4)); // No cobra otros 3 kg.
    assert_eq!(terminado.state().stock("piezas"), Some(1));
    assert_eq!(
        terminado
            .state()
            .process("taller.fabricar")
            .unwrap()
            .completed,
        1
    );
    Ok(())
}
