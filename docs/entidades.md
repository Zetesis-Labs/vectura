# Construir una fábrica durante la partida

El [ejemplo completo](../examples/fabrica.rs) define dos arquetipos en Rust. Un horno funde mineral y deja placas en un almacén propio. Un torno retira las placas del horno que le asignemos y deposita piezas en un almacén compartido. Los dos hornos compiten por una central de 1 J/s.

Con Docker activo, ejecuta desde la raíz del proyecto lo siguiente.

```sh
./mundo
./mundo --medir
```

El script usa la imagen oficial de Rust 1.98.1 y compila con `rustc` sin acceso a la red dentro del contenedor. La primera descarga de la imagen requiere conexión. Solo se necesita la biblioteca estándar. Al editar los arquetipos o sus funciones, vuelve a compilar el ejemplo. Crear otra copia durante la partida utiliza el código ya compilado.

## 1. Definir un arquetipo

```rust
use motor_gestion::{Archetype, Demand, Instance, Process, Read, Resource, World};

let horno = Archetype::new("horno")
    .port("energia", "J")
    .resource(Resource::stock("mineral", 2, 2).unit("kg"))
    .resource(Resource::stock("placas", 0, 2).unit("placa"))
    .process(Process::new("fundir", 1)
        .repeat()
        .when_rust([Read::stock("mineral")], |_, [kg]| Ok(kg > 0))
        .needs(Demand::batch("mineral", (1, "kg")))
        .needs(Demand::flow("energia", (1, "J")))
        .produces("placas", (1, "placa")));
```

Cada copia comienza con los 2 kg declarados, su almacén vacío de placas y progreso independiente. La creación no cobra materiales de construcción. El juego debe decidir qué existencias iniciales concede.

Los nombres de instancias, arquetipos, recursos, puertos y procesos del mundo dinámico deben tener contenido y carecer de puntos. El punto separa la identidad del nombre local. Dentro de la receta, `mineral` pertenece al horno y `energia` necesita una conexión explícita. Los procesos y las reglas solo pueden usar los recursos locales y los puertos declarados.

## 2. Conectar y avanzar

```rust
let mundo = World::new(1, vec![Resource::supply("central", 1).unit("J")])?;
let crear = |id| Instance::new(id, &horno).connect("energia", "central");
let norte = mundo.change([crear("norte")], &[])?;
let pausa = norte.advance(1, &[])?.world;
let ambos = pausa.change([crear("sur")], &[])?;
assert_eq!(ambos.state().stock("norte.mineral"), Some(1));
assert_eq!(ambos.state().stock("sur.mineral"), Some(2));
```

El primer argumento de `advance` es el segundo final exclusivo. Las órdenes de suministro, presión y corte se aplican al comienzo de cada paso. `run` permite desactivar la traza o elegir el número de hilos de evaluación. Ambos devuelven un informe con el mundo sucesor, los eventos del intervalo y el número de revisiones. El mundo anterior sigue disponible para abrir otra rama de simulación.

Usa `.connect("entrada", "norte.placas")` para conectar un torno al almacén de otro edificio. Las altas de un mismo bloque pueden referirse unas a otras en cualquier orden. Se comprueban unidades, referencias, nombres y condiciones de servicio al crear el mundo o aplicar el bloque.

Para redes espaciales, `World::network` recibe el paso, los recursos de infraestructura, los nodos y los tramos. Una instancia puede elegir un nodo con `.at("parcela")` y añadir recorridos por orden de preferencia con `.via("agua", ["troncal", "ramal"])`. El puerto se conecta además al recurso de origen con `connect`. Los tramos pertenecen a la infraestructura inicial. Dos entidades se pueden conectar directamente a un recurso sin ubicación o a un almacén del mismo nodo. La infraestructura permanece fija durante la partida. Puedes [cambiar el recorrido de un puerto](ediciones.md) entre pasos.

## 3. Escribir reglas nativas

`when_rust` recibe lecturas y una función que devuelve `Result<bool, &'static str>`. La función lee el instante y un array de valores en el orden declarado. En una salida, `produces_rust` añade la cantidad base. El torno entrega una pieza extra si al iniciar el paso había dos placas disponibles.

```rust
.produces_rust("salida", (2, "pieza"), [Read::stock("entrada")],
    |_, base, [placas]| base.checked_add(u64::from(placas > 1)).ok_or("desbordamiento"))
```

El compilador comprueba la firma y el número de lecturas. El motor comprueba al preparar el plan que `Read::stock` apunta a un almacén y `Read::pressure` a una presión medida en origen. Resuelve los identificadores a posiciones por copia. Todas las copias comparten la función. Cada paso lee la misma instantánea anterior al reparto.

Estas funciones son código Rust de confianza. Para preservar el determinismo deben ser puras, usar aritmética comprobada y devolver errores explícitos. El motor no puede impedir accesos al reloj, efectos externos o un `panic!` dentro de una función escrita por el juego. Tampoco analiza las unidades dentro de esa función. Las [pruebas de reglas](../tests/rust_rules.rs) y las [de entidades](../tests/world.rs) comparan los resultados con expresiones equivalentes del evaluador.

## 4. Retirar sin perder recursos

`mundo.change(altas, bajas)` devuelve otro mundo en el mismo segundo. Rechaza el bloque completo si una retirada descarta existencias, interrumpe un ciclo o deja una instancia sin una conexión declarada. Una identidad retirada queda reservada en esa historia. Los identificadores retirados ocupan memoria mientras exista el mundo.

En el ejemplo, la primera retirada de norte falla porque quedan dos placas. Al agotarlas, el torno t1 aún está conectado al horno y sigue impidiendo su retirada individual. Se pueden retirar juntos con `mundo.change([], &["norte", "t1"])`. Los balances locales de una entidad retirada se consultan en la instantánea anterior. Los recursos compartidos conservan sus balances.

| Segundo | Entidades activas | Placas norte | Placas sur | Piezas acumuladas | Energía consumida |
|---:|---:|---:|---:|---:|---:|
| 0 | 1 | 0 | 0 | 0 | 0 J |
| 1 | 1 | 1 | 0 | 0 | 1 J |
| 2 | 2 | 2 | 0 | 0 | 2 J |
| 3 | 4 | 1 | 1 | 3 | 3 J |
| 4 | 4 | 0 | 1 | 7 | 4 J |
| 5 | 4 | 0 | 0 | 9 | 4 J |
| 5 tras retirar las líneas | 0 | — | — | 9 | 4 J |

Para retirar un edificio con existencias, indica el destino de cada saldo y las reconexiones necesarias en [una sola edición](ediciones.md).

## 5. Coste de los cambios de población en la v0.6

El [ensayo](../examples/measure_world.rs) usa un trabajador, 20 pasos sin traza y 21 muestras tras un calentamiento en Linux ARM64. Cada taller tiene una reserva local, una regla Rust y una demanda eléctrica compartida. Los tiempos están en milisegundos, como mediana y percentil 95 de las muestras. La columna de paso divide la duración de cada ejecución por 20. La creación de los descriptores de instancia y la compilación quedan fuera del cronómetro.

| Talleres | Alta de todo el lote | Paso medio | Añadir uno al mundo poblado |
|---:|---:|---:|---:|
| 1 000 | 1,191 / 1,250 | 0,041 / 0,042 | 1,121 / 1,169 |
| 10 000 | 13,436 / 14,300 | 0,527 / 0,543 | 16,990 / 18,733 |

En la [medición de la v0.6](v06-entidades.csv), añadir un solo taller a 10 000 costaba más que crear el lote inicial. Cada cambio reconstruía y validaba el plan completo y trasladaba saldos, presiones, progreso, turnos y créditos por identidad. La [medición de la v0.7](ediciones.md) compara esa preparación completa con la reutilización de procesos. Las listas ordenadas permiten recorrer los registros anteriores y nuevos una vez para trasladarlos. Conviene agrupar todas las altas y bajas de un instante en una sola llamada. Las cifras no incluyen transporte hidráulico, renderizado ni presupuestos de tiempo real.
