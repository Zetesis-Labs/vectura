# Sustituir un almacén sin detener el taller

El [ejemplo ejecutable](../examples/relevo.rs) parte de un almacén de 7 kg. El taller consume 3 kg al iniciar un lote de dos pasos. Después del primero quedan 4 kg y el taller lleva medio ciclo. En ese instante podemos cambiar de almacén.

```sh
./mundo --relevo
```

| Segundo | Operación | Almacén viejo | Almacén nuevo | Piezas |
|---:|---|---:|---:|---:|
| 0 | Inicio | 7 kg | — | 0 |
| 1 | Comienza el lote | 4 kg | — | 0 |
| 1 | Se rechaza un almacén de 3 kg | 4 kg | — | 0 |
| 1 | Se acepta uno de 6 kg | — | 4 kg | 0 |
| 2 | Termina el lote | — | 4 kg | 1 |

## Una edición, una instantánea

Con los [arquetipos](entidades.md) ya definidos, el siguiente fragmento sustituye el almacén, traslada el saldo y cambia la entrada del taller.

```rust
use motor_gestion::{Edit, Instance, Reconnect};

let relevo = Edit::new()
    .insert(Instance::new("nuevo", &nuevo))
    .transfer("viejo.stock", "nuevo.stock")
    .reconnect(Reconnect::new("taller", "entrada", "nuevo.stock"))
    .remove("viejo");

let resultado = en_curso.edit(relevo)?;
assert_eq!(resultado.at, 1);
assert_eq!(resultado.transfers[0].amount, 4);
let terminado = resultado.world.advance(2, &[])?.world;
assert_eq!(terminado.state().stock("nuevo.stock"), Some(4));
```

El orden de las llamadas al construir la petición es libre. El motor valida las conexiones del conjunto resultante y devuelve un mundo nuevo en el mismo segundo. Si devuelve un error, puedes volver a intentarlo con la instantánea original. Para altas y bajas sencillas sigue disponible `World::change`.

- **Traslados.** Cada almacén con saldo de una instancia retirada necesita un destino único. Puede ser un almacén global, de otra instancia o de una recién creada. Deben coincidir las etiquetas de unidad. Si el juego distingue trigo y hierro, usa etiquetas distintas como `kg_trigo` y `kg_hierro`. El motor carece de información para distinguirlos si ambos llevan solo `kg`.
- **Capacidad.** El destino debe admitir su saldo previo o inicial más todos los traslados recibidos. Una suma que desborde el entero también rechaza el bloque. Los suministros por segundo carecen de inventario transferible.
- **Registro.** `transfers` contiene origen, destino, unidad y cantidad en orden de origen. El traslado es instantáneo, sin transporte ni consumo energético. Se contabiliza aparte de la producción y el consumo. Guarda el informe si necesitas ese historial. Los balances de almacenes retirados siguen en la instantánea anterior.
- **Retiradas.** Una instancia con un ciclo sin terminar debe esperar. Ningún puerto puede quedar huérfano, aunque una receta todavía no lo use. Las identidades retiradas quedan reservadas en esa rama de la partida.

## Reconectar una máquina o cambiar su ruta

Una reconexión modifica un puerto existente de una instancia que permanece activa. Las instancias nuevas declaran sus conexiones con `Instance::connect`. Dos reconexiones del mismo puerto en una edición se rechazan.

```rust
let cambio = Reconnect::new("parcela", "riego", "agua")
    .via(["troncal", "ramal"])
    .via(["reserva"]);
let resultado = mundo.edit(Edit::new().reconnect(cambio))?;
```

La primera ruta utiliza dos tramos. La segunda es la alternativa. La lista sustituye las rutas previas de esa copia, incluidas las heredadas del arquetipo. Omitir `via` despeja las rutas y exige que la conexión directa sea válida. Los nodos y tramos se definen al crear el mundo. Se conservan cortes, pérdidas acumuladas y presiones medidas.

El taller mantiene su progreso y su turno. Una entrada por lote ya cobrada se vuelve a exigir al iniciar el ciclo siguiente. Las entradas continuas, lecturas y salidas usan los puertos vigentes en el paso de evaluación. Un consumidor proporcional pierde su fracción de redondeo al cambiar de fuente.

## Coste de editar un mundo poblado

`World::edit` puede reutilizar procesos de instancias intactas si el plan anterior tiene procesos, carece de nodos y dependencias de suministro y solo utiliza reglas Rust o ninguna regla. El motor actualiza las posiciones de entradas, salidas y lecturas, valida los recursos y comprueba la política de reparto conjunta. Sigue recorriendo el mundo, de modo que conviene agrupar los cambios. `reused_processes` indica cuántos procesos se aprovecharon. Los pasos ordinarios conservan el mismo bucle.

En los demás casos se prepara el plan completo. Puedes forzar esta vía con `World::edit_full` para contrastar resultados. Las [pruebas de biblioteca](../tests/edits.rs) cubren, entre otros casos, las lecturas Rust al cambiar los índices, las reglas de reparto incompatibles y los cortes en una red hidráulica.

```sh
./mundo --medir-ediciones
```

El [ensayo](../examples/measure_edits.rs) usa dos centrales y talleres con una regla Rust y reserva local. Tras diez pasos, añade un taller al principio del orden de identificadores, cambia uno de central o retira una instancia temporal ya vacía. Cada caso parte de la misma instantánea. Antes de medir comprueba igualdad de instancias, estado, traza del paso siguiente y número de revisiones.

| Instancias | Operación | Reutilización, mediana / p95 (ms) | Completa, mediana / p95 (ms) |
|---:|---|---:|---:|
| 1 000 | Alta | 0,486 / 0,513 | 1,176 / 1,219 |
| 1 000 | Reconexión | 0,477 / 0,514 | 1,142 / 1,175 |
| 1 000 | Retirada | 0,467 / 0,482 | 1,138 / 1,209 |
| 10 000 | Alta | 8,011 / 9,862 | 17,256 / 20,347 |
| 10 000 | Reconexión | 7,567 / 8,275 | 15,732 / 17,716 |
| 10 000 | Retirada | 10,157 / 12,060 | 20,696 / 24,029 |

[Medición local](v07-ediciones.csv) en Linux ARM64 con Rust 1.98.1 y optimización `-O`. Se descarta el calentamiento y se alterna el orden de los métodos en 21 pares de muestras. El cronómetro excluye la copia de la petición, la destrucción del resultado y el paso siguiente. Estas cifras miden una edición aislada. El coste de cambios simultáneos, traslados masivos y redes físicas requiere ensayos propios.
