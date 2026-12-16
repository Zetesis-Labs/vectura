# Reglas funcionales y compilación opcional

## De la plantilla al resultado

El [invernadero](../escenarios/invernadero.pkl) solo cultiva cuando hay presión de agua. Una bajada de presión reduce la cosecha, y la presencia de una mejora añade un kilo al resultado de cada ciclo. En Pkl las expresiones son cadenas, así que las comillas de los identificadores van escapadas.

```pkl
cuando = "presion(\"agua\") > 0"
```

En la salida de cosecha, la cantidad base y la fórmula son

```pkl
cantidad = 4
formula = "(if presion(\"agua\") < 3 { base / 2 } else { base }) + (if stock(\"mejora\") > 0 { 1 } else { 0 })"
```

La [variante mejorada](../escenarios/invernadero-mejorado.pkl) hereda el escenario y cambia una existencia inicial. La tecnología se modela aquí con un indicador almacenado de 0 o 1. La presión es una medición que cambia por órdenes.

| Segundo de inicio | Presión | Cosecha | Cosecha con mejora | Consumo de agua |
|---:|---:|---:|---:|---:|
| 0 | 3 bar | 4 kg | 5 kg | 2 L |
| 1 | 2 bar | 2 kg | 3 kg | 2 L |
| 2 | 0 bar | 0 kg | 0 kg | 0 L |
| 3 | 3 bar | 4 kg | 5 kg | 2 L |
| **Total** | | **10 kg** | **13 kg** | **6 L** |

El [mercado con precios](../escenarios/mercado-precios.pkl) cambia solo la salida de monedas. Cuando el puesto abre el paso con menos de diez cajas, cobra el doble por lote. Los tres ingresos son 5, 5 y 10 monedas. Si la caja tiene capacidad para 15, el tercer lote se queda sin vender y el saldo final es de 7 cajas y 10 monedas.

## Expresiones admitidas

| Expresión | Tipo y significado |
|---|---|
| `cuando` | Booleano opcional por proceso, verdadero por defecto. Se comprueba en cada paso activo |
| `formula` | Cantidad opcional por salida. Sustituye la cantidad base al entregar el producto |
| `base` | Cantidad nominal de esa salida en su propia unidad. Solo existe en una fórmula |
| `tiempo_s` | Tiempo al inicio del paso, en segundos |
| `stock("fruta")` | Saldo inicial de un almacén, en la unidad declarada |
| `presion("agua")` | Presión medida en origen en bar, antes del reparto. Para exigir [presión en destino](presion.md) usa `min_bar` en la entrada. Una garantía expresa un mínimo y no sirve como lectura |
| `true`, `false`, `!`, `&&`, `\|\|` | Valores y operaciones booleanas con cortocircuito |
| `==`, `!=`, `<`, `<=`, `>`, `>=` | Comparación de magnitudes compatibles. La igualdad también admite booleanos |
| `+`, `-`, `*`, `/`, `%` | Aritmética entera comprobada. La división descarta el resto |
| `if condición { a } else { b }` | Ambas ramas deben tener tipos compatibles. Solo se evalúa la elegida |

Los literales son enteros decimales sin signo de hasta 64 bits. Pueden adoptar la unidad del contexto o servir de escala. Las sumas, restas y restos requieren unidades compatibles. El producto requiere un factor escalar y la división exige divisor escalar. Las unidades se comparan por etiqueta. No se realizan conversiones. La precedencia sigue el orden habitual de Rust y se admiten paréntesis. Los nombres de recurso dentro de la regla van entre comillas dobles y no admiten escapes ni caracteres de control.

Cada expresión se limita a 4096 bytes, 128 nodos y 32 niveles de análisis anidado. No se admiten bucles, funciones arbitrarias ni escritura del estado.

## Cuándo se evalúa

1. El motor aplica las órdenes del instante y calcula la disponibilidad de los suministros. Las reglas ven las mismas existencias de apertura, aunque otro consumidor tenga prioridad.
2. Si `cuando` es falsa, el proceso registra `condition_false`, conserva su progreso y deja libres los recursos. Se acumula espera como en otros bloqueos. El reparto proporcional mantiene su requisito de una entrada incondicional.
3. En el paso final del ciclo, cuando las entradas están disponibles, el motor calcula las salidas y comprueba su capacidad antes de cobrar las entradas de ese paso. Si el producto no cabe, registra `output_full` y vuelve a calcularlo en el próximo intento. Los lotes pagados al inicio de un ciclo de varios pasos siguen pagados. Una fórmula que nunca cabe puede dejar el proceso esperando indefinidamente.
4. Si el resultado es cero, el ciclo puede completarse y consumir sus entradas. Para detener también el consumo se utiliza `cuando`.
5. Una expresión inválida se rechaza al preparar el plan con `invalid_rule` y la ruta del JSON. Una división por cero o un desbordamiento en una rama evaluada aborta el paso con `rule_evaluation`, el proceso y el tiempo del último estado confirmado. Se conservan los pasos anteriores en `Error::last` de la biblioteca.

## Postbuild

Desde la raíz, elige un nombre de salida nuevo. El primer comando usa el evaluador de referencia. Los otros dos generan y ejecutan el binario de ese escenario.

```sh
./sim ejecutar escenarios/invernadero-mejorado.json --resumen
./postbuild escenarios/invernadero-mejorado.json cultivo.bin
./sim nativo cultivo.bin --resumen
```

El binario es un ejecutable Linux para la arquitectura del contenedor de construcción. En macOS se ejecuta mediante Docker. En un Linux compatible se puede ejecutar directamente con `./cultivo.bin --resumen`. Ejecuta solo binarios de confianza. El lanzador no sobrescribe destinos existentes.

La postbuild valida el plan, deduplica expresiones idénticas después de resolver los índices y emite Rust a partir de operaciones conocidas. El texto original de las expresiones queda en los datos JSON incrustados. El compilador enlaza las funciones con la biblioteca ya compilada. Al arrancar, el ejecutable vuelve a preparar el plan y asocia cada expresión a su función nativa. Si falta una función, falla. No hay compilación ni lectura de JSON por paso. El binario contiene el escenario completo, así que también hay que regenerarlo si cambian solo los datos.

`./verificar-nativo` compara las trazas y los resúmenes byte a byte. Incluye todos los operadores, cortocircuito y un error de división por cero. Usa Docker y los JSON incluidos.

## Medición reproducible

```sh
tmp=$(mktemp -d)
pkl eval --no-project --root-dir "$PWD" --allowed-modules 'pkl:,file:' --allowed-resources '^$' -f json examples/carga.pkl > "$tmp/carga.json"
./postbuild "$tmp/carga.json" "$tmp/carga.bin"
./sim nativo "$tmp/carga.bin" --medir
```

El [ensayo](../examples/carga.pkl) tiene 10 000 procesos que comparten agua y espacio de salida, un límite de extracción, tres cambios de presión y 20 pasos. En Linux ARM64 con Rust 1.98.1 y optimización de release, ambos modos consumieron 240 000 L y produjeron 400 000 kg. Se compararon además los resúmenes completos.

| [Resultados locales](v03-cultivos.json) | Mediana por paso | Percentil 95 |
|---|---:|---:|
| Evaluador de expresiones | 0,806 ms | 1,021 ms |
| Código nativo generado | 0,593 ms | 0,623 ms |

Se ejecuta una pareja de calentamiento y se alterna el orden durante 21 muestras por modo, con un hilo y sin traza. Se mide el tiempo medio por paso de cada ejecución, incluido el reparto. Se excluyen la preparación del plan, compilación, serialización y arranque de Docker. En otro ensayo sobre el invernadero mejorado de un proceso, compilar y enlazar con rustc tardó 54 ms de mediana en cinco ejecuciones con las bibliotecas ya construidas. Ese dato no mide el comando completo ni la compilación de la carga de 10 000 procesos.

El ensayo anterior sin reglas se repitió en el mismo contenedor, con un hilo y sin traza. Las medianas de seis configuraciones fueron de 0,388 a 0,434 ms en [v0.2](v02-sin-reglas.csv) y de 0,377 a 0,402 ms en [v0.3](v03-sin-reglas.csv). Las diferencias entre ejecuciones incluyen ruido del entorno. Estas cargas no estiman el rendimiento de un juego completo.
