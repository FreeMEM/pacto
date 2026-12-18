# Compilador de Pacto en Rust: diseño

18 de diciembre de 2026 · Francisco y Claude

## Intención

Pacto lo escribe una IA y lo dirige una persona que **nunca mira el código fuente, ni siquiera las firmas**. La persona ve el *qué* (llaves, efectos, contratos, promesas) en PactoCode, contado en español. Francisco lo decidió el 2026-12-18 y de ahí sale el objetivo de este trabajo:

1. **Velocidad, no solo seguridad.** Como nadie lee el código, la sintaxis se diseña para la IA que lo escribe y para el procesador que lo ejecuta. La IA no se cansa de escribir de más, así que las simplificaciones que se hicieron por legibilidad (sin tiempos de vida, copiar al leer un campo) dejan de tener sentido si cuestan velocidad.
2. **Un compilador en Rust que sustituye al prototipo de Python.** Francisco eligió hacerlo directamente en Rust y "sin python": no se mantienen dos implementaciones.
3. **La seguridad no se negocia.** Toda comprobación que se quite para ganar velocidad tiene que estar demostrada al compilar.

## Objetivos

- **O1. Sustituir al prototipo.** El compilador acepta y rechaza los mismos programas de Pacto 0.1, con los mismos códigos (E…, W…, R…), y da el mismo JSON en `check --json`, `modelo`, `traza`, `resumen` y `explica`. PactoCode deja de llamar a `python3` y llama al binario `pacto`.
- **O2. Más rápido que C.** `pacto build` genera ejecutables para x86-64 y ARM64 (y WASM). La meta de Francisco es ganar al C equivalente, no igualarlo.
- **O3. Semántica pensada para la velocidad (Pacto 0.2).** Préstamos que se devuelven, campos que se prestan, efecto `alloc`, arrays de tamaño fijo, números en coma flotante y comprobaciones que desaparecen cuando están demostradas.
- **O4. Sin Python en el repositorio.** El patio de juegos corre el compilador compilado a WASM, y las pruebas y los generadores (`probar.py`, `patio/construir.py`, `estudio/construir.py`) pasan a Rust.

## No objetivos (en este trabajo)

- Módulos con `use`, rasgos y genéricos de usuario: son otro trabajo de 0.2.
- Autoalojamiento, el destino m68k, el kernel de AliadaOS.
- Prueba formal completa con SMT (nivel 3). Aquí solo entra un análisis sencillo para quitar comprobaciones.
- `pacto fmt`.

## Antiobjetivos (fracaso aunque funcione)

- **Ganar velocidad con comportamiento indefinido.** No hay desbordamiento silencioso, ni índices sin comprobar que no estén demostrados, ni `nsw`/`nuw`/`inbounds` en LLVM sin demostración.
- **Romper PactoCode.** Es la ventana del piloto: cada fase deja PactoCode funcionando.
- **Que algo nuevo solo se entienda leyendo código.** Todo concepto nuevo que importe a la persona (reservar memoria, comprobaciones que quedan, promesas) sale en el JSON de `modelo` para que PactoCode lo cuente.

## Restricciones

- Rust 1.100 (instalado). clang 21 instalado; no hay `llc` ni `wasm-ld` sueltos.
- Licencia MIT o Apache 2.0, como el resto del repositorio.
- Vive en el repositorio `pacto`, en `compilador/` (un workspace de cargo).
- Flujo de Francisco: cada fase en su rama y su PR, sin push a main. No se hace commit ni push de lunes a viernes de 9:00 a 14:00, hora de Madrid.
- PactoCode está en otro repositorio (`FreeMEM/pactocode`). Su cambio (`app/nucleo/src/pacto.rs`, que hoy lanza `python3 -m pacto`) va en un PR de ese repositorio.

## Enfoques

### Dónde se hace (decidido por Francisco)

1. Ampliar el prototipo de Python: rápido de iterar, pero no hay velocidad que medir.
2. **Compilador en Rust desde ya, sustituyendo al prototipo.** ← elegido. Se mide de verdad, y no se duplica el trabajo.
3. Las dos cosas en paralelo: más visible pronto, pero dos implementaciones de reglas difíciles.

### Cómo genera código (decisión de Claude)

1. **Cranelift.** Es Rust puro y compila deprisa, pero genera código más lento que LLVM y no da WASM como salida.
2. **LLVM con enlace a sus bibliotecas (inkwell).** Da el mejor código, pero ata el compilador a una versión de LLVM y complica la compilación.
3. **LLVM IR en texto, compilado con `clang`.** ← elegido. Da la calidad de LLVM (`-O2`/`-O3`), expresa directamente lo que Pacto sabe (`noalias`, `readonly`, metadatos de rango) y sirve los destinos que hacen falta con `--target` (x86-64, aarch64, wasm32-wasip1). El compilador no enlaza LLVM: solo necesita `clang` en el sistema.
4. Generar C: igual de rápido de montar, pero C tiene comportamiento indefinido por todas partes y expresa peor lo que sabemos.

### Orden (decisión de Claude)

Primero la paridad con el prototipo (F1) y después la velocidad. Los 26 casos de `probar.py` hacen de oráculo gratuito, y PactoCode y el patio dependen de esa paridad. La representación intermedia (MIR) se diseña desde el principio para la semántica nueva, para no rehacerla.

## Arquitectura

Un workspace en `compilador/`:

| Crate | Qué hace |
| --- | --- |
| `pacto-sintaxis` | Léxico y análisis: AST con posición (línea, columna) de cada nodo |
| `pacto-comprobar` | Nombres, tipos (inferencia local completa), efectos, llaves, propiedad, préstamos y regiones, `match` exhaustivo, contratos puros. Emite los diagnósticos con sus arreglos |
| `pacto-mir` | Representación intermedia: grafo de bloques con lugares, préstamos explícitos y **cada comprobación como instrucción** (`check desbordamiento`, `check índice`, `check requires`…), para poder quitarlas una a una al demostrarlas |
| `pacto-ejecutar` | Intérprete de MIR: `run` y `traza` con los mismos eventos que hoy, contratos y llaves limitadas a carpeta. Es lo que usa el patio en el navegador y lo que da la ejecución real a PactoCode |
| `pacto-llvm` | MIR → LLVM IR en texto → `clang` |
| `pacto-rt` | Biblioteca de ejecución en Rust (`staticlib`, `extern "C"`): `Text`, `List`, llaves sobre el sistema. En Linux, `FsRead`/`FsWrite` abren con `openat2` y `RESOLVE_BENEATH` (cubre el caso `f14` del enlace simbólico); en WASI, con las carpetas preabiertas |
| `pacto` | La orden: `check`, `run`, `resumen`, `explica`, `modelo`, `traza` (las de hoy, mismas opciones y códigos de salida) y `build` |

Los diagnósticos conservan el formato de texto y el JSON de la especificación 0.1 (código, gravedad, tipo, mensaje, dónde, arreglos con `riesgo`).

## Semántica nueva para la velocidad (Pacto 0.2)

La especificación 0.1 se actualiza con estas reglas. Donde dice "sin tiempos de vida" y "la persona lee la firma", cambia.

1. **Préstamos que se devuelven, con regiones.** Una función puede devolver `ref` o `mut` prestado de sus parámetros, con la región escrita: `fn mayor['a](gastos: ref['a] List[Expense]) -> ref['a] Expense`. Siempre explícita, sin reglas de omisión: la IA la escribe sin esfuerzo y el comprobador no adivina. Sigue prohibido guardar préstamos en registros, así que las regiones solo viven en parámetros, locales y retornos. Es más simple que Rust (no hay registros con tiempos de vida). Mientras viva un préstamo, su origen no se mueve, ni se cambia si el préstamo es `ref`, ni se usa si el préstamo es `mut`. `f08` (dos orígenes sin región común) sigue siendo error.
2. **Nada se copia sin decirlo.** Leer un campo de un tipo que no se copia es moverlo (si el registro es propio y no se vuelve a usar entero) o un error que propone `ref r.campo` o `r.campo.copy()`. `copy()` es explícito y PactoCode lo cuenta como coste. Como no hay copias escondidas, no hace falta copy-on-write.
3. **Efecto `alloc`.** Reservar memoria en el montón es un efecto, como `fs.read`. Una función sin `alloc` no reserva memoria, garantizado. PactoCode puede decir "esta función no reserva memoria".
4. **Arrays de tamaño fijo.** `Array[T, N]`, en la pila, sin `alloc`.
5. **Coma flotante.** `F32` y `F64` (IEEE 754, sin `fast-math`). Sin ellos no se puede medir ni usar trabajo numérico.
6. **Comprobaciones demostradas.** Un análisis de intervalos que usa los `requires`, los refinados y las condiciones de `if` y bucles como hechos quita las instrucciones `check` que nunca fallan. Las que quedan se compilan con `llvm.*.with.overflow` y una trampa. `modelo` dice cuántas comprobaciones quedan y dónde.
7. **Lo que Pacto sabe, se lo dice a LLVM.** Parámetros `ref` → `noalias readonly`; `mut` → `noalias`. Como no hay alias, el optimizador puede vectorizar y reordenar.
8. **Niveles.** Nivel 0: sin contratos al ejecutar. Nivel 1: contratos como `check` (quitados si se demuestran). Nivel 2 y 3: como hoy, fuera de este trabajo.

## Fases

Cada fase es un PR que deja todo funcionando.

| Fase | Qué entrega | Se da por buena cuando |
| --- | --- | --- |
| F1. Paridad | Sintaxis, comprobador, MIR, intérprete y las órdenes de hoy en Rust. PR en `pactocode` para que use `pacto` en vez de `python3` | Los 26 casos de `probar.py`, portados a `cargo test`, dan los mismos códigos y salidas; el JSON de `modelo` y `traza` es el mismo; PactoCode funciona sin `python3` |
| F2. Nativo | `pacto build` con LLVM para x86-64 y ARM64 (cruzado con `--target`), `pacto-rt`, y una batería de pruebas de rendimiento en `bancos/` con su versión en C y en Rust | Los ejemplos compilados dan lo mismo que el intérprete; la batería queda a ≤ 1,25× del tiempo de C con `clang -O2` (todavía con todas las comprobaciones: es el punto de partida) |
| F3. Velocidad | Las reglas 1 a 7 de arriba, en el comprobador, la MIR, el intérprete y LLVM, más la especificación 0.2 | La batería, reescrita con la semántica nueva, es **más rápida que C** en conjunto (media geométrica < 1,0× del C normal) y en ninguna prueba pasa de 1,05×; los bucles calientes quedan sin `alloc` y sin comprobaciones restantes |
| F4. Sin Python | El compilador compilado a WASM dentro del patio; `--target wasm32-wasip1`; `probar.py` y los `construir.py` en Rust; fuera `pacto/` | No queda ningún `.py` en el repositorio; el patio pasa su prueba en Chrome |

Notas de las fases (decisiones de Claude):

- **F1 conserva la semántica 0.1**, también que leer un campo copia, para que la paridad sea exacta. La semántica cambia en F3, con sus propios casos en `fallos/`.
- **Paquetes de PactoCode.** `app/escritorio/empaquetar/preparar.sh` copia hoy el prototipo de Python en el paquete. En F1 copiará el binario `pacto`. `clang` es dependencia opcional: solo hace falta para `pacto build`.
- **ARM64** se compila de forma cruzada y se prueba con `qemu-aarch64` si está instalado, o en una Raspberry Pi.
- **Más rápido que C** (meta de Francisco). Pacto solo puede ganar donde sabe más que C: no hay alias (C solo lo sabe con `restrict`), las comprobaciones demostradas desaparecen, la disposición en memoria la elige el compilador y nada se copia sin decirlo. Para que la comparación sea limpia, cada prueba tiene tres versiones: C normal (`clang -O2`), C afinado a mano (`restrict`, `-O3`) y Rust (`--release`). La meta se mide contra el C normal y se informa también contra el afinado. Las cifras se apuntan con la máquina y la fecha. La meta de F2 (≤ 1,25×) es mía: el punto de partida antes de la semántica nueva.

Batería de F2/F3 (`bancos/`): sumar los importes de un CSV grande (texto, análisis, enteros), ordenar una lista de registros, buscar palabras en un texto largo, y un cálculo numérico en `F64` (en F3, cuando haya coma flotante).

## Lo que queda al constructor

La forma interna de cada crate, el estilo del analizador, la forma exacta de la MIR, los detalles de `pacto-rt` (cadenas cortas sin reservar, crecimiento de listas), los textos y números de los códigos nuevos, la sintaxis exacta de las regiones si `['a]` choca con la gramática, y cómo se reparte la batería de rendimiento.

## Documentos que cambian

- `docs/especificacion-pacto-0.1.md` → nueva `especificacion-pacto-0.2.md` en F3. La 0.1 queda como historia.
- `docs/pacto-arquitectura.md` y `CLAUDE.md`: la persona ya no lee la firma, sino PactoCode; el compilador es Rust con LLVM vía `clang`; el prototipo de Python desaparece en F4.
