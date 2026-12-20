# Compilador F3.3: nada se copia sin decirlo, vistas de texto y regiones — plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Que el compilador de Rust no haga ninguna copia escondida: `lines()`, `split()` y `trim()` dan vistas del texto original, leer un campo que no se copia lo mueve o es un error con arreglo, y una función puede devolver algo prestado si escribe su región.

**Architecture:** Una vista es un texto con capacidad 0 que apunta dentro de otro, la misma forma que ya tienen los literales: el runtime no lo libera y su copia es siempre de verdad, así que la MIR, la liberación y LLVM no cambian para las vistas. Todo el trabajo de seguridad está en el comprobador: cada variable lleva sus *orígenes* (de quién es vista o préstamo) y, mientras está en su ámbito, sus orígenes no se mueven ni cambian. El intérprete sigue copiando por dentro: como nada cambia a través de una vista, da lo mismo.

**Tech Stack:** Rust (workspace `compilador/`), LLVM como texto y `clang -O2`, `pacto-rt`.

**Spec:** `docs/superpowers/specs/2026-12-18-compilador-rust-design.md`, "Semántica nueva para la velocidad", reglas 1 y 2. Subfase F3.3 del reparto en `docs/superpowers/plans/2026-12-19-compilador-f3-1-comprobaciones.md`.

## Decisiones de lenguaje (Francisco las revisa en el PR)

1. **Vistas.** `t.lines()`, `t.split(s)` y `t.trim()` no copian: dan vistas de `t` (`List[Text]` de vistas, o una vista `Text`). Una vista se lee como cualquier texto. Mientras la variable que la guarda siga en su ámbito (hasta el final del bloque donde se declaró), su origen no se mueve, no se asigna, ni se le hace `push`/`pop`, ni se presta con `mut` (E0505, como ya pasa con lo que recorre un `for`).
2. **Una vista no se guarda.** Para meterla en un registro, una variante o una lista, entregarla a un parámetro propio o devolverla sin región, hay que escribir `.copy()` (E0506, con ese arreglo). `.to_text()` sigue valiendo y hace lo mismo en un texto.
3. **No hay vista de un temporal.** `leer().lines()` es E0507 ("guarda el texto en una variable antes de partirlo"): el texto se liberaría con la vista viva.
4. **Leer un campo que no se copia** donde se consume (en un `let`, un argumento propio, un campo, `push` o `return`) lo mueve si el registro es una variable propia: el registro queda deshecho (usarlo después, entero o por partes, es E0501, con el arreglo "lee antes los otros campos") y el resto de sus campos se libera ahí mismo. Si el registro es prestado o una vista, es E0506 con dos arreglos: `ref r.campo` y `r.campo.copy()`.
5. **Leer un elemento de lista que no se copia** donde se consume es siempre E0506: de una lista no se saca nada. Los arreglos son `ref l[i]` y `l[i].copy()`.
6. **`let x = ref lugar;`** guarda un préstamo de solo lectura (`lugar` es una variable o una parte de ella). Cuenta como vista a efectos de las reglas 1 y 2. `let x = mut lugar;` no existe todavía.
7. **`match` y `for` no copian.** Las variables de un brazo o de un `for` sobre un lugar son préstamos. Si el brazo cambia lo que se está mirando, es E0505 (hoy se copiaba a escondidas). Si se hace `match` sobre un temporal (`match f(x) { Ok(e) => ... }`), lo ligado se mueve, sin copiar.
8. **`.copy()`** existe para todo tipo, hace una copia a fondo y es el único sitio donde se copia algo que no se copia solo.
9. **Regiones.** `fn mayor['a](l: ref['a] List[Expense]) -> ref['a] Expense`. La región va siempre escrita, sin reglas que la adivinen. Lo que se devuelve tiene que colgar de un parámetro de esa región. En la llamada, el resultado es un préstamo cuyos orígenes son los argumentos de los parámetros de la región. Una función sin región que devuelve un préstamo sigue siendo E0503, ahora con el arreglo de escribir la región. Una región que no está declarada es E0508. `f08` sigue fallando igual.
10. **El prototipo de Python no cambia.** Los programas que comparten las dos implementaciones (`ejemplos/`, `fallos/`, `compilador/oro/extra/`) se reescriben, si lo necesitan, con `.to_text()` o leyendo antes los campos, de modo que Python dé la misma salida. Lo que solo entiende Rust (`.copy()`, `let x = ref`, regiones) va en `compilador/oro/vistas/` con su `.esperado`, como los decimales.

## Global Constraints

- Sin Python en el compilador. Todo en Rust, dentro de `compilador/`.
- Paridad: tras reescribir los programas compartidos, `compilador/oro/generar.sh` vuelve a generar los oros y `cargo test` (paridad, nativo y aarch64) sigue en verde. Si un programa compartido tiene que dar a propósito otra cosa en Rust, va a `DISTINTOS_A_PROPOSITO` con su motivo.
- `python3 probar.py` sigue dando "28 de 28 casos correctos" y "El patio pasa".
- Nada de banderas `fast-math`. Clippy con `-D warnings`.
- Commits: el trailer `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Nunca de lunes a viernes de 9:00 a 14:00 (hora de Madrid). Rama `compilador-f3-3`, PR contra `main`.
- Los códigos nuevos: E0506 `copia_escondida`, E0507 `vista_de_temporal`, E0508 `region_desconocida`. E0505 y E0503 conservan su nombre.
- Medir solo con la carga por debajo de 1,2.

## Review Focus

1. **Escribir a través de una vista.** Asignar a una variable que guarda una vista (`let mut t = l.trim(); t = t + "x";`) no toca el texto original, y la liberación de `t` no libera el original. Va como caso en `oro/vistas/vistas.pacto` y en la pasada de ASan.
2. **Vista de una vista.** `for linea in texto.lines() { let p = linea.split(";"); ... }` protege a `texto`, no solo a `linea`: asignar `texto` dentro del bucle es E0505. Va en `comprobar/tests/vistas.rs`.
3. **Movimiento de un campo en una sola rama.** `if c { let x = r.nombre; } else { }` y después nada más: el registro se libera bien en las dos ramas, sin doble liberación ni fuga. Va en `oro/vistas/campos.pacto` y en la pasada de ASan con `PACTO_RT_CONTAR=1` (0 reservas vivas).
4. **La vista sobrevive a su `for`.** Una vista de la variable de un `for` no se puede guardar fuera del bucle (E0506 si se hace `push` a una lista de fuera). Va en `comprobar/tests/vistas.rs`.
5. **Región en una vista de texto.** `fn campo['a](l: ref['a] Text) -> ref['a] Text { l.trim() }` devuelve una vista, no un puntero a un temporal que muere. Va en `oro/vistas/regiones.pacto`, compilado y con ASan.

---

### Task 1: vistas de texto y `.copy()`

**Files:**
- Modify: `compilador/rt/src/lib.rs` (añadir `Texto::vista(b: &[u8]) -> Texto`, con `cap: 0` y sin reservar)
- Modify: `compilador/rt/src/texto.rs` (`pacto_texto_trim`, `pacto_texto_split` y `pacto_texto_lines` usan `Texto::vista`; prueba nueva `vistas_apuntan_al_original`)
- Modify: `compilador/comprobar/src/lib.rs` (`Var` gana `origenes: Vec<u64>` y `vista: bool`; el contexto guarda las protegidas)
- Modify: `compilador/comprobar/src/propiedad.rs` (`check_not_iterated` pasa a llamarse `check_origen_libre` y mira también las protegidas por vistas vivas; `mover` da E0506 si la variable es una vista)
- Modify: `compilador/comprobar/src/expr.rs` (el método `copy` vale para todo tipo y da el mismo tipo; `lines`/`split`/`trim` marcan el resultado como vista del receptor; E0507 si el receptor no cuelga de una variable)
- Modify: `compilador/comprobar/src/tipado.rs` (`"copy"` baja a `TK::Copia`)
- Modify: `compilador/ejecutar/src/lib.rs` (método `copy`: clona el valor)
- Create: `compilador/comprobar/tests/vistas.rs`
- Create: `compilador/oro/vistas/vistas.pacto` y `vistas.esperado`
- Rename: `compilador/pacto/tests/flotante.rs` → `compilador/pacto/tests/solo_rust.rs`, que recorre `oro/flotante` y `oro/vistas` (y lo mismo en `aarch64_da_lo_mismo`)

**Interfaces:**
- Produces: `Var.origenes: Vec<u64>` (los uid de las variables de las que cuelga, transitivos) y `Var.vista: bool`. `fn origenes_de(&self, e: &Expr) -> Vec<u64>` en el comprobador: para un lugar, su variable raíz más los orígenes de esta. Las tareas 2 y 3 usan las dos cosas para `let x = ref`, para `match`/`for` y para el resultado de una llamada con región.
- Produces: `Texto::vista`, que usa la tarea 3 para devolver `ref['a] Text`.

- [ ] **Step 1: Write the failing tests**

En `comprobar/tests/vistas.rs`, con las mismas ayudas `codigos` y `en_f` de `comprobar/tests/flotante.rs`:

```rust
#[test]
fn leer_vistas_bien() {
    let c = "let t = \"a;b\\nc;d\";\nlet mut n: U64 = 0;\nfor l in t.lines() {\n let p = l.split(\";\");\n if p[0].trim() == \"a\" { n += 1; }\n}\nlet k = t.trim().copy();";
    assert_eq!(codigos(&en_f(c)), Vec::<String>::new());
}

#[test]
fn origen_no_cambia_con_vista_viva() {
    for c in [
        "let mut t = \"a b\";\nlet v = t.trim();\nt = \"c\";",
        "let mut t = \"a\";\nfor l in t.lines() {\n let p = l.split(\";\");\n t = \"x\";\n}",
        "let t = \"a\";\nlet v = t.trim();\nlet u = t;",
    ] {
        assert_eq!(codigos(&en_f(c)), vec!["E0505"], "{c}");
    }
}

#[test]
fn vista_no_se_guarda() {
    for c in [
        "let t = \"a\";\nlet mut l: List[Text] = [];\nl.push(t.trim());",
        "let t = \"a\";\nlet mut fuera: List[Text] = [];\nfor x in t.lines() { fuera.push(x); }",
    ] {
        assert_eq!(codigos(&en_f(c)), vec!["E0506"], "{c}");
    }
}

#[test]
fn vista_de_temporal_es_e0507() {
    assert_eq!(codigos(&en_f("let v = (\"a\" + \"b\").trim();")), vec!["E0507"]);
}
```

Y una función que devuelve una vista sin región (`fn f(t: ref Text) -> Text { t.trim() }`) es E0506, con el arreglo `.copy()` en el diagnóstico.

En `rt/src/texto.rs`, `vistas_apuntan_al_original`: `pacto_texto_lines`, `pacto_texto_split` y `pacto_texto_trim` sobre `" a;b \nc"` dan elementos con `cap == 0` cuyo `ptr` cae dentro de los bytes del original. Los cortes siguen siendo los de las pruebas que ya existen.

`oro/vistas/vistas.pacto` suma un CSV pequeño escrito como literal con `lines`/`split`/`trim`/`parse_int`. Además guarda con `.copy()` dos trozos en una lista que sobrevive al texto, asigna a una variable que tenía una vista (`t = t + "!"`) y lo imprime todo. Su `.esperado` se calcula a mano.

- [ ] **Step 2: Run them to verify they fail**

Run: `cd compilador && cargo test -p pacto-comprobar --test vistas; cargo test -p pacto-rt vistas_apuntan`
Expected: FAIL. Faltan E0505, E0506 y E0507, `copy` es un método desconocido, y `cap` vale la longitud.

- [ ] **Step 3: Implement**

Seguir la sección Files. Los orígenes son transitivos: la vista de una vista hereda los orígenes de esta. Una variable deja de proteger a sus orígenes al cerrarse su ámbito. E0506 lleva `Arreglo::nuevo("copiar", "escribe '<expr>.copy()' para guardar una copia propia")`.

- [ ] **Step 4: Run the tests and the whole suite**

Run: `cd compilador && cargo build -q --release -p pacto-rt --target x86_64-unknown-linux-gnu && cargo build -q --release -p pacto-rt --target aarch64-unknown-linux-gnu && cargo test --no-fail-fast 2>&1 | grep -E "FAILED|panicked|test result" | grep -v " 0 failed"`
Expected: nada (todo pasa). Si un programa compartido falla ahora en paridad porque guarda una vista, se arregla en el propio programa con `.to_text()` y se apunta como Ruling. Es la decisión 10.

- [ ] **Step 5: ASan sobre `oro/vistas`**

Run: `PACTO_CLANG="-fsanitize=address -g"`, `PACTO_RT_CONTAR=1`, como en F3.2.
Expected: 0 errores de ASan y "reservas vivas: 0".

- [ ] **Step 6: Commit**

`git commit -m "Compilador F3.3: vistas de texto sin copiar y .copy()"`

### Task 2: nada se copia sin decirlo

**Files:**
- Modify: `compilador/comprobar/src/expr.rs` y `propiedad.rs` (campo o índice que no se copia en un sitio que consume: mover el campo, con el registro deshecho, o E0506; `let x = ref lugar`; `match` y `for` sin copia, con E0505 si el cuerpo cambia lo mirado)
- Modify: `compilador/sintaxis/src/analizar.rs` y `ast.rs` (`let x = ref lugar;`: `ExprK::Ref(Box<Expr>)`, solo como valor de un `let`)
- Modify: `compilador/comprobar/src/tipado.rs` (quitar la `TK::Copia` implícita de `expr()` y la `copia` de `ParaLista`/`Segun`/patrones; `TK::Mover(campo)` para el movimiento de un campo; `TK::Ref(lugar)` → una local `Clase::Vista`)
- Modify: `compilador/mir/src/bajar.rs` (`TK::Mover`: mover el campo, `Instr::Libera` de los otros campos que no se copian y `Bandera(raiz, false)`; `TK::Ref`: `Valor::Direccion`; `match` sobre un temporal liga moviendo)
- Modify: `compilador/ejecutar/src/lib.rs` (`ExprK::Ref`: el valor del lugar)
- Modify: los programas compartidos que lo necesiten (al menos `ejemplos/gastos.pacto`), y luego `compilador/oro/generar.sh`
- Create: `compilador/comprobar/tests/copias.rs`
- Create: `compilador/oro/vistas/campos.pacto` y `campos.esperado`

**Interfaces:**
- Consumes: `Var.origenes`, `Var.vista` y `origenes_de` (tarea 1).
- Produces: `TK::Ref(Box<TExpr>)`, que la tarea 3 reutiliza para devolver un préstamo con región.

- [ ] **Step 1: Write the failing tests**

En `comprobar/tests/copias.rs`, con `codigos` como en `flotante.rs` y `con_r(cuerpo)`, que mete el cuerpo en `fn f()` de un programa con `type R { nombre: Text, n: U64 }`, `fn h(r: ref R) -> Text { r.nombre }` sustituible y un `main` vacío:

```rust
#[test]
fn mover_un_campo_bien() {
    for c in ["let r = R { nombre: \"a\", n: 1 };\nlet k = r.n;\nlet x = r.nombre;",
              "let r = R { nombre: \"a\", n: 1 };\nlet x = ref r.nombre;\nlet m = r.n;",
              "let l = [\"a\"];\nlet x = ref l[0];\nlet y = l[0].copy();"] {
        assert_eq!(codigos(&con_r(c)), Vec::<String>::new(), "{c}");
    }
}

#[test]
fn registro_deshecho_es_e0501() {
    let c = "let r = R { nombre: \"a\", n: 1 };\nlet x = r.nombre;\nlet m = r.n;";
    assert_eq!(codigos(&con_r(c)), vec!["E0501"]);
}

#[test]
fn copia_escondida_es_e0506() {
    assert_eq!(codigos(&con_r("let l = [\"a\"];\nlet x = l[0];")), vec!["E0506"]);
    let prestado = "module prueba\n\ntype R { nombre: Text, n: U64 }\n\nfn h(r: ref R) -> Text { r.nombre }\n\nfn main() {}\n";
    assert_eq!(codigos(prestado), vec!["E0506"]);
}

#[test]
fn match_que_cambia_lo_mirado_es_e0505() {
    let c = "let mut o = Some(\"a\");\nmatch o { Some(x) => { o = None; }, None => {} }";
    assert_eq!(codigos(&con_r(c)), vec!["E0505"]);
}
```

Los diagnósticos E0506 llevan los arreglos `ref` (`prestar`) y `.copy()` (`copiar`); la prueba lo comprueba en uno de ellos.

`oro/vistas/campos.pacto` cubre el punto 3 del Review Focus: un campo movido en una sola rama, un `match` sobre `parse(...)` que liga moviendo (`Ok(e) => lista.push(e)`) y `let x = ref r.nombre`. Su `.esperado` se calcula a mano.

- [ ] **Step 2: Run to verify they fail**

Run: `cd compilador && cargo test -p pacto-comprobar --test copias`
Expected: FAIL. Hoy todo eso se copia sin error, y `ref` en un `let` es un error de sintaxis.

- [ ] **Step 3: Implement**

Seguir la sección Files. Reescribir los programas compartidos que ahora fallen, de modo que Python dé exactamente la misma salida, y lanzar `compilador/oro/generar.sh`. Cada programa reescrito va en el ledger.

- [ ] **Step 4: Whole suite, probar.py and ASan**

Run: la suite como en la tarea 1, más `python3 probar.py` y ASan sobre `oro/vistas`.
Expected: todo en verde, "28 de 28 casos correctos", "El patio pasa" y 0 reservas vivas.

- [ ] **Step 5: Commit**

`git commit -m "Compilador F3.3: leer un campo lo mueve o lo presta; ninguna copia escondida"`

### Task 3: regiones

**Files:**
- Modify: `compilador/sintaxis/src/lexico.rs` (`Tk::Region(String)` para `'a`: un apóstrofo seguido de un identificador)
- Modify: `compilador/sintaxis/src/ast.rs` y `analizar.rs` (`Funcion.regiones: Vec<String>` tras el nombre, `['a, 'b]`; `Param.region: Option<String>` y `Funcion.ret_region: Option<String>` en `ref['a] T`)
- Modify: `compilador/sintaxis/src/formato.rs` (las imprime)
- Modify: `compilador/comprobar/src/lib.rs` y `propiedad.rs` (E0508; `mover`/E0503 aceptan devolver lo que cuelga de un parámetro de la región de retorno; en la llamada, el resultado es una vista con los orígenes de los argumentos de esa región)
- Modify: `compilador/comprobar/src/tipado.rs` (el tipo de retorno `ref['a] T` es una local `Clase::Vista`)
- Modify: `compilador/mir/src/lib.rs` y `bajar.rs` (`Valor::Vista(Lugar)`: una copia superficial de un `Text` con `cap` 0; devolver `ref['a] Text` devuelve esa cabecera y devolver `ref['a] T` de otro tipo devuelve el puntero)
- Modify: `compilador/llvm/src/funcion.rs` y `lib.rs` (el tipo de retorno de esas funciones: `%vec` para `Text`, `ptr` para el resto)
- Modify: `compilador/ejecutar/src/lib.rs` (ignora las regiones: devuelve el valor)
- Create: `compilador/comprobar/tests/regiones.rs`
- Create: `compilador/oro/vistas/regiones.pacto` y `regiones.esperado`

**Interfaces:**
- Consumes: `origenes_de` y `Var.vista` (tarea 1); `TK::Ref` (tarea 2); `Texto::vista` (tarea 1), por su forma con `cap` 0.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn regiones_bien() {
    let src = "module prueba\n\ntype E { n: U64 }\n\n\
        fn mayor['a](l: ref['a] List[E]) -> ref['a] E {\n let mut m: U64 = 0;\n for i in 0..l.len() { if l[i].n > l[m].n { m = i; } }\n ref l[m]\n}\n\n\
        fn campo['a](t: ref['a] Text) -> ref['a] Text { t.trim() }\n\n\
        fn main() {\n let l = [E { n: 1 }, E { n: 3 }];\n let g = mayor(ref l);\n let k = g.n;\n let t = \" x \";\n let c = campo(ref t);\n}\n";
    assert_eq!(codigos(src), Vec::<String>::new());
}

#[test]
fn origen_protegido_tras_la_llamada() {
    let src = "module prueba\n\ntype E { n: U64 }\n\nfn primero['a](l: ref['a] List[E]) -> ref['a] E { ref l[0] }\n\n\
        fn main() {\n let mut l = [E { n: 1 }];\n let g = primero(ref l);\n l.push(E { n: 2 });\n}\n";
    assert_eq!(codigos(src), vec!["E0505"]);
}

#[test]
fn sin_region_sigue_siendo_e0503_y_region_desconocida_e0508() {
    let f08 = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../fallos/f08_prestamo_devuelto.pacto")).unwrap();
    assert!(codigos(&f08).contains(&"E0503".to_string()));
    let src = "module prueba\n\nfn f['a](x: ref['b] Text) -> ref['a] Text { x }\n\nfn main() {}\n";
    assert_eq!(codigos(src), vec!["E0508"]);
}
```

Un apóstrofo suelto o `'1` es E0001.

`oro/vistas/regiones.pacto` usa `mayor` y `campo` e imprime lo que devuelven. Su `.esperado` se calcula a mano.

- [ ] **Step 2: Run to verify they fail**

Run: `cd compilador && cargo test -p pacto-comprobar --test regiones`
Expected: FAIL con E0001 (`'a` no se reconoce).

- [ ] **Step 3: Implement**

Seguir la sección Files.

- [ ] **Step 4: Whole suite, aarch64, probar.py and ASan**

Expected: como en la tarea 2.

- [ ] **Step 5: Commit**

`git commit -m "Compilador F3.3: devolver un préstamo con su región"`

### Task 4: cifras, documentación y PR

**Files:**
- Modify: `bancos/RESULTADOS.md` (lo escribe `bancos/medir.sh`), y `bancos/medir.sh` con una nota de F3.3
- Modify: `docs/especificacion-pacto-0.1.md` (sección "Sin copias escondidas, vistas y regiones (solo en el compilador de Rust)", tras "Memoria: propiedad y préstamos"; la tabla de códigos gana E0506–E0508)
- Modify: `CLAUDE.md` (línea de F3.3 junto a la de F3.2)

- [ ] **Step 1: Medir.** Esperar a que la carga baje de 1,2 y lanzar `bash bancos/medir.sh`.
Expected: las cuatro versiones dan lo mismo. Las cifras se apuntan tal como salgan. Lo que se espera es que csv y palabras bajen de 1,0× de C, porque C sí copia cada trozo; si no bajan, se dice en el PR.
- [ ] **Step 2: Documentar** las decisiones 1–10 en la especificación, en frases para personas, con un ejemplo de región.
- [ ] **Step 3: Suite completa, clippy, `probar.py`.** Expected: todo en verde.
- [ ] **Step 4: Commit** `"Compilador F3.3: cifras y documentación"`. Push de `compilador-f3-3` y PR contra `main`, con el cuerpo en español y la línea de Claude Code al final.
