//! Two invocations of the same compiled game, sharing only a file.
use motor_gestion::{
    Archetype, Catalog, Demand, Edit, Instance, Order, Process, Read, Reconnect, Resource, World,
};
use std::{
    env,
    error::Error,
    fs::OpenOptions,
    io::{self, Write},
    path::Path,
};

struct Fabrica {
    catalogo: Catalog,
    inicial: World,
    relevo: Edit,
    reparacion: Order,
}

fn fabrica() -> Result<Fabrica, motor_gestion::Error> {
    let base = World::new(
        1,
        vec![
            Resource::stock("piezas", 0, 2).unit("pieza"),
            Resource::supply("central", 1).unit("J"),
        ],
    )?;
    let viejo = Archetype::new("silo").resource(Resource::stock("stock", 7, 7).unit("kg"));
    let nuevo = Archetype::new("deposito").resource(Resource::stock("stock", 0, 6).unit("kg"));
    let taller = Archetype::new("taller")
        .port("entrada", "kg")
        .port("salida", "pieza")
        .port("energia", "J")
        .process(
            Process::new("fabricar", 2)
                .when_rust([Read::stock("salida")], |_, [piezas]| Ok(piezas < 2))
                .needs(Demand::batch("entrada", (3, "kg")))
                .needs(Demand::flow("energia", (1, "J")))
                .produces("salida", (1, "pieza")),
        );
    let inicial = base.change(
        [
            Instance::new("viejo", &viejo),
            Instance::new("taller", &taller)
                .connect("entrada", "viejo.stock")
                .connect("salida", "piezas")
                .connect("energia", "central"),
        ],
        &[],
    )?;
    let relevo = Edit::new()
        .insert(Instance::new("nuevo", &nuevo))
        .transfer("viejo.stock", "nuevo.stock")
        .reconnect(Reconnect::new("taller", "entrada", "nuevo.stock"))
        .remove("viejo");
    let catalogo = Catalog::new("fabrica-v1", &base, [viejo, nuevo, taller])?;
    let reparacion = Order::supply(3, "central", (1, "J"));
    Ok(Fabrica {
        catalogo,
        inicial,
        relevo,
        reparacion,
    })
}

fn corte(inicial: &World) -> Result<World, motor_gestion::Error> {
    Ok(inicial
        .advance(2, &[Order::supply(1, "central", (0, "J"))])?
        .world)
}

fn guardar(ruta: &Path) -> Result<(), Box<dyn Error>> {
    let Fabrica {
        catalogo,
        inicial,
        relevo,
        reparacion,
    } = fabrica()?;
    let pausa = corte(&inicial)?;
    assert_eq!(pausa.state().stock("viejo.stock"), Some(4));
    let lote = pausa.state().process("taller.fabricar").unwrap();
    assert_eq!((lote.steps, lote.waiting), (1, 1));
    let mut registro = catalogo.record(&pausa)?;
    println!("Segundo 2. Corte de energía con medio lote terminado y 4 kg en el silo.");
    registro.edit(relevo)?;
    registro.advance(4, &[reparacion])?;
    let bytes = registro.finish();
    let mut archivo = OpenOptions::new().write(true).create_new(true).open(ruta)?;
    archivo.write_all(&bytes)?;
    archivo.sync_all()?;
    println!("Guardados {} bytes en {}.", bytes.len(), ruta.display());
    Ok(())
}

fn reproducir(ruta: &Path) -> Result<(), Box<dyn Error>> {
    let Fabrica {
        catalogo,
        inicial,
        relevo,
        reparacion,
    } = fabrica()?;
    let resultado = catalogo.replay(&std::fs::read(ruta)?, 2)?;
    // The uninterrupted run is only an independent check of the replay.
    let cambio = corte(&inicial)?.edit(relevo)?;
    let referencia = cambio.world.advance(4, &[reparacion])?;
    assert_eq!(resultado.events, referencia.events);
    assert_eq!(resultado.transfers, [(2, cambio.transfers[0].clone())]);
    assert_eq!(resultado.transfers[0].1.amount, 4);
    assert_eq!(resultado.world.state(), referencia.world.state());
    let estado = resultado.world.state();
    assert_eq!(estado.stock("nuevo.stock"), Some(4));
    assert_eq!(estado.stock("piezas"), Some(1));
    assert_eq!(estado.balance("central").unwrap().consumed, 2);
    println!(
        "Segundo 4. Trasladados 4 kg y terminada una pieza con 2 J. Coinciden la traza, el traslado y el estado."
    );
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args_os().skip(1);
    let (Some(modo), Some(ruta), None) = (args.next(), args.next(), args.next()) else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "uso: partida <guardar|reproducir> <ruta>",
        )
        .into());
    };
    match modo.to_str() {
        Some("guardar") => guardar(Path::new(&ruta)),
        Some("reproducir") => reproducir(Path::new(&ruta)),
        _ => Err(io::Error::new(io::ErrorKind::InvalidInput, "modo desconocido").into()),
    }
}
