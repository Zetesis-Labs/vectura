# Redes de recursos · v0.4

Cada entrada remota puede fijar una ruta o enumerar alternativas en orden de preferencia. El motor usa la primera que permite completar la entrega. Solo reserva el transporte cuando el proceso también puede obtener las demás entradas y, si termina el ciclo, entregar sus productos.

## Tres variantes de una red de riego

```text
                               ┌── rama-a ───► Parcela A (2, −1)
Depósito ── troncal ──► Unión ─┤
 (0, 0)    10 L/s       (2, 0) └── rama-b ───► Parcela B (2,  1)
           20 % de pérdida        ╰ reserva ─► Parcela B

Generador ── cable-a ───────────────────────► Bomba A
  6 J/s   └─ cable-b ───────────────────────► Bomba B
```

El [escenario base](../escenarios/riego.pkl) comienza con 100 L. Cada parcela necesita 8 L/s útiles y 3 J/s. La troncal solo puede atender una parcela por segundo. El motor elige a la que lleva más tiempo esperando y usa el identificador para desempatar. Los escenarios duran cuatro segundos.

| Variante | Parcelas atendidas en orden | Saldo | Entregado | Pérdidas | Energía |
|---|---|---:|---:|---:|---:|
| [Riego](../escenarios/riego.pkl) | A, B, A, B | 60 L | 32 L | 8 L | 12 J |
| [Cortes](../escenarios/riego-cortes.pkl) | A, A, ninguna, B | 70 L | 24 L | 6 L | 9 J |
| [Reserva](../escenarios/riego-reserva.pkl) | A, B, A, B | 60 L | 32 L | 8 L | 12 J |

En la variante con cortes se cierra el ramal B durante el segundo 1. Al abrirlo en el segundo 2 se corta la generación. Las bombas permanecen paradas y el depósito conserva 80 L. Al volver la electricidad en el segundo 3 tiene prioridad B. La variante con reserva mantiene cerrado el ramal B desde el principio. Sus dos entregas de agua pasan por la otra conexión.

```sh
./sim validar escenarios/riego.json
./sim ejecutar escenarios/riego.json --resumen
./sim ejecutar escenarios/riego-cortes.json
./sim ejecutar escenarios/riego-reserva.json --resumen
```

## Controlar el recorrido desde Pkl

La entrada de agua de B puede quedar fijada a un solo camino con esta lista.

```pkl
rutas = new Listing<Listing<String>> {
  new Listing<String> { "troncal"; "rama-b" }
}
```

Si la definición incluye un tramo de reserva, basta con añadir una segunda opción. El orden de la lista decide la preferencia, incluso cuando otra opción sea más corta.

```pkl
rutas = new Listing<Listing<String>> {
  new Listing<String> { "troncal"; "rama-b" }
  new Listing<String> { "troncal"; "reserva" }
}
```

Para cambiar la disponibilidad de un tramo se añade una orden a la lista `ordenes`.

```pkl
new OrdenTramo { en_s = 1; tramo = "rama-b"; activo = false }
```

Tras editar las fuentes, ejecuta `./exportar` y revisa las diferencias en los JSON. `./exportar --check` comprueba su correspondencia. El ejecutable obtenido mediante `./postbuild escenarios/riego-reserva.json riego.bin` incorpora la red, sus alternativas y sus órdenes. Se puede ejecutar con `./sim nativo riego.bin --resumen`.

## Contrato de datos

| Ubicación | Campos y significado |
|---|---|
| Raíz, `nodos` | Lista opcional de lugares con `id`, `x` e `y`. Coordenadas enteras con signo de 64 bits |
| Raíz, `tramos` | Lista opcional de conexiones dirigidas con `id`, `desde`, `hasta`, `recurso`, `unidad` y `capacidad_s` positiva a la entrada. `activo` vale por defecto verdadero y `perdida_pb` vale cero |
| Recurso, `nodo` | Origen de ese almacén o suministro. Un recurso sin ubicación está disponible globalmente como en v0.3 |
| Proceso, `nodo` | Destino de sus entradas remotas. Las salidas con ubicación deben ser locales |
| Entrada, `rutas` | Lista ordenada de recorridos. Cada recorrido es una lista de identificadores de tramo. La cantidad solicitada es la que debe llegar al destino |
| Orden | `en_s`, `tramo` y `activo`. El cambio se aplica antes del reparto. Dos cambios para el mismo tramo en el mismo segundo son inválidos |

Cada tramo está asociado a un único recurso de origen. Se puede compartir entre muchos consumidores. Los tramos consecutivos deben coincidir en el nodo de unión y transportar el mismo recurso. El recorrido debe ir desde el origen al proceso, sin visitar un nodo dos veces. Se rechazan recorridos vacíos, duplicados o incompletos y tramos con unidades incompatibles.

Si el proceso y el recurso están en el mismo nodo, se omite `rutas`. Una demanda remota requiere al menos una ruta. Se admiten lotes y flujos completos. El reparto proporcional sigue disponible para demandas locales o globales sin transporte. En esta versión el motor no divide una misma entrega entre rutas ni busca caminos fuera de la lista.

Para representar una bomba que repone una cisterna, se crea un proceso en el nodo de destino con dos entradas, el agua transportada y la energía. Su salida es un almacén local distinto. Otro consumidor puede retirar esa agua a partir del paso siguiente. El consumo energético de la bomba es el que declare el proceso. La red de suministro del campo `requiere` comprueba disponibilidad y sigue siendo independiente de los tramos del mapa.

## Cálculo y redondeo

La distancia de un tramo es `abs(x2 − x1) + abs(y2 − y1)`. Un punto básico representa el 0,01 %. Para la troncal, dos celdas por 1 000 puntos básicos por celda dan un 20 % de pérdida. La pérdida total de un tramo debe quedar por debajo del 100 %. Cada tramo limita la entrada a `capacidad_s × paso_s`.

Se recorre la ruta hacia atrás. Para entregar 6 L al final de dos tramos con rendimientos del 80 % y del 75 %, el segundo necesita recibir 8 L y el primero debe retirar 10 L. Si el segundo solo admite 7 L, se prueba la siguiente ruta. Un intento fallido deja intactos las existencias, el resto de la capacidad y los residuos de redondeo.

Los cálculos usan enteros. Cada tramo conserva la fracción de entrega ya pagada por el redondeo al alza. Con un rendimiento del 80 %, cuatro entregas sucesivas de una unidad requieren envíos de 2, 1, 1 y 1. El crédito pertenece al tramo compartido y persiste durante cierres, pausas y reanudaciones. En Rust se puede consultar el resultado mediante `State::link`, `State::links` y `State::balance`. Hay [ejemplos de reanudación y reparto](../tests/transport.rs).

## Qué observar

- `balances` muestra el consumo bruto en origen. Cuando hay tramos, `entregado` suma las entregas útiles y los consumos locales, y `perdido` refleja la pérdida de transporte. La suma coincide con `consumido`.
- `tramos` conserva la distancia, disponibilidad final y cantidades acumuladas de entrada, salida y pérdida. Un mismo litro puede cruzar varios tramos. Para conocer la retirada del depósito se consulta su balance.
- `eventos` detalla la ruta aceptada y la entrega neta de las entradas transportadas. Un cierre se identifica con `link_closed` y una saturación con `link_capacity`. Cuando fallan todas las alternativas se indica el primer impedimento de la primera ruta.
- El transporte se resuelve en un paso. El modelo simple comprueba la presión declarada del recurso. Desde v0.5 se puede activar el [cálculo lineal de presión de entrega](presion.md). Se mantienen las direcciones explícitas y quedan fuera los retardos y la tensión eléctrica.

## Rendimiento local

El [ensayo](../examples/measure_network.rs) usa 10 000 parcelas, 20 002 tramos, 20 pasos, un hilo y sin traza. Cada parcela necesita agua y energía. Tras un calentamiento se miden 21 ejecuciones en Linux ARM64 con Rust 1.98.1 y se verifican saldos y cantidades desviadas. Se excluyen del cronómetro la preparación del plan y la serialización.

| Pasos con la troncal principal cerrada | Mediana por paso | Percentil 95 |
|---:|---:|---:|
| 0 | 1,327 ms | 1,756 ms |
| 5 | 1,597 ms | 1,853 ms |
| 20 | 1,381 ms | 1,657 ms |

Los [resultados](v04-redes.csv) corresponden a una ejecución local. El coste del desvío incluye probar la ruta cerrada. La variación entre muestras impide atribuir una diferencia precisa al número de cierres.

El [ensayo de control](../examples/measure.rs) mantiene 10 000 procesos sin rutas. Con un hilo y sin traza, las medianas de las seis cargas estuvieron entre 0,387 y 0,405 ms en [v0.3](v03-control-redes.csv) y entre 0,309 y 0,384 ms en [v0.4](v04-control-redes.csv). En v0.4 el motor selecciona una ejecución especializada según la presencia de tramos y la traza solicitada. Guarda los datos de las rutas solo para las entradas que los necesitan y mantiene los diagnósticos de bloqueo fuera del vector que se ordena para repartir recursos.

```sh
docker run --rm -v "$PWD:/work:ro" -w /work -e CARGO_TARGET_DIR=/tmp/target rust:1.98.1-bookworm cargo run -p motor-gestion --locked --release --example measure_network
```
