# Compilador de Pacto, fase F1 (paridad): plan de implementación

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Un binario `pacto` en Rust que acepta, rechaza, explica y ejecuta los programas de Pacto 0.1 exactamente como el prototipo de Python, y PactoCode lo usa en vez de `python3`.

**Architecture:** Workspace de cargo en `compilador/` con cuatro bibliotecas (`pacto-sintaxis`, `pacto-comprobar`, `pacto-mir`, `pacto-ejecutar`) y el binario `pacto`. La paridad se fija con **ficheros de oro**: antes de escribir Rust, se guarda lo que el prototipo responde a cada programa de prueba, y cada tarea hace que el binario dé lo mismo, byte a byte.

**Tech Stack:** Rust 1.100 (edición 2024), `serde_json` con `preserve_order`, `cap-std` para las llaves de disco.

**Spec:** `docs/superpowers/specs/2026-12-18-compilador-rust-design.md` (fase F1). Se lee junto con `docs/especificacion-pacto-0.1.md`, que es la fuente de verdad del lenguaje 0.1.

## Global Constraints

- Parte de `main` **con el PR #2 (llaves que solo bajan) fusionado**: los oros deben incluir E0304 y `fallos/f17`, `f18`.
- F1 conserva la semántica 0.1 tal cual, también que "leer un campo copia". Nada de semántica 0.2 en esta fase.
- Mismos códigos (E…, W…, R…), mensajes, arreglos, códigos de salida (0 bien, 1 error al compilar o `main` devolvió `Err`, 2 uso incorrecto, 3 fallo en ejecución) y JSON que el prototipo. El orden de las claves del JSON es el de Python; `check --json` y `modelo` con sangría de 2 espacios, `traza` con sangría de 1; sin escapar lo que no es ASCII.
- Las columnas cuentan caracteres (puntos de código), no bytes, como Python.
- Licencia `MIT OR Apache-2.0` en cada `Cargo.toml`.
- Flujo de Francisco: rama `compilador-f1` y PR, sin push a main; sin commit ni push de lunes a viernes de 9:00 a 14:00 (Madrid).
- El patio y el estudio siguen con Python en F1 (se cambian en F4). `probar.py` se queda hasta F4, pero deja de ser la prueba principal.

## Review Focus

1. **Enteros en los bordes:** `U64` máximo + 1, `I64` mínimo − 1, `0xFF`, `1_000_000`. El prototipo calcula con enteros sin límite y comprueba después; Rust debe calcular en `i128` y dar el mismo R0003 con el mismo mensaje. → prueba `extra/enteros_borde.pacto` en la Tarea 1, y su paso en la Tarea 6.
2. **Texto con acentos antes de un error:** la columna del `^` debe contar caracteres. → `extra/columna_utf8.pacto` (un `"ñandú"` antes del fallo), comprobado en la Tarea 3.
3. **Salir de la carpeta de la llave:** `../secreto.txt`, enlaces simbólicos hacia fuera (`f14`) y `restrict("..")`. → los oros de `f12` y `f14`, y `extra/restrict_fuera.pacto`, en la Tarea 6.
4. **Recursión y bucles sin fin:** 2000 llamadas anidadas deben dar R0009, no desbordar la pila de Rust. Un bucle sin fin con `--limite` debe dar R0010 con su línea. → `f15` y `f16` en la Tarea 6.
5. **Sin entrada por teclado:** `read_line` sin `--stdin` da `None`; con `--stdin`, lee lo dado. → `saludo.pacto` en sus dos formas en la Tarea 6.

---

### Task 1: Workspace, ficheros de oro y prueba de paridad

**Files:**
- Create: `compilador/Cargo.toml` (workspace), `compilador/pacto/Cargo.toml`, `compilador/pacto/src/main.rs` (vacío: sale con 2)
- Create: `compilador/oro/generar.sh`, `compilador/oro/extra/*.pacto`, `compilador/oro/casos/**` (generado)
- Create: `compilador/pacto/tests/paridad.rs`

**Interfaces:**
- Produces: el directorio de oros. Para cada programa `P` (ruta relativa a la raíz del repo, con `/` cambiada por `__`), `compilador/oro/casos/<P>/` guarda `orden`, `stdout`, `stderr` y `codigo` de cada orden: `check`, `check_json`, `resumen`, `explica`, `modelo`, `traza`, `run`, `run_json`. Para `saludo.pacto` hay además `traza_stdin` y `run_stdin` con la entrada `Francisco\n`.
- Produces: `paridad.rs` con una prueba por orden (`check`, `check_json`, `resumen`, `explica`, `modelo`, `traza`, `run`, `run_json`). Cada una recorre todos los casos, lanza `env!("CARGO_BIN_EXE_pacto")` con los mismos argumentos y carpeta de trabajo que `generar.sh`, y compara los cuatro campos. Al fallar, lista **todos** los casos distintos, no solo el primero.

- [ ] **Step 1: Escribir los programas de `extra/`**, uno por cada código que no cubren `ejemplos/` ni `fallos/`. La lista sale de comparar los códigos del prototipo (E0001–E0004, E0101, E0102, E0201–E0204, E0301–E0304, E0401–E0403, E0501–E0504, E0601, E0701, E0702, E0704–E0707, E0801, W0201, W0301, R0001–R0010) con los que ya dan los casos. Añadir además los de Review Focus 1–3. Cada fichero lleva un comentario que dice qué código busca, y el caso debe darlo de verdad con el prototipo.

- [ ] **Step 2: Escribir `generar.sh`.** Lanza `python3 -m pacto` desde la raíz del repo para `ejemplos/*.pacto`, `fallos/*.pacto` y `compilador/oro/extra/*.pacto`: `run` y `traza` con `--root . --limite 2`. `f14` se lanza con la carpeta temporal que monta `probar.py` (los mismos enlaces), copiada a `compilador/oro/f14/` como un `generar` aparte. `R0099` (error interno) no lleva caso.

- [ ] **Step 3: Generar los oros y revisarlos.** Run: `compilador/oro/generar.sh`. Expected: un directorio por caso; `grep -L . compilador/oro/casos/*/check_json/stdout` no lista nada; todos los códigos de la lista del Step 1 aparecen en algún `check_json/stdout` o `run_json/stdout`.

- [ ] **Step 4: Escribir `paridad.rs` y ver que falla.** Run: `cd compilador && cargo test -p pacto --test paridad`. Expected: FAIL en las 8 pruebas, con la lista de casos distintos.

- [ ] **Step 5: Commit** (`compilador/` entero, oros incluidos).

### Task 2: Léxico, análisis y formato (`pacto-sintaxis`)

**Files:**
- Create: `compilador/sintaxis/{Cargo.toml,src/lib.rs,src/lexico.rs,src/ast.rs,src/analizar.rs,src/formato.rs}`
- Modify: `compilador/pacto/src/main.rs` (orden `check` con solo errores de sintaxis)
- Test: `compilador/sintaxis/tests/analizar.rs`

**Interfaces:**
- Produces: `pub struct Pos { pub linea: u32, pub columna: u32 }` (columna en caracteres, desde 1); `pub struct Diag { pub codigo: &'static str, pub tipo: &'static str, pub mensaje: String, pub pos: Pos, pub funcion: Option<String>, pub arreglos: Vec<Arreglo> }`; `pub struct Arreglo { pub accion: String, pub descripcion: String, pub riesgo: Option<String> }`.
- Produces: `pub fn analizar(fuente: &str) -> Result<Programa, Diag>` y el AST en `ast.rs` (`Programa { nombre, nivel, items }`, `Item::{Fn, Registro, Refinado, Enum}`, `Expr`, `Stmt`, `Patron`, `Tipo { nombre, args }`), con `Pos` en cada nodo.
- Produces: `pub fn fmt_expr(e: &Expr) -> String` y `pub fn fmt_tipo(t: &Tipo) -> String`, el mismo texto que `pacto/formato.py` (los usan contratos, modelo y traza).

- [ ] **Step 1: Pruebas que fallan.** `analiza_todos_los_validos`: todo `.pacto` de `ejemplos/`, `fallos/` y `oro/extra/` cuyo oro no tenga E0001–E0004 se analiza sin error. `fmt_ida_y_vuelta`: para cada `requires`/`ensures` de esos ficheros, `fmt_expr` da el mismo texto que el `texto` del evento `contrato` de su oro de `traza`, si lo hay.
- [ ] **Step 2: Run** `cargo test -p pacto-sintaxis`. Expected: FAIL (no compila).
- [ ] **Step 3: Implementar** siguiendo la gramática de la especificación y `pacto/sintaxis.py`: las palabras reservadas, la regla del registro literal (mayúscula y `nombre:` tras `{`, y no dentro de la condición de `if`/`while`/`for`/`match`) y los símbolos que Pacto escribe con palabras (`&&` → E0004…) son los del prototipo.
- [ ] **Step 4: Run** `cargo test -p pacto-sintaxis` y `cargo test -p pacto --test paridad check_json`. Expected: PASS en el crate; en paridad, ya coinciden los casos de error de sintaxis.
- [ ] **Step 5: Commit.**

### Task 3: Comprobador, parte 1: nombres, tipos, efectos y llaves (`pacto-comprobar`)

**Files:**
- Create: `compilador/comprobar/{Cargo.toml,src/lib.rs,src/tipos.rs,src/efectos.rs,src/llaves.rs}`
- Modify: `compilador/pacto/src/main.rs` (`check` y `check --json` completos, formato de texto con `^`)

**Interfaces:**
- Consumes: `analizar`, `Diag`, AST.
- Produces: `pub fn comprobar(p: &Programa, archivo: &str) -> (Vec<Diag>, Vec<Diag>)` (errores, avisos), en el mismo orden que el prototipo; `pub enum Ty` (el `T` de `pacto/tipos.py`, con `Desconocido` en lugar de `None` y `IntLit`), con un `Display` igual que su `__repr__` (aparece en los mensajes).
- Produces: las tablas de `pacto/tipos.py` (`INT_RANGES`, `KEY_KINDS`, `KNOWN_EFFECTS`, `KEY_METHODS`, `PRELUDE_ENUMS`) como constantes en `tipos.rs`.

- [ ] **Step 1: Run** `cargo test -p pacto --test paridad check_json`. Expected: FAIL; la lista de casos es la referencia de esta tarea.
- [ ] **Step 2: Implementar** las comprobaciones de `pacto/comprobador.py` de nombres, tipos, efectos (E02xx, W0201), llaves (E03xx), `main` (E0801), documentación (W0301) y tipos (E07xx), con los mismos mensajes y arreglos.
- [ ] **Step 3: Run** `cargo test -p pacto --test paridad check_json check`. Expected: solo fallan los casos de propiedad, préstamos, mutabilidad y `match` (E04xx, E05xx, E0601); `extra/columna_utf8.pacto` ya coincide en `check` (el `^` bajo el carácter correcto).
- [ ] **Step 4: Commit.**

### Task 4: Comprobador, parte 2: propiedad, préstamos, mutabilidad y `match`

**Files:**
- Create: `compilador/comprobar/src/propiedad.rs`, `compilador/comprobar/src/patrones.rs`

**Interfaces:**
- Consumes: `comprobar` de la Tarea 3; se engancha en su recorrido del cuerpo.

- [ ] **Step 1: Implementar** E0401–E0403, E0501–E0504 (movimientos con unión al salir de `if`/`match` y la regla del bucle) y E0601 (exhaustividad anidada, con el mensaje que dice qué falta), como en `pacto/comprobador.py`.
- [ ] **Step 2: Run** `cargo test -p pacto --test paridad check_json check`. Expected: PASS.
- [ ] **Step 3: Commit.**

### Task 5: Modelo, explicación y resumen

**Files:**
- Create: `compilador/comprobar/src/modelo.rs`
- Modify: `compilador/pacto/src/main.rs` (`modelo`, `explica`, `resumen`)

**Interfaces:**
- Produces: `pub fn modelo(p: &Programa) -> serde_json::Value` (el `program_model` de `pacto/modelo.py`) y `pub fn explicar(m: &Value) -> String` (el `explain_text`). La traza (Tarea 6) mete este mismo `modelo` en su JSON.

- [ ] **Step 1: Implementar** a partir de `pacto/modelo.py` y `cmd_resumen` de `pacto/__main__.py`.
- [ ] **Step 2: Run** `cargo test -p pacto --test paridad modelo explica resumen`. Expected: PASS.
- [ ] **Step 3: Commit.**

### Task 6: MIR e intérprete: `run` y `traza` (`pacto-mir`, `pacto-ejecutar`)

**Files:**
- Create: `compilador/mir/{Cargo.toml,src/lib.rs,src/bajar.rs}`
- Create: `compilador/ejecutar/{Cargo.toml,src/lib.rs,src/valores.rs,src/llaves.rs,src/traza.rs}`
- Modify: `compilador/pacto/src/main.rs` (`run`, `run --json`, `traza`, `--root`, `--deny`, `--limite`, `--stdin`)

**Interfaces:**
- Consumes: AST, `comprobar`, `modelo`, `fmt_expr`.
- Produces: `pub fn bajar(p: &Programa) -> mir::Programa`. Funciones como grafos de bloques; lugares (`Local`, `Campo`, `Indice`); préstamos explícitos (`Prestar { modo: Ref|Mut }`); y **cada comprobación como instrucción propia**: `Check::{Desbordamiento(Ty), Indice, Division, Refinado(nombre), Requires(i), Ensures(i)}`, cada una con `Pos` y el texto que necesita su evento. F3 quitará instrucciones `Check` demostradas sin tocar lo demás.
- Produces: `pub struct Interprete` con `pub fn nuevo(p: &mir::Programa, raiz: &Path, entrada: String, limite: Option<Duration>) -> Self` y `pub fn ejecutar_main(&mut self, negar: &[String]) -> Result<(i32, Valor), Diag>`. Escribe en un `Vec<u8>` de salida y guarda `eventos: Vec<serde_json::Value>`, con los tipos y campos de `pacto/interprete.py` (`llamada`, `retorno`, `contrato`, `cambio`, `efecto`, `restriccion`, `fallo`), el mismo tope de eventos y el mismo `fallo` final.

- [ ] **Step 1: Run** `cargo test -p pacto --test paridad run run_json traza`. Expected: FAIL.
- [ ] **Step 2: Implementar `bajar`** y el intérprete. Aritmética en `i128` comprobada contra el rango del tipo (Review Focus 1). Límite de recursión 2000 (R0009) sin desbordar la pila de Rust: el intérprete corre en un hilo con una pila de 512 MiB, o con pila explícita. Plazo con `--limite` (R0010, con la línea en curso). Llaves de disco con `cap_std::fs::Dir` abierto en la carpeta de la llave: `restrict` abre una subcarpeta, y salir por `..` o por un enlace da `Err(IoError.Denied)`, como en `f12`/`f14`. Las etiquetas de llave (`<llave FsRead: datos/>`) y de valor (`short(show_inner(v))`) son como en el prototipo.
- [ ] **Step 3: Run** `cargo test -p pacto --test paridad`. Expected: PASS en las 8 pruebas.
- [ ] **Step 4: Commit.**

### Task 7: Pruebas propias, documentación y rama

**Files:**
- Modify: `CLAUDE.md` (órdenes: `cd compilador && cargo build --release` y `cargo test`; estructura: `compilador/`; el prototipo sigue para el patio hasta F4)
- Modify: `probar.py` (al final, si existe `compilador/target/release/pacto`, lanza también `cargo test` en `compilador/` y lo cuenta)

- [ ] **Step 1: Run** `cd compilador && cargo test && cargo clippy -- -D warnings`. Expected: todo PASS, sin avisos.
- [ ] **Step 2: Run** `python3 probar.py`. Expected: "27 de 27 casos correctos" (los 26 de antes más `cargo test`), y el patio pasa.
- [ ] **Step 3: Commit, push de `compilador-f1` y PR** (fuera del horario de 9:00 a 14:00 entre semana).

### Task 8: PactoCode usa el binario `pacto` (repositorio `pactocode`, PR aparte)

**Files:**
- Modify: `pactocode/app/nucleo/src/pacto.rs` (`donde`, `prototipo`)
- Modify: `pactocode/app/escritorio/empaquetar/preparar.sh`

**Interfaces:**
- Produces: `fn binario_pacto(raiz: Option<&Path>) -> Option<PathBuf>`, que busca en este orden: `PACTOCODE_PACTO` (variable nueva); `<raíz del repo de Pacto>/compilador/target/release/pacto`; `pacto` en el `PATH`. `prototipo(...)` lanza ese binario con los mismos argumentos (`modelo`, `check --json`, `traza …`) y conserva el plazo de 20 s, la lectura en hilos y la entrada por teclado. Si no hay binario, sigue con `python3` (solo en F1) y lo dice en el mensaje de error.

- [ ] **Step 1: Prueba que falla** en `pacto.rs`: `usa_el_binario_si_existe`. Con `PACTOCODE_PACTO` apuntando al binario de la Tarea 7 y `PATH` sin `python3`, abrir `ejemplos/gastos.pacto` da un modelo con la pieza `main` y sin error.
- [ ] **Step 2: Run** `cd pactocode/app && cargo test -p pactocode-nucleo usa_el_binario_si_existe`. Expected: FAIL.
- [ ] **Step 3: Implementar** `binario_pacto` y cambiar `prototipo`. `preparar.sh` copia `compilador/target/release/pacto` al paquete y fija `PACTOCODE_PACTO` en el servicio, en lugar de copiar `pacto/`.
- [ ] **Step 4: Run** `cargo test -p pactocode-nucleo`. Expected: PASS, también las pruebas que ya había.
- [ ] **Step 5: Comprobar en vivo:** `cargo build` y `systemctl --user restart pactocode`; abrir `ejemplos/gastos.pacto` en PactoCode y ejecutarlo. Expected: el mapa y la ejecución real salen como antes.
- [ ] **Step 6: Commit, push de la rama `pacto-en-rust` en `pactocode` y PR.**
