# Compilador F3.4: Pacto 0.2 (efecto `alloc`, `Array[T, N]`, lo que Pacto sabe a LLVM) — plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Cerrar F3: reservar memoria pasa a ser un efecto (`alloc`), hay arrays de tamaño fijo en la pila, el compilador le dice a LLVM que lo prestado con `ref` no cambia, la especificación 0.2 recoge todo F3 y la batería, reescrita en 0.2, cumple la meta (media geométrica < 1,0× del C normal, ninguna prueba > 1,05×).

**Architecture:** `alloc` es un efecto sin llave: el comprobador lo marca como usado en cada operación que reserva (lista no vacía, `push`, `+` de textos, `to_text`, `.copy()`, `lines`/`split`, los métodos de llave que devuelven un texto o una lista nuevos y las llamadas a funciones con `alloc`), y las reglas de efectos que ya existen (E0201, W0201, efectos en contratos) hacen el resto. `Array[T, N]` es un tipo nuevo del comprobador, el tipado, la MIR y LLVM (`[N x T]` en la pila), solo de elementos que se copian. La velocidad sale de marcar en LLVM las lecturas de la cabecera de una lista prestada con `ref` como invariantes (`!invariant.load`): hoy LLVM las relee en cada vuelta porque no sabe que escribir en otra lista no las cambia.

**Tech Stack:** Rust (workspace `compilador/`), LLVM como texto y `clang -O2`, `pacto-rt`.

**Spec:** `docs/superpowers/specs/2026-12-18-compilador-rust-design.md`, "Semántica nueva para la velocidad", reglas 3, 4 y 7, y la fila F3 de "Fases" ("los bucles calientes quedan sin `alloc` y sin comprobaciones restantes"). Subfase F3.4 del reparto en `docs/superpowers/plans/2026-12-19-compilador-f3-1-comprobaciones.md`.

## Lo que medí antes de escribirlo (2026-12-20, carga < 1)

- `ordenar` (1,22× de C): crear los 200 000 registros cuesta lo mismo en Pacto y en C (24 ms). Los 11 ms de más están en `mezcla`. En el LLVM optimizado, el bucle interior vuelve a cargar en cada vuelta el puntero de `de` y la longitud de `regs` (la cabecera de una lista prestada), porque la escritura `a[k] = ...` podría tocarlas según LLVM. C las tiene en variables locales.
- `palabras` (1,06×): `contains` ya va con SSE2. El recorrido `for l in lineas` relee la cabecera igual.
- perf no está permitido en esta máquina (`perf_event_paranoid` = 4): se mide por fases.

## Decisiones de lenguaje (Francisco las revisa en el PR)

1. **`alloc` es un efecto sin llave.** Se declara como los demás (`effects { alloc }`), lo pide toda función que reserve memoria en el montón o llame a una que la reserve (E0201, con el arreglo "añade alloc a effects") y, si se declara sin usarse, avisa W0201. Una función sin `alloc` no reserva memoria; PactoCode puede decir "no reserva memoria" de toda función que no lo declare.
2. **Qué reserva:** una lista literal no vacía, `push`, `+` entre textos, `to_text`, `.copy()` de algo que no se copia solo, `lines` y `split` (la lista de vistas; `trim` no), y los métodos de llave que devuelven un texto o una lista nuevos (`read_text`, `list`, `read_line`). No reserva: `[]`, mover, prestar, construir registros y variantes, `pop`, `len`, `contains`, `trim`, leer.
3. **Escribir un número con una llave no reserva.** `out.print(n)` con un entero o un decimal se escribe desde la pila (función nueva del runtime), así que `main` solo pide `alloc` si de verdad construye textos o listas.
4. **Al pararse por un fallo** (trampa, `Err` en `main`) el runtime puede reservar para el mensaje: el programa ya se está acabando, y no cuenta.
5. **El prototipo de Python aprende el nombre `alloc`** (lo acepta y nunca avisa W0201 por él), para que los programas compartidos (`ejemplos/`, `fallos/`, `compilador/oro/extra/`) se escriban con `alloc` y sigan dando lo mismo en los dos. Es un cambio de tres líneas en `pacto/tipos.py`, `pacto/comprobador.py` y `pacto/modelo.py`; el prototipo no comprueba la regla.
6. **`Array[T, N]`**: `N` es un número escrito; `T`, un tipo que se copia solo (enteros, decimales, `Bool` y registros solo de ellos). Se crea con una lista literal de exactamente `N` elementos o con `Array.fill(v)` (todos iguales). Se lee y escribe con `a[i]` (comprobado, o quitado si se demuestra: la longitud es `N`), `a.len()` da `N` y `for x in a` lo recorre. Vive en la pila: no pide `alloc`. No se copia solo: se mueve, se presta (`ref`, `mut`) o se copia con `.copy()`. Solo lo entiende el compilador de Rust.
7. **La especificación 0.2** (`docs/especificacion-pacto-0.2.md`) recoge la 0.1 más F3 entero (comprobaciones demostradas, `F32`/`F64`, vistas y regiones, sin copias escondidas, `alloc`, `Array`, niveles). La 0.1 queda como historia, con una línea al principio que remite a la 0.2. CLAUDE.md pasa a decir que la 0.2 es la fuente de verdad del compilador de Rust.

## Global Constraints

- Sin Python en el compilador. Todo en Rust, dentro de `compilador/`. En el prototipo, solo la decisión 5.
- Paridad: `compilador/oro/generar.sh` vuelve a generar los oros tras reescribir los programas compartidos, y `cargo test` (paridad, nativo, aarch64) sigue en verde.
- `python3 probar.py`: "28 de 28 casos correctos" y "El patio pasa". Estudio y patio, regenerados si cambian los ejemplos.
- Antiobjetivos del diseño: nada de comportamiento indefinido para ganar velocidad (ni `nsw`/`nuw`/`inbounds` sin demostración, ni `fast-math`), y no romper PactoCode (`pacto modelo` sin opciones da el mismo JSON, salvo el efecto nuevo en las funciones que lo declaran).
- Clippy con `-D warnings`. Commits con `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`, nunca de lunes a viernes de 9:00 a 14:00 (Madrid). Rama `compilador-f3-4`, PR contra `main`.
- Código nuevo: ninguno; `alloc` usa E0201/W0201/E0202. `Array` usa los de tipos (E07xx) y E0901 donde ya se usan.
- Medir solo con la carga por debajo de 1,2.

## Review Focus

1. **`alloc` escondido en una expresión que no parece reservar:** `let t = a + b;` dentro de un `if` de una función sin `alloc`, o `x.to_text()` como argumento de una llave, dan E0201. Va en `comprobar/tests/alloc.rs`.
2. **`alloc` en un contrato:** `requires (a + b).len() > 0` es E0202 (un contrato no tiene efectos). Va en `comprobar/tests/alloc.rs`.
3. **Un programa sin `alloc` no llama a `pacto_reserva`:** compilar un programa puro y buscar `pacto_reserva` en su LLVM fuera de las trampas. Va en `pacto/tests/nativo.rs`.
4. **`Array` fuera de rango con índice calculado:** `a[i]` con `i` leído de una lista sigue comprobado y para con R0002 y su línea; con `for i in 0..a.len()` la comprobación desaparece. Va en `oro/arrays/` y en `mir/tests/`.
5. **`!invariant.load` solo donde es verdad:** una lista prestada con `mut` (que la función puede hacer crecer) nunca lleva la marca. Va en `llvm/tests/`.

---

### Task 1: el efecto `alloc`

**Files:**
- Modify: `compilador/comprobar/src/tipos.rs` (`KNOWN_EFFECTS` gana `alloc`), `compilador/comprobar/src/expr.rs` (marcar `alloc` como usado en cada operación de la decisión 2), `compilador/comprobar/src/modelo.rs` ("reservar memoria")
- Modify: `compilador/rt/src/llaves.rs` y `compilador/llvm/` (escribir un número sin reservar, decisión 3)
- Modify: `pacto/tipos.py`, `pacto/comprobador.py`, `pacto/modelo.py` (decisión 5)
- Modify: `ejemplos/*.pacto`, `fallos/*.pacto`, `compilador/oro/**/*.pacto`, `bancos/*/*.pacto` (añadir `alloc` donde reservan); oros, estudio y patio regenerados
- Test: `compilador/comprobar/tests/alloc.rs`, `compilador/pacto/tests/nativo.rs`

- [ ] **Step 1: Pruebas que fallan** en `alloc.rs`: `push_sin_alloc_es_e0201`, `concatenar_en_un_if_es_e0201`, `to_text_en_una_llave_es_e0201`, `llamar_a_una_funcion_con_alloc_lo_pide`, `alloc_sin_usar_es_w0201`, `alloc_en_un_contrato_es_e0202`, `lo_que_no_reserva_no_lo_pide` (`[]`, `trim`, `pop`, registros, variantes, `out.print(42)`). En `nativo.rs`, `sin_alloc_no_hay_pacto_reserva`.
Expected: fallan (E0203 "efecto desconocido" o sin error).
- [ ] **Step 2: Comprobador.** Expected: `alloc.rs` en verde.
- [ ] **Step 3: Runtime y LLVM** para escribir números sin reservar. Expected: `sin_alloc_no_hay_pacto_reserva` en verde.
- [ ] **Step 4: Prototipo y programas compartidos.** Añadir `alloc` donde haga falta (lo dice el propio comprobador de Rust), regenerar oros, estudio y patio. Expected: `cargo test` entero y `probar.py` en verde; las salidas no cambian salvo el texto fuente en las trazas.
- [ ] **Step 5: Commit** `"Compilador F3.4: reservar memoria es un efecto (alloc)"`.

### Task 2: `Array[T, N]`

**Files:**
- Modify: `compilador/sintaxis` (el `N` numérico en los argumentos de tipo), `compilador/comprobar/src/{tipos,expr,tipado}.rs` (`TN::Array(T, N)`, literal, `Array.fill`, `len`, índice, `for`, mover y `.copy()`), `compilador/mir/src/{bajar,demostrar}.rs` (índice con longitud constante para el análisis de intervalos), `compilador/llvm/src/{tipos,funcion}.rs` (`[N x T]`), `compilador/ejecutar/src/lib.rs`
- Create: `compilador/oro/arrays/arrays.pacto` y `.esperado` (y uno que para con R0002); se añaden a `pacto/tests/solo_rust.rs` y a `aarch64_da_lo_mismo`
- Test: `compilador/comprobar/tests/arrays.rs`, `compilador/mir/tests/` (`for i in 0..a.len()` no deja comprobación de índice)

- [ ] **Step 1: Pruebas que fallan:** `array_de_texto_es_error`, `literal_de_otro_tamano_es_error`, `array_no_pide_alloc`, `array_se_mueve_y_se_copia_con_copy`; el oro y la prueba de la MIR.
Expected: fallan (tipo desconocido).
- [ ] **Step 2: Implementar** en el orden del pipeline. Expected: las pruebas en verde; `oro/arrays` da lo mismo en el intérprete, en x86-64 y en aarch64.
- [ ] **Step 3: ASan** sobre `oro/arrays` con `PACTO_RT_CONTAR=1`. Expected: 0 errores, 0 reservas vivas.
- [ ] **Step 4: Commit** `"Compilador F3.4: arrays de tamaño fijo en la pila"`.

### Task 3: lo que Pacto sabe, a LLVM

**Files:**
- Modify: `compilador/llvm/src/funcion.rs` (`!invariant.load` en las lecturas de puntero y longitud de la cabecera de un parámetro de lista o texto prestado con `ref`, y en un `for` sobre una lista que el cuerpo no cambia)
- Test: `compilador/llvm/tests/` (`ref_lleva_invariant_load`, `mut_no_lo_lleva`)

- [ ] **Step 1: Pruebas que fallan.** Expected: no aparece `!invariant.load`.
- [ ] **Step 2: Implementar.** Expected: verde; en el LLVM optimizado de `bancos/ordenar` la carga de la cabecera sale del bucle interior de `mezcla`.
- [ ] **Step 3: Suite entera y ASan** de `oro/vistas` y `oro/arrays`. Expected: verde, 0 errores.
- [ ] **Step 4: Commit** `"Compilador F3.4: una lista prestada no cambia, y LLVM lo sabe"`.

### Task 4: especificación 0.2, batería y meta

**Files:**
- Create: `docs/especificacion-pacto-0.2.md`
- Modify: `docs/especificacion-pacto-0.1.md` (una línea al principio), `CLAUDE.md`, `bancos/medir.sh` (la meta de F3 y su juicio), `bancos/RESULTADOS.md`

- [ ] **Step 1: Medir** con `bash bancos/medir.sh` (carga < 1,2). Expected: media geométrica de Pacto/C < 1,0 y ninguna > 1,05. Si una pasa de 1,05, se busca la causa por fases (como en "Lo que medí") y se arregla en el compilador o el runtime, nunca cambiando el algoritmo del C ni quitando comprobaciones sin demostración. Lo que no se alcance se dice en el PR con su cifra.
- [ ] **Step 2: Bucles calientes.** `pacto modelo --comprobaciones` de cada banco: ninguna función de bucle caliente declara `alloc`; las comprobaciones que queden en ellos se listan en `RESULTADOS.md` con su motivo (p. ej. `regs[de[i]]` depende de los datos).
- [ ] **Step 3: Especificación 0.2** y CLAUDE.md. Expected: las decisiones 1–7 y todo F3, en frases para personas, con ejemplos.
- [ ] **Step 4: Suite completa, clippy, `probar.py`.** Expected: todo en verde.
- [ ] **Step 5: Commit** `"Compilador F3.4: especificación 0.2 y la meta de F3"`. Push y PR contra `main`, en español, con la línea de Claude Code al final.
