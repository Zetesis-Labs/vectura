# Dos economías con el mismo motor

Las dos [definiciones en Rust](../examples/economias/mod.rs) crean arquetipos, los conectan en un mundo y entregan al motor órdenes con instantes explícitos. El núcleo de la 0.8 admite ambos casos sin cambios. En la raíz del proyecto, con Docker activo, ejecuta la [demostración](../examples/dos_economias.rs) y el [ensayo](../examples/measure_economies.rs).

```sh
./mundo --economias
./mundo --medir-economias
```

La demo usa un paso de un segundo. En cada mundo compara doce pasos consecutivos con una pausa en el segundo 4, una carga y una reproducción de los ocho pasos restantes. Comprueba los 36 eventos y el estado final. Las [pruebas](../tests/economies.rs) verifican además los balances esperados, la ejecución sin traza, tres trabajadores con revisión completa y la recuperación con un catálogo reconstruido.

## Industria

Cada línea tiene una mina, un horno y un taller. Comparten la central y la refrigeración. La mina consume 1 J para extraer 3 kg por paso. El horno cobra 4 kg al inicio de cada fundición. Necesita 2 J y 2 L en cada uno de sus dos pasos para producir dos placas. El taller transforma una placa con 1 J en una pieza.

El horno inicia su primer lote en el segundo 2. La central cae en el 3 y vuelve en el 5. Mientras está parada, el horno conserva el mineral del lote y deja libre el agua. Al reanudar, entrega las dos placas sin cobrar otros 4 kg. El taller puede usarlas a partir del segundo 6.

| Recurso | Producido | Consumido | Saldo a los 12 s |
|---|---:|---:|---:|
| Mineral | 24 kg | 16 kg | 8 kg |
| Placas | 8 | 6 | 2 |
| Piezas | 6 | 0 | 6 |

Una línea consume 30 J y 16 L. La mina se detiene si no caben 3 kg más en su almacén de 9 kg al inicio del paso, aunque el horno vaya a retirar material en ese mismo paso.

## Agricultura y comercio

Cada línea tiene un huerto, una envasadora y un puesto. Los huertos comparten el agua y dos tuberías. El riego exige 2 L útiles, 1 J y una presión de entrega de al menos 3 bar. La cosecha por paso de trabajo es de 3 kg durante la primera mitad de un ciclo de doce segundos y 2 kg durante la segunda. La envasadora consume 2 kg y 1 J por caja.

- Entre los segundos 2 y 4 la tubería principal está cortada. El ramal de reserva pierde el 20 %. Para recibir 4 L en esos dos pasos se extraen 5 L.
- Entre los segundos 6 y 8 el origen baja a 3 bar. La caída en cualquiera de los tramos impide llegar con 3 bar. El riego se detiene y la envasadora sigue trabajando con la fruta acumulada.
- Cada venta reserva dos cajas al inicio y paga al final de tres pasos. La regla consulta las cajas disponibles al inicio del último paso. Paga 10 monedas si quedan menos de cuatro y 5 en otro caso. Los ingresos en los segundos 5, 8 y 11 son 10, 10 y 5 monedas.

En doce segundos se extraen 21 L, llegan 20 L y quedan 9 L en el pozo. Se consumen 21 J. De los 26 kg cosechados, 22 kg producen 11 cajas y quedan 4 kg. El puesto vende seis cajas, conserva cinco en la envasadora e ingresa 25 monedas. La demanda de compradores es implícita y el precio es una regla por lote. El escenario no simula carteras de compradores ni un mercado de órdenes.

## Cómo interpretar las medidas

Cada fila del CSV corresponde a un proceso Linux independiente. Se crean 100 o 3.334 líneas de tres instancias cada una. La potencia, los recursos de origen y las capacidades se dimensionan por línea. Los conductos agrícolas y su presión se comparten. Cada ejecución comprueba el total de piezas o ingresos y el número de eventos de la última muestra.

Se descarta un calentamiento y se hacen 21 mediciones por caso con un trabajador. La construcción incluye mapa, definiciones, instancias, preparación del mundo y catálogo. El tiempo por paso es el tiempo de ejecutar doce pasos dividido por doce. La mediana y el percentil 95 se calculan sobre esos promedios, sin contar la destrucción del informe. La traza completa conserva un evento por proceso y paso durante los doce pasos.

El pico de memoria residente es el máximo del proceso durante el ensayo, leído de `VmHWM` en `/proc/self/status` antes de serializar. Incluye el ejecutable, el asignador, la construcción y el informe. El tamaño de la instantánea se mide aparte. Los resultados excluyen compilación, escritura a disco y representación gráfica. Son referencias locales para estas dos cargas concretas.

### Primera medición en la 0.9

[CSV de la 0.9](v09-economias.csv) en Linux ARM64 y Rust 1.98.1 con optimización `-O`. La tabla resume las filas de 10.002 instancias. Los tiempos se indican como mediana y p95.

| Mundo | Traza | Construcción (ms) | Paso (ms) | Pico (MiB) |
|---|---|---:|---:|---:|
| Industria | Sin eventos | 15,16 / 16,53 | 0,632 / 0,707 | 25,1 |
| Industria | Completa | 14,92 / 16,25 | 1,596 / 1,700 | 104,4 |
| Huerta | Sin eventos | 19,57 / 21,72 | 0,704 / 0,833 | 35,4 |
| Huerta | Completa | 19,07 / 20,01 | 2,254 / 2,362 | 154,6 |

Para avanzar durante intervalos largos y consultar balances al final, usa `World::run` con `RunOptions { trace: false, ..Default::default() }`. Activa la traza cuando necesites explicar las decisiones o revisar un intervalo concreto desde una instantánea.

### Repetición desde una copia limpia de la 1.0

El [CSV de la 1.0](v10-economias.csv) recoge las ocho combinaciones. Se usó el paquete independiente de Rust, la misma imagen Linux ARM64 y los mismos parámetros. Los tamaños de las instantáneas y los recuentos de eventos coinciden con la 0.9 en las ocho filas.

| Mundo | Instancias | Traza | Construcción (ms) | Paso (ms) | Pico (MiB) |
|---|---:|---|---:|---:|---:|
| Industria | 300 | Sin eventos | 0,379 / 0,416 | 0,015 / 0,016 | 2,9 |
| Industria | 300 | Completa | 0,384 / 0,395 | 0,030 / 0,032 | 5,3 |
| Huerta | 300 | Sin eventos | 0,495 / 0,549 | 0,017 / 0,019 | 3,4 |
| Huerta | 300 | Completa | 0,509 / 0,599 | 0,047 / 0,052 | 6,9 |
| Industria | 10 002 | Sin eventos | 15,37 / 15,89 | 0,642 / 0,719 | 25,1 |
| Industria | 10 002 | Completa | 15,23 / 17,43 | 1,682 / 1,761 | 104,4 |
| Huerta | 10 002 | Sin eventos | 20,03 / 20,90 | 0,829 / 0,948 | 35,4 |
| Huerta | 10 002 | Completa | 19,86 / 21,00 | 2,903 / 2,997 | 154,6 |

En los casos grandes la traza contiene 120 024 eventos. La instantánea final ocupa 2 328 483 bytes en industria y 2 601 902 bytes en la huerta, con o sin traza. Se verificaron hasta 10 002 instancias con un proceso por instancia. El tiempo varía entre ejecuciones incluso con el mismo código del núcleo. Estos ensayos no fijan una población máxima, un límite de latencia por paso individual ni un presupuesto para otros juegos.
