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

## F8.2: tamaños (`N: Size`)

- [ ] `sintaxis`: `[T, N: Size]` en `type`, `enum` y `fn`; `N` como tamaño en `Array[T, N]`.
- [ ] `comprobar`: deducir `N` del tipo del array; `N` como `U64` de solo lectura en el cuerpo; error si no coincide.
- [ ] `T: Copy` en un `type`, para guardar un `Array[T, N]` en un registro.
- [ ] `tipado.rs`: `N` como parte del nombre de la copia (`suma[4]`).
- [ ] `mir/src/demostrar.rs`: comprobar que un índice menor que `N` se demuestra en cada copia.
- [ ] El intérprete: de dónde saca `N`, porque hoy no sabe de tipos.
- [ ] Pruebas como en F8.1, con un búfer de audio.

## F8.3b: sumar y comparar un `T`

Lleva su propio diseño.
