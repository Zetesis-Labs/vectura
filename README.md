# Vectura

**Motor de logística y gestión de recursos en Rust para juegos de simulación.**

¿Qué le pasa a una fábrica si se corta la electricidad a mitad de una fundición? ¿Cuánta agua llega a un huerto si falla la tubería principal? Vectura simula la producción y el reparto de recursos paso a paso. Puedes consultar qué consumió cada proceso, por qué se detuvo y cómo cambió el resultado al tomar otra decisión.

El núcleo usa solo la biblioteca estándar de Rust. El juego define los edificios, las recetas, las reglas y las conexiones. Vectura resuelve las demandas, conserva el progreso y permite guardar y reproducir una partida.

[Descargar la versión 1.0.0](https://github.com/Zetesis-Labs/vectura/releases/tag/v1.0.0) · [Integrar en un juego](docs/contrato-1.0.md) · [Ver las definiciones Rust](examples/economias/mod.rs) · [Consultar el rendimiento](docs/economias.md)

## Probar dos economías

Con Git y Docker activos, ejecuta la demo desde una copia del repositorio.

```sh
git clone https://github.com/Zetesis-Labs/vectura.git
cd vectura
./mundo --economias
```

La primera descarga de la imagen oficial de Rust 1.98.1 necesita conexión. Las demos de `./mundo` se ejecutan sin red.

| Mundo | Incidencia | Resultado tras 12 segundos |
|---|---|---|
| Mina → horno → taller | Apagón durante un lote | 6 piezas con 30 J y 16 L de agua |
| Huerto → envasadora → puesto | Desvío del riego y caída de presión | 6 cajas vendidas por 25 monedas |

La demo interrumpe cada partida en el segundo 4. Al recuperarla, compara el estado final y los 36 eventos con la ejecución seguida. Para medir construcción, tiempo por paso y memoria con 300 y 10 002 instancias, ejecuta `./mundo --medir-economias`.

## Integrar Vectura

La versión 1.0 conserva el nombre de paquete `motor-gestion`. Puedes fijar la etiqueta en el `Cargo.toml` de tu juego.

```toml
[dependencies]
motor-gestion = { git = "https://github.com/Zetesis-Labs/vectura.git", tag = "v1.0.0" }
```

En Rust se importa como `motor_gestion`. La [guía de entidades](docs/entidades.md) explica cómo construir una fábrica. Para usar la biblioteca desde una ruta local, consulta el [contrato de integración](docs/contrato-1.0.md).

## Guardar y reproducir una partida

Con Docker activo, ejecuta desde esta carpeta la [demo de partida](examples/partida.rs).

```sh
./mundo --partida
./mundo --medir-partidas
```

El primer comando lanza dos procesos en un contenedor temporal. El primero guarda una fábrica a mitad de un lote durante un corte de energía y registra el traslado de los 4 kg restantes y la reparación. El segundo lee el fichero, reproduce los cambios y compara el resultado con una ejecución directa. Al terminar hay una pieza y se han consumido 2 J. El segundo comando mide el guardado y la carga en memoria.

La [guía de partidas](docs/partidas.md) explica cómo conservar el fichero, versionar las reglas de Rust y elegir entre reanudar y reproducir. El núcleo sigue sin dependencias externas.

## Cambiar una fábrica en marcha

Con Docker activo, ejecuta el [relevo de un almacén](examples/relevo.rs) desde esta carpeta.

```sh
./mundo --relevo
```

El taller inicia un lote con 3 de los 7 kg disponibles. Mientras trabaja, intenta sustituir el almacén por otro de 3 kg. La operación se rechaza porque quedan 4 kg. Al repetirla con capacidad para 6 kg, el motor traslada los 4 kg, reconecta el taller y retira el almacén viejo en el mismo segundo. El taller termina una pieza y siguen quedando 4 kg.

La [guía de ediciones](docs/ediciones.md) explica cómo combinar cambios con `World::edit`, consultar el registro de traslados y medir el coste de reconectar un taller entre 10 000 con `./mundo --medir-ediciones`.

## Entidades dinámicas en Rust

Define arquetipos, conexiones y reglas en Rust. Crea y retira instancias entre pasos sin reiniciar la simulación. La [fábrica de ejemplo](examples/fabrica.rs) funciona con la biblioteca estándar. Desde esta carpeta, con Docker activo, ejecuta la demo y la medición por separado.

```sh
./mundo
./mundo --medir
```

Dos hornos y dos tornos producen nueve piezas con cuatro julios. El motor impide desmontar un horno con placas almacenadas y protege las conexiones del torno que las necesita. La [guía de entidades](docs/entidades.md) explica cómo definir otra fábrica y cómo se midió la creación de 10 000 instancias en la v0.6.

## Compatibilidad con escenarios estáticos

La [CLI](cli/src/definition.rs) conserva el flujo Pkl y JSON de las versiones anteriores. Es independiente del ejemplo dinámico en Rust.

## Una red, dos modelos

Con Docker activo, compara estas dos variantes de la misma instalación.

```sh
./sim ejecutar escenarios/riego-simple.json --resumen
./sim ejecutar escenarios/riego-presion.json
```

En cuatro segundos se entregan **56 L** en el modelo simple y **40 L** al calcular la presión de entrega. La [variante hidráulica](escenarios/riego-presion.pkl) cambia solo el modelo del agua y el nombre del escenario. La electricidad conserva el comportamiento simple. La [guía de presión](docs/presion.md) explica el reparto paso a paso, la configuración y el coste medido.

## Redes espaciales y rutas alternativas

Con Docker activo, ejecuta estos escenarios desde esta carpeta.

```sh
./sim ejecutar escenarios/riego-cortes.json --resumen
./sim ejecutar escenarios/riego-reserva.json
```

En el primer caso dos parcelas compiten por una tubería y dependen de la generación eléctrica. Salen 30 L del depósito, llegan 24 L y se pierden 6 L. En el segundo, una parcela mantiene el riego por un ramal de reserva. Cada entrada puede elegir una ruta fija o declarar alternativas en orden. La [guía de redes](docs/redes.md) explica los campos, el cálculo y las mediciones de 10 000 parcelas.

## Reglas que cambian durante la simulación

```sh
./sim validar escenarios/invernadero.json
./sim ejecutar escenarios/invernadero-mejorado.json --resumen
./sim ejecutar escenarios/mercado-precios.json --resumen
```

Las expresiones `cuando` y `formula` permiten parar un proceso y calcular la cantidad de cada salida. El invernadero produce 10 kg con una caída de presión y 13 kg si se activa la mejora. El mercado cobra el doble por el último lote cuando escasea la fruta.

La [guía de reglas](docs/reglas.md) incluye la sintaxis, el orden de evaluación, la postbuild opcional con `rustc` y mediciones de 10 000 procesos. Los JSON incluidos funcionan directamente con Docker.

## Un mercado con dos variantes

Con Docker activo, ejecuta desde esta carpeta los dos escenarios incluidos. Solo necesitas Pkl si vas a editar las fuentes. La primera llamada a `./sim` descarga la imagen oficial de Rust y las dependencias de Cargo si faltan. Docker reutiliza el binario mientras no cambien sus fuentes o dependencias. Los escenarios quedan fuera de la imagen y la simulación se ejecuta sin red.

```sh
./sim validar escenarios/mercado.json
./sim ejecutar escenarios/mercado.json --resumen
./sim ejecutar escenarios/mercado-escaso.json --resumen
```

El [mercado](escenarios/mercado.pkl) empieza con 12 cajas de fruta. Cada segundo tres transportistas pueden traer una caja cada uno y el puesto vende un lote de cinco cajas por cinco monedas. La [variante](escenarios/mercado-escaso.pkl) reduce la capacidad de transporte a un porte por segundo a partir del segundo 1.

| Después de 3 segundos | Cajas recibidas | Cajas vendidas | Existencias finales | Monedas |
|---|---:|---:|---:|---:|
| Mercado | 9 | 15 | 6 | 15 |
| Mercado con transporte limitado | 5 | 15 | 2 | 15 |

Para crear tu propio escenario consulta la [guía de definiciones](docs/definiciones.md) y los [tipos Pkl](escenarios/tipos.pkl). Las pruebas comparan la traza completa del [horno](escenarios/horno.pkl) y su [variante con corte](escenarios/horno-corte.pkl) con las dos simulaciones originales en Rust.

## Ejemplos integrados en Rust

```sh
./sim horno --resumen
./sim horno --corte 4 --resumen
```

El horno necesita 2 L/s y 180 J/s, con al menos 3 bar de presión. El depósito empieza con 100 L. La primera ejecución dura 10 s y consume 20 L. En la segunda, la red se corta al principio del segundo 4. La válvula se cierra, el horno conserva cuatro pasos de progreso y quedan 92 L.

Quita `--resumen` para ver qué ocurrió en cada paso. Por ejemplo, si tienes jq, esta consulta devuelve la primera causa de parada.

```sh
./sim horno --corte 4 | jq 'first(.eventos[] | select(.codigo != null))'
```

| Comando | Resultado que conviene comprobar |
|---|---|
| `./sim horno --presion 2` | 100 L restantes y bloqueo por presión baja |
| `./sim dos-consumidores` | El segundo recibe los 2 L que el primero no puede usar por falta de electricidad |
| `./sim panaderias` | La más antigua recibe 8 sacos y quedan 2 |
| `./sim plantas` | En un paso de demostración se reparten 4 y 8 L, con carencia en ambos grupos |
| `./sim cadena --resumen` | La fundición convierte 6 kg de mineral en tres placas. El taller termina tres piezas en 7 s |
| `./sim cadena --hasta 2` | La primera placa aparece al cerrar el segundo paso. El taller aún no la ha consumido |

La CLI emite un documento JSON por ejecución. Los saldos corresponden a existencias y los balances acumulan cantidades efectivas desde el inicio. La traza incluye consumos, productos y un código de bloqueo estable. Las opciones de tiempo se expresan en segundos enteros. El límite de 100.000 s es propio de la demostración. La biblioteca admite otros horizontes. Para experimentos repetidos conviene reutilizar un contenedor o el plan de la biblioteca.

## Utilizar la biblioteca

El [ejemplo ejecutable de la documentación](src/lib.rs) muestra cómo preparar un plan, iniciar una partida y bifurcarla. Los [escenarios de consola](cli/src/lib.rs) y las [pruebas públicas](tests/simulation.rs) sirven como ejemplos de declaraciones.

1. `Plan::prepare` comprueba referencias, capacidades, escalas, relaciones de suministro, condiciones de presión y políticas de reparto. Ordena los identificadores y prepara el orden de cálculo.
2. `Plan::start` crea el estado inicial. `Plan::advance` recibe un estado prestado, un instante final absoluto y órdenes. Devuelve un nuevo estado, los eventos y el recuento de revisiones de modelos.
3. `Plan::run` añade opciones de observación y ejecución. El modo de referencia usa `refresh_all: true` y `workers: 1`. Con `trace: false` se conservan los balances y el progreso sin retener todos los eventos.
4. Si el cálculo de un paso falla, `Error::last` contiene el último estado confirmado. Los errores de preparación o de órdenes se devuelven antes de iniciar la ejecución. Una escasez ordinaria se registra como bloqueo.

### Contratos del mundo

- **Tiempo.** La duración de un proceso y el periodo de un suministro se expresan en pasos. Las órdenes y el final son segundos alineados con el paso. Se aplican las órdenes de `[inicio, final)`. Para una reanudación, entrega en la siguiente llamada las órdenes del extremo derecho. Se rechazan dos cambios de la misma propiedad en el mismo instante.
- **Unidades.** Las cantidades son enteros sin signo. El recurso fija la unidad mínima con `.unit("mL")`. En entradas, salidas y órdenes se usa, por ejemplo, `(2000, "mL")`. Sin etiqueta se usa `unit`. El motor comprueba igualdad de etiquetas, sin conversión automática. Las tasas se expresan en unidades por segundo y las presiones de origen y mínima en bares enteros. Las entregas hidráulicas se informan en milibares.
- **Existencias y suministro.** `stock` conserva cantidades entre pasos. `supply` proporciona una tasa cuya parte sobrante caduca al cierre. `limit` limita la extracción conjunta por segundo. `requires_supply` requiere que todos los suministros indicados estén activos. Para descontar el consumo de una bomba hay que declarar también la demanda correspondiente.
- **Modelos.** `Resource::model` acepta una función Rust de confianza que calcula una tasa a partir del inicio de su ventana y de la tasa nominal. Debe ser pura, determinista y expresar sus fallos con `Err`. El núcleo invalida los dependientes si cambia el servicio. Los ciclos instantáneos se rechazan con su recorrido. Un depósito puede enlazar producción y consumo entre pasos.
- **Presión.** Una medición se puede actualizar. Una garantía declara un mínimo. Si una receta exige presión y falta esta información se rechaza el plan. Con `Resource::hydraulic()` y `Link::resistance_per_cell` se calcula una caída lineal por tramo. El modelo simple se mantiene por defecto.
- **Lotes.** `Demand::batch` se cobra una vez al arrancar cada ciclo. `Demand::flow` se cobra por paso de trabajo. Los procesos ordinarios esperan si no consiguen todos los recursos. Se prioriza la espera acumulada y se desempata por identificador estable. Las salidas se comprueban al terminar el ciclo y están disponibles en el paso siguiente. El espacio liberado tampoco se reutiliza hasta ese paso.
- **Reparto proporcional.** Se admite una entrada de flujo divisible sin salidas. Se cuenta el intervalo aunque haya carencia. La fracción pendiente se conserva entre pasos y reanudaciones, y se reinicia al cambiar la demanda total del grupo. Mezclar esta política con lotes enteros sobre el mismo recurso se rechaza al preparar.
- **Reproducibilidad.** Una partida se puede clonar y reanudar en memoria. Para un mundo dinámico, `Catalog` también permite reconstruir la partida desde una instantánea binaria. Conserva turnos, carencias, saldos y crédito de redondeo. La caché se reconstruye al iniciar cada llamada, así que el número de revisiones puede variar con las pausas. Al reanudar directamente con `Plan` y `State`, los modelos personalizados requieren el plan original o su clon. Al cargar un mundo con `Catalog`, los modelos proceden del juego compilado.

## Verificación y medidas

Desde este directorio, el primer comando descarga las dependencias fijadas y ejecuta todas las pruebas en un contenedor temporal. El segundo mide solo el núcleo. El tercero compara las fuentes Pkl con los JSON incluidos.

```sh
docker run --rm -v "$PWD:/work:ro" -w /work -e CARGO_TARGET_DIR=/tmp/target rust:1.98.1-bookworm cargo test --workspace --locked --release
docker run --rm -v "$PWD:/work:ro" -w /work -e CARGO_TARGET_DIR=/tmp/target rust:1.98.1-bookworm cargo run -p motor-gestion --locked --release --example measure
./exportar --check
```

El [ensayo](examples/measure.rs) compara 10.000 procesos sobre uno o cien depósitos. Cambian el 1 %, 10 % o 100 % de las cien redes eléctricas en cada paso. Cada fila resume 21 ejecuciones de 20 pasos e incluye el coste de preparar las órdenes y confirmar los cambios. La mediana y el percentil 95 se calculan sobre el tiempo medio por paso de cada ejecución. El cronómetro excluye la construcción del plan, serialización, comprobación de igualdad y liberación del informe.

En la [medición de la v0.1 en Linux ARM64](docs/medidas-linux-arm64.csv), las medianas con un hilo sin traza estuvieron entre 0,36 y 0,40 ms por paso. Activar la traza completa elevó las medianas a 1,08–1,96 ms. Cuatro hilos no mejoraron esta carga. Por defecto se usa uno. La evaluación paralela reparte propuestas de lectura entre hilos temporales. El reparto de recursos y la confirmación siguen un orden único.

## Alcance

Las definiciones permiten combinar operaciones existentes. Para incorporar un modelo físico nuevo o una función personalizada de suministro sigue haciendo falta Rust. El juego se encarga de guardar los bytes en disco y de la interfaz gráfica.

## Licencia

Vectura se distribuye bajo la [licencia MIT](LICENSE).
