# Presión de entrega · v0.5

Una tubería puede admitir el volumen solicitado y aun así dejar a una máquina sin la presión que necesita. En el modelo hidráulico, el motor prueba qué pasaría si abriese una toma más antes de descontar el agua y la energía.

## Comparar los modelos

Desde la raíz del proyecto con Docker activo, ejecuta las dos simulaciones.

```sh
./sim ejecutar escenarios/riego-simple.json
./sim ejecutar escenarios/riego-presion.json
```

[El escenario simple](../escenarios/riego-simple.pkl) amplía la [red de riego](redes.md) a 20 L/s en la troncal. Cada parcela requiere 8 L/s útiles y 3 J/s. La parcela A necesita 3 bar y B necesita 2 bar. La [variante hidráulica](../escenarios/riego-presion.pkl) contiene todo el cambio necesario.

```pkl
amends "riego-simple.pkl"

nombre = "riego-presion"
recursos {
  [0] { modelo_red = "hidraulico" }
}
```

El padre asigna las resistencias de las tuberías cuando se activa ese modelo. Los cables eléctricos conservan el modelo simple. Ambos escenarios usan las mismas órdenes y recetas.

| Segundo | Origen | Cambio | Simple | Hidráulico, presión al entregar |
|---:|---:|---|---|---|
| 0 | 4 bar | Arranque | A y B | A a 3 000 mbar |
| 1 | 5 bar | Sube la presión | A y B | A y B a 3 200 mbar cada una |
| 2 | 5 bar | Cierra el ramal B | A | A a 4 000 mbar |
| 3 | 3 bar | Reabre B y baja la presión | A y B | B a 2 000 mbar |

Al arrancar, A tiene prioridad por desempate. Para entregarle 8 L entran 10 L en la troncal porque se pierde el 20 % del volumen. En las dos celdas de la troncal cae la presión en 2 × 40 × 10 = 800 mbar. En su ramal cae otros 1 × 25 × 8 = 200 mbar. A recibe justo los 3 000 mbar exigidos. Si se abriese B, la presión de ambas bajaría a 2 200 mbar. B cumpliría su mínimo, pero A perdería el suyo. El motor conserva la primera entrega y B espera.

El segundo 1 empieza con B por delante en el reparto. Cuando se incorpora A, la traza de B también refleja la caída adicional. En el segundo 3 se atiende a B. A queda bloqueada por falta de presión. Ningún intento rechazado consume electricidad.

| Modelo | Retirado | Entregado | Perdido | Agua restante | Energía consumida |
|---|---:|---:|---:|---:|---:|
| Simple | 70 L | 56 L | 14 L | 30 L | 21 J |
| Hidráulico | 50 L | 40 L | 10 L | 50 L | 15 J |

## Definir tu propia red

- El campo opcional `modelo_red` del recurso admite `"simple"` por defecto o `"hidraulico"`. El segundo requiere `nodo` y `presion.medida_bar`. Una garantía por sí sola no proporciona la lectura de origen.
- Declara `resistencia_mbar` en cada tramo hidráulico. Es un entero no negativo que mide la caída en milibares por celda para una unidad del recurso por segundo. Usa cero para un tramo ideal. El modelo simple rechaza este campo. Si cambias de L a mL, ajusta también la escala de la resistencia. Se comprueba que las unidades del recurso, el tramo y la entrada coincidan.
- La entrada puede indicar `min_bar` en bares enteros. Por defecto exige que la caída no supere la presión de origen. Se admite alcanzar exactamente el mínimo. Una demanda local se comprueba en origen.
- Una orden con `presion_bar` modifica la medición antes del reparto. La expresión `presion("agua")` lee esa medición en bar. La presión final depende de las demandas admitidas durante el paso y se consulta después en `eventos[].presion_entrega_mbar.agua`. En Rust se accede mediante `Delivery::pressure_mbar`.
- En la biblioteca se activa con `Resource::hydraulic()` y `Link::resistance_per_cell`. Consulta las [pruebas ejecutables](../tests/hydraulics.rs) para ver cómo configurar rutas alternativas, reanudar con órdenes y cambiar de número de hilos.

Tras editar los Pkl, usa `./exportar` con Pkl instalado. Para comprobar una definición sin avanzar el reloj, ejecuta `./sim validar escenarios/riego-presion.json`. La compilación opcional funciona igual que para [las reglas](reglas.md).

```sh
./postbuild escenarios/riego-presion.json riego-presion.bin
./sim nativo riego-presion.bin --resumen
```

## Cálculo y límites

```text
caída_mbar = redondear_arriba(resistencia_mbar × distancia × entrada_bruta_del_paso / paso_s)
presión_entrega_mbar = 1000 × medida_bar − suma_de_caídas_de_la_ruta
```

La distancia es Manhattan. La entrada bruta suma lo enviado por todos los usuarios del tramo en ese paso, incluidos los lotes. Se redondea una vez sobre el total de cada tramo. La resistencia por la distancia debe caber en un entero sin signo de 64 bits. El producto por el volumen y la comparación de presiones usan 128 bits. El redondeo del volumen conserva su crédito entre pasos, mientras que la presión se recalcula en cada paso.

Para cada demanda se prueba la primera ruta declarada y luego sus alternativas. El motor conserva el mínimo de todas las entregas ya admitidas y revierte las reservas provisionales si falla otra entrada o falta espacio de salida. Si fallan todas las rutas se explica el primer impedimento de la primera. El código `low_pressure` indica una medición de origen insuficiente. `delivery_pressure` indica que la propuesta vulneraría un mínimo en destino, propio o de una entrega previa. En este último cálculo el mensaje indica cuánto falta como mínimo hasta el tramo donde se detectó el fallo.

Es una aproximación lineal para juegos. No hay equilibrio hidráulico global, inercia, propagación temporal, elevación ni aumento de presión por bombas. Cada ruta conserva su dirección. Un mismo nodo puede recibir agua por caminos con presiones distintas. El consumo eléctrico se declara como entrada conjunta. El modelo se elige al preparar el plan.

## Coste medido

El [ensayo](../examples/measure_network.rs) usa 10 000 parcelas, 20 002 tramos, 20 pasos, un hilo y 21 muestras tras un calentamiento, en Linux ARM64 con Rust 1.98.1. Mide el paso completo sin traza, preparación del plan ni serialización. El ensayo hidráulico aplica resistencia en las dos troncales alternativas y en los ramales. La presión de origen se eligió para que todas las parcelas pudieran operar y comparar el mismo volumen transportado.

| Pasos con desvío | [Simple](v05-simple.csv), mediana / p95 | [Hidráulico](v05-hidraulico.csv), mediana / p95 |
|---:|---:|---:|
| 0 | 0,965 / 0,998 ms | 1,192 / 1,270 ms |
| 5 | 1,024 / 1,125 ms | 1,298 / 1,411 ms |
| 20 | 1,253 / 1,588 ms | 1,589 / 1,673 ms |

Son medidas locales. Aquí las parcelas comparten una sola troncal activa y tienen ramales privados. Para evitar revisar cada parcela al añadir otra, el motor agrupa las rutas que comparten exactamente los mismos tramos con resistencia y conserva el menor margen disponible de cada grupo. Una red con muchos grupos distintos sobre un tramo común puede requerir trabajo cuadrático en el número de rutas. Estas medidas no cubren ese caso.

Para repetir la medición desde un contenedor Rust con el proyecto montado, ejecuta ambos comandos.

```sh
cargo run --release --locked -p motor-gestion --example measure_network
cargo run --release --locked -p motor-gestion --example measure_network -- --hidraulico
```
