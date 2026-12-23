# Plan de F8: genéricos de usuario

Diseño: `docs/superpowers/specs/2026-12-22-genericos-design.md`. Cada fase va en su PR y acaba con `cargo test` entero.

## F8.1: tipos y funciones (hecha)

- [x] `sintaxis`: parámetros de tipo en `type`, `enum` y `fn`, y que los módulos no los completen con su nombre.
- [x] `comprobar/src/generico.rs`: reglas E1401 y E1402, deducción al llamar y al construir, y `extern` cuando `T` es un recurso.
- [x] `comprobar/src/tipado.rs`: una copia por cada tipo usado; E1403 si no acaban.
- [x] `mir` y `llvm`: nombres sin tipos en las trampas y al escribir un registro.
- [x] `resumen` y `modelo` enseñan los parámetros.
- [x] Pruebas: `oro/genericos/`, `oro/genericos-mal/`, `oro/externo/genericos.pacto`; `run`, nativo y WASM dan lo mismo; sin coste frente a lo escrito a mano; AddressSanitizer.
- [x] Especificación y `CLAUDE.md`.

## F8.3a: `T: Copy` (hecha, antes que F8.2)

La sesión que hace los programas de medios la necesita más que los tamaños: sus `Array` son de números y de tamaño fijo.

- [x] `sintaxis`: `fn f[T: Copy]`; en tipos, E0001.
- [x] `comprobar`: `is_copy` dice que sí para ese `T`; E1404 en la llamada; `resumen` y `modelo` lo enseñan.
- [x] Pruebas: `oro/genericos/copia.pacto` y `oro/genericos-mal/{e1404_no_se_copia,e0001_condicion,e0001_en_tipo}.pacto`.

## Abrir registros (hecha)

- [x] `let Par { primero, mut segundo: b, tercero: _ } = p;` en `sintaxis`, `comprobar`, `mir` y `ejecutar`.
- [x] Pruebas: `oro/abrir/`, `oro/abrir-mal/` y `oro/externo/abrir.pacto` (un recurso de C se cierra una vez).

## F8.2: tamaños en las funciones (hecha)

- [x] `sintaxis`: `fn f[T: Copy, N: Size]`; `N` como tamaño en `Array[T, N]`.
- [x] `comprobar`: `N` sale del tipo de un parámetro (E1401 si no); dentro, un `U64` que no cambia.
- [x] `tipado.rs`: `TN::Tam`, parte del nombre de la copia (`suma[4]`).
- [x] `ejecutar`: `N` es el largo del Array que llega.
- [x] Pruebas: `oro/genericos/tamanos.pacto`, `oro/genericos/tamano_fuera.pacto` y `oro/genericos-mal/e1401_tamano.pacto`.

## F8.2b: tamaños y `T: Copy` en un `type`

- [ ] `type Buf[T: Copy, N: Size] { datos: Array[T, N] }`, para un búfer circular en la pila. Cuando un programa lo pida.

## F8.3b: `T: Ord` (hecha)

- [x] `fn f[T: Ord]` y `fn f[T: Copy + Ord]`; E1405 en la llamada.
- [x] Pruebas: `oro/genericos/orden.pacto` y `oro/genericos-mal/{e1405_orden,e0001_tamano_y}.pacto`.

## F8.3c: `T: Num` (hecha)

- [x] El intérprete sabe qué copia ejecuta (`tipado::copias`), y ve el desbordamiento con el rango de su tipo.
- [x] `+`, `-`, `*`, `/`, comparaciones y literales de 0 a 127 dentro de la genérica; E1406 en la llamada.
- [x] `old(...)` de un `T` que se copia.
- [x] Pruebas: `oro/genericos/numeros*.pacto` y `oro/genericos-mal/e1406_numeros.pacto`.
