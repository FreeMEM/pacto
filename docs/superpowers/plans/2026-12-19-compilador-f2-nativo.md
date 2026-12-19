# Compilador de Pacto, fase F2 (nativo): plan de implementación

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `pacto build` convierte un programa de Pacto 0.1 en un ejecutable nativo para x86-64 y ARM64 que da lo mismo que el intérprete y que, con todas sus comprobaciones, queda a ≤ 1,25× del tiempo de C (`clang -O2`) en la batería `bancos/`.

**Architecture:** Un paso de tipado completa el tipo de cada expresión; la MIR baja el AST tipado a bloques con lugares, movimientos, banderas de liberación y **cada comprobación como instrucción** (`Check`); `pacto-llvm` escribe LLVM IR en texto y `clang -O2` lo enlaza con `pacto-rt`, una biblioteca estática en Rust (texto, listas, llaves sobre el sistema, trampas). El intérprete sigue sobre el AST (decisión de F1).

**Tech Stack:** Rust 1.100 (edición 2024), clang 21 (`-O2`, `--target`), `libc` (para `openat2`), `qemu-aarch64` para probar ARM64.

**Spec:** `docs/superpowers/specs/2026-12-18-compilador-rust-design.md` (fase F2). Lenguaje: `docs/especificacion-pacto-0.1.md`.

## Global Constraints

- Parte de la rama `compilador-f1` (PR #4 sin fusionar); la rama es `compilador-f2` y va en su propio PR.
- F2 no cambia el lenguaje: Pacto 0.1, también "leer un campo copia". Las reglas 1 a 7 de la semántica 0.2 son de F3.
- Antiobjetivo: nada de comportamiento indefinido. Sin `nsw`/`nuw`/`inbounds`, sin `fast-math`; todo desbordamiento e índice se comprueba (`llvm.*.with.overflow` y comparación) y falla con su trampa.
- El compilador no enlaza LLVM: escribe IR en texto y llama a `clang`. `clang` es dependencia opcional: sin él, `pacto build` lo dice y sale con 2; las demás órdenes no cambian.
- Mismos códigos de salida que `pacto run`: 0 bien, 1 `main` devolvió `Err` (con "main terminó con error: …" en la salida de errores), 3 fallo en ejecución (con el diagnóstico en texto, como `run`).
- Las órdenes de F1 dan los mismos bytes que antes: los oros de F1 siguen pasando sin regenerarse.
- Licencia `MIT OR Apache-2.0` en cada `Cargo.toml`. Flujo de Francisco: rama y PR, sin push a main; sin commit ni push de lunes a viernes de 9:00 a 14:00 (Madrid).

## Decisiones de diseño (de Claude, para este plan)

- **Enteros.** Cada operación se calcula en el tipo de la expresión y se comprueba ahí (`llvm.sadd.with.overflow.i8`…); el tipo lo pone el tipado (un literal solo es `I64`). Al fallar, la rama fría calcula el valor exacto en `i128` y la trampa dice `desbordamiento: {v} se sale del rango de {T} ({lo}..{hi})`. En el intérprete 0.1 los intermedios pueden salirse del tipo si vuelven antes de una frontera: esa diferencia se acepta y se documenta (la especificación 0.2 la fija en F3, como ya dice la regla 6 del diseño). En `fallos/f13` coinciden mensaje y posición.
- **Propiedad.** Valores propios con movimientos; cada local que necesita liberarse lleva una bandera (`alloca i1`) que se pone al iniciarlo y se quita al moverlo, y se libera al salir de su ámbito, en `return` y en `?` si la bandera sigue puesta. LLVM quita las banderas que sobran. Se copia a fondo (`copy_T`) solo donde el intérprete hace `deepcopy`: `let` y asignación desde un campo o un índice, y `old(...)`.
- **Vistas.** La variable de un `for` sobre una lista, las variables de un patrón de `match` y los parámetros `ref` son vistas (no se liberan). Consumir una vista la copia a fondo.
- **Representación.** `Text` = `{ptr, len, cap}` en UTF-8 (`len()` cuenta puntos de código, como Python); `List[T]` = `{ptr, len, cap}` de elementos `T` en línea; registros = `struct`; `Option`, `Result` y enumeraciones = etiqueta `i32` + carga; llaves: `Console`/`Clock` = `{}`, `FsRead`/`FsWrite` = descriptor de la carpeta (`i32`).
- **Llaves de disco nativas** con `openat2(fd_carpeta, ruta, RESOLVE_BENEATH)`: `EXDEV` (ruta absoluta, `..` que sale, enlace hacia fuera) → `Denied`; `ENOENT` → `NotFound`; otro error → `Invalid(strerror)`; `restrict` fuera → trampa R0007 `restrict no puede salir de la carpeta de la llave`. `list` ordena los nombres. Cierra la carrera que el intérprete tiene entre resolver y abrir.
- **El ejecutable** acepta `--root CARPETA` (por defecto `.`) y `--deny LLAVE`, como `pacto run`, y lee el teclado de su entrada estándar. La salida estándar va con búfer y se vacía al leer del teclado, al salir y antes de una trampa.
- **Recursión:** un contador de llamadas para con R0009 a las 2000 anidadas, con el mensaje del intérprete. **R0010** no existe en nativo (como `run` sin `--limite`).
- **Lo que el tipado no resuelve** (p. ej. `let xs = []` sin anotación ni uso que lo fije) es un error solo de `build`: E0901 `tipo_sin_resolver`, `no sé de qué tipo es esta expresión: anótalo` con arreglo `anotar_tipo`.

## Review Focus

1. **Liberar dos veces o nunca:** movimientos dentro de `if`/`match`/bucles, `return` y `?` a mitad de un ámbito, y vistas consumidas. → `nativo/propiedad.pacto` en la Tarea 4, ejecutado bajo `valgrind` si está instalado y con un contador de reservas vivas en `pacto-rt` (`PACTO_RT_CONTAR=1` imprime las vivas al salir; deben ser 0).
2. **Desbordamiento en cada anchura:** `U8 255+1`, `I8 -128 - 1`, `I64::MIN / -1`, `U64` máximo `* 2`, `%` con negativos, división por cero. → `nativo/enteros.pacto` en la Tarea 5, comparado con el intérprete salvo el caso documentado de intermedios.
3. **Llaves de disco:** `../secreto.txt`, ruta absoluta, enlace hacia fuera (`f14`), `restrict("..")`, leer una carpeta (`Invalid("Is a directory")`), escribir con `FsRead` imposible. → los oros de `f12`, `f14`, `extra/disco.pacto` y `extra/restrict_fuera.pacto` compilados, en la Tarea 6.
4. **Texto no ASCII:** `len()`, `to_upper`, `split`, `lines` (con `\r\n`), `trim` y `parse_int` con acentos y emoji. → `extra/metodos.pacto` y `extra/columna_utf8.pacto` compilados, en la Tarea 6.
5. **Sin teclado y con teclado:** `read_line` con la entrada cerrada da `None`; con datos, los lee, también tras un `print` sin salto que debe verse antes. → `saludo.pacto` con y sin entrada en la Tarea 6.

---

### Task 1: Tipado completo

**Files:**
- Modify: `compilador/sintaxis/src/ast.rs` (campo `id: u32` en `Expr`, único por programa), `compilador/sintaxis/src/analizar.rs` (lo asigna)
- Create: `compilador/comprobar/src/tipado.rs`
- Test: `compilador/comprobar/tests/tipado.rs`

**Interfaces:**
- Consumes: `pacto_sintaxis::ast::*`, `pacto_comprobar::tipos::{Ty, from_node}`.
- Produces: `pub struct Tipado { pub tipos: Vec<Ty> /* por Expr::id */, pub locales: HashMap<(String /*fn*/, String /*var*/, Pos), Ty> }` y `pub fn tipar(p: &Programa) -> Result<Tipado, Vec<Diag>>`. Solo se llama con programas que `comprobar` acepta. Tipos concretos siempre: sin `IntLit` (pasa a `I64` salvo que el contexto pida otro entero) y sin argumentos desconocidos.

- [ ] **Step 1: Pruebas que fallan** en `tests/tipado.rs`: `tipa_todos_los_validos` (cada programa de `ejemplos/` y de `compilador/oro/extra/` sin errores de `check` da `Ok`, y ningún `Ty` del resultado lleva `IntLit` ni `None`); `literal_toma_el_tipo_del_contexto` (`let x: U8 = 200;` → el `200` es `U8`; `f(7)` con `f(a: U16)` → `U16`); `lista_vacia_sin_pista_es_e0901` (`let xs = []; out.print(xs.len().to_text());` → `Err` con un diagnóstico E0901 en la línea del `[]`).
- [ ] **Step 2: Run** `cd compilador && cargo test -p pacto-comprobar --test tipado`. Expected: FAIL (no existe `tipar`).
- [ ] **Step 3: Implementar** `tipar` como un recorrido bidireccional: el tipo esperado baja de anotaciones, parámetros, campos, `push` y retornos; el tipo calculado sube. Reutiliza las reglas de `expr.rs` (retorno de métodos, `Option`/`Result`, rangos `a..b`). E0901 con el mensaje y el arreglo de "Decisiones de diseño".
- [ ] **Step 4: Run** lo mismo y `cargo test -p pacto --test paridad` (los oros siguen iguales). Expected: PASS.
- [ ] **Step 5: Commit** "Compilador F2: tipado completo".

### Task 2: La MIR

**Files:**
- Create: `compilador/mir/` (crate `pacto-mir`): `src/lib.rs` (tipos de datos), `src/bajar.rs` (AST tipado → MIR), `src/mostrar.rs` (texto legible para pruebas)
- Test: `compilador/mir/tests/bajar.rs`

**Interfaces:**
- Consumes: `Programa`, `Tipado` (Tarea 1).
- Produces:
  - `pub struct Mir { pub funciones: Vec<FuncionMir>, pub tipos: Vec<TipoMir> }`; `FuncionMir { nombre, params: Vec<(Local, Modo)>, ret: TipoId, locales: Vec<LocalMir { tipo: TipoId, libera: bool }>, bloques: Vec<Bloque>, pos }`.
  - `Bloque { instr: Vec<Instr>, fin: Fin }`; `Fin = Salta(b) | Si(op, b1, b2) | Devuelve(op) | Segun(op, Vec<(i32, b)>, b)`.
  - `Instr = Asigna(Lugar, Valor) | Bandera(Local, bool) | Libera(Local) | Check(Check) | Efecto(LlamadaLlave)`; `Lugar = Local + proyecciones (campo, índice, variante)`; `Valor = Usa(Op) | Mueve(Lugar) | Copia(Lugar) | Bin(op, Op, Op) | Llama(fn, Vec<Op>) | Construye(...) | Metodo(...)`.
  - `pub enum Check { Desborde { op, tipo, a, b, pos }, Indice { lista, i, pos }, DivCero { pos }, Rango { valor, tipo, pos }, Refinado { tipo, valor, pos }, Requires { fn, cond, frase, pos }, Ensures { fn, cond, frase, resultado, pos }, Recursion { pos } }` — cada una con la posición y los datos para el mensaje exacto del intérprete.
  - `pub fn bajar(p: &Programa, t: &Tipado) -> Mir` y `pub fn mostrar(m: &Mir) -> String`.

- [ ] **Step 1: Pruebas que fallan** en `tests/bajar.rs`, comparando `mostrar` con texto esperado escrito en la prueba: `suma_u8_lleva_check_desborde` (`fn add(a: U8, b: U8) -> U8 { a + b }` contiene `check desborde + U8`); `indexar_lleva_check_indice`; `requires_y_ensures_son_checks` (nivel 1) y `nivel0_sin_contratos`; `mover_quita_la_bandera` (`let t = "a"; g(t);` → `bandera t = falso` antes de la llamada y `libera t` solo si la bandera sigue); `leer_campo_copia` (`let x = r.campo;` → `copia`); `vista_de_for_no_se_libera`.
- [ ] **Step 2: Run** `cargo test -p pacto-mir`. Expected: FAIL.
- [ ] **Step 3: Implementar** `bajar` siguiendo "Decisiones de diseño" (propiedad, vistas, copias, contratos según `nivel`, `old` copiado al entrar, `?` y `return` liberando lo vivo) y `mostrar`.
- [ ] **Step 4: Run** `cargo test -p pacto-mir`. Expected: PASS.
- [ ] **Step 5: Commit** "Compilador F2: MIR con las comprobaciones como instrucciones".

### Task 3: pacto-rt

**Files:**
- Create: `compilador/rt/` (crate `pacto-rt`, `crate-type = ["staticlib", "rlib"]`, dependencia `libc`): `src/lib.rs`, `src/texto.rs`, `src/lista.rs`, `src/llaves.rs`, `src/trampa.rs`, `src/arranque.rs`
- Test: pruebas unitarias en cada módulo (`cargo test -p pacto-rt`)

**Interfaces:**
- Produces (todas `#[unsafe(no_mangle)] pub extern "C"`, prefijo `pacto_`), con `Texto = #[repr(C)] { ptr: *mut u8, len: usize, cap: usize }` y `Lista` igual con `ptr` de elementos:
  - Memoria y listas: `pacto_reserva(n) -> *mut u8`, `pacto_libera(p, n)`, `pacto_lista_crece(l: *mut Lista, tam_elem)`; el camino rápido de `push`/`len`/índice lo escribe la Tarea 4 en el IR.
  - Texto: `pacto_texto_lit(ptr, len) -> Texto`, `pacto_texto_concat`, `pacto_texto_len_chars`, `pacto_texto_split(t, sep, *mut Lista)`, `pacto_texto_lines`, `pacto_texto_trim`, `pacto_texto_upper`, `pacto_texto_contains`, `pacto_texto_starts_with`, `pacto_texto_parse_int(t, *mut i64) -> i32` (0 None, 1 Some, 2 desborde con el texto exacto para R0003), `pacto_texto_de_entero(i128) -> Texto`, `pacto_texto_cmp`, `pacto_texto_libera`.
  - Llaves: `pacto_print(Texto)`, `pacto_read_line(*mut Texto) -> bool`, `pacto_now_ms() -> i64`, `pacto_restrict(fd, Texto, linea, col, fn) -> i32`, `pacto_read_text(fd, Texto, *mut Resultado)`, `pacto_list(fd, Texto, *mut Resultado)`, `pacto_write_text(fd, Texto, Texto, *mut Resultado)`; `Resultado` = etiqueta (`0` Ok, `1` NotFound, `2` Denied, `3` Invalid) más su carga.
  - Trampas: `pacto_trampa(codigo, tipo, mensaje: Texto, linea, col, fn: Texto) -> !` (vacía la salida, imprime el diagnóstico como `salida::texto` con la línea del fuente, que va incrustado en el ejecutable, y sale con 3); `pacto_error_main(Texto) -> !` (sale con 1).
  - Arranque: `pacto_arranque(argc, argv, fuente: Texto, llaves: *const u8 /*kinds de main*/, n, salida: *mut i32 /*fds*/) -> i32` lee `--root`/`--deny`, abre la carpeta con `O_PATH|O_DIRECTORY`, y aplica `--deny` (R0007 `el sistema no concede la llave {kind}` en la posición del parámetro).
  - `PACTO_RT_CONTAR=1`: al salir, `reservas vivas: N` en la salida de errores.

- [ ] **Step 1: Pruebas que fallan**: `len_cuenta_puntos_de_codigo` ("ñandú🙂" → 6); `lines_como_python` (`"a\r\nb\n\nc"` → `["a","b","","c"]`); `parse_int_como_python` (`" -12 "` → Some(-12), `"1_0"` → Some(10), `"x"` → None, `"99999999999999999999"` → desborde); `read_text_no_sale` (carpeta temporal con enlace hacia fuera: `Denied`; `"../x"` → `Denied`; `"/etc/passwd"` → `Denied`; una carpeta → `Invalid("Is a directory")`); `restrict_fuera_es_error`; `list_ordena`.
- [ ] **Step 2: Run** `cargo test -p pacto-rt`. Expected: FAIL.
- [ ] **Step 3: Implementar.** Las reglas de texto son las de `pacto_ejecutar` (reutiliza `py::splitlines`, `es_espacio`, `parse_int`): mismas salidas que el intérprete.
- [ ] **Step 4: Run** `cargo test -p pacto-rt`. Expected: PASS.
- [ ] **Step 5: Commit** "Compilador F2: biblioteca de ejecución pacto-rt".

### Task 4: MIR → LLVM IR y `pacto build`

**Files:**
- Create: `compilador/llvm/` (crate `pacto-llvm`): `src/lib.rs`, `src/tipos.rs` (TipoMir → tipo LLVM; `show_T`, `copy_T`, `drop_T`, `eq_T`, `cmp_T` generados), `src/funcion.rs`, `src/checks.rs`
- Modify: `compilador/pacto/src/main.rs` (orden `build`), USO
- Create: `compilador/pacto/tests/nativo.rs`, `compilador/oro/nativo/propiedad.pacto`

**Interfaces:**
- Consumes: `Mir` (Tarea 2), símbolos de `pacto-rt` (Tarea 3).
- Produces: `pub fn generar(m: &Mir, fuente: &str, archivo: &str, destino: Destino) -> String` (el `.ll`); `pub enum Destino { X86_64, Aarch64 }` con su triple (`x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`). Orden: `pacto build programa.pacto [-o SALIDA] [--target x86_64|aarch64] [--emit-llvm]`: comprueba (errores como `check`, salida 1), tipa (E0901, salida 1), genera, y llama a `clang -O2 --target=<triple> prog.ll <libpacto_rt.a> -o SALIDA` (más `-lm -ldl -lpthread`). `libpacto_rt.a` se busca en `PACTO_RT`, junto al binario `pacto` y en `target/<triple>/release/`; si falta, lo dice con la orden que lo construye. Sin `-o`, el nombre del fichero sin `.pacto`.
- Checks: `Desborde` → `llvm.{s,u}{add,sub,mul}.with.overflow.iN` y rama fría a la trampa; `Indice` → `icmp ult`; nada de `nsw`, `nuw` ni `inbounds`.

- [ ] **Step 1: Prueba que falla** en `tests/nativo.rs`: `hola_compilado` (compila `ejemplos/hola.pacto` y su salida es la del oro `run`); `propiedad_sin_fugas` (compila `oro/nativo/propiedad.pacto`, que mueve en `if`, `match`, bucles, `return` a mitad y `?`, y consume vistas; con `PACTO_RT_CONTAR=1` acaba en `reservas vivas: 0`; si hay `valgrind`, también sin errores). Las pruebas que necesitan `clang` lo dicen y fallan si no está (no se saltan en silencio).
- [ ] **Step 2: Run** `cargo test -p pacto --test nativo`. Expected: FAIL.
- [ ] **Step 3: Implementar** `generar` y la orden `build`.
- [ ] **Step 4: Run** lo mismo. Expected: PASS.
- [ ] **Step 5: Commit** "Compilador F2: pacto build con LLVM vía clang".

### Task 5: Enteros y contratos nativos

**Files:**
- Create: `compilador/oro/nativo/enteros.pacto`, `compilador/oro/nativo/enteros.esperado` (stdout, stderr y código esperados)
- Modify: `compilador/pacto/tests/nativo.rs`

- [ ] **Step 1: Prueba que falla**: `enteros_en_cada_anchura` — `enteros.pacto` ejecuta casos que no fallan (`%` con negativos, división truncada, `I64::MIN + 1`, `U64` máximo) e imprime sus valores, y luego uno que desborda; el ejecutable da exactamente `enteros.esperado`. `fallos_en_ejecucion_como_el_interprete` — `f09`, `f10`, `f11`, `f13` y `f15` compilados dan el stdout, stderr y código de su oro `run`.
- [ ] **Step 2: Run** `cargo test -p pacto --test nativo enteros fallos`. Expected: FAIL hasta que los mensajes cuadren.
- [ ] **Step 3: Ajustar** los mensajes de las trampas (R0001, R0002, R0003, R0005, R0006, R0009) para que digan lo mismo que el intérprete, con los valores escritos por `show_T`.
- [ ] **Step 4: Run**. Expected: PASS.
- [ ] **Step 5: Commit** "Compilador F2: enteros, contratos y trampas como el intérprete".

### Task 6: Paridad de los ejemplos

**Files:**
- Modify: `compilador/pacto/tests/nativo.rs`

- [ ] **Step 1: Prueba que falla**: `ejemplos_dan_lo_mismo_que_el_interprete` recorre todos los casos de `compilador/oro/casos/` que tienen `run` con código 0, 1 o 3 y cuyo programa pasa `check`, los compila, los ejecuta con los mismos argumentos (`--root`, `--deny`) y la misma entrada, y compara stdout, stderr y código con el oro. Lista en la prueba, con su motivo, los casos que difieren a propósito (solo los de "intermedios que salen del tipo" y R0010); cualquier otro distinto falla.
- [ ] **Step 2: Run** `cargo test -p pacto --test nativo ejemplos`. Expected: FAIL con la lista de casos distintos.
- [ ] **Step 3: Arreglar** hasta que solo queden los de la lista.
- [ ] **Step 4: Run**. Expected: PASS.
- [ ] **Step 5: Commit** "Compilador F2: los programas compilados dan lo mismo que el intérprete".

### Task 7: ARM64

**Files:**
- Modify: `compilador/pacto/tests/nativo.rs`, `CLAUDE.md`

Necesita la libc de aarch64 para enlazar y `qemu-aarch64` para ejecutar. En Ubuntu: `sudo apt install gcc-aarch64-linux-gnu libc6-dev-arm64-cross qemu-user` (lo instala Francisco). El runtime se compila con `cargo build --release -p pacto-rt --target aarch64-unknown-linux-gnu` (el destino de Rust ya está instalado), y `clang` enlaza con `--target=aarch64-linux-gnu --sysroot=/usr/aarch64-linux-gnu -fuse-ld=lld`.

- [ ] **Step 1: Prueba que falla**: `aarch64_da_lo_mismo` repite la prueba de la Tarea 6 con `--target aarch64`, ejecutando con `qemu-aarch64 -L /usr/aarch64-linux-gnu`. Sin `qemu-aarch64` o sin la libc, la prueba falla diciendo qué paquete falta (no se salta en silencio); `probar.py` la cuenta solo si están.
- [ ] **Step 2: Run** `cargo test -p pacto --test nativo aarch64`. Expected: FAIL.
- [ ] **Step 3: Implementar** el destino en `build` (triple, sysroot, `lld`) y la búsqueda de `libpacto_rt.a` por triple.
- [ ] **Step 4: Run**. Expected: PASS.
- [ ] **Step 5: Commit** "Compilador F2: destino ARM64".

### Task 8: La batería `bancos/` y la meta de ≤ 1,25×

**Files:**
- Create: `bancos/csv/` (`suma.pacto`, `suma.c`, `suma_afinado.c`, `suma.rs`), `bancos/ordenar/` (lo mismo: ordenar 200 000 registros `{nombre: Text, importe: U64}` por importe con el mismo algoritmo, ordenación por mezcla escrita a mano en las cuatro versiones, porque 0.1 no trae `sort`), `bancos/palabras/` (contar cuántas líneas de un texto largo contienen cada una de 50 palabras), `bancos/datos.sh` (genera los datos de entrada, deterministas, con `awk`), `bancos/medir.sh` (compila todo, comprueba que las cuatro versiones dan la misma salida, mide la mediana de 5 ejecuciones con `/usr/bin/time` y escribe `bancos/RESULTADOS.md` con la máquina, la fecha, los tiempos y la razón Pacto/C), `bancos/README.md`
- Modify: `compilador/llvm/` y `compilador/rt/` según lo que pida la medida

- [ ] **Step 1: Run** `bancos/medir.sh`. Expected: las cuatro versiones de cada prueba dan la misma salida; se apunta la primera razón Pacto/C (sin meta todavía).
- [ ] **Step 2: Mejorar** lo que diga el perfil (`perf` si está), sin quitar ninguna comprobación: camino rápido de `push`, índice y `len` en el IR (sin llamar al runtime), sin copias de más al pasar `ref`, búfer de salida, `Text` y `List` sin reservas al leer.
- [ ] **Step 3: Run** `bancos/medir.sh`. Expected: cada prueba a ≤ 1,25× de `C -O2`; si alguna no llega, lo dice `RESULTADOS.md` con su causa y lo que la resolverá en F3, y el PR lo cuenta.
- [ ] **Step 4: Commit** "Compilador F2: batería bancos/ y sus cifras".

### Task 9: Documentación y rama

**Files:**
- Modify: `CLAUDE.md` (orden `pacto build`, `bancos/`, F2 hecha, ARM64 y sus paquetes), `probar.py` (cuenta `cargo test`, que ya incluye las pruebas nativas)

- [ ] **Step 1: Run** `cd compilador && cargo test && cargo clippy --all-targets -- -D warnings`. Expected: todo PASS, sin avisos.
- [ ] **Step 2: Run** `python3 probar.py`. Expected: "27 de 27 casos correctos".
- [ ] **Step 3: Commit, push de `compilador-f2` y PR** (fuera del horario de 9:00 a 14:00 entre semana), que diga que va después de #4.
