# Compilador F3.1: comprobaciones demostradas — plan de implementación

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `pacto build` quita las comprobaciones de la MIR que demuestra que nunca fallan (desbordamiento, división por cero, índice, rango) y `pacto modelo --comprobaciones` dice cuántas quedan y dónde.

**Architecture:** Un análisis hacia delante sobre el grafo de bloques de cada `FuncionMir` (`pacto-mir/src/demostrar.rs`) con dos dominios: intervalos por local entero y hechos `a < b` / `a <= b` entre locales y largos de listas. Los hechos salen de constantes, aritmética, ramas de `if`/`while`/`for`, `and`/`or`, `len()`, `requires` y refinados. Solo lo usa `pacto build`: el intérprete sigue con la MIR entera, así que los oros no cambian.

**Tech Stack:** Rust 1.100 (workspace `compilador/`), clang 21.

**Spec:** `docs/superpowers/specs/2026-12-18-compilador-rust-design.md`, regla 6 ("Comprobaciones demostradas") y regla 7 de "Semántica nueva para la velocidad".

## F3 dividida en cuatro subfases

F3 junta siete reglas casi independientes. Cada subfase es una rama y un PR que deja todo funcionando. La meta de F3 (media geométrica < 1,0× del C normal, ninguna > 1,05×) se juzga al final de F3.4. Cada subfase apunta sus cifras.

| Subfase | Reglas del diseño | Por qué en este orden |
| --- | --- | --- |
| **F3.1 Comprobaciones demostradas** (este plan) | 6 y 7 (`readonly`) | Es aditiva: no cambia el lenguaje ni los oros, y la necesitan todas las demás para los bucles calientes |
| F3.2 Números | 4 (`Array[T, N]`) y 5 (`F32`, `F64`), con la prueba numérica en `bancos/` | Aditiva también: tipos nuevos, nada se rompe |
| F3.3 Sin copias | 1 (regiones) y 2 (nada se copia sin decirlo), con vistas de texto | Cambia la semántica: `lines()`, `split()` y `trim()` dan vistas. Es la que más gana en `csv` |
| F3.4 Pacto 0.2 | 3 (efecto `alloc`), `especificacion-pacto-0.2.md`, batería reescrita | Cierra F3 y mide la meta |

## Global Constraints

- Antiobjetivo: "Ganar velocidad con comportamiento indefinido. No hay desbordamiento silencioso, ni índices sin comprobar que no estén demostrados, ni `nsw`/`nuw`/`inbounds` en LLVM sin demostración."
- Antiobjetivo: "Romper PactoCode." `pacto modelo` sin opciones da exactamente lo mismo que hoy (los oros de `compilador/oro/casos` siguen pasando).
- Antiobjetivo: "Que algo nuevo solo se entienda leyendo código." Las comprobaciones que quedan salen en el JSON de `modelo` (con `--comprobaciones`).
- Las comprobaciones que quedan se compilan como hoy: `llvm.*.with.overflow` y una trampa.
- Nunca se quitan `Check::Requires`, `Check::Ensures`, `Check::Refinado` ni `Check::Recursion` en esta subfase (solo sirven como hechos).
- Rama `compilador-f3-1`, PR contra `main` que va después de #6. Sin commit ni push de lunes a viernes de 9:00 a 14:00 (Madrid).
- Commits con `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Review Focus

1. **Una lista que cambia de largo entre el hecho y el índice** (`push`, `pop`, asignar la lista entera, prestarla con `mut` a una función): el índice tiene que seguir comprobado. Prueba: `indice_tras_pop_sigue_comprobado`, `indice_tras_prestar_mut_sigue_comprobado` (Tarea 2).
2. **Un bucle donde el intervalo crece en cada vuelta** (`x = x * 2` sin cota): el análisis tiene que terminar (ensanchamiento) y no dar el `*` por seguro. Prueba: `bucle_que_crece_termina_y_comprueba` (Tarea 1).
3. **`<=` en lugar de `<`** (`while i <= l.len() { l[i] }`): el índice sigue comprobado y la trampa R0004 sale igual que en el intérprete. Prueba: `menor_o_igual_no_basta` (Tarea 2) y el caso de `oro/nativo/demostrar.pacto` (Tarea 4).
4. **Un hecho sobre una variable que se reasigna después** (`let i = 0; if i < n {...}; i = i + 5; l[i]`): el hecho muere con la asignación. Prueba: `hecho_muere_al_reasignar` (Tarea 2).
5. **El `or` y la rama "falso" de un `and`**: de `if a < n or b < n` no se sabe `a < n`, y de la rama `else` de `if a < n and b < n` tampoco. Prueba: `or_no_da_hechos` (Tarea 2).

---

### Task 1: Intervalos, ensanchamiento y quitar lo que demuestran

**Files:**
- Create: `compilador/mir/src/demostrar.rs`
- Modify: `compilador/mir/src/lib.rs` (`mod demostrar; pub use demostrar::{demostrar, Informe, Quedan};`)
- Test: `compilador/mir/tests/demostrar.rs`

**Interfaces:**
- Produces:
  - `pub fn demostrar(m: &mut Mir) -> Informe`: quita de cada función los `Instr::Check` demostrados.
  - `pub struct Informe { pub quitadas: usize, pub quedan: Vec<Quedan> }`
  - `pub struct Quedan { pub funcion: String, pub tipo: &'static str, pub pos: Pos }`. `tipo` es uno de `"desbordamiento"`, `"division_por_cero"`, `"indice"`, `"rango"`, `"refinado"`, `"requires"`, `"ensures"`, `"recursion"`.
  - Dentro del módulo: `struct Estado { inter: HashMap<LocalId, (i128, i128)>, hechos: HashSet<Hecho>, conds: HashMap<LocalId, (Conj, Conj)>, muerto: bool }`. Tareas 2 y 3 lo amplían, sin cambiar la firma pública.

Reglas de esta tarea:
- Un local entero sin dato vale todo su tipo (`IntT` da `bits` y `con_signo`). `I128`/`U128` usan los límites de `i128` y saturan.
- Se aprende de `Asigna(Lugar sin proy, Valor)` con `Usa(Const)`, `Usa(Lugar sin proy)`, `Arit`, `Conv` e `Intr("m.len")`, que da `[0, i64::MAX]`.
- La aritmética de intervalos usa `+ - * / %`. Si el resultado puede salirse del tipo, el local vale el tipo entero. La comprobación de esa operación va antes y se queda.
- Una asignación a un lugar con proyección, como `a[k] = ...` o `r.x = ...`, no cambia ningún local entero.
- Unión en un bloque con varios predecesores: la envolvente de los intervalos. Ensanchamiento: si la entrada de un bloque cambia más de 3 veces, cada extremo que siga creciendo salta al límite del tipo.
- Recorrido: lista de trabajo en orden inverso al posterior; se acaba cuando ninguna entrada cambia.
- Se demuestran:
  - `Desborde` con `+ - *` cuando el intervalo exacto (en `i128`) cabe en el tipo; con `/`, cuando no es `MIN / -1`.
  - `DivCero` cuando el intervalo de `b` no contiene 0.
  - `Rango` cuando el intervalo de `v` cabe en `a`.

- [ ] **Step 1: Escribir las pruebas que fallan**

`compilador/mir/tests/demostrar.rs` copia de `tests/bajar.rs` las ayudas `mir`, que aquí devuelve el `Mir` sin mostrar, y `funcion`. Añade `fn tras(src: &str) -> (String, Informe)`, que hace `demostrar(&mut m)` y devuelve `(mostrar(&m), informe)`.

```rust
#[test]
fn constantes_que_caben_no_se_comprueban() {
    // let x: U8 = 100; let y = x + 27;  → el + no puede desbordar
    let (m, inf) = tras("module t\nfn main() {\n    let x: U8 = 100;\n    let y = x + 27;\n}\n");
    assert!(!funcion(&m, "main").contains("check desborde"), "{m}");
    assert_eq!(inf.quitadas, 1);
}

#[test]
fn parametro_sin_cota_se_comprueba() {
    let (m, _) = tras("module t\nfn f(a: U8) -> U8 {\n    a + 1\n}\nfn main() {\n    let y = f(1);\n}\n");
    assert!(funcion(&m, "f").contains("check desborde + U8 @3:7"), "{m}");
}

#[test]
fn division_por_constante_no_cero() {
    let (m, _) = tras("module t\nfn f(a: U64) -> U64 {\n    a / 4\n}\nfn main() {\n    let y = f(9);\n}\n");
    assert!(!funcion(&m, "f").contains("check divcero"), "{m}");
}

#[test]
fn bucle_que_crece_termina_y_comprueba() {
    let src = "module t\nfn main() {\n    let mut x: U64 = 1;\n    let mut i: U64 = 0;\n    while i < 10 {\n        x = x * 2;\n        i += 1;\n    }\n}\n";
    let (m, _) = tras(src);
    assert!(funcion(&m, "main").contains("check desborde * U64"), "{m}");
}
```

Escribe las cadenas de `check …` tal como las saca `mostrar.rs` (`check desborde + U8 @3:7`, `check indice xs`). Si alguna cadena de arriba no coincide, corrige la prueba según `mostrar.rs`, no el código.

- [ ] **Step 2: Comprobar que fallan**

Run: `cd compilador && cargo test -p pacto-mir --test demostrar`
Expected: no compila (`demostrar` no existe).

- [ ] **Step 3: Implementar `demostrar` con intervalos según las reglas de arriba**

- [ ] **Step 4: Comprobar que pasan**

Run: `cd compilador && cargo test -p pacto-mir`
Expected: todo en verde, también `tests/bajar.rs`.

- [ ] **Step 5: Commit**

`git add compilador/mir && git commit -m "Compilador F3.1: intervalos que quitan comprobaciones"`

---

### Task 2: Hechos entre variables y largos de listas: los índices

**Files:**
- Modify: `compilador/mir/src/demostrar.rs`
- Test: `compilador/mir/tests/demostrar.rs`

**Interfaces:**
- Consumes: `Estado` y el recorrido de la Tarea 1.
- Produces (privado del módulo):
  - `enum Termino { Local(LocalId), Largo(LocalId) }`
  - `struct Hecho { a: Termino, b: Termino, estricto: bool }`, que significa `a < b` si es estricto y `a <= b` si no.
  - `type Conj = Option<HashSet<Hecho>>`, donde `None` es "imposible", lo que vale todo.
  - `fn menor(&self, a: Termino, b: Termino) -> bool`: un camino de hechos de `a` a `b` con al menos un `<`.

Reglas:
- **De dónde salen los hechos:**
  - `x := Usa(y)`: `x <= y` y `y <= x`.
  - `x := Arit("+", a, b)`: con `lo(b) >= 1`, `a < x`; con `lo(b) >= 0`, `a <= x`.
  - `x := Arit("-", a, b)`: con `lo(b) >= 1`, `x < a`.
  - `n := Intr("m.len", [Lugar l])`, si `l` no tiene proyección: `n <= Largo(l)` y `Largo(l) <= n`.
- **Condiciones:**
  - `c := Cmp(op, a, b, Int)`: `conds[c]` es la pareja (hechos si es verdad, hechos si es falso). `<` da `a<b` y su contrario `b<=a`; `<=` da `a<=b` y `b<a`; `==` da `a<=b` y `b<=a`, y su contrario es vacío; `!=` da vacío y, en contrario, `a<=b` y `b<=a`.
  - Las constantes se tratan con intervalos: `i < 10` estrecha `hi(i)` a 9 en la rama verdadera.
  - `c := Usa(Lugar d)` copia `conds[d]`. `c := Usa(Const(Bool(v)))` da `(Some(∅), None)` si `v` es verdad y `(None, Some(∅))` si es falso.
- **Unión:** en cada predecesor, el conjunto de una condición es lo que esa condición dice más los hechos del estado de ese predecesor. Al unir, se cortan los conjuntos (`None` es neutro). Así, de `and` y `or`, que bajan con dos bloques y un `r` común, sale lo correcto.
- **Ramas:** en `Fin::Si(Lugar c, t, e)`, la entrada de `t` suma los hechos de "verdad" de `c`, y la de `e` los de "falso". Un conjunto `None` deja la rama como inalcanzable (`muerto`).
- **Hechos al unir bloques:** se cortan. Si un hecho está como `<` en un lado y `<=` en el otro, queda `<=`.
- **Qué mata un hecho:**
  - Asignar el local `x` entero quita todo hecho y toda condición que nombre `Local(x)`. Si `x` es una lista, también `Largo(x)`.
  - `Intr("m.push" | "m.pop", [Lugar l, ..])`, si `l` no tiene proyección, quita `Largo(l)`.
  - `Llama` con `ArgM::Mut(l)` quita `Local(raíz)` y `Largo(raíz)`.
  - Los parámetros `ref` nunca cambian dentro de la función: E0505 y `noalias` lo garantizan.
- **Qué se demuestra:**
  - `Check::Indice { lista, i }` cuando `lista` es un local sin proyección, `lo(i) >= 0` y `menor(Local(i), Largo(lista))`. Si `i` es constante, cuando `menor` llega con un local cuyo `lo` es mayor que la constante.
  - `Desborde "+"` con `lo(b) >= 0` y `hi(b) <= 1`, si hay `menor(Local(a), T)` con `T` del mismo tipo entero o un `Largo` (y el tipo es de 64 bits o más).
  - `Desborde "-"` sin signo, si `b <= a` por hechos.

- [ ] **Step 1: Escribir las pruebas que fallan**

```rust
#[test]
fn for_con_len_no_comprueba_indice() {
    let src = "module t\nfn f(xs: ref List[U64]) -> U64 {\n    let mut s: U64 = 0;\n    let mut i: U64 = 0;\n    while i < xs.len() {\n        s = s ^ xs[i];\n        i += 1;\n    }\n    s\n}\nfn main() {\n    let v: List[U64] = [1];\n    let y = f(ref v);\n}\n";
    let (m, _) = tras(src);
    let f = funcion(&m, "f");
    assert!(!f.contains("check indice"), "{m}");
    assert!(!f.contains("check desborde + U64"), "{m}"); // i += 1 con i < len
}

#[test]
fn indice_tras_pop_sigue_comprobado() {
    let src = "module t\nfn main() {\n    let mut l: List[U64] = [1, 2];\n    let n = l.len();\n    if 1 < n {\n        let x = l.pop();\n        let y = l[1];\n    }\n}\n";
    assert!(funcion(&tras(src).0, "main").contains("check indice l"));
}

#[test]
fn indice_tras_prestar_mut_sigue_comprobado() {
    let src = "module t\nfn vacia(l: mut List[U64]) { l = []; }\nfn main() {\n    let mut l: List[U64] = [1, 2];\n    let mut i: U64 = 0;\n    while i < l.len() {\n        vacia(mut l);\n        let y = l[i];\n        i += 1;\n    }\n}\n";
    assert!(funcion(&tras(src).0, "main").contains("check indice l"));
}

#[test]
fn menor_o_igual_no_basta() {
    let src = "module t\nfn f(xs: ref List[U64], i: U64) -> U64 {\n    if i <= xs.len() { xs[i] } else { 0 }\n}\nfn main() {\n    let v: List[U64] = [1];\n    let y = f(ref v, 1);\n}\n";
    assert!(funcion(&tras(src).0, "f").contains("check indice xs"));
}

#[test]
fn hecho_muere_al_reasignar() {
    let src = "module t\nfn f(xs: ref List[U64]) -> U64 {\n    let mut i: U64 = 0;\n    if i < xs.len() {\n        i = i + 5;\n        xs[i]\n    } else { 0 }\n}\nfn main() {\n    let v: List[U64] = [1];\n    let y = f(ref v);\n}\n";
    assert!(funcion(&tras(src).0, "f").contains("check indice xs"));
}

#[test]
fn y_da_hechos_y_o_no() {
    let y = "module t\nfn f(xs: ref List[U64], a: U64, b: U64) -> U64 {\n    if a < xs.len() and b < xs.len() { xs[a] + xs[b] } else { 0 }\n}\nfn main() {\n    let v: List[U64] = [1];\n    let r = f(ref v, 0, 0);\n}\n";
    assert!(!funcion(&tras(y).0, "f").contains("check indice"), "{}", tras(y).0);
}

#[test]
fn or_no_da_hechos() {
    let o = "module t\nfn f(xs: ref List[U64], a: U64, b: U64) -> U64 {\n    if a < xs.len() or b < xs.len() { xs[a] } else { 0 }\n}\nfn main() {\n    let v: List[U64] = [1];\n    let r = f(ref v, 0, 0);\n}\n";
    assert!(funcion(&tras(o).0, "f").contains("check indice xs"));
    let e = "module t\nfn f(xs: ref List[U64], a: U64, b: U64) -> U64 {\n    if a < xs.len() and b < xs.len() { 0 } else { xs[a] }\n}\nfn main() {\n    let v: List[U64] = [1];\n    let r = f(ref v, 0, 0);\n}\n";
    assert!(funcion(&tras(e).0, "f").contains("check indice xs"));
}

#[test]
fn medio_acotado_por_if() {
    // el patrón de bancos/ordenar: medio = min(izq + ancho, n), i < medio ⇒ de[i] seguro
    let src = "module t\nfn f(de: ref List[U64], izq: U64, ancho: U64) -> U64 {\n    let n = de.len();\n    let medio = if izq + ancho < n { izq + ancho } else { n };\n    let mut s: U64 = 0;\n    let mut i = izq;\n    while i < medio {\n        s = s ^ de[i];\n        i += 1;\n    }\n    s\n}\nfn main() {\n    let v: List[U64] = [1];\n    let y = f(ref v, 0, 1);\n}\n";
    let f = funcion(&tras(src).0, "f").to_string();
    assert!(!f.contains("check indice"), "{f}");
}
```

Si el comprobador rechaza alguno de estos programas (`l = []` dentro de `vacia`, tipos de las ramas…), ajusta el programa de la prueba para que compile sin cambiar lo que pone a prueba.

- [ ] **Step 2: Comprobar que fallan**

Run: `cd compilador && cargo test -p pacto-mir --test demostrar`
Expected: fallan `for_con_len_no_comprueba_indice`, `y_da_hechos_y_o_no` y `medio_acotado_por_if`. Las que piden que la comprobación se quede ya pasan, porque hoy no se quita ningún índice.

- [ ] **Step 3: Implementar hechos, condiciones, muertes y las demostraciones de arriba**

- [ ] **Step 4: Comprobar que pasan**

Run: `cd compilador && cargo test -p pacto-mir`
Expected: todo en verde.

- [ ] **Step 5: Commit**

`git commit -am "Compilador F3.1: hechos entre variables y largos; índices demostrados"`

---

### Task 3: `requires` y refinados como hechos

**Files:**
- Modify: `compilador/mir/src/demostrar.rs`
- Test: `compilador/mir/tests/demostrar.rs`

**Interfaces:**
- Consumes: `conds`, `menor` (Tarea 2) y `TPrograma::refinados` (`TRefinado { nombre, base, pred: TExpr, .. }`).
- Produces: `fn intervalo_refinado(prog: &TPrograma, nombre: &str) -> Option<(i128, i128)>` (privada).

Reglas:
- Tras `Check::Requires { cond: Lugar c, .. }` (y `Ensures`), el estado suma los hechos de "verdad" de `c`.
- `intervalo_refinado` lee `pred` si es una cadena de `and` cuyas hojas comparan `value` con una constante entera (`value >= 1`, `value <= 100`, `0 < value`). Con cualquier otra forma, `None`.
- Tras `Check::Refinado { nombre, v: Lugar x, .. }`, el intervalo de `x` se corta con `intervalo_refinado`. Los parámetros de tipo refinado reciben ese intervalo al empezar la función, porque el que llama ya lo comprobó.

- [ ] **Step 1: Escribir las pruebas que fallan**

```rust
#[test]
fn requires_de_largos_iguales_quita_indice() {
    let src = "module t\nfn f(de: ref List[U64], a: mut List[U64])\n    requires a.len() == de.len()\n{\n    let mut i: U64 = 0;\n    while i < de.len() {\n        a[i] = de[i];\n        i += 1;\n    }\n}\nfn main() {\n    let v: List[U64] = [1];\n    let mut w: List[U64] = [0];\n    f(ref v, mut w);\n}\n";
    let f = funcion(&tras(src).0, "f").to_string();
    assert!(!f.contains("check indice"), "{f}");
    assert!(f.contains("check requires f"), "{f}");
}

#[test]
fn refinado_acota_el_parametro() {
    let src = "module t\ntype Pct = U8 where value <= 100\nfn f(p: Pct) -> U8 {\n    p.value() + 100\n}\nfn main() {\n    let y = f(Pct(5));\n}\n";
    let f = funcion(&tras(src).0, "f").to_string();
    assert!(!f.contains("check desborde"), "{f}");
}
```

Copia de `ejemplos/` o `docs/especificacion-pacto-0.1.md` la sintaxis exacta de los refinados y la forma de leer su valor base, y ajusta `refinado_acota_el_parametro` a ella, sin cambiar lo que pone a prueba.

- [ ] **Step 2: Comprobar que fallan**

Run: `cd compilador && cargo test -p pacto-mir --test demostrar requires refinado`
Expected: FAIL las dos.

- [ ] **Step 3: Implementar**

- [ ] **Step 4: Comprobar que pasan**

Run: `cd compilador && cargo test -p pacto-mir`
Expected: todo en verde.

- [ ] **Step 5: Commit**

`git commit -am "Compilador F3.1: requires y refinados como hechos"`

---

### Task 4: `pacto build` demuestra; `pacto modelo --comprobaciones` lo cuenta

**Files:**
- Modify: `compilador/pacto/src/construir.rs` (tras `pacto_mir::bajar(&tipado)`: `pacto_mir::demostrar(&mut mir)`)
- Modify: `compilador/pacto/src/main.rs` (`modelo` acepta `--comprobaciones`; texto de ayuda: `pacto modelo  programa.pacto [--comprobaciones]`)
- Create: `compilador/oro/nativo/demostrar.pacto` y `compilador/oro/nativo/demostrar.esperado`
- Test: `compilador/pacto/tests/nativo.rs`

**Interfaces:**
- Consumes: `demostrar`, `Informe`, `Quedan` (Tarea 1).
- Produces: con `--comprobaciones`, el JSON de `modelo` lleva una clave más al final: `"comprobaciones": {"quitadas": N, "quedan": [{"funcion": "f", "tipo": "indice", "linea": 7, "columna": 13}, ...]}`, con `quedan` en el orden de la MIR. Sin la opción, la salida es la de hoy, byte a byte.

`demostrar.pacto` es un programa con:
- un bucle `while i < l.len()` que suma `l[i]`, con el índice demostrado;
- un `while i <= l.len()` que llega a `l[l.len()]`, que tiene que dar R0004 con la misma línea, columna y mensaje que `pacto run`.

`demostrar.esperado` se escribe con la salida de `pacto run`, en el formato de `enteros.esperado`.

- [ ] **Step 1: Escribir las pruebas que fallan**

En `nativo.rs`:
- `demostrado_da_lo_mismo`: compila `demostrar.pacto` y compara stdout, stderr y código con `demostrar.esperado`, como `enteros_en_cada_anchura`.
- `modelo_cuenta_comprobaciones`: ejecuta `pacto modelo compilador/oro/nativo/demostrar.pacto --comprobaciones` y comprueba que `comprobaciones.quitadas >= 1` y que `quedan` tiene un `"tipo": "indice"` en la línea del `l[l.len()]`. Además, `pacto modelo` sin la opción no lleva la clave `comprobaciones`.

- [ ] **Step 2: Comprobar que fallan**

Run: `cd compilador && cargo test -p pacto --test nativo demostrado modelo_cuenta`
Expected: FAIL (`--comprobaciones` es una opción desconocida).

- [ ] **Step 3: Implementar**

`modelo` con `--comprobaciones` tipa y baja el programa como `build` y llama a `demostrar`. Si el programa tiene errores, la clave no sale.

- [ ] **Step 4: Comprobar que pasan, junto con toda la batería**

Run: `cd compilador && cargo test --no-fail-fast`
Expected: todo en verde. `como_el_oro` y `aarch64_da_lo_mismo` comparan ya los programas compilados con demostración.

Run: AddressSanitizer sobre `ejemplos/` y `compilador/oro/nativo/`, como en F2: `PACTO_CLANG="-fsanitize=address -g"` y `PACTO_RT_CONTAR=1`.
Expected: ningún `ERROR: AddressSanitizer` ni `reservas vivas` mayor que 0.

- [ ] **Step 5: Commit**

`git add -A compilador && git commit -m "Compilador F3.1: build quita lo demostrado y modelo --comprobaciones lo cuenta"`

---

### Task 5: `readonly` en los préstamos `ref`

**Files:**
- Modify: `compilador/llvm/src/funcion.rs` (atributo de cada parámetro)
- Test: `compilador/pacto/tests/nativo.rs` (`noalias_en_todas`)

**Interfaces:**
- Consumes: `TFuncion::params: Vec<Modo>` (en `m.prog`, por el nombre de la función).

Los parámetros `Puntero` con modo `Ref` llevan `ptr noalias readonly`. Los `Mut` llevan `ptr noalias`. Las funciones de refinados (`refinado.X`) y cualquier función que no esté en `prog.funciones` se quedan como hoy.

- [ ] **Step 1: Cambiar `noalias_en_todas` para que pida `ptr noalias readonly %a0, ptr noalias %a1` en `copia_en`, `ptr noalias readonly %a0, ptr noalias readonly %a1` en `suma`, y `ptr noalias %a0, ptr noalias readonly %a1` en `cuenta` y `anade`**
- [ ] **Step 2: Run** `cd compilador && cargo test -p pacto --test nativo noalias` → Expected: FAIL (falta `readonly`)
- [ ] **Step 3: Implementar**
- [ ] **Step 4: Run** `cd compilador && cargo test --no-fail-fast` → Expected: todo en verde
- [ ] **Step 5: Commit** `git commit -am "Compilador F3.1: readonly en los préstamos ref"`

---

### Task 6: Cifras, documentación y PR

**Files:**
- Modify: `bancos/ordenar/ordenar.pacto` (solo contratos: `requires a.len() == de.len()` en `mezcla`; el algoritmo no cambia)
- Modify: `bancos/RESULTADOS.md` (lo regenera `bancos/medir.sh`)
- Modify: `docs/especificacion-pacto-0.1.md` (en "Niveles de verificación": el compilador quita las comprobaciones que demuestra y `modelo --comprobaciones` dice cuáles quedan)
- Modify: `CLAUDE.md` (párrafo de F3.1 junto al de F2, con `pacto modelo --comprobaciones`)

- [ ] **Step 1: Run** `python3 -m pacto run bancos/ordenar/ordenar.pacto` y `bash bancos/medir.sh` → Expected: las cuatro versiones dan lo mismo y `RESULTADOS.md` se reescribe
- [ ] **Step 2: Run** `compilador/target/debug/pacto modelo bancos/ordenar/ordenar.pacto --comprobaciones` → apuntar en `RESULTADOS.md` ("Cómo leerlo") qué comprobaciones quedan en `mezcla` y por qué (por ejemplo, `regs[de[i]]` depende de los datos)
- [ ] **Step 3: Run** `cd compilador && cargo test --no-fail-fast && cargo clippy --all-targets -- -D warnings` y `python3 probar.py` → Expected: todo en verde, 28 de 28
- [ ] **Step 4: Commit y PR** contra `main` ("va después de #6"), con las cifras de antes y después
