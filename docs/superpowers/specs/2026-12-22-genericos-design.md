# Genéricos de usuario: diseño (F8)

Fecha: 2026-12-22. Estado: F8.1 hecha, F8.2 en las funciones, y F8.3 (`T: Copy`, `T: Ord` y `T: Num`); el resto, propuesto. Sale del commit `e6231a7` de F7.1 (`2026-12-22-bibliotecas-externas-design.md`), así que su PR va apilado sobre el de F7.1.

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

fn junta[A, B](a: A, b: B) -> Par[B, A] {
    Par { primero: b, segundo: a }
}

fn cuantos[T](l: ref List[T]) -> U64 { l.len() }
```

- Los parámetros van entre corchetes tras el nombre. En una función, después de las regiones: `fn f['a, T](x: ref['a] T) -> ref['a] T`.
- **Al llamar no se escriben.** Se deducen de los argumentos: `junta(7, "siete")`. Si los argumentos no bastan, del tipo que se espera: `let c: Cola[I16] = vacia();`. Si tampoco, E0901 al compilar, como con `None`.
- Un número sin tipo cuenta como `I64` y uno con decimales como `F64`, igual que hoy en `Some(3)`, salvo que otro argumento o el tipo esperado digan otro entero. Si no cabe en él, E0707.
- **Dentro de un genérico no se convierte nada**: `Par[U8, Text]` no vale donde se pide `Par[U64, Text]`, y un decimal para `F32` se escribe con `.to_f32()`. El intérprete no sabe qué es `T`, y así da lo mismo que lo compilado.
- Al construir un registro o una variante se deduce igual: `Par { primero: 1, segundo: "a" }`.

### Qué se puede hacer con un `T`

Moverlo, prestarlo (`ref`, `mut`), guardarlo en un registro, `List`, `Option` o `Result`, y dejarlo morir. Nada más: ni operadores, ni `.copy()`, ni métodos, ni `match` con literales (E1402). Tampoco lo que copia o compara por dentro: `get`, `unwrap_or`, `contains`, `to_text`.

Un `T` se trata como un tipo que **no se copia**: usarlo dos veces es E0501 y sacarlo de un préstamo, E0506. Así la función vale también para un recurso de F7, que no se puede duplicar.

### Abrir un registro

Pacto no deja sacar dos campos de un mismo registro por separado: con el primero, el registro queda deshecho. Con tipos concretos se copiaba uno; con un `T` no se puede. Por eso hay una forma de sacarlos todos a la vez, que vale para cualquier registro:

```
fn da_la_vuelta[A, B](p: Par[A, B]) -> Par[B, A] {
    let Par { primero, segundo } = p;
    Par { primero: segundo, segundo: primero }
}
```

- El registro se entrega (E0501 si se usa después) y cada campo queda en una variable. No copia ni reserva nada.
- `primero: a` le da otro nombre, `mut primero` lo deja cambiar y `primero: _` lo descarta: muere al acabar el bloque.
- **Se nombran todos los campos** (E0704). Si mañana el registro gana uno, el compilador avisa en cada sitio que lo abre.
- Lo prestado no se abre (E0502), ni el elemento de una lista (E0506).
- Solo un nivel y solo registros: para las enumeraciones está `match`.

### Las reglas

1. **`T` nunca es una llave** ni contiene una (E0302), ni un `CPtr` (E1303). Si pudiera serlo, `Par[Key[Console], U64]` guardaría una llave.
2. **`T` no es un préstamo.** Los préstamos siguen saliendo solo por regiones.
3. **Los nombres de los parámetros** no repiten un tipo que exista ni otro parámetro, y todos se usan en la firma o en los campos (E1401).
4. **Una copia no puede pedir otra mayor sin fin.** `fn f[T](x: T) { f(Caja { dentro: x }) }` necesitaría infinitas copias: E1403 al pasar de 64 niveles de anidamiento o de 4096 copias. Solo lo dice `pacto build`: el intérprete no hace copias.
5. **`Array[T, N]` con `T` de parámetro no se admite en F8.1**: solo lleva tipos que se copian, y eso es una condición sobre `T` (F8.3).
6. **`main` no es genérica**, ni lo son los refinados ni lo declarado en `extern`.
7. **Los efectos no dependen de `T`**, con una excepción que hay que resolver: soltar un `T` que lleva un recurso de F7 llama a C, y eso pide `extern`. Se mira en cada uso: si el tipo concreto contiene un recurso y la función se lo queda (no lo recibe con `ref`), quien llama y ella tienen que declarar `extern` (E0201 en la llamada). Es la única comprobación que no se hace en la definición. **Hueco:** si esa genérica se lo pasa a otra genérica, a la segunda no se le exige; quien lee la primera sí ve `extern`.

### `T: Copy` (F8.3, primera condición)

```
fn llena[T: Copy](n: U64, v: T) -> List[T] effects { alloc } { … }
```

Va antes que los tamaños porque es lo que piden los programas de audio y vídeo: hacer una lista con n veces el mismo valor.

- `Copy` pide un tipo que **se copia solo**: números, `Bool`, refinados de ellos, enumeraciones sin datos, y `Option` y `Result` de todo eso. Un `Text` o una lista no valen (E1404 en la llamada), aunque tengan `.copy()`: esa copia reserva memoria y la firma tendría que decirlo.
- Dentro, el `T` se usa como un número: dos veces, sacado de una lista prestada, con `.copy()`, `get`, `unwrap_or` y en `Array[T, 4]`. Sumarlo o compararlo sigue siendo E1402.
- Una genérica que llama a otra que pide `Copy` tiene que pedirlo también (E1404).
- Solo en funciones. En un `type` o un `enum` es E0001: habría que mirarlo en cada sitio donde se nombra el tipo. Hará falta para un búfer con un `Array[T, N]` dentro, con F8.2.

### `T: Ord` (F8.3, segunda condición)

```
fn ordena[T: Copy + Ord](l: mut List[T]) { … if l[i] > l[m] { … } }
```

- `Ord` pide un número (también refinado) o un `Text` (E1405 en la llamada). Da `==`, `!=`, `<`, `<=`, `>` y `>=` entre dos valores del mismo `T`; con otro tipo o con un literal, E0707.
- No implica `Copy`: se escriben las dos, `T: Copy + Ord`. Sin `Copy` se comparan los elementos de una lista sin sacarlos.
- Con decimales, `NaN` no es mayor ni menor que nada: una lista que lo lleve no queda ordenada. Es lo que ya pasa sin genéricos.
- No se comparan listas ni registros con un `T` dentro (E1402).

### `T: Num` (F8.3, tercera condición)

```
fn suma[T: Num](l: ref List[T]) -> T { let mut s: T = 0; for i in 0..l.len() { s += l[i]; } s }
```

- `Num` pide un entero, `F32` o `F64` (E1406 en la llamada). Implica `Copy` y `Ord`. Un refinado no vale: una suma podría no cumplir su condición.
- Da `+`, `-`, `*`, `/` y las comparaciones entre dos `T`. No da `%`, las de bits, las que dan la vuelta ni el signo menos (E1402): no existen en todos los números.
- Un literal entero de 0 a 127 vale como `T`, porque cabe en todos. Otro número, o uno con decimales, se recibe como parámetro (E0707). `let mut s = 0` sin tipo sigue siendo `I64`: se escribe `let mut s: T = 0`.
- `/` es la división de cada tipo: con enteros quita los decimales y entre cero para (R0005); con decimales da `inf`.
- El desbordamiento (R0003) se comprueba en cada operación con el rango de su tipo, también en `pacto run`.

**Cómo sabe el intérprete qué es `T`.** Si el programa tiene alguna función `T: Num`, lo tipa antes de empezar y guarda, por cada copia (`suma[U8]`), el tipo de cada cuenta, qué literales son decimales y a qué copia llama cada llamada (`tipado::copias`). Al llamar, la copia de quien llama dice cuál es la siguiente. Un programa sin `Num` no paga nada.

### Errores nuevos

| Código | Cuándo |
| --- | --- |
| E1401 | Parámetro de tipo repetido, sin usar o con el nombre de otro tipo |
| E1402 | Operación que `T` no permite |
| E1403 | Copias sin fin |
| E1404 | Un tipo que no se copia donde se pide `T: Copy` |
| E1405 | Un tipo que no se ordena donde se pide `T: Ord` |
| E1406 | Un tipo que no es un número donde se pide `T: Num` |

Un número equivocado de argumentos de tipo sigue siendo E0702, como en `List`.

### Cómo se hace en el compilador

1. **`sintaxis`**: `Funcion`, `Registro` y `Enumeracion` ganan `tipos: Vec<(String, Pos)>`. En `modulos.rs`, un parámetro no se completa con el nombre del módulo.
2. **`comprobar`**, fichero nuevo `generico.rs`: sustituir parámetros en un tipo, casar un tipo con parámetros contra uno concreto y las reglas de arriba. Dentro del cuerpo, `T` es un `Ty` con su nombre, que `is_copy` da por no copiable. `x_call`, `x_recordlit`, `enum_ctor`, los campos y los patrones sustituyen antes de comparar.
3. **`tipado.rs`**: aquí se hacen las copias. Una llamada deduce los tipos, da nombre a la copia (`junta[U64, Text]`) y la apunta en una cola; `tipar` la vacía. Los registros y las enumeraciones, igual: `TN::Rec("Par[U64, Text]")`.
4. **`mir` y `llvm`** reciben un programa sin genéricos y no cambian, salvo para citar los nombres sin sus tipos en las trampas y al escribir un registro.
5. **`ejecutar`** no cambia: los valores llevan su propio tipo y el cuerpo corre tal cual. Lo que no sabría hacer (redondear a `F32` o mirar si un literal cabe en `T`) lo cierra el comprobador antes.
6. **`resumen` y `modelo`**: la función sale una vez, con sus parámetros. Los modelos de los programas de hoy no cambian. `--comprobaciones` y las trampas citan el nombre sin los tipos.

## F8.2. Tamaños

```
fn suma[N: Size](a: ref Array[F32, N]) -> F32 { … for i in 0..N { … } }
fn gira[T: Copy, N: Size](a: mut Array[T, N]) { … }
```

- `N` es un número mayor que 0 conocido al compilar. Se deduce en cada llamada, como un tipo, y cada tamaño usado tiene su copia (`suma[4]`).
- **Sale de un parámetro**: alguno tiene que ser `Array[…, N]` (E1401). Así el intérprete lo sabe mirando el Array que llega.
- Dentro se lee como un `U64` que no cambia (E0401) y es una constante en cada copia, así que `demostrar.rs` quita comprobaciones de índice.
- Con él se declaran otros: `let r: Array[Bool, N] = Array.fill(false);`. Con una lista escrita no, porque el largo cambia (E0707).
- No es un tipo (E0702). Sin cuentas en el tipo (`Array[T, N + 1]`); con el valor, las que se quiera.

**Falta** ponerlo en un `type` (`type Buf[N: Size] { datos: Array[F32, N] }`): el intérprete no sabría cuánto vale al construirlo. Nadie lo pide aún: los `Array` de los programas de medios tienen el tamaño fijo.

## Pruebas

- `oro/genericos/`: registros, árbol, cola en otro módulo con dos tipos, funciones que se llaman entre sí, `T` con `Text` dentro y `F32`. Cada uno con su `.esperado`, en `run` y en `build`.
- `oro/genericos-mal/`: un caso por error, y E0501 y E0506 sobre un `T`.
- `oro/externo/genericos.pacto`: un recurso de C dentro de un `Par` se cierra una vez, también con `-fsanitize=address`; `.copy()` no compila y sin `extern` tampoco.
- **Sin coste**: la LLVM IR de `junta[I64, Text]` es la misma que la de la función escrita a mano, salvo los nombres (`generico_sin_coste`).
- Los 63 casos del oro dan lo mismo, byte a byte.

F8.1 está hecha cuando `oro/genericos/colas.pacto` usa una misma cola con dos tipos y todo lo anterior pasa.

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
