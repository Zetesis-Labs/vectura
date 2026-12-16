# Guardar, reanudar y reproducir un mundo

Usa `Catalog::save` y `Catalog::load` para continuar una partida desde el último paso confirmado. Si quieres revisar lo sucedido a partir de ese momento, usa `Catalog::record` y `Catalog::replay`. Ambos flujos trabajan con bytes. El juego decide dónde guardarlos y cuándo reemplazar una partida anterior.

## Probar la recuperación entre dos procesos

Con Docker activo, ejecuta `./mundo --partida`. La [demo](../examples/partida.rs) usa un fichero temporal de 718 bytes dentro del contenedor. Al terminar el contenedor se elimina el fichero.

| Segundo | Qué sucede |
|---:|---|
| 0 | El taller inicia un lote con 3 de los 7 kg y consume 1 J. |
| 1 | La central deja de suministrar energía. El taller espera. |
| 2 | Se toma la instantánea. El registro empieza con una edición que traslada 4 kg, cambia la entrada del taller y retira el silo. La central sigue parada. |
| 3 | Una orden restablece la central y el taller consume otro julio. |
| 4 | Hay una pieza y 4 kg en el nuevo depósito. La reproducción coincide con la ejecución directa. |

Para conservar la partida en el directorio actual puedes lanzar el ejemplo con dos contenedores independientes. Los comandos compilan la biblioteca y el ejemplo sin red. Necesitan la imagen de Rust indicada, que también usa `./mundo`. El primer comando de la demo se niega a sobrescribir un fichero existente.

```sh
ejecutar_partida() {
  docker run --rm --network none -v "$PWD:/work" -w /work rust:1.98.1-bookworm sh -ec '
    rustc --edition 2024 -O -F unsafe_code --crate-type rlib --crate-name motor_gestion src/lib.rs --out-dir /tmp
    rustc --edition 2024 -O -F unsafe_code --extern motor_gestion=/tmp/libmotor_gestion.rlib examples/partida.rs -o /tmp/partida
    exec /tmp/partida "$1" /work/fabrica.mg
  ' sh "$1"
}
ejecutar_partida guardar
ejecutar_partida reproducir
```

## Crear una instantánea

El catálogo recibe una versión de reglas elegida por el juego, el mundo inicial sin población y las definiciones de todos los arquetipos que pueden aparecer. Cada arquetipo tiene un nombre único en el catálogo. Usa las mismas definiciones o sus clones para construir las instancias de esa partida. Los nombres de instancia sí pueden variar.

```rust
use motor_gestion::{Archetype, Catalog, Instance, Resource, World};

let base = World::new(1, vec![])?;
let silo = Archetype::new("silo").resource(Resource::stock("grano", 7, 10));
let silo_vacio = Archetype::new("reserva").resource(Resource::stock("grano", 0, 10));
let catalogo = Catalog::new("granja-v1", &base, [silo.clone(), silo_vacio.clone()])?;
let mundo = base.change([Instance::new("norte", &silo)], &[])?;

let bytes = catalogo.save(&mundo)?;
let recuperado = catalogo.load(&bytes)?;
assert_eq!(recuperado.state().stock("norte.grano"), Some(7));
```

La carga prepara el plan con el catálogo del ejecutable. Recupera los identificadores activos y retirados, conexiones, rutas, reloj, saldos, tasas vigentes, presión medida y balances. También recupera el progreso de los lotes, la espera, la carencia, las fracciones de reparto, los cortes y las fracciones de pérdida en los tramos. La caché de suministros se reconstruye. El número de revisiones internas puede cambiar al dividir una ejecución.

Se guardan los efectos de las órdenes ya aplicadas. El juego aporta las órdenes futuras al llamar de nuevo a `advance`. El extremo derecho de cada intervalo pertenece a la llamada siguiente. La instantánea por sí sola carece del historial anterior de eventos y traslados.

## Grabar una secuencia y comprobarla

```rust
use motor_gestion::Edit;

let mut registro = catalogo.record(&recuperado)?;
registro.advance(2, &[])?;
registro.edit(Edit::new()
    .transfer("norte.grano", "reserva.grano")
    .insert(Instance::new("reserva", &silo_vacio))
    .remove("norte"))?;
let partida = registro.finish();
let resultado = catalogo.replay(&partida, 2)?;
assert_eq!(resultado.transfers[0].1.amount, 7);
```

El registro incluye la instantánea inicial. Las llamadas aceptadas a `advance` y `edit` se registran en orden, incluidas varias ediciones en el mismo segundo. Si falla una llamada, el registro y su mundo siguen en el último límite de llamada confirmado. Las operaciones que hagas en otra copia del mundo quedan fuera del registro.

`replay` devuelve el mundo final, los eventos calculados y los traslados con su segundo de aplicación. Su segundo argumento limita los pasos que se pueden volver a simular en total, con independencia de la duración del paso y de la edad de la instantánea inicial. Una reproducción larga puede acumular muchas trazas. Para empezar otro registro más corto usa `catalogo.record(&resultado.world)`. Para guardar solo el final usa `catalogo.save(&resultado.world)`. `load` rechaza un registro con operaciones pendientes de reproducir.

## Compatibilidad

El formato binario v1 identifica la versión del formato, la versión de reglas y una huella de las declaraciones del mapa y del catálogo completo. Usa enteros de ancho fijo en orden de bytes de menor a mayor peso y texto UTF-8. Conserva el orden de declaración de recursos, nodos, tramos, puertos y recetas. El catálogo ordena los arquetipos por nombre. Cambiar una declaración o añadir un arquetipo puede invalidar una partida aunque todavía no se use.

**Cambia la versión de reglas si modificas una función Rust.** El fichero guarda los datos y las referencias necesarias para reconstruir las reglas. Las funciones nativas se toman del programa que carga la partida. El motor desconoce si ha cambiado el cuerpo de una función. Usa funciones puras y deterministas.

Una suma de comprobación FNV-1a de 64 bits detecta daños accidentales. Utiliza ficheros de confianza. El formato carece de autenticación, migración automática y garantías de escritura ante apagones. El juego debe gestionar el reemplazo seguro de ficheros. Las [pruebas](../tests/save.rs) cubren partidas truncadas o alteradas, incompatibilidades y continuidad del reparto y del transporte.

## Tamaño y tiempos de guardado y carga en memoria

Ejecuta `./mundo --medir-partidas`. El [ensayo](../examples/measure_save.rs) prepara talleres con almacén local, regla Rust y suministro compartido, más una instancia auxiliar. Toma la instantánea tras diez pasos y comprueba el estado recuperado y la traza del paso siguiente.

| Instancias | Bytes | Guardar, mediana / p95 (ms) | Cargar, mediana / p95 (ms) |
|---:|---:|---:|---:|
| 1 000 | 197 090 | 0,237 / 0,262 | 1,516 / 1,620 |
| 10 000 | 1 970 090 | 2,421 / 3,202 | 21,570 / 23,698 |

[Resultados locales](v08-partidas.csv) en Linux ARM64 con Rust 1.98.1 y optimización `-O`. Se alternó el orden de guardado y carga en 21 pares tras un calentamiento. La carga incluye reconstruir y validar el plan. Quedan fuera del cronómetro el disco, la compilación, la creación del catálogo, el paso de comparación y la liberación del resultado. Las cifras corresponden a instantáneas sin registro ni redes físicas.
