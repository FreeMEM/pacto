# Genéricos de usuario: diseño (F8)

Fecha: 2026-12-22. Estado: propuesto, sin construir. Sale del commit `e6231a7` de F7.1 (`2026-12-22-bibliotecas-externas-design.md`), así que su PR va apilado sobre el de F7.1.

Hoy solo son genéricos los tipos del sistema: `List`, `Array`, `Option`, `Result`. Un programa que necesita una cola de sonidos y otra de imágenes escribe la cola dos veces. Fases, cada una en su rama y su PR:

- **F8.1. Tipos y funciones con parámetros.** Guardar, mover y prestar valores de cualquier tipo.
- **F8.2. Tamaños.** `N` como parámetro, para `Array[T, N]`.
- **F8.3. Condiciones sobre `T`.** Sumar, comparar o copiar un `T`. Con su propio diseño; aquí solo se le reserva el sitio.

## Principios

- **Se comprueba una vez, en la definición.** Una función genérica correcta lo es para todos los tipos. El error sale donde está el fallo, no donde se usa.
- **No cuesta nada al ejecutar.** Cada tipo usado tiene su propia copia compilada, igual que si se hubiera escrito a mano.
- **La firma dice todo.** Lo que una función puede hacer con `T` se lee en ella.

## F8.1. Tipos y funciones con parámetros

### Qué escribe el programador

```
type Par[A, B] { primero: A, segundo: B }

enum Arbol[T] { Hoja(valor: T), Vacio }

fn da_la_vuelta[A, B](p: Par[A, B]) -> Par[B, A] {
    Par { primero: p.segundo, segundo: p.primero }
}

fn cuantos[T](l: ref List[T]) -> U64 { l.len() }
```

- Los parámetros van entre corchetes tras el nombre. En una función, después de las regiones: `fn f['a, T](x: ref['a] T) -> ref['a] T`.
- **Al llamar no se escriben.** Se deducen de los argumentos: `da_la_vuelta(p)`. Si los argumentos no bastan, del tipo que se espera: `let c: Cola[I16] = vacia();`. Si tampoco, E1402, con la anotación como arreglo.
- Un número sin tipo cuenta como `I64` y uno con decimales como `F64`, igual que hoy en `Some(3)`, salvo que otro argumento o el tipo esperado digan otra cosa.
- Al construir un registro o una variante se deduce igual: `Par { primero: 1, segundo: "a" }`.

### Qué se puede hacer con un `T`

Moverlo, prestarlo (`ref`, `mut`), guardarlo en un registro, `List`, `Option` o `Result`, y dejarlo morir. Nada más: ni operadores, ni `.copy()`, ni métodos, ni campos (E1403).

Un `T` se trata como un tipo que **no se copia**: usarlo dos veces es E0501 y sacarlo de un préstamo, E0506. Así la función vale también para un recurso de F7, que no se puede duplicar.

### Las reglas

1. **`T` nunca es una llave** ni contiene una (E1404). Si pudiera serlo, `Par[Key[Console], U64]` guardaría una llave.
2. **`T` no es un préstamo.** Los préstamos siguen saliendo solo por regiones.
3. **Los nombres de los parámetros** no repiten un tipo que exista ni otro parámetro, y todos se usan en la firma o en los campos (E1401).
4. **Una copia no puede pedir otra mayor sin fin.** `fn f[T](x: T) { f(Par { primero: x, … }) }` necesitaría infinitas copias: E1405 al pasar de 64 niveles de anidamiento.
5. **`Array[T, N]` con `T` de parámetro no se admite en F8.1**: solo lleva tipos que se copian, y eso es una condición sobre `T` (F8.3).
6. **`main` no es genérica**, ni lo son los refinados ni lo declarado en `extern`.
7. **Los efectos no dependen de `T`**, con una excepción que hay que resolver: soltar un `T` que lleva un recurso de F7 llama a C, y eso pide `extern`. Se mira en cada uso: si el tipo concreto contiene un recurso, quien llama y la función genérica tienen que declarar `extern` (E0201 en la llamada). Es la única comprobación que no se hace en la definición.

### Errores nuevos

| Código | Cuándo |
| --- | --- |
| E1401 | Parámetro de tipo repetido, sin usar o con el nombre de otro tipo |
| E1402 | No se puede deducir un tipo en una llamada |
| E1403 | Operación que `T` no permite |
| E1404 | Una llave en el lugar de `T` |
| E1405 | Copias sin fin |

Un número equivocado de argumentos de tipo sigue siendo E0702, como en `List`.

### Cómo se hace en el compilador

1. **`sintaxis`**: `Funcion`, `Registro` y `Enumeracion` ganan `tipos: Vec<(String, Pos)>`. En `modulos.rs`, un parámetro no se completa con el nombre del módulo.
2. **`comprobar`**, fichero nuevo `generico.rs`: sustituir parámetros en un tipo, casar un tipo con parámetros contra uno concreto y las reglas de arriba. Dentro del cuerpo, `T` es un `Ty` con su nombre, que `is_copy` da por no copiable. `x_call`, `x_recordlit`, `enum_ctor`, los campos y los patrones sustituyen antes de comparar.
3. **`tipado.rs`**: aquí se hacen las copias. Una llamada deduce los tipos, da nombre a la copia (`da_la_vuelta[U64, Text]`) y la apunta en una cola; `tipar` la vacía. Los registros y las enumeraciones, igual: `TN::Rec("Par[U64, Text]")`.
4. **`mir` y `llvm`** reciben un programa sin genéricos y no deberían cambiar: buscan registros y funciones por su nombre, y los símbolos de LLVM ya van entre comillas. Es lo primero que hay que comprobar.
5. **`ejecutar`**: los valores llevan su propio tipo, así que el cuerpo corre tal cual. Hay que vigilar las fronteras: `check_value` y `a_tipo` miran el nombre del tipo (`F32`, `U8`, un refinado) y con `T` no harían nada. El valor ya pasó por ahí al entrar, salvo los literales: `Par { primero: 0.1, … }` donde se espera `Par[F32, …]` tiene que redondear igual que lo compilado.
6. **`resumen` y `modelo`**: la función sale una vez, con sus parámetros. Los modelos de los programas de hoy no cambian. `--comprobaciones` y las trampas citan el nombre sin los tipos.

## F8.2. Tamaños

```
type Buf[N: Size] { datos: Array[F32, N], pos: U64 }
fn suma[N: Size](a: ref Array[F32, N]) -> F32 { ... a.len() ... }
```

`N` es un número mayor que 0 conocido al compilar. Se deduce igual que un tipo. Dentro vale como un `U64` constante, así que `demostrar.rs` puede quitar comprobaciones de índice en cada copia. Sin cuentas con `N` (`N + 1`) en esta fase.

Es lo que la sesión de audio y vídeo prevé necesitar primero: tablas de onda, búferes de mezcla y la memoria de 64 KB. Es una previsión: aún no hay un programa que lo pida.

## Pruebas

- `oro/genericos/`: par, árbol, cola con listas, funciones que se llaman entre sí con tipos distintos, genéricos de otro módulo, `T` con `Text` dentro (se libera una vez) y `F32` con literales. Cada uno con su `.esperado`, y lo mismo en `run`, `build` y WASM.
- `oro/genericos-mal/`: un caso por error, y E0501 y E0506 sobre un `T`.
- Un recurso de F7 dentro de `Par[Conexion, Text]`: se cierra una vez, `.copy()` no compila y sin `extern` tampoco.
- Con `-fsanitize=address`: ni fugas ni dobles liberaciones.
- **Sin coste**: la LLVM IR de `da_la_vuelta[U64, Text]` es la misma que la de la función escrita a mano, salvo los nombres.
- Los 63 casos del oro dan lo mismo, byte a byte.

F8.1 está hecha cuando `ejemplos/cola.pacto` usa una misma cola con dos tipos y todo lo anterior pasa.

## Qué queda fuera

- Rasgos, métodos de usuario y funciones como valores.
- Escribir los tipos en la llamada (`f[U64](x)`). La sintaxis queda libre por si hace falta.
- Genéricos sobre regiones o efectos.

## Decisiones que puede cambiar Francisco

| Decisión | Propuesta | Alternativa |
| --- | --- | --- |
| Cuándo se comprueba | Una vez, en la definición (como Rust) | En cada uso (como C++): más permisivo sin condiciones, pero los errores salen lejos del fallo |
| Cómo se compila | Una copia por tipo | Una sola con punteros: ejecutable menor, más lento; va contra la meta de ganar a C |
| Tipos en la llamada | Solo deducidos | También escritos: útil si no se deducen, a cambio de dos formas de decir lo mismo |
| Orden | Tipos, tamaños, condiciones | Condiciones antes que tamaños, si se quiere un `ordena[T]` antes que el audio |
