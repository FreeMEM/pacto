# Compilador F3.2: coma flotante — plan de implementación

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Pacto tiene `F32` y `F64` (IEEE 754, sin `fast-math`) en el comprobador, el intérprete y `pacto build`, y `bancos/` mide un cálculo numérico en `F64`.

**Architecture:** Los decimales entran como un literal nuevo (`Tk::Float`, `ExprK::Float`). El comprobador los trata como los enteros sin mezclarlos con ellos. El tipado añade `TN::Float(bits)`, el intérprete `Valor::Float(f64)` (un `F32` se redondea a `f32` tras cada operación) y la MIR operaciones sin comprobaciones (IEEE no falla), salvo pasar a entero. LLVM usa `double`/`float` con `fadd`/`fcmp` sin banderas. El texto de un decimal es `format!("{:?}")` de Rust en el intérprete y en `pacto-rt`.

**Tech Stack:** Rust 1.100, clang 21.

**Spec:** `docs/superpowers/specs/2026-12-18-compilador-rust-design.md`, regla 5: "`F32` y `F64` (IEEE 754, sin `fast-math`). Sin ellos no se puede medir ni usar trabajo numérico." Y la batería: "un cálculo numérico en `F64` (en F3, cuando haya coma flotante)".

## Decisiones de lenguaje (propuestas por Claude; Francisco las revisa en el PR)

- **Literal:** dígitos, `.` y dígitos (`1.5`, `0.25`), con exponente opcional (`1.0e-9`, `6.02e23`). `1.` y `.5` no son decimales, para que `0..3` siga siendo un rango. Sin tipo fijo vale `F64`; con un `F32` esperado, `F32`.
- **Operaciones:** `+ - * /` y `-x` entre decimales del mismo tipo; `%` no existe para decimales. Comparaciones IEEE (con `NaN`, todas falsas salvo `!=`). Dividir entre cero da `inf` o `NaN` y no para el programa.
- **Nada se mezcla sin decirlo:** sumar un entero y un decimal, o un `F32` y un `F64`, es E0707 con el arreglo "convierte con `.to_f64()`".
- **Métodos:**
  - En los enteros: `.to_f64()` y `.to_f32()`.
  - En los decimales: `.to_f64()`, `.to_f32()`, `.sqrt()`, `.abs()`, `.to_text()` y `.to_i64()`.
  - `.to_i64()` trunca hacia cero. Con `NaN` o fuera de rango para el programa con R0003 y el mensaje `el número {x:?} no cabe en I64`.
- **Texto:** `print` y `to_text` escriben el `{:?}` de Rust: `1.0`, `0.1`, `1e-7`, `inf`, `NaN`. Un `F32` se escribe como `f32`.
- **Patrones:** un decimal no puede ir en un patrón de `match`. Es un error de sintaxis, como hoy.
- **El prototipo de Python no los entiende.** Los programas con decimales viven en `compilador/oro/flotante/` y `bancos/`, fuera de lo que `oro/generar.sh` pasa por Python. El patio sigue siendo 0.1 hasta F4.

## Fuera de esta subfase

`Array[T, N]` pasa a F3.4, junto al efecto `alloc`, porque su razón de ser es no reservar memoria en el montón.

## Global Constraints

- "IEEE 754, sin `fast-math`": ni `fast`, ni `nnan`, ni `contract`, ni otras banderas en las operaciones de LLVM.
- El C de `bancos/` se compila con `-ffp-contract=off` para que haga las mismas operaciones IEEE que Pacto y Rust.
- Lo que ya compila no cambia: `python3 probar.py` (28 de 28) y los oros de `compilador/oro/casos` siguen pasando.
- Rama `compilador-f3-2` sobre `compilador-f3-1`; PR contra `main` que va después de #7. Sin commit ni push de lunes a viernes de 9:00 a 14:00 (Madrid).

## Review Focus

1. **`0..3` y `x.len()` tras un número**: el léxico no puede leer `0.` como decimal. Prueba: `rango_sigue_siendo_rango` (Tarea 1).
2. **`NaN` en comparaciones y en `to_i64`**: `NaN == NaN` es falso; `NaN.to_i64()` para con R0003 igual en el intérprete y en el ejecutable. Prueba: casos de `oro/flotante/especiales.pacto` (Tareas 2 y 3).
3. **`F32` que se redondea**: `0.1 + 0.2` en `F32` da lo mismo en el intérprete y en el ejecutable. Prueba: `oro/flotante/f32.pacto` (Tareas 2 y 3).
4. **Un decimal que llega donde se esperaba un entero**: un índice `l[1.0]`, un `for i in 0.0..3.0` o un argumento `U64`. E0707, no un fallo al ejecutar. Prueba: `decimal_no_sirve_de_entero` (Tarea 1).
5. **`demostrar` con decimales**: ningún intervalo para decimales, y `to_i64` nunca se da por demostrado. Prueba: `a_entero_no_se_quita` (Tarea 3).

---

### Task 1: Léxico, sintaxis y comprobador

**Files:**
- Modify: `compilador/sintaxis/src/lexico.rs` (`Tk::Float(f64)`), `ast.rs` (`ExprK::Float(f64)`, nombre `"float"`), `analizar.rs` (literal en expresiones), `formato.rs` (escribe el `{:?}`)
- Modify: `compilador/comprobar/src/tipos.rs` (`"F32"`, `"F64"` en los tipos del sistema; `floatlit()` y `es_floatlit()`, con `Display` "un número con decimales"; `es_flotante(n)`)
- Modify: `compilador/comprobar/src/expr.rs` (literal, `x_bin`, unario `-`, métodos), `lib.rs` (`compatible`, `is_copy`)
- Test: `compilador/comprobar/tests/flotante.rs` (crear)

**Interfaces:**
- Produces: `ExprK::Float(f64)`; `pub fn es_flotante(n: &str) -> bool` en `tipos.rs`; métodos `to_f64`, `to_f32`, `to_i64`, `sqrt` y `abs` en `metodo_valor` y `ret_metodo`. `to_f64` y `to_f32` valen en enteros y decimales. `to_i64` devuelve `I64`.

- [ ] **Step 1: Escribir las pruebas que fallan**

`tests/flotante.rs` lleva una ayuda `fn codigos(src) -> Vec<String>`, que da los códigos de error de `pacto_comprobar::comprobar` tras `pacto_sintaxis::analizar`, y estas pruebas:
- `decimales_bien`: un programa con `let x: F64 = 1.5; let y = x * 2.0 + 1.0e-3; let z: F32 = 0.5; let w = z / 2.0; let n = y.to_i64(); let r = (y.sqrt() + x.abs()).to_text(); let m = 3.to_f64() + x; let b = x < y;` da `[]`.
- `mezclar_es_e0707`: `1.5 + 1` da E0707; `F32 + F64`, E0707; `5.5 % 2.0`, E0707.
- `decimal_no_sirve_de_entero`: `l[1.0]`, `for i in 0.0..3.0 {}` y `f(2.0)` con `f(n: U64)` dan E0707 cada uno.
- `rango_sigue_siendo_rango`: `for i in 0..3 {}`, `let a = 1.5e3;` y `let b = 7.to_f64();` dan `[]`. Además, la lista de tokens de `0..3` es `Int(0)`, `..` e `Int(3)`.

- [ ] **Step 2: Run** `cd compilador && cargo test -p pacto-comprobar --test flotante` → Expected: FAIL (`1.5` es un error de sintaxis)
- [ ] **Step 3: Implementar.** Un literal decimal sin tipo es `FloatLit`: es compatible con `F32` y `F64` y se queda en `F64` si nada lo fija, como `IntLit` con `I64`. Los mensajes nuevos de E0707 son estos, con `{op}` la operación:
  - `"no se mezclan enteros y números con decimales: convierte con .to_f64()"`, con el arreglo `convertir`.
  - `"no se mezclan F32 y F64: convierte con .to_f64() o .to_f32()"`.
  - `"'%' no se usa con números con decimales"`.
- [ ] **Step 4: Run** `cd compilador && cargo test -p pacto-comprobar && cargo test -p pacto --test paridad` → Expected: verde (los oros de 0.1 no cambian)
- [ ] **Step 5: Commit** `git commit -am "Compilador F3.2: decimales en el léxico y el comprobador"`

---

### Task 2: Tipado e intérprete

**Files:**
- Modify: `compilador/comprobar/src/tipado.rs` (`TN::Float(u8)` con `bits` 32 o 64; `TK::Float(f64)`; las conversiones de los métodos)
- Modify: `compilador/ejecutar/src/valores.rs` (`Valor::Float(f64)`; texto con `{:?}`, y `F32` como `(x as f32)`)
- Modify: `compilador/ejecutar/src/lib.rs` (literal, aritmética, comparaciones, `-x` y los métodos)
- Create: `compilador/oro/flotante/{basico,f32,especiales}.pacto` y su `.esperado`
- Test: `compilador/pacto/tests/flotante.rs` (crear)

**Interfaces:**
- Consumes: `ExprK::Float`, `es_flotante` (Tarea 1).
- Produces: `TN::Float(u8)`, `TK::Float(f64)` y `Valor::Float(f64)`.

Cada operación de un `F32` en el intérprete se calcula en `f64` y se redondea con `as f32 as f64`. `to_i64` para con R0003 si el número es `NaN` o, truncado, no cabe en `I64`. El mensaje es `el número {x:?} no cabe en I64`.

- [ ] **Step 1: Escribir los programas y su resultado esperado**

Las cuentas esperadas se escriben a mano, comprobadas con Rust (`{:?}`):
- `basico.pacto`: imprime `1.5 * 2.0` (`3.0`), `1.0 / 3.0` (`0.3333333333333333`), `2.0.sqrt()` (`1.4142135623730951`), `(-2.5).abs()` (`2.5`), `7.9.to_i64()` (`7`), `(-7.9).to_i64()` (`-7`), `3.to_f64() / 2.0` (`1.5`) y `1.0e-7` (`1e-7`). Termina con código 0.
- `f32.pacto`: `let a: F32 = 0.1; let b: F32 = 0.2; out.print(a + b);` da `0.3` (en `f32`, `0.1 + 0.2` da `0.3`), y `out.print((a + b).to_f64())` da `0.30000001192092896`.
- `especiales.pacto`: `1.0 / 0.0` (`inf`), `0.0 / 0.0` (`NaN`), `n == n` con `n` `NaN` (`false`), `n != n` (`true`) y, por último, `n.to_i64()`, que para con R0003 (código 3) en la línea y columna del `.to_i64()`.

El formato de `.esperado` es el de `oro/nativo/enteros.esperado`. Si un valor escrito a mano no coincide con lo que da Rust, manda Rust: corrige el `.esperado` y apúntalo en el registro.

- [ ] **Step 2: Escribir la prueba que falla**

`tests/flotante.rs`: `interprete_da_lo_esperado` ejecuta `pacto run` sobre cada programa de `compilador/oro/flotante/` y compara stdout, stderr y código con su `.esperado`, con la misma ayuda `esperado()` que `nativo.rs`.

- [ ] **Step 3: Run** `cd compilador && cargo test -p pacto --test flotante` → Expected: FAIL
- [ ] **Step 4: Implementar el tipado y el intérprete**
- [ ] **Step 5: Run** `cd compilador && cargo test --no-fail-fast` → Expected: verde
- [ ] **Step 6: Commit** `git commit -am "Compilador F3.2: decimales en el tipado y el intérprete"`

---

### Task 3: MIR, LLVM y runtime

**Files:**
- Modify: `compilador/mir/src/lib.rs`:
  - `Const::Float(f64, u8)`;
  - `Valor::AritF(&'static str, Op, Op, u8)`, `Valor::NegF(Op, u8)`, `Valor::AFlot(Op, TN, u8)` (de entero o decimal a decimal) y `Valor::AEntero(Op, u8)` (de decimal a `I64`, tras su comprobación);
  - `Check::AEntero { v: Op, bits: u8, pos: Pos }`.
  - `Valor::Cmp` ya lleva el `TN`.
- Modify: `compilador/mir/src/bajar.rs`, `mostrar.rs`, `demostrar.rs` (`Check::AEntero` es `"desbordamiento"`; nunca se demuestra)
- Modify: `compilador/llvm/src/{funcion,tipos,checks,lib}.rs`:
  - `double`/`float`, `fadd`/`fsub`/`fmul`/`fdiv`/`fneg` y `fcmp` (`oeq`, `une`, `olt`, `ole`, `ogt`, `oge`), sin banderas;
  - `sitofp`/`uitofp`/`fpext`/`fptrunc`;
  - `@llvm.sqrt.*`, `@llvm.fabs.*`;
  - la comprobación de `AEntero`: no es `NaN` y está en `[-2^63, 2^63)` antes de `fptosi`.
- Modify: `compilador/rt/src/texto.rs`: `pacto_flotante_texto(x: f64, bits: u32, sal: *mut Texto)` y `pacto_trampa_a_entero(x: f64, bits: u32, linea, columna, funcion)` con el mensaje del intérprete.
- Test: `compilador/pacto/tests/flotante.rs` y `compilador/mir/tests/demostrar.rs`

**Interfaces:**
- Consumes: `TN::Float(u8)` y `TK::Float(f64)` (Tarea 2).

- [ ] **Step 1: Escribir las pruebas que fallan**
  - En `tests/flotante.rs`, `compilado_da_lo_esperado`: compila cada programa de `oro/flotante/` con `pacto build` y compara con su `.esperado`, como `interprete_da_lo_esperado`.
  - En `mir/tests/demostrar.rs`, `a_entero_no_se_quita`: en `fn f(x: F64) -> I64 { x.to_i64() }` queda `check aentero`.
  - En `tests/flotante.rs`, `sin_fast_math`: el `.ll` de `basico.pacto` (`--emit-llvm`) tiene `fadd double` o `fmul double`, y ninguna línea con ` fast `, `nnan`, `ninf`, `contract` ni `reassoc`.
- [ ] **Step 2: Run** `cd compilador && cargo test -p pacto --test flotante && cargo test -p pacto-mir --test demostrar a_entero` → Expected: FAIL
- [ ] **Step 3: Implementar**
- [ ] **Step 4: Run** `cd compilador && cargo build --release -p pacto-rt --target x86_64-unknown-linux-gnu && cargo build --release -p pacto-rt --target aarch64-unknown-linux-gnu && cargo test --no-fail-fast` → Expected: verde, también ARM64 bajo qemu. Para que ARM64 compare también los decimales, `aarch64_da_lo_mismo` recorre `oro/flotante/` como los demás programas.
- [ ] **Step 5: Run** AddressSanitizer sobre `oro/flotante/*.pacto` (`PACTO_CLANG="-fsanitize=address -g"`, `PACTO_RT_CONTAR=1`) → Expected: sin errores; las reservas vivas, solo en `especiales` (que para con R0003)
- [ ] **Step 6: Commit** `git commit -am "Compilador F3.2: decimales en la MIR, LLVM y el runtime"`

---

### Task 4: La prueba numérica, cifras y documentación

**Files:**
- Create: `bancos/mandel/mandel.pacto`, `mandel.c`, `mandel_afinado.c` y `mandel.rs`
- Modify: `bancos/medir.sh` (entrada `mandel`; `-ffp-contract=off` en todo el C), `bancos/README.md`, `bancos/RESULTADOS.md`
- Modify: `docs/especificacion-pacto-0.1.md` (apartado "Números con decimales (solo en el compilador de Rust)"), `CLAUDE.md` (F3.2 hecha)

La prueba cuenta los puntos de una malla de 1200 × 800 sobre `[-2, 0.5] × [-1, 1]` que no escapan en 500 iteraciones. Las cuatro versiones hacen las mismas operaciones en el mismo orden:
- `cr = -2.0 + i * (2.5 / 1200)` y `ci = -1.0 + j * (2.0 / 800)`, con `i` y `j` convertidos a `F64`;
- en cada vuelta, `zr2 = zr*zr`, `zi2 = zi*zi`; si `zr2 + zi2 > 4.0` escapa; `zi = 2.0*zr*zi + ci` y `zr = zr2 - zi2 + cr`.

La salida es un número entero. La versión afinada en C usa `-O3`; el algoritmo es el mismo, sin vectorizar a mano.

- [ ] **Step 1: Escribir las cuatro versiones**
- [ ] **Step 2: Run** `bash bancos/medir.sh` con la máquina tranquila (carga por debajo de 1,2) → Expected: las cuatro dan el mismo número y `RESULTADOS.md` lleva la fila `mandel`
- [ ] **Step 3: Documentación**
- [ ] **Step 4: Run** `cd compilador && cargo test --no-fail-fast && cargo clippy --all-targets -- -D warnings` y `python3 probar.py` → Expected: todo en verde, 28 de 28
- [ ] **Step 5: Commit y PR** contra `main`, que va después de #7
