//! Run each economy, then repeat its last eight seconds from a saved interruption.
mod economias;

use economias::Economy;
use motor_gestion::Error;

fn main() -> Result<(), Error> {
    for economy in [Economy::Industry, Economy::Agriculture] {
        let (world, catalog) = economy.build(1)?;
        let orders = economy.orders();
        let reference = world.advance(12, &orders)?;
        let pause = world.advance(4, &orders[..1])?;
        let restored = catalog.load(&catalog.save(&pause.world)?)?;
        let mut journal = catalog.record(&restored)?;
        journal.advance(12, &orders[1..])?;
        let result = catalog.replay(&journal.finish(), 8)?;
        assert_eq!(result.world.state(), reference.world.state());
        assert!(
            pause
                .events
                .iter()
                .chain(&result.events)
                .eq(&reference.events)
        );

        let state = result.world.state();
        let water = state.balance("agua").unwrap();
        match economy {
            Economy::Industry => println!(
                "Industria | {} kg extraídos | {} placas fabricadas | {} piezas | {} J | {} L",
                state.balance("mina0.mineral").unwrap().produced,
                state.balance("horno0.placas").unwrap().produced,
                state.stock("taller0.piezas").unwrap(),
                state.balance("central").unwrap().consumed,
                water.consumed
            ),
            Economy::Agriculture => println!(
                "Huerta    | {} kg cosechados | {} cajas vendidas | {} monedas | {} L útiles | {} L de pérdida",
                state.balance("huerto0.fruta").unwrap().produced,
                state.balance("envase0.cajas").unwrap().consumed,
                state.stock("puesto0.ingresos").unwrap(),
                water.consumed - water.lost,
                water.lost
            ),
        }
        println!(
            "  Pausa en el segundo 4. Coinciden los {} eventos y el estado del segundo 12.",
            reference.events.len()
        );
    }
    Ok(())
}
