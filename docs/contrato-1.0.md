# Contrato de integración 1.0

La 0.9 comprueba dos economías con el mismo núcleo. La 1.0 estabiliza la interfaz pública de la biblioteca Rust sobre esa base. Este documento describe el contrato para quien integra el motor en un juego. Los [ensayos de las economías](economias.md) detallan las cargas verificadas en ambas distribuciones. La 1.0 conserva el código de la biblioteca de la 0.8 y la 0.9.

## Integrar la biblioteca Rust

Añade el directorio extraído del paquete, sea completo o solo Rust, como dependencia local del juego. En su `Cargo.toml`, usa una ruta relativa real desde el propio juego.

```toml
[dependencies]
motor-gestion = { path = "../motor-gestion-rust" }
```

En el código se importa como `motor_gestion`. Define los recursos y procesos con `Plan::prepare`, o construye un `World` con arquetipos Rust cuando necesites crear y retirar instancias durante la partida. `Plan::start` inicia el estado estático. `Plan::advance` y `World::advance` avanzan hasta un segundo absoluto y devuelven un estado o mundo sucesor sin modificar el anterior. Un ejemplo mínimo de plan está en [la documentación del módulo](../src/lib.rs) y una fábrica dinámica completa en [el ejemplo de fábrica](../examples/fabrica.rs).

Las guías de [entidades](entidades.md), [ediciones](ediciones.md) y [partidas](partidas.md) desarrollan la construcción del mundo, los cambios entre pasos y la persistencia. El juego aporta sus archivos, interfaz y decisiones de contenido. La CLI de escenarios estáticos Pkl y JSON pertenece únicamente al paquete completo. No es una dependencia necesaria para integrar la biblioteca Rust.

## Qué permanece compatible

- La interfaz Rust documentada para preparar, iniciar, avanzar y consultar planes y mundos, crear instancias, editar conexiones y trasladar existencias, y guardar, cargar, registrar y reproducir mediante `Catalog`. Las reglas y los modelos nativos se definen en Rust y se recompilan con el juego.
- La semántica de pasos fijos y reparto conjunto. Las reglas leen la instantánea de partida del paso, el reparto resuelve a la vez las demandas y los efectos aceptados aparecen al cierre. Un producto terminado y el espacio liberado se pueden usar desde el paso siguiente. Se conserva el orden determinista de decisiones y efectos, incluidos los desempates por identificador estable.
- El tiempo de `advance` es un final absoluto, exclusivo y alineado con el paso. Las órdenes del intervalo `[inicio, final)` se aplican al comienzo del paso correspondiente. Una orden situada exactamente en `final` se entrega en la siguiente llamada. Las ediciones se confirman entre pasos y una edición rechazada conserva el mundo de entrada.
- La distinción entre carencia ordinaria y error. Una carencia bloquea un lote completo o reduce la cantidad concedida a una demanda proporcional. Puede aparecer en los eventos. Una definición, orden o edición inválida devuelve `Error`. Si falla un paso durante la ejecución, `Error::last` conserva el último estado confirmado. `trace: false` evita retener eventos del intervalo sin perder saldos ni progreso.
- La instantánea binaria **MGSV v1** y sus comprobaciones de formato, versión de reglas y huella de las declaraciones. Guardar y cargar usan bytes. El juego se encarga de escribirlos de forma segura y debe mantener el catálogo y el mapa compatibles para reanudar. La [guía de partidas](partidas.md) concreta las condiciones de carga y reproducción.
- En el paquete completo, el contrato de entrada JSON v1 de escenarios estáticos y su flujo de CLI. La 0.9 de escenarios no exige cambiar el núcleo ni ese contrato. Las definiciones admitidas siguen sujetas a su validación, unidades, campos y límites propios de la CLI.

La reproducción de resultados presupone las mismas declaraciones, versión y comportamiento de las funciones Rust, órdenes en el mismo orden y opciones de simulación que preserven los resultados observables. Los modelos y reglas personalizados deben ser puros y deterministas, usar aritmética comprobada y comunicar fallos con `Err`. El motor no puede impedir que el código del juego lea el reloj, tenga efectos externos o provoque un `panic!`. El número de revisiones internas de modelos puede variar al dividir la ejecución en varias llamadas.

## Migrar de 0.8 a 1.0

1. Actualiza la ruta de dependencia a la carpeta de la entrega 1.0. Si fijaste también la versión de Cargo, actualízala a `1.0.0`, regenera el bloqueo de dependencias de tu juego y recompílalo. La integración Rust existente usa los mismos puntos de entrada. Si solo distribuyes el paquete Rust, conserva las referencias a las guías y ejemplos de ese paquete sin depender de la CLI.
2. Conserva los identificadores, unidades, arquetipos, mapa, orden de declaraciones y versión de reglas de las partidas que deban reanudarse. Cambia la versión de reglas cuando cambie el comportamiento de una función Rust. Comprueba la carga con el mismo `Catalog` que usará el juego, antes de sustituir el archivo guardado.
3. Mantén las órdenes futuras fuera de la instantánea y entrégalas en el intervalo correcto al reanudar. Si necesitas reconstruir operaciones posteriores, usa `Catalog::record` y `Catalog::replay` en el orden de confirmación. Las ediciones y traslados ya confirmados están en el estado guardado.
4. Si usas escenarios estáticos, conserva `version` igual a `1` en los JSON. Su CLI y sus definiciones se distribuyen en el paquete completo. La migración de un juego Rust no requiere Pkl ni JSON.

## Límites

Las reglas de interés general siguen siendo las del núcleo de recursos. Las rutas se declaran de forma explícita y la entrega se resuelve en el paso. La presión usa una caída lineal por tramo. Los nodos y tramos del mapa se fijan al inicio. La espera, las capacidades y el desempate determinista condicionan el reparto, que puede dejar recursos sin asignar. El texto exacto de los diagnósticos, los índices internos y los tiempos de ejecución quedan fuera del contrato.

La compatibilidad es de código fuente y comportamiento bajo estas condiciones. No se garantiza ABI entre binarios Rust compilados por separado. MGSV v1 no implica que cualquier catálogo futuro pueda leer una partida anterior. No hay migración automática entre formatos, declaraciones o versiones de reglas incompatibles. Este contrato tampoco adelanta cambios de arquitectura, modelos físicos adicionales ni garantías de rendimiento para cargas que no se hayan medido.
