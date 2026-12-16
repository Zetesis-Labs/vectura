# Crear y comprobar un escenario

La fuente editable es un módulo Pkl. Cada módulo de escenario genera un JSON de igual nombre que el motor puede consumir sin instalar Pkl. El campo `version` identifica el contrato de datos. La versión 0.3 mantiene el contrato 1 y acepta las definiciones de la 0.2. Los campos opcionales [`cuando` y `formula`](reglas.md) requieren la 0.3.

La v0.4 añade [nodos, tramos, rutas y órdenes de apertura y cierre](redes.md) opcionales al mismo contrato. La v0.5 permite [seleccionar el modelo de red por recurso](presion.md) con `modelo_red` y especificar `resistencia_mbar` en los tramos hidráulicos.

## Una variante de cinco segundos

Crea `escenarios/mercado-largo.pkl` con estas dos líneas.

```pkl
amends "mercado-escaso.pkl"
hasta_s = 5
```

Ejecuta estos comandos desde la raíz del proyecto. Se ha probado con Pkl 0.33.1. Si el binario está fuera del PATH puedes definir `PKL` con su ruta absoluta.

```sh
./exportar
./exportar --check
./sim validar escenarios/mercado-largo.json
./sim ejecutar escenarios/mercado-largo.json --resumen
```

La fruta pasa por 10, 6, 2, 3 y 4 cajas al cerrar cada paso. En los dos últimos pasos el vendedor carece de las cinco cajas que exige el lote, así que las monedas se mantienen en 15. Quita `--resumen` para ver qué proceso se bloqueó y en qué instante.

`./exportar` evalúa los módulos de `escenarios/` salvo `tipos.pkl`, valida todos los resultados y después sustituye los JSON correspondientes. Revisa los cambios de las variantes junto con la plantilla. `--check` comprueba la igualdad byte a byte sin modificar los ficheros. Para trabajar solo con un borrador, la CLI también lee JSON de la entrada estándar.

```sh
./sim ejecutar - --resumen < escenarios/mercado.json
```

## Contrato JSON 1

Los registros son objetos JSON con claves explícitas. Los nombres de las propiedades distinguen mayúsculas y minúsculas. Se rechazan campos desconocidos, campos repetidos y valores explícitos `null`. Las cantidades e instantes son enteros sin signo de 64 bits en Rust. Al escribir en Pkl hay que respetar también el rango de sus enteros.

| Campo raíz obligatorio | Significado |
|---|---|
| `version`, `nombre` | El número 1 y una cadena con el nombre que aparecerá en el informe |
| `paso_s`, `hasta_s` | Segundos positivos. El final es exclusivo, múltiplo del paso y como máximo 100 000 s en la CLI |
| `recursos`, `procesos`, `ordenes` | Listas que pueden estar vacías. Los identificadores son únicos dentro de cada catálogo |

### Recursos

Un recurso declara `id`, `unidad` y una de estas dos alternativas.

- `almacen` contiene `inicial` y `capacidad`. El saldo persiste entre pasos.
- `suministro` contiene `tasa_s`. La disponibilidad sobrante caduca al final de cada paso.

Ambos admiten un límite conjunto de salida `limite_s`, un periodo de revisión `periodo_pasos` (por defecto 1), una lista `requiere` de suministros que deben estar activos y una `presion` con `medida_bar` o `garantia_bar`. Exigir servicio no descuenta consumo. Para consumirlo hay que añadir una entrada al proceso. El núcleo detecta ciclos instantáneos.

### Procesos

Se necesitan `id`, `duracion_pasos` positiva y `entradas`. Se pueden añadir `cuando`, `salidas`, `repetir`, `proporcional` y `espera_pasos`. Por defecto las listas opcionales están vacías, los indicadores son falsos y la espera es cero.

- Una entrada indica `recurso`, `unidad` y una cantidad positiva en `lote` al arrancar o en `flujo_s` por segundo de trabajo. `min_bar` exige conocer o garantizar la presión.
- Una salida declara `recurso`, `unidad` y `cantidad` positiva por ciclo. La expresión opcional `formula` calcula la cantidad efectiva al entregar. El destino debe ser un almacén. El producto está disponible en el paso siguiente.
- El reparto proporcional exige una sola entrada de flujo sin presión mínima y sin salidas. Todos los consumidores del recurso deben usar la misma política.

### Órdenes

Cada orden aplica un cambio al principio de `en_s`, alineado con el paso y anterior a `hasta_s`. Para un `recurso` se indica `suministro` con `tasa_s` y `unidad`, o `presion_bar` sobre una medición. Para abrir o cerrar un `tramo` se indica su identificador y `activo`. La misma propiedad de un recurso solo admite un cambio por instante.

## Diagnósticos

`validar` comprueba el documento, el plan y las órdenes sin ejecutar pasos. Un plan válido puede quedarse sin existencias, bloquearse o fallar en ejecución. `ejecutar` distingue los bloqueos normales en `eventos` de los errores que impiden completar la simulación. Para mundos grandes usa `--resumen` para evitar guardar la traza completa en memoria.

En caso de éxito se emite un documento JSON por la salida estándar. En caso de error de definición se devuelve un código de salida distinto de cero y un diagnóstico por la salida de error. Este diagnóstico identifica una entrada en mL para un recurso medido en L.

```json
{"codigo":"unit_mismatch","ruta":"$.procesos[0].entradas[0].unidad","error":"agua requiere L, se recibió mL"}
```

Las rutas corresponden al JSON generado. Los errores de lectura de la estructura JSON incluyen línea y columna. Algunas restricciones compartidas del núcleo usan la ruta raíz con `invalid_plan` o la lista de órdenes con `invalid_order`. Para localizar el origen de una expresión Pkl consulta la plantilla que generó ese dato.
