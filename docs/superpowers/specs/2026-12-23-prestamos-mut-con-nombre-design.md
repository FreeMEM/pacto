# Préstamos `mut` con nombre: `let x = mut lugar`

Fecha: 2026-12-23. Estado: propuesto, sin implementar. Lo piden los reproductores de `medios/`, que hoy lo rodean con funciones que reciben `mut`.

## El problema

```
// Hoy: el lugar se repite en cada línea, y cada `[i]` se comprueba otra vez.
e.notas[i].volumen = 0;
e.notas[i].fase += e.notas[i].paso;

// Lo que se quiere
let n = mut e.notas[i];
n.volumen = 0;
n.fase += n.paso;
```

`let x = ref lugar` ya existe, pero solo sirve para leer.

## Las reglas

1. **`let x = mut lugar;`** da un nombre a una variable o a una parte de ella para cambiarla. La raíz tiene que poder cambiarse: `let mut`, un parámetro `mut` u otro préstamo `mut` (E0402 si no).
2. **Mientras `x` viva, la raíz no se toca**: ni se lee, ni se cambia, ni se presta, ni se entrega (E0505). `x` vive hasta el final del bloque donde se declaró, igual que las vistas de hoy. Para acabar antes se abre un bloque: `{ let n = mut e.notas[i]; … }`.
3. **`x` se usa como un parámetro `mut`**: se lee, se asigna (`x = v`, `x.campo = v`), se le hace `push` si es una lista y se pasa como `ref x` o `mut x`. No se entrega (E0502), no se guarda (E0506) y no se devuelve (E0503).
4. **El lugar se calcula una vez**, al declarar. El índice se comprueba ahí (R0004), y cambiar `i` después no mueve `x`.
5. **No hay `let mut x = mut lugar`** (E0001): `x` no puede pasar a nombrar otro sitio. `x = v` cambia lo que hay en el lugar.
6. **Solo en un `let` y sin tipo escrito**, como `ref`.
7. **En `par for`** se permite dentro del cuerpo sobre `lista[i]`, con la `i` del bucle. Sobre otra cosa, E1202, como hoy.

La regla 2 bloquea la raíz entera, no solo el lugar: con `n = mut e.notas[i]` vivo tampoco se lee `e.reloj`. Es lo más sencillo de explicar y de demostrar. Permitir los campos separados (`e.reloj` sí, `e.notas` no) usa la misma cuenta que ya hace `separados` en las llamadas, y va en una segunda fase.

## La regla de `caja(mut l, l.an)`

Hoy es E0505, aunque `caja(mut l, l.an + 0)` compila y hace lo mismo. **Un argumento que se pasa sin `ref` ni `mut`, y cuyo tipo se copia, deja de contar en E0505**: su valor se saca antes de entrar en la función, así que no puede ver el cambio. Siguen siendo E0505 `caja(mut l, ref l.an)` y `caja(mut l, l.nombre)` con un `Text`, que se movería.

Los argumentos se calculan de izquierda a derecha y antes de la llamada. `f(mut l, l.an)` da el `an` de antes, en `run` y en lo compilado.

## Cómo se hace

- **Analizador:** `mut` delante de una expresión, donde hoy se admite `ref`; nodo `ExprK::Mut`.
- **Comprobador:** la variable lleva `mode: Mut` y `origenes`, más una marca de exclusiva. Al leer una variable se mira si es origen de una exclusiva viva; hoy solo se mira al cambiarla.
- **Tipado:** otra clase de local, que es un puntero que se puede escribir (`Clase::Mut`, la de los parámetros).
- **MIR y LLVM:** el puntero ya existe para los parámetros `mut`. No lleva `noalias`: LLVM solo lo admite en parámetros. Lo que se gana es una comprobación de índice en lugar de varias.
- **Intérprete:** `place` ya da un lugar con los índices calculados; la variable guarda ese lugar y no una copia.

## Fases

| Fase | Qué | Pruebas |
| --- | --- | --- |
| 1 | `caja(mut l, l.an)` | Un caso que vale y dos que siguen siendo E0505 |
| 2 | `let x = mut lugar`, con la raíz entera bloqueada | `oro/prestamos/`, `oro/prestamos-mal/` (uno por regla), AddressSanitizer |
| 3 | Campos separados y `par for` | ThreadSanitizer |

## Qué queda fuera

`match mut m { M.Uno(a) => cambia(mut a) }`, para cambiar una enumeración por dentro. Necesita estas mismas reglas, así que va después y con su propio diseño.

## Lo que decide Francisco

- **¿La raíz entera bloqueada (fase 2), o esperar a tener los campos separados (fase 3)?** Propongo empezar por la 2: lo que compila en la 2 sigue compilando en la 3.
- **¿Hasta el final del bloque, o hasta el último uso?** Propongo el final del bloque, que es lo que ya hacen las vistas. Hasta el último uso es más cómodo, pero habría que cambiarlo también en `ref`.
