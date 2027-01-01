# Especificación de Pacto 0.2

Dec 20, 2026 · @Francisco

## Resumen

Pacto 0.2 es el lenguaje que compila el compilador de Rust (`compilador/`, `pacto build`). Parte de 0.1 y la cambia para que el código sea tan rápido como C sin perder ninguna garantía. El código lo escribe un agente. La persona no lo lee: ve en PactoCode qué llaves pide cada parte, qué promete, qué memoria reserva y qué comprobaciones quedan. La 0.1 (`especificacion-pacto-0.1.md`) queda como historia y es la que entiende el prototipo de Python.

Qué cambia respecto a 0.1:

1. **Reservar memoria es un efecto** (`alloc`). Una función que no lo declara no reserva memoria en el montón, garantizado.
2. **Nada se copia sin decirlo.** Leer un campo lo mueve o lo presta; `lines`, `split` y `trim` dan vistas del texto original; `.copy()` es la única copia de algo que no se copia solo.
3. **Préstamos que se devuelven, con regiones** (`fn mayor['a](l: ref['a] List[T]) -> ref['a] T`). Siempre escritas, sin reglas que las adivinen.
4. **Números con decimales** (`F32`, `F64`) y **arrays de tamaño fijo** en la pila (`Array[T, N]`).
5. **Comprobaciones demostradas.** Las que el compilador demuestra que no fallan, desaparecen; las demás se dicen.
6. **Lo que Pacto sabe, se lo dice a LLVM**: lo prestado no se solapa (`noalias`) y lo prestado con `ref` no cambia mientras dura la llamada.

Lo que sigue de 0.1:

1. **Palabras clave en inglés.** `fn`, `type`, `requires`, `effects`. Los modelos han visto muchísimo código así y lo escriben mejor desde el primer día. Los comentarios y los nombres pueden ir en cualquier idioma.
2. **Todo efecto en la firma.** Una función sin `effects` es pura; si llama a algo con efectos, el compilador la rechaza.
3. **Las llaves no se fabrican.** Solo existen las que el sistema entrega a `main` por sus parámetros, y solo se pueden pasar o restringir.
4. **Préstamos visibles en la llamada.** `copy(ref a, mut b)`: leyendo una llamada se sabe qué se lee y qué se modifica sin abrir la otra función.
5. **Sin tiempos de vida escondidos.** Un préstamo no se guarda nunca en un registro; solo sale de una función si la firma escribe su región.
6. **Contratos en la firma.** `requires` y `ensures`, comprobados en ejecución en el nivel 1; la prueba formal llega en versiones posteriores.
7. **Genéricos con corchetes.** `List[U32]`, `Result[T, E]`: sin ambigüedad con `<` y `>`.
8. **Un compilador en Rust** con LLVM (`pacto build`, para x86-64 y ARM64), un intérprete (`pacto run`) y las mismas órdenes que el prototipo de Python, que sigue en 0.1 hasta que desaparezca.

## Léxico

El código fuente es UTF-8. Las palabras clave están en inglés; los textos y los comentarios pueden ir en cualquier idioma. Un nombre lleva letras de los alfabetos latino, griego y cirílico, con sus tildes, cifras y `_`.

| Grupo | Palabras |
| --- | --- |
| Estructura | `module`, `level`, `use`, `pub`, `type`, `enum`, `fn` |
| Variables y préstamos | `let`, `mut`, `ref` |
| Control | `if`, `else`, `match`, `for`, `in`, `while`, `break`, `continue`, `return` |
| Efectos y contratos | `effects`, `requires`, `ensures`, `where`, `old`, `result`, `value` |
| Valores | `true`, `false` |
| Código de fuera | `unsafe`; y solo en su sitio, `extern`, `lib` y `drop` |
| Solo en su sitio | `const`, al empezar una declaración |
| Reservadas para después | `region`, `trait`, `impl` |

- **Regiones.** Un apóstrofo y un nombre: `'a`, `'datos`. Solo van en la firma de una función.

- **Nombres.** Valores y funciones en `snake_case`; tipos y variantes en `PascalCase`. `pacto fmt` escribe un programa de su única forma (véase "Formato").
- **Enteros.** `42`, `1_000_000`, `0xFF`. Un literal no tiene tipo fijo hasta que se usa. Si nada lo dice, `I64`, o `U64` si no cabe; uno mayor que el mayor `U64` es un error de sintaxis (E0001). Si no cabe en el tipo que toma, no compila (E0707): `let x: U8 = 300;`, o `x + 300` con `x: U8`. Tampoco un caso de un `match` con un número que no cabe en lo que se mira, porque no encajaría nunca. Al comparar, en cambio, conserva el suyo: `x < 300` vale con `x: U8`.
- **El byte de una letra.** `b'a'` es 97, y `b'{'`, 123. Es un entero escrito de otra forma, así que toma el tipo que toque y vale donde vale uno: `c == b'/'`, `c in b'0'..=b'9'`, `c - b'0'`, los casos de un `match` y las constantes. Entre los apóstrofos va una sola letra de las del teclado inglés, o `\n`, `\r`, `\t`, `\0`, `\'` y `\\`. Una como la `ñ` ocupa dos bytes, y no vale (E0001): los de un texto son `"ñ".bytes()`. Pacto no tiene un tipo para una letra suelta: `'a'`, sin la `b`, es E0001.
- **Constantes.** `const RELOJ: U64 = 3579545;`, fuera de las funciones, y con `pub` si se usa desde otro módulo. Su nombre va en mayúsculas y su tipo se escribe siempre (E0001 si no): un número, `Bool`, `Text`, un registro, una enumeración, un `Option`, un `Result`, una `List` de ellos o un `Array` de números o de `Bool` (E0713 con otro). Su valor se calcula al compilar, así que solo lleva valores escritos, otras constantes, en cualquier orden, y cuentas entre ellos con `+ - * / %` y, entre enteros, `<< >> & | ^` (E0713 si lleva otra cosa, E0714 si depende de sí misma). Esas cuentas entre enteros son exactas, del menor `I64` al mayor `U64`: solo importa que quepa el resultado (E0707). Las de decimales se hacen en `F64`.
  - Usarla es como escribir su número, pero con su tipo: si `ESCALON` es `U8`, `x + ESCALON * 2` se hace en `U8`. El compilador ve cuánto vale: `l[i & TAPA]` no lleva comprobación si `TAPA` deja `i` dentro de la lista, y dividir entre una que vale 0 no compila (E0712).
  - Sirve de tamaño, `Array[U8, CANALES]`, y de caso de un `match`, `chip.SILENCIO => …`, menos si lleva decimales, es una tabla, un registro o un caso de una enumeración (E0713). Una variable con el mismo nombre la tapa, y mientras tanto no sirve de caso.
  - No es una función ni una variable: ni `RELOJ()` (E0101) ni `RELOJ = 3` (E0401).
  - **Tablas.** `const TONOS: Array[U16, NOTAS] = [856, 808, …];`: cada elemento es un valor como los de arriba, y su tamaño, un número u otra constante. El programa lleva una sola copia: `TONOS[i]`, `TONOS.len()`, `for x in TONOS` y `f(ref TONOS)` no la copian. `let mut t = TONOS;` da una copia que se puede cambiar; `TONOS[0] = 3` no compila (E0401).
  - **Listas.** `const DIAS: List[Text] = ["lunes", "martes", …];`: no hay que contar cuántos lleva, puede llevar textos y puede estar vacía. Tampoco reserva memoria, ni pide `alloc`. Se lee y se presta como cualquier otra, `DIAS[i]`, `for d in DIAS`, `t in DIAS`, `f(ref DIAS)`, y una función la puede devolver prestada, entera o una parte: `fn dia['a](n: U64) -> ref['a] Text { ref DIAS[n % 7] }`. Como es de todos, no se entrega (E0506): `let mut l = DIAS.copy();` da una que se puede cambiar, y `DIAS.push("x")` no compila (E0401). Un `Array` constante puede salir de una `List` del mismo tamaño, y al revés.
  - **Registros.** `const DO: Nota = Nota { nombre: "do", midi: BASE, hz: 261.6 };` y `const NOTAS: List[Nota] = [DO, Nota { … }];`: llevan números, `Bool`, textos, listas y otros registros, unos dentro de otros. No vale un tipo con condición ni uno genérico (E0713), tampoco dentro de un campo. Cada campo se mira como en una función: han de estar todos (E0704), y cada número escrito, caber en el suyo (E0707). Se leen sin copiarlos y sin reservar, `NOTAS[i].hz`, y no se entregan, tampoco uno de sus campos (E0506), salvo los que se copian solos: `DO.midi` sí, y `DO.nombre` pide `ref` o `.copy()`.
  - **Casos.** `const COMUN: Modo = Modo.Mayor;`, `const ESC: Tecla = Tecla.Mando(27, "salir");`, `const TOPE: Option[U8] = Some(99);` y `const NADIE: Option[Text] = None;`: con lo mismo dentro que un registro, y también en sus campos y en una lista. Un `match` y un `if let` los miran donde están, sin copiarlos ni reservar. No se entregan (E0506), salvo los que se copian solos, como `TOPE`, y los casos sin datos, que es como escribirlos. Si un caso lleva algo que no puede ir en una constante, los demás de su enumeración sí valen. No vale llamar a un método, tampoco de otra constante: ni `TOPE.unwrap_or(0)` (E0713).
- **Texto.** Entre comillas dobles, con `\n`, `\r`, `\t`, `\0`, `\"` y `\\`. Otra letra tras la barra es E0001.
- **Valores en un texto.** Con una `f` delante, lo que va entre llaves es una expresión: `f"hola {nombre}, {n + 1} veces"` vale lo mismo que `"hola " + nombre + ", " + (n + 1).to_text() + " veces"`, y también usa `alloc`. Un texto se lee, no se entrega. Una llave de verdad se escribe doble, `{{` y `}}`. Sin la `f`, las llaves de un texto son llaves.
  - **Cómo se escribe.** Detrás de la expresión y de dos puntos va el ancho, los decimales o la base, sin espacios:

    | Se escribe | Sale |
    |---|---|
    | `f"{x:.2}"`, con dos decimales | `3.14` |
    | `f"{n:5}"`, hasta cinco letras de ancho | `"   42"` |
    | `f"{t:10}"` | `"pan       "` |
    | `f"{n:<5}"` y `f"{t:>10}"`, a la izquierda y a la derecha | `"42   "` y `"       pan"` |
    | `f"{n:05}"`, con ceros delante | `00042` |
    | `f"{n:x}"`, `f"{n:X}"` y `f"{n:b}"`, en base 16 y en base 2 | `2a`, `2A` y `101010` |
    | `f"{x:08.2}"` y `f"{b:02x}"`, varias cosas a la vez | `00003.14` y `0a` |
    | `f"{t:>{ancho}}"` y `f"{x:.{n}}"`, con una cuenta entre llaves | |

    Si no se dice el lado, un número va a la derecha y lo demás a la izquierda. El ancho se cuenta en letras, como `t.len()`, y lo que no cabe no se corta. Los decimales son de un `F32` o un `F64`: se redondea lo que vale de verdad, y un empate va al par, así que `f"{2.5:.0}"` es `2`. La base es de un entero, y un negativo lleva su signo: `-2a`. Los ceros son de los números, van detrás del signo, y un infinito se rellena con espacios. El ancho y los decimales entre llaves son un `U64`, y se calculan detrás de lo que se escribe. Otra cosa es E0001, y una que ese tipo no tiene, E0707.
- **Comentarios.** `//` hasta el final de la línea.
- **Unidad.** `()` es el valor vacío, lo que devuelve una función sin resultado.

## Tipos

Todo tipo tiene un tamaño y un significado explícitos: no hay `int` a secas, ni nulos. Un entero pasa de un tipo a otro sin decirlo: si siempre cabe, no cuesta nada; si puede no caber, se comprueba (R0003).

| Tipo | Qué es | Se copia o se mueve |
| --- | --- | --- |
| `U8` `U16` `U32` `U64` | Enteros sin signo | Se copia |
| `I8` `I16` `I32` `I64` | Enteros con signo | Se copia |
| `F32` `F64` | Números con decimales, IEEE 754 (ver abajo) | Se copia |
| `Bool` | `true` o `false` | Se copia |
| `()` | Unidad: sin valor | Se copia |
| `Text` | Texto UTF-8 | Se mueve |
| `List[T]` | Lista que crece, en el montón | Se mueve |
| `Array[T, N]` | N elementos de un tipo que se copia, en la pila | Se mueve; `.copy()` lo copia |
| `Option[T]` | `Some(x)` o `None` | Se copia si `T` se copia |
| `Result[T, E]` | `Ok(x)` o `Err(e)` | Se copia si `T` y `E` se copian |
| `Key[K]` | Una llave del sistema (ver Efectos y llaves) | Se mueve; nunca se fabrica |
| Registros y enumeraciones | Definidos por el programa | Se mueven, salvo enumeraciones sin datos |

**Números con decimales.** `F32` y `F64` siguen IEEE 754 al pie de la letra, sin `fast-math`, y dan lo mismo en el intérprete, en x86-64 y en ARM64.

- Se escriben con punto y al menos un dígito a cada lado (`1.5`, `0.25`), con exponente si hace falta (`1.0e-9`). `1.` y `.5` no son números, para que `0..3` siga siendo un rango. Sin otro tipo que lo fije, un decimal es `F64`.
- `+ - * /` y `-x` entre decimales del mismo tipo. `%` no existe para decimales. Mezclar enteros y decimales, o `F32` y `F64`, es E0707: se convierte con `.to_f64()` o `.to_f32()`.
- Dividir entre cero no para el programa: da `inf`, `-inf` o `NaN`. `NaN` no es igual a nada, ni a sí mismo; con él, toda comparación es falsa salvo `!=`.
- Métodos: `.sqrt()`, `.abs()`, `.min(y)`, `.max(y)`, `.to_f64()`, `.to_f32()` (también en los enteros), `.to_i64()` (trunca hacia cero; con `NaN` o fuera de `I64` para el programa con R0003) y `.to_text()`.
- `print` y `.to_text()` escriben el número más corto que vuelve a dar el mismo valor: `1.0`, `0.1`, `1e-7`, `inf`, `NaN`.
- Un decimal no puede ir en un patrón de `match`, ni servir de índice ni de rango.

**Arrays de tamaño fijo.** `Array[T, N]` guarda N elementos en la pila, sin reservar memoria. N es un número escrito, de 1 a 65536, y T, un tipo que se copia solo (números, `Bool`, enumeraciones sin datos u `Option` de ellos); para lo demás está `List`.

```
fn histograma(n: U64) -> Array[U32, 8] {
    let mut h: Array[U32, 8] = Array.fill(0);
    let mut x: U64 = 12345;
    for i in 0..n {
        x = x * 48271 % 2147483647;
        let c = x % 8;
        h[c] += 1;
    }
    h
}
```

- Se escribe con una lista de exactamente N elementos donde se espera un `Array`: `let a: Array[U64, 3] = [1, 2, 3];`, un campo, el argumento de una llamada, lo que devuelve una función, una asignación, lo que valen un `if`, un `match` o un bloque, dentro de un `Some` o de una lista, o a la derecha de `==`. No reserva memoria. Con otro número de elementos es E0707. O con `Array.fill(v)`, todos iguales, que vale en los mismos sitios. Si nada dice que sea un `Array`, `[1, 2, 3]` es una `List`, y `Array.fill(v)`, E0901; tampoco vale en un parámetro `Array[T, N]` de una genérica si `T` solo saldría de ahí.
- Una tabla de números escritos que no cambia (`let t: Array[U64, 3] = [1, 2, 3];`) está una sola vez en el programa compilado: ponerla dentro de una función no cuesta nada, por grande que sea y por muchas veces que se la llame.
- `a[i]` lee y escribe, comprobado (R0004) salvo que el compilador demuestre que `i` cabe; `a.len()` es N; `for x in a` lo recorre.
- Se entrega, se presta (`ref`, `mut`) o se copia con `.copy()`, que no reserva memoria.

Registros, enumeraciones y tipos refinados:

```
type Expense {
    concept: Text,
    cents: U64,
}

enum Shape {
    Circle(radius: U32),
    Rect(width: U32, height: U32),
}

// Un tipo refinado: un U32 que nunca pasa de 100.
type Percent = U32 where value <= 100
```

- **Construcción.** `Expense { concept: "Café", cents: 180 }`, `Shape.Circle(10)`, `Percent(20)`.
- **Ramas con literales.** Si una rama de un `if` o un `match` es un literal, toma el tipo de las otras, vaya delante o detrás: `if x < 0.0 { 0.0 } else { x }` con `x: F32` es `F32`, y `if c { 4 } else { n }` con `n: U8`, `U8`: un 300 ahí es E0707. Dos ramas que son enteros de distinto tamaño se juntan, como en una cuenta (ver abajo).
- **Enteros de distinto tamaño.** En una cuenta, los dos lados van al tipo más pequeño en el que caben los dos, vaya cual vaya delante: con `a: U8` y `b: U32`, `a + b` y `b + a` son un `U32`; con un `U32` y un `I32`, un `I64`. Vale para `+ - * / %`, `& | ^`, las comparaciones, `min` y `max`, un rango `a..b`, los elementos de `[a, b]` y las ramas de un `if` o de un `match`. No hace falta un `let` antes para ensanchar el pequeño.
  - El resultado se guarda donde sea, y ahí se mira si cabe: `let x: U8 = (a + b) / 1000;`. En `a += b`, el resultado vuelve al tipo de `a`.
  - Un `U64` y uno con signo no tienen un tipo para los dos. La cuenta se hace con lo que vale cada uno, y solo para (R0003) si lo que sale no cabe en un `I64`, o en un `U64` si va a uno: con `i: U64` en 7 y `paso: I64` en -5, `i + paso` es 2, `paso - i` es -12, `paso % i` es -5 y `i.max(paso)`, 7. Así `l[i + paso]` e `i += paso;` se mueven hacia los dos lados. Cada cuenta se mira por su lado: en `let x: U64 = i + paso + 1;`, `i + paso` tiene que caber en un `I64`. Al comparar se comparan los valores, y nada para, tampoco con `o == Some(paso)` si `o` es un `Option[U8]`. Un rango `a..b`, los elementos de `[a, b]` y las ramas de un `if` o un `match` van a un `I64`. Si el `if` o el `match` va a un sitio con tipo, cada rama va directa a ese tipo: `let x: I64 = if c { l.len() } else { -1 };`.
  - En `+%`, `-%` y `*%` manda el de la izquierda, porque dice dónde se da la vuelta; y en `<<` y `>>`, lo que se desplaza.
  - Un número escrito no cuenta: toma el tipo del otro lado, y `a + 300` es E0707. Dentro de una función con un `T: Num` no se mezcla nada (E0707).
- **Decimales dentro de una lista, un `Some`, un `Ok` o un `Err`.** Toman el tipo del sitio al que van (`let l: List[F32] = [0.5, 2.0];`, un campo, un argumento o lo que devuelve la función), o el de los que los acompañan (`[0.5, x]` con `x: F32` es `List[F32]`). Si nada lo dice, `F64`. Igual con un `None` o un `[]`: `[None, Some(3)]` es `List[Option[I64]]`.
- **Elementos de una lista.** Todos del mismo tipo: `[1, "x"]` es E0707. Si son enteros de distinto tamaño, el de la lista es uno en el que caben todos.
- **Desbordamiento comprobado.** Un entero que se sale del rango de su tipo detiene el programa con el error R0003; nunca da la vuelta en silencio. Cada cuenta se hace en su tipo, también a mitad de una expresión: con `a: U8` en 200, `a + 100 - 100` para. Interpretado y compilado paran en el mismo sitio. Lo que se mira al compilar es cada número escrito, no la cuenta: `let x: U8 = 200 + 100;` compila, y para.
- **Dividir enteros entre cero** para con R0005, con `/` y con `%`. Entre un 0 escrito no compila (E0712).
- **Refinados.** La condición tras `where` es pura y usa `value`. Se comprueba cada vez que algo llega a un sitio de ese tipo: un `let`, una asignación, un campo, un parámetro, lo que se devuelve, un elemento de una lista o lo que lleva una variante; si falla, R0006.
  - Un tipo con condición se usa como el que tiene debajo. Una lista, un `Array`, un `Some(…)` o un `None` se escriben donde se espera uno (`let x: Cortos = [1, 2];`, `mira([])`, `Caja { cortos: [1] }`), y se lee `x[i]`, se recorre con `for`, se abre con `match` o `?` y se saca un trozo igual. Solo `with mut` lo rechaza (E0707): los hilos verían la condición a medio cumplir.
  - **Al cambiar por dentro**, también. Tras `x.push(…)`, `x.pop()` y los demás métodos que cambian a `x`, `x[i] = …`, `x.campo = …` o `f(mut x)` se vuelve a mirar la condición de lo que ha cambiado y la de todo lo que lo lleva, de dentro afuera: con `type Buena = Caja where value.n < 30`, `cajas[1].n = 40` para con R0006 si `cajas` es una `List[Buena]`. Dentro de `f`, si pide una `Caja` cualquiera, `x` puede pasar por lo que no valdría: se mira al volver.
  - **Al prestar** algo sin condición a quien la pide (`f(ref n)` o `f(mut n)`, con `n: U64` y `f(x: ref Poco)`), se mira al llamar.
  - La condición se calcula entera cada vez. Si recorre una lista larga, es mejor llenarla sin condición y ponérsela al final: `let x = Ordenada(l);`.
- **Un tipo no se contiene a sí mismo** (E0711), ni por medio de otro o de un `Option`: no tendría tamaño. Tampoco se define consigo mismo (`type U = U where …`), ni por medio de otro o de una lista. Un árbol guarda sus ramas en una lista: `enum Cuenta { Numero(n: I64), Suma(partes: List[Cuenta]) }`.
- **Genéricos.** Con corchetes: `List[Expense]`, `Result[(), IoError]`. Un programa define los suyos con parámetros tras el nombre: `type Par[A, B] { primero: A, segundo: B }`, `enum Arbol[T] { … }`, `fn junta[A, B](a: A, b: B) -> Par[B, A] { … }` (en una función, detrás de las regiones: `fn f['a, T]`).
  - Al llamar o al construir no se escriben: se deducen de los valores y, si no basta, del tipo que se espera (`let c: Cola[F32] = vacia();`).
  - Un `T` se mueve, se presta y se guarda; no se copia, ni se compara, ni se opera, ni se escribe (E1402). La función se comprueba una vez, donde se define.
  - `fn llena[T: Copy](n: U64, v: T)` pide un tipo que se copia solo; dentro, ese `T` se copia. Con otro tipo, E1404. Solo en funciones.
  - `fn ordena[T: Copy + Ord](l: mut List[T])` pide además que se ordene: un número o un `Text` (E1405). Dentro, dos `T` se comparan con `==`, `<` y los demás, uno se busca entre otros con `x in lista` o `contains`, y se resume con `x.hash()`.
  - `fn suma[T: Num](l: ref List[T]) -> T` pide un número, que además se copia y se ordena (E1406; un refinado no vale). Dentro hay `+`, `-`, `*`, `/`, `min`, `max` y comparaciones entre dos `T`, y un literal de 0 a 127 vale como `T` (`let mut s: T = 0;`).
  - `fn suma[N: Size](a: ref Array[I64, N])` vale para un `Array` de cualquier tamaño. `N` sale de un parámetro (E1401) y dentro es un `U64` que no cambia. Solo en funciones.
  - Dentro de un genérico no se convierten números: `Par[U8, Text]` no es `Par[U64, Text]` (E0707). Un campo que no lleva un `T` sí es como el de cualquier registro: con `sitios: List[U32]`, `t.sitios[0] = n` convierte `n`. Lo escrito, en cambio, toma el tipo del sitio al que va, también dentro de una lista y de lo que valen un `if`, un `match` o un bloque: `let x: Par[U8, List[U8]] = Par { a: 1, b: [1, 2] };`. Un entero, si cabe; uno con decimales, `F32` o `F64`; y un tipo con condición se mira (R0006). Un valor que dice una parte de su tipo toma el resto de lo que se espera: el `8` de `Par { a: n, b: 8 }`. Una lista de números escritos y de otros que ya dicen su tipo tiene el del primero que lo dice: con `n: U8`, `[n, 4]` y `[4, n]` son una `List[U8]`, y `[300, n]` es E0707. También al sumar dos escritas: `[4] + [n]`. Un `Array` no se escribe dentro de un genérico: se da antes a un `let` con su tipo.
  - Un `T` no puede ser una llave (E0302). Si es un recurso de C y la función se lo queda, las dos declaran `extern`.
  - `pacto build` hace una copia por cada tipo usado: no cuesta nada al ejecutar.

## Funciones, expresiones y control de flujo

Una función dice en su cabecera todo lo que un revisor necesita: parámetros con su modo de paso, resultado, efectos y contrato. El cuerpo es un bloque cuyo último valor, sin `;`, es el resultado.

```
fn apply_discount(price: U64, discount: Percent) -> U64
    requires price > 0
    ensures result <= price
{
    price - price * discount / 100
}
```

- **Todo es expresión** salvo `let`, la asignación, `return`, `break` y `continue`. `if` y `match` devuelven valor: `let label = if n < 10 { "0" + n.to_text() } else { n.to_text() };` Un `if` sin `else` no da ningún valor: usar el de su rama es E0707.
- **Variables.** `let x = ...` no cambia nunca; `let mut x = ...` puede reasignarse con `=` o con una operación delante: `+=`, `-=`, `*=`, `/=`, `%=`, `+%=`, `-%=`, `*%=`, `&=`, `|=`, `^=`, `<<=` y `>>=`.
- **El tipo de una lista vacía.** `let mut l = [];`, `let mut o = None;` y una llamada que no dice qué lleva, como `let mut d = dic.nuevo();`, no necesitan el tipo escrito: lo dice lo que se hace con la variable en el resto de la función.
  - Manda el sitio al que va entera: lo que devuelve la función, un argumento, un campo, otra variable con tipo, `l + otra`, `l.utf8()`. Si se devuelve como `List[U8]`, es una `List[U8]` aunque en ella se metan `U32`, que se miran al meterlos.
  - Si no va a ninguno, lo primero que se guarda en ella: `l.push(x)`, `l[i] = x`, `l += [x]`, `o = Some(x)`, `d.claves.push(x)`, `dic.pon(mut d, "a", x)`.
  - Si solo se guardan números escritos, es de `I64` o de `F64`, como en `let x = 3;`.
  - Lo demás se mira como si el tipo estuviera escrito en el `let`. Si nadie lo dice, es E0901.
- **El sitio de `a[i] += x`** se calcula una sola vez, antes que `x`: en `l[siguiente(mut k)] += 1`, `k` avanza una vez, y se lee y se escribe en el mismo sitio. Si al calcular `x` la lista cambia, el sitio se vuelve a mirar antes de escribir (R0004 si ya no está). En `a[i] = x`, `x` va antes que `i`.
- **Varios índices** se calculan de izquierda a derecha, y cada uno se mira antes de calcular el siguiente: en `m[9][f()]`, si `m` no llega a 9, es R0004 y a `f` no se la llama.
- **Desde el final.** `l[-1]` es lo último de `l`, `l[-2]` lo de antes, y así. Vale en una lista y en un `Array`, y es un sitio como los demás: se lee, se presta y se cambia (`pila[-1].usado = true`, `f(mut l[-1])`, `ref camino[-1]`). `l` se calcula una sola vez. Si no hay tantos es R0004, que dice el índice como está escrito: `índice -1 fuera de la lista de 0 elementos`. Tras `if l.len() > 0` no se comprueba. Solo cuenta desde el final un número escrito con su menos: una variable que valga -1 está fuera de la lista.
- **Sumar listas.** `a + b` da una lista nueva con los elementos de las dos, y `l += otra` añade los de `otra` al final de `l`. Las dos llevan lo mismo, y algo que se copia sin reservar memoria: números, `Bool`, `Array`, registros hechos de ellos. Con lo demás (`List[Text]`), `a + b` es E0707, y `l += otra` se lleva `otra`: la entrega, y sus elementos pasan a `l` sin copiarse. Después `otra` ya no está (E0501); una prestada no se puede entregar (E0502, E0506), y si hace falta después se escribe `l += otra.copy()`. Sumar algo que no es una lista es E0707: un elemento se añade con `push`. Una lista escrita entre `[ ]` toma el tipo de la otra: en `l + [1, 2]`, el de `l`.
- **Sacar un trozo.** `l[a..b]` da una lista nueva con los elementos de `l` desde `a` hasta antes de `b`. Vale para una `List` y para un `Array`, de lo que se copia sin reservar memoria, como al sumar; con lo demás es E0707. `a` no pasa de `b` ni `b` del largo: si no, es R0004. `l[a..a]` es una lista vacía. Si falta `b`, es hasta el final, `l[2..]`; si falta `a`, desde el principio, `l[..2]`. Uno de los dos se escribe siempre: la lista entera es `l.copy()`, y `l[..]` es E0001. También se cuenta desde el final: `l[..-1]` es todo menos lo último y `l[-3..]`, los tres últimos. `l` se calcula una sola vez. No se le da otro valor en su sitio (`l[0..2] = x` es E0001). De un texto se sacan sus bytes: `t.bytes()[a..b]`.
- **Meter y quitar en medio.** `l.insert(i, x)` mete `x` en el sitio `i` y corre los que hay desde ahí; `i` puede ser `l.len()`, que es como `push`. `l.remove(i)` saca el elemento `i`, lo da y corre los de detrás. Con un `i` que no está es R0004. `l.truncate(n)` deja solo los `n` primeros, y si no hay tantos no hace nada. Valen para una lista de lo que sea: `x` se entrega, lo que da `remove` es propio, y lo que sobra se suelta. `insert` y `remove` cuestan más cuantos más elementos haya detrás.
- **Una lista ya llena.** `[v; n]` da una lista de `n` elementos iguales a `v`: `[0; 2048]`, 2.048 ceros. `v` se calcula una vez, y después `n`, que es una cuenta cualquiera; negativo es R0003, y con 0 sale una lista vacía. `v` es de lo que se copia sin reservar memoria, como al sumar; con lo demás es E0707. El tipo sale como en `[v, v]`: de donde va la lista o del otro lado de la suma (`l + [0; 3]`). La memoria se reserva una vez, justa. Un `Array` se llena con `Array.fill(v)`: su largo ya lo dice su tipo.
- **Una lista hecha con un `for`.** `[x * 2 for x in l if x > 3]` da una lista nueva: por cada `x` de `l` que cumple la condición, lo que vale `x * 2`. El `if` se puede quitar. Vale todo lo que recorre un `for`: una lista, un `Array`, `[f"{i}: {t}" for i, t in l]` con la cuenta y `[k * k for k in 0..n]` con un rango. Es lo mismo que hacer una lista vacía y meterle cada valor con `push` dentro de ese `for`, y cuesta lo mismo: pide `alloc`, lo que se mete se entrega (un texto de `l` va con `.copy()`, o es E0506) y `l` no puede cambiar mientras se recorre (E0505). El tipo sale como en una lista escrita: de donde va la lista, del otro lado de la suma o, si no lo dice nadie, de lo que se mete. Dentro, `?`, `return`, `continue` y `break` hacen lo que harían en el `for`: `[match t.parse_int() { Some(n) => n, None => { continue; } } for t in l]` se salta los que no son números. Pueden ir unas dentro de otras: `[[i * j for j in 0..3] for i in 0..3]`. Solo lleva un `for`, sin `mut` ni `par` (E0001). No da un `Array` (E0707).
- **Si alguno o todos cumplen algo.** `any(x > 3 for x in l)` es `true` si algún `x` de `l` cumple la condición, y `all(x > 3 for x in l)`, si la cumplen todos. Con nada que recorrer, `any` es `false` y `all`, `true`. Paran en cuanto lo saben. Detrás del `for` va lo mismo que en una lista hecha con él: una lista, un `Array`, un rango, la cuenta (`for i, x in l`) y un `if` que deja fuera a los que no la cumplen. No piden `alloc`. Valen donde vale un `Bool`: en un `if`, uno dentro de otro, y también en un contrato o en la condición de un tipo, que es donde dicen lo que promete una lista entera: `requires any(x > 0 for x in l)`, `ensures all(l[i] <= l[i + 1] for i in 0..l.len() - 1)`, `type Baja = List[U8] where all(x < 100 for x in value)`. Lo que miran es un `Bool` (E0707). `any` y `all` no son palabras reservadas: sin el `for`, `any(x)` llama a la función `any` del programa, si la hay (E0101 si no).
- **Contar y sumar.** `count(x > 3 for x in l)` dice cuántos `x` de `l` cumplen la condición, y es un `U64`. `sum(c.peso for c in cajas)` suma lo que vale `c.peso` en cada vuelta; con nada que recorrer, 0. Detrás del `for` va lo mismo que en `any`, y también valen en contratos y en condiciones de tipos: `type Pesos = List[U64] where sum(p for p in value) == 100`. Lo que mira `count` es un `Bool` y lo que suma `sum`, un número (E0707). Los enteros se suman en 64 bits, `I64` si tienen signo y `U64` si no: sumar una lista de `U8` no se desborda al pasar de 255, y al guardarlo en un `U8` se mira si cabe (R0003). Los números con decimales se suman en su tipo, y un número escrito, en `I64` o `F64`. En una función con un `T: Num`, todo se suma en el tipo de lo que se suma: `fn total[T: Num](l: ref List[T]) -> T { sum(x for x in l) }`. `count` y `sum` tampoco son palabras reservadas. Para juntar textos, `[f"{x}" for x in l].join("")`.
- **El primero que cumple algo.** `first(i for i, x in l if x == n)` da lo que vale `i` en la primera vuelta que cumple la condición, y ya no sigue. Es un `Option`: `None` si no hay ninguno. Sin el `if`, el de la primera vuelta. Si no hay, otro valor: `first(c.peso for c in cajas if c.nombre == n).unwrap_or(0)`; o salir: `let Some(k) = first(…) else { return None; };`. El tipo de lo que lleva lo dice el sitio al que va, como en `[v for x in l]`. Lo que se guarda tiene que ser propio: con textos, `first(x.copy() for x in l if …)` (E0506 si no). `first` tampoco es una palabra reservada.
- **El mayor y el menor de varios.** `max(v for x in l if c)` y `min(v for x in l if c)` dan un `Option` con el mayor o el menor de lo que vale `v` en las vueltas que cumplen la condición: `None` si no hay ninguna. `v` es un número (E0707 si no), y se calcula una sola vez por vuelta. Si no hay, otro valor: `max(c.peso for c in cajas).unwrap_or(0)`; y empezando en uno que ya se tiene, `min(f for f in finales).unwrap_or(tope).min(tope)`. El tipo es el de `v`, salvo que el sitio diga otro: entonces cada `v` tiene que caber en él. Entre decimales comparan como `x.max(y)`: uno que no es un número (`NaN`) solo cuenta si es el primero. Tampoco son palabras reservadas.
- **Bits.** `&`, `|`, `^`, `~`, `<<` y `>>`, solo entre enteros. `>>` conserva el signo en los tipos con signo. `<<` pierde los bits que se salen. Desplazar menos de 0 bits, o tantos como tiene el tipo o más, para el programa (R0013). Un literal desplazado toma el tipo del otro lado de la cuenta: en `(1 << n) + x`, el de `x`. Van por encima de las comparaciones: `a & 8 == 8` es `(a & 8) == 8`.
- **Estar entre varios.** `c in [b'\n', b'\r', b' ']` es cierto si `c` es uno de esos valores; `c in 0..10`, si está en el rango, que no incluye el 10, como en `for`; `c in b'0'..=b'9'`, si está en él con el último incluido. Con `not in`, lo contrario. Valen para todo lo que se compara: `m in ["GET", "HEAD"]`, `d in [Dia.Sabado, Dia.Domingo]`. Lo de la izquierda se calcula una sola vez, aunque sea una llamada, y lo de los corchetes se mira de izquierda a derecha hasta dar con uno igual: no se hace ninguna lista, ni se reserva memoria. Detrás del `in` también va una lista, un `Array` o un texto que ya esté en una variable o en una constante: `x in lista` es `lista.contains(x)`. Se compara lo que vale cada uno, aunque sean enteros de distinto tamaño o los de la lista lleven una condición: con `l: List[U8]` y `n: U32` en 100000, `n in l` es falso, y no para. Con `const MALOS: Array[U8, 3] = [10, 13, 0];`, `c in MALOS`. Es una comparación, así que no se encadena con otras: `(x in l) == true`. `[]` no vale (E0001), y `..=` solo va aquí y en los casos de un `match`: en un `for` y en `l[a..b]` se escribe el final más 1.
- **Aritmética que da la vuelta.** `+%`, `-%` y `*%` no fallan al pasarse: se quedan con los bits que caben en el tipo. En un `U8`, `200 +% 100` es 44. Con `+`, `-` y `*`, pasarse sigue siendo un fallo (R0003). La vuelta se da en el tipo de la izquierda, y lo de la derecha tiene que caber en él.
- **El menor y el mayor.** `x.min(y)` y `x.max(y)`, entre dos números cualesquiera; `x.max(0).min(255)` lo deja entre 0 y 255. Con dos enteros de distinto tamaño, el resultado es de uno en el que caben los dos, como en una cuenta. Un número escrito toma el tipo de `x`. Por eso no va detrás de un número escrito (E0707): `n.min(5)`, no `5.min(n)`. Vale también para un `T: Num`. Con decimales da `y` solo si es menor (o mayor) que `x`: con un `NaN`, o si son iguales, da `x`.
- **Sin su signo.** `x.abs()`: si `n` es -3, `n.abs()` es 3. No va detrás de un entero escrito (E0707). Da el mismo tipo que `x`; si `x` es de un tipo con condición, el de debajo, como `min`. El menor de cada tipo no tiene contrario, y para el programa (R0003): un `I8` llega a 127, y -128 sin signo sería 128. El compilador sabe que el resultado no es negativo: en `l[n.abs() & 7]`, con 8 elementos, no mira el índice. Un entero sin signo no lo tiene (E0707): nunca es negativo.
- **Resumir un valor.** `x.hash()`, de un número o un texto, da un `U64`: dos iguales dan siempre el mismo, en cualquier máquina, y dos distintos, casi nunca. Sirve para buscar en una tabla. De un texto es el FNV-1a de sus bytes. De un entero cuenta lo que vale, no su tipo; los decimales tienen un solo cero. No protege de quien busque adrede dos que den lo mismo.
- **Buscar por una clave.** Para eso está `bibliotecas/dic.pacto`, escrita en Pacto. `dic.pon(mut edades, "Ana", 31)` pone, `dic.da(ref edades, ref "Ana")` da un `Option`, y `dic.mete(mut cuantas, palabra, 0)` pone la clave si no estaba y dice su sitio: `cuantas.valores[i] += 1`. Encontrar una cuesta lo mismo haya las que haya. Las claves, números o textos, van en el orden en que entraron: `for i, quien in edades.claves { … edades.valores[i] … }`. Lo que no se copia solo se mira donde está, con `dic.sitio`. `dic.quita` conserva el orden, y por eso tarda como `l.remove(i)`.
- **Cambiar de sitio.** `l.swap(i, j)` cambia entre sí dos elementos de una lista o un `Array`, sin copiarlos: vale también para los que no se copian. Los dos sitios tienen que existir (R0004); pueden ser el mismo.
- **Ordenar.** Para eso está `bibliotecas/ordena.pacto`, escrita en Pacto. `ordena.lista(mut l)` ordena números o textos de menor a mayor. Lo demás se ordena por una clave, que es una lista con un número o un texto por elemento: `ordena.por(mut fichas, [f.nombre.copy() for f in fichas])`; los de la misma clave siguen en el orden en que estaban. `ordena.sitios(ref claves)` dice en qué orden mirar una lista sin moverla, y `ordena.al_reves(mut l)` le da la vuelta.
- **Quedarse con los bits bajos.** `let b: U8 = x & 255;` no lleva comprobación de rango: el compilador ve que siempre cabe. Y `x.wrap_i16()` da los bits de `x` que caben en un `I16`, leídos como un `I16`: con `x: U32` en 65535 es -1. Nunca falla, como `+%`. Hay uno por cada tipo de entero (`wrap_u8`, `wrap_u16`, `wrap_u32`, `wrap_u64`, `wrap_i8`, `wrap_i16`, `wrap_i32` y `wrap_i64`), y vale detrás de cualquier entero, también de uno escrito. Lo que da tiene ese tipo, y las cuentas se hacen en él: `x.wrap_i8() * 100` se pasa enseguida; `let y: I32 = x.wrap_i8();` y luego `y * 100`, no. Para cambiar de tipo comprobando que cabe basta con `let y: I16 = x;`: por eso `x.to_i16()` no existe, y el error (E0101) lo dice.
- **Bucles en varios núcleos.** `par for i in 0..n with mut lista { }` (ver "Hilos").
- **Sacar o irse.** `let Some(x) = valor else { return; };` saca lo que lleva una variante (de `Option`, `Result` o una enumeración) y sigue; si es otra, hace lo del `else`, que tiene que acabar en `return`, `break` o `continue` (E0001). Vale lo mismo que un `match` con el resto del bloque en su brazo: de lo que devuelve una llamada, `x` es de uno; de una variable, un préstamo, o de uno si se entrega. `let Some(mut x)` deja cambiarla.
- **Cambiar lo que sale de un patrón.** `mut` delante de un nombre deja cambiarlo en cualquier patrón: `match orden { Anda(mut n) if n > 9 => { n -= 1; n }, Salta(mut de, _) => { … }, … }`, `if let Some(mut x) = valor`, y al abrir un registro, `let P { mut n, l } = p;`. Es un `let mut x = x;` delante de lo que se hace con él: lo que se mira se queda como estaba, y la condición del caso ve lo que había (E0402 si lo cambia). Lo que sale prestado de una variable no se puede cambiar así (E0401): va con `match mut` o con `.copy()`. En `a | b` no se dan nombres, con `mut` tampoco (E0602).
- **Sacar y seguir.** `if let Some(x) = valor { } else { }` hace el bloque si el valor es de esa variante, con lo que lleva en `x`; el `else` no hace falta. Es un `match` con dos casos: el escrito y el resto, así que lo de una variable se presta, o se saca si se entrega, y lo que devuelve una llamada es de uno, y también vale algo (`let n = if let Some(x) = v { x } else { 0 };`). Van seguidos con `else if let` y mezclados con `else if`. `while let Some(x) = lista.pop() { }` repite mientras lo sea, y vuelve a calcular el valor en cada vuelta. Detrás del `let` va una variante, como `Some(x)`, `Ok(x)` o `Dato.Texto(t)`: `Some(mut x)` deja cambiarla, `Some(3)` pide además que lleve un 3.
  - Con `and` lleva más condiciones, que ven lo que saca el patrón: `if let Some(x) = valor and x > 3 and cabe(x) { } else { }`. Si alguna no se cumple, se hace el `else`; en un `while let`, se sale del bucle.
  - No pueden entregar nada de fuera (E0506), porque al `else` también se llega sin ellas.
  - Con `or` no se sabría si está lo que saca el patrón (E0001): dentro de una condición va entre paréntesis, `and (x < 3 or x > 9)`.
  - Puede haber más de un `let`, y condiciones delante: `if n > 3 and let Some(x) = valor and x > n and let Ok(y) = lee(x) { } else { }`. Se mira en orden, cada `let` ve lo que sacan los de delante, y en cuanto algo no se cumple se hace el `else`, que es uno para todo. Igual en un `while`: `while n < 10 and let Some(x) = l.pop() { }`. El `let` va fuera de paréntesis y sin un `or` suelto delante (E0001).
  - Lo que mira un `let` que va detrás de otra condición tampoco entrega nada (E0506). Lo que sacan todos se entrega cuando ya ha encajado el último: en el `else`, las variables de las que salía siguen enteras. En su bloque, la que se ha entregado no se puede nombrar, ni en lo que miran los `let` de detrás.
  - Si dos sacan el mismo nombre, vale el de detrás.
- **Cambiar lo que lleva una variante.** Con `mut` delante de lo que se mira, lo que sale del patrón es ese mismo sitio, prestado con `mut`: `if let Some(m) = mut cancion.motor { m.vueltas += 1; toca(mut m); }` cambia el motor que hay dentro de `cancion`, sin sacarlo ni copiarlo. Vale en `match mut lugar { }`, `if let … = mut lugar`, `while let … = mut lugar` y `let … = mut lugar else { }`, con cualquier patrón que dé nombres, también anidado. Lleva una variable que se pueda cambiar (E0402 si no) o una parte de ella (E0403 si no lo es), y sus índices se calculan una vez. Mientras se use alguno de esos nombres, el lugar solo se toca por ellos, ni para leerlo (E0505); otro campo del mismo registro, sí. Detrás de la última sentencia del caso que usa uno, queda libre: `if let Some(m) = mut c.motor { m.vueltas = 0; c.motor = None; }`. El lugar, y lo que lo lleva, no pueden tener una condición (E0707); la de lo que sale se mira en cuanto cambia. Dentro del patrón sobra el `mut` (E0001).
- **Un caso con una condición.** Detrás del patrón puede ir un `if`: el caso vale si además se cumple, y si no, se mira el siguiente. `match o { Some(n) if n > 100 => "muchos", Some(0) => "nada", Some(n) => f"{n}", None => "no hay" }`.
  - La condición es un `Bool` (E0707) y ve lo que liga el patrón. Con `a | b` vale para los dos.
  - Solo mira: no puede cambiar nada de fuera de ella (E0505) ni entregarlo (E0506). Así, si no se cumple, el caso siguiente ve lo mismo que vio este. Si detrás solo queda un `_`, que no mira nada, sí puede cambiar cosas. Lo que liga se entrega en lo que hace el caso, como siempre: `Some(t) if t.len() > 3 => l.push(t)` se queda `t` solo si se cumple.
  - Un caso con condición no cuenta para cubrir todos los valores (E0601), porque puede no cumplirse, ni tapa a los de detrás.
  - No lleva `let` (E0001): lo de dentro se mira en el mismo patrón, como en `Some(Some(x))`.
- **Un caso que cambia algo o se va.** Lo que hace un caso de un `match` puede ser una asignación, un `return`, un `break` o un `continue`, sin llaves ni `;`: `match o { Orden.Suma(n) => total += n, Orden.Salta => continue, Orden.Para => return total, _ => {} }`. Vale lo mismo que `{ total += n; }`. Con más de una cosa, o con un `let`, un `for` o un `while`, van entre llaves.
- **El valor que nadie usa.** En un `if`, un `match` o un bloque que es una sentencia, lo que da cada caso se tira, y puede ser distinto en cada uno: `match l.pop() { Some(x) => guarda(x), None => {} }` vale aunque `guarda` devuelva algo.
- **Bucles.** `for i in 0..n { }` recorre un rango sin incluir `n`; `for x in lista { }` la recorre sin consumirla; `for i, x in lista { }` da además por cuál va, desde 0 y como `U64`; con `for mut x in lista { }` y `for i, mut x in lista { }` se cambia cada elemento (ver abajo); `while cond { }`. `break;` sale del bucle más cercano y `continue;` pasa a su vuelta siguiente; fuera de un bucle son un error (E0710). Entregar dentro algo de fuera es un error si después puede venir otra vuelta (E0504); con un `break` o un `return` detrás, no: `while true { if t.len() > 9 { return t; } … }`.
- **Del último al primero.** `reversed` detrás de lo que se recorre: `for x in lista reversed { }`, `for mut x in lista reversed { }` y `for i in 0..n reversed { }`, que empieza en `n - 1` y acaba en 0. En `for i, x in lista reversed { }`, `i` es la posición de `x` en la lista, así que baja. También dentro de `[…]`, `any(…)`, `first(…)` y los demás, delante del `if`: `first(i for i, x in l reversed if x == n)` da la última posición de `n`. No copia ni da la vuelta a nada, y cuesta lo mismo que ir hacia delante. El rango se escribe igual, de menor a mayor: `for i in 9..0 reversed` no da ninguna vuelta. Un `par for` no va en orden y no lo lleva (E0001). `reversed` solo es una palabra del lenguaje en ese sitio: una variable se puede llamar así.
- **De varios en varios.** `step` detrás de un rango: `for i in 0..n step 4 { }` pasa por 0, 4, 8… mientras sea menor que `n`. Con `step 4 reversed` pasa por los mismos, del último al primero: con `n` a 10, por 8, 4 y 0. También dentro de `[…]`, `any(…)`, `sum(…)` y los demás, delante del `if`. El paso es un entero cualquiera, que se calcula una vez, después de los extremos, y tiene que caber en el tipo del rango (R0003) y ser 1 o más: un 0 o un negativo escritos no compilan (E0707), y uno calculado para el programa antes de la primera vuelta (R0014), aunque no hubiera ninguna que dar. Si su tipo ya lo dice, como `type Paso = U32 where value > 0`, no se mira. Cerca del mayor de su tipo no se desborda: `for i in a..255 step 100`, con una `a` `U8` que valga 0, pasa por 0, 100 y 200. Cuesta lo mismo que un `while` con `i += 4`, y dentro se sabe que `i` está entre los extremos. Una lista no lo lleva (E0001): es `for i in 0..lista.len() step 2`. Un `par for`, tampoco. Como `reversed`, solo es una palabra del lenguaje en ese sitio.
- **Cambiar cada elemento.** En `for mut x in lista { }`, `x` es el elemento mismo, prestado con `mut`: `x.campo = 1`, `x = otro` y `f(mut x)` se quedan en la lista. Vale con una lista o un `Array` que se pueda cambiar (E0402 si no), o una parte de una variable, como `banda.voces`; de un temporal es E0403. Hasta que acaba el bucle, lo que se recorre solo se toca por `x`, ni para leerlo (E0505); otro campo del mismo registro, sí: `for mut v in banda.voces { v.alto += banda.tono; }`. Los índices del lugar se calculan una vez, antes de empezar. Si la lista, o algo que la lleva, tiene una condición, no compila (E0707), porque se miraría a medio cambiar; la de cada elemento se mira en cuanto cambia.
- **Un sitio con nombre.** En `let v = mut banda.voces[i];`, `v` es ese sitio, prestado con `mut`: `v.alto = 1` y `f(mut v)` lo cambian ahí. Lleva una variable que se pueda cambiar (E0402 si no) o una parte de ella (E0403 si no lo es), y no se le pone tipo. Sus índices se calculan y se comprueban una vez, en el `let`: aunque luego cambie `i`, `v` no cambia de sitio. Mientras `v` viva, que es hasta lo último que la nombra, como una vista, lo que hay en ese sitio solo se toca por `v`, ni para leerlo (E0505); otro campo del mismo registro, sí. Si algo que lleva ese sitio tiene una condición, no compila (E0707); la del sitio mismo se mira en cuanto cambia.
- **match exhaustivo.** Debe cubrir todas las variantes, también las anidadas, o terminar en `_ =>`. Si falta alguna, el compilador dice cuál (E0601).
- **Un caso que sobra.** Se mira en orden, así que a un caso no se llega nunca si los de antes ya cubren todo lo suyo: uno repetido, uno detrás de `_`, un rango que ya estaba dentro de otros, o el propio `_` cuando ya están todos. Avisa W0204, también de uno solo de los de `a | b`. Un nombre encaja con todo, y no se compara con la variable que se llame igual: en `match n { tope => 1, _ => 2 }` sobra el `_`. De un caso que lleva varias cosas solo se avisa si uno de antes lo cubre entero; el `else` de un `if let` no cuenta.
- **Un caso con un rango.** `b'0'..=b'9' => …` encaja con las cifras, y `0..10 => …`, con los números del 0 al 9: sin el `=`, el último no entra, como en `for` y en `in`. Cada lado es un número entero escrito, con su menos o sin él, o el nombre de una constante (`PRIMERA..=ULTIMA`). Va también dentro de una variante, `Some(0..=99)`, y entre otros, `48..=57 | 65..=70`. Dentro del caso se sabe entre qué números está lo que se mira: en `48..=57 => c - 48` no se comprueba la resta. Si dos casos comparten un número, se lo queda el primero.
  - Si entre todos los casos están todos los números del tipo, no hace falta `_`: `match c { 0..128 => 1, 128..=255 => 2 }` con `c: U8`. Si están el menor y el mayor pero falta alguno en medio, E0601 dice cuáles: `faltan casos en el match: 10..=19`.
  - Un rango en el que no hay ningún número (`9..=3`) o que se sale del tipo de lo que se mira (`250..=300` con un `U8`) no compila (E0707).
- **Varios casos en uno.** `4 | 6 | 9 => 30`, o `Forma.Punto | Forma.Raya(0 | 1) => …`: encaja si encaja alguno, y vale también dentro de una variante y en `let … else`. Entre los `|` no se da nombre a nada (E0602): se pone `_`, o se escribe un caso para cada uno.
- **Errores como valores.** `?` tras un `Result` u `Option` devuelve el error al que llamó; solo se usa en funciones que devuelven ese tipo, y con el mismo tipo de error (E0705).
- **Comparaciones sin encadenar.** `a < b < c` no compila: se escribe `a < b and b < c`.
- **Qué se ordena.** `<`, `<=`, `>` y `>=` valen entre números, `Bool`, textos y listas o `Array` de ellos, donde manda el primer elemento distinto; con lo demás es E0707. `==` y `!=` valen entre dos valores del mismo tipo.
- **Lo que reciben los métodos** tiene su tipo: `l.contains(x)` y `o.unwrap_or(x)` piden uno de los de dentro, que en `contains` puede ser un entero de otro tamaño; `t.contains(x)`, `split` y `starts_with`, un `Text`, y `l.get(i)`, un entero (E0707 si no).
- **Métodos del sistema.** `Text`: `len`, `is_empty`, `contains`, `split`, `lines`, `trim`, `to_upper`, `to_lower`, `starts_with`, `ends_with`, `parse_int`, `parse_u8` y los de los demás enteros, `parse_float`, `byte_len`, `bytes` (sus bytes en UTF-8, una `List[U8]`). `parse_int` da un `Option[I64]`; `parse_u8`, `parse_u16`, `parse_u32`, `parse_u64`, `parse_i8`, `parse_i16`, `parse_i32` y `parse_i64`, uno de su tipo, y `parse_float`, un `Option[F64]`: `None` si el texto no es un número o si no cabe. Ninguno para el programa, y `parse_float` nunca lee un infinito ni un `NaN`. Todos admiten espacios alrededor, un signo y `_` entre las cifras. Lo que viene de fuera se lee con el del tipo en el que se va a guardar: en `let p: U16 = t.parse_int().unwrap_or(80);`, un 70000 para el programa al pasar a `U16` (R0003), y con `t.parse_u16()` es `None`. `List`: `len`, `is_empty`, `push`, `pop`, `insert`, `remove`, `truncate`, `get`, `contains`; en `List[Text]`, `join(por)`, que da un solo texto con `por` entre cada dos (al revés que `split`); en `List[U8]`, `utf8` (un `Option[Text]`: `None` si no es UTF-8) ; e índice `lista[i]` comprobado (R0004). `Array`: `len`, `is_empty`, `get`, `contains` e índice. `Option`: `is_some`, `is_none`, `unwrap_or`. `Result`: `is_ok`, `is_err`. Cualquier valor: `to_text` y `copy`.

## Efectos y llaves

Todo contacto con el exterior necesita dos cosas: una llave que el programa recibió y el efecto declarado en la firma. La llave dice *a qué* se puede acceder; el efecto dice *qué tipo de acción* hace la función, para que el revisor lo vea sin leer el cuerpo.

| Llave | Método | Efecto | Devuelve |
| --- | --- | --- | --- |
| `Key[Console]` | `print(valor)` | `console.print` | `()` |
| `Key[Console]` | `print_error(valor)`, en la salida de errores | `console.print` | `()` |
| `Key[Console]` | `read_line()` | `console.read` | `Option[Text]` |
| `Key[FsRead]` | `read_text(ruta)` | `fs.read` | `Result[Text, IoError]` |
| `Key[FsRead]` | `read_bytes(ruta)` | `fs.read` | `Result[List[U8], IoError]` |
| `Key[FsRead]` | `list(ruta)` | `fs.read` | `Result[List[Text], IoError]` |
| `Key[FsWrite]` | `write_text(ruta, texto)` | `fs.write` | `Result[(), IoError]` |
| `Key[FsWrite]` | `write_bytes(ruta, bytes)` | `fs.write` | `Result[(), IoError]` |
| `Key[Clock]` | `now_ms()` | `clock.read` | `U64` |
| `Key[Run]` | `run(programa, opciones)` | `process.run` | `Result[Text, RunError]` |
| `Key[Run]` | `run_with(programa, opciones, entrada)` | `process.run` | `Result[Text, RunError]` |
| `Key[Listen]` | `listen(puerta)` | `net.listen` | `Result[(), NetError]` |
| `Key[Listen]` | `wait(ms)` | `net.listen` | `List[NetEvent]` |
| `Key[Listen]` | `send(con, bytes)` | `net.listen` | `Result[(), NetError]` |
| `Key[Listen]` | `close(con)` | `net.listen` | `()` |
| `Key[FsRead]`, `Key[FsWrite]` | `restrict(subcarpeta)` | ninguno | Una llave más limitada |
| `Key[Run]` | `restrict(programa)` | ninguno | Una llave que solo lanza ese programa |
| `Key[Listen]` | `restrict(puerta)` | ninguno | Una llave que solo abre esa puerta |

Reglas:

1. **Las llaves no se fabrican** (E0301). No hay forma de escribir una llave: solo existen las que el sistema entrega a `main`. Nada se declara con un nombre del sistema, tampoco una función: `fn Some(…)` no se podría llamar.
2. **Las llaves no se esconden** (E0302). No pueden ir en un campo de registro ni de enumeración, ni dentro de una lista, un `Option` o un `Result`; viajan siempre solas, como parámetros, a la vista.
3. **Las llaves solo bajan** (E0304). Una función no puede devolver una llave: la autoridad va de `main` hacia quien la usa, nunca hacia arriba. Así, quien lee una llamada sabe qué llave usa cada línea sin abrir otras funciones. La única llave nueva que aparece en una función es la que da `restrict`, más limitada que la original y escrita a la vista. El intérprete lo comprueba otra vez: una función que intenta devolver una llave detiene el programa (R0007).
4. **Todo efecto se declara** (E0201). Si una función llama a un método de llave o a otra función con efectos, debe declararlos en `effects { ... }`. Sin `effects`, la función es pura.
5. **Lo que sobra se avisa** (W0201). Un efecto declarado y no usado es un permiso de más. Solo se mira en las funciones sin errores: lo que falta por arreglar puede usarlo.
6. **Restringir, nunca ampliar.** `disk.restrict("datos")` da una llave que solo ve `datos/`. Una ruta que intente salir, como `../secreto.txt`, devuelve `Err(IoError.Denied)`; un `restrict` que intente salir detiene el programa (R0007).
7. **Cada llave, lo suyo.** Una `Key[FsRead]` solo lee y lista; una `Key[FsWrite]`, solo escribe. Lo exige el comprobador (E0101) y, por si acaso, también el intérprete: un método que la llave no tiene detiene el programa (R0007).

```
fn main(out: Key[Console], disk: Key[FsRead]) -> Result[(), IoError]
    effects { alloc, console.print, fs.read }
{
    let data = disk.restrict("datos");
    let text = data.read_text("gastos.csv")?;
    out.print(text);
    Ok(())
}
```

En PactoOS cada `Key` será una llave del kernel, comprobada otra vez en ejecución. En `pacto run` y en el ejecutable de `pacto build`, la llave está limitada a una carpeta (`--root`).

### Lanzar programas: `Key[Run]`

`run("clang", ["-O2", "a.c"])` lanza un programa, espera a que acabe y da lo que ha escrito en su salida. Las opciones le llegan tal cual: no hay ninguna shell por medio. Un nombre sin `/` se busca en `PATH`; con ella, es una ruta desde la carpeta de `--root`, que es también donde trabaja el programa. No lee del teclado: con `run_with` lee por su entrada el texto que se le da, y con `run`, nada.

- **Acabar mal es un error.** Con un código distinto de 0 da `Err(RunError.Failed(code, out, err))`, con lo que escribió en la salida y en la de errores; si lo mató una señal, `code` es 128 más la señal. Los demás casos son `NotFound`, `Denied` (la llave es de otro programa) e `Invalid(reason)` (no se pudo lanzar, o lo que escribió no es UTF-8).
- **Se limita a un programa.** `programas.restrict("clang")` da una llave que solo lanza `clang`. Pedirle otro a esa llave con `restrict` detiene el programa (R0007).
- **El sistema no la concede si no se le pide.** Lo que se lanza tiene los permisos de quien lo lanza y no está limitado a la carpeta de las llaves de disco. Por eso un programa con `Key[Run]` no arranca (R0007) sin `--allow Run`, tanto con `pacto run` como compilado. En WASM no se puede.

### Atender por la red: `Key[Listen]`

`red.listen(8080)?` abre una puerta, y `red.wait(1000)` espera hasta que pase algo, o esos milisegundos, y da todo lo que ha pasado. Una conexión es un número que no se repite nunca: se guarda en una lista como cualquier otro, y usar la de una que ya se cerró da `Err(NetError.Closed)`.

```
enum NetEvent { Open(con: U64), Data(con: U64, bytes: List[U8]), Closed(con: U64) }
enum NetError { InUse, Denied, Closed, Invalid(reason: Text) }

fn main(red: Key[Listen]) -> Result[(), NetError] effects { net.listen, alloc } {
    red.listen(8080)?;
    while true {
        for e in red.wait(1000) {
            match e {
                NetEvent.Data(con, bytes) => { let _ido = red.send(con, bytes); },
                _ => {},
            }
        }
    }
    Ok(())
}
```

- **Para HTTP está `bibliotecas/http.pacto`**, que convierte esos eventos en peticiones y las respuestas en bytes.
- **Para JSON está `bibliotecas/json.pacto`**, que lee y escribe. Lo que llega de fuera nunca para el programa: si no es JSON, da la línea, la columna y por qué.
- **`send` no espera.** Lo que no cabe se guarda y sale según se pueda. `close` cierra cuando se ha mandado lo pendiente.
- **`Closed` quiere decir que el otro no va a mandar más.** Lo que se le mande antes del siguiente `wait` aún le llega. Una conexión que cierra el programa no da `Closed`.
- **Los límites los pone el sistema**, para que nadie de fuera agote la memoria: 1024 conexiones a la vez, 64 KB de cada una en cada `wait` y 1 MB esperando a salir. A quien no lee y se le manda más, se le cierra; una respuesta de más de 1 MB sí cabe si no hay nada delante.
- **Se limita a una puerta.** `red.restrict(8080)` da una llave que solo abre esa. Pedirle otra a esa llave con `restrict` detiene el programa (R0007).
- **El sistema no la concede si no se le pide.** Sin `--allow Listen=8080` el programa no arranca (R0007), y así solo se le llega desde esta máquina. Para que se llegue desde cualquier sitio hay que escribirlo entero, `--allow Listen=0.0.0.0:8080`; `--allow Listen` vale para cualquier puerta, desde esta máquina. En WASM no se puede, y de momento solo en Linux.

### Reservar memoria: el efecto `alloc`

Reservar memoria en el montón es un efecto, como leer un archivo, pero sin llave: lo declara toda función que reserve o llame a una que reserve (E0201, con el arreglo de añadir `alloc`), y si se declara sin usarse, avisa W0201. Así, una función sin `alloc` no reserva memoria, garantizado, y PactoCode lo puede decir de cada parte del programa.

```
fn total(gastos: ref List[Expense]) -> U64 {
    let mut s: U64 = 0;
    for g in gastos {
        s += g.cents;
    }
    s
}

fn etiqueta(n: U64) -> Text effects { alloc } {
    "total: " + n.to_text()
}
```

- **`a + b + c` hace un solo texto:** calcula primero todas las partes, en orden, y luego reserva una vez lo que ocupan. Si una parte cambia o entrega una variable que sale en otra de antes, lo que había se copia aparte. `f"…"` es lo mismo, y un número se escribe ahí directamente, sin hacer antes su texto. En `s += f"…"` cada parte se añade al final de `s`.
- **`s += x` no rehace el texto:** añade `x` al final del mismo, y solo reserva cuando no cabe, el doble cada vez. Vale también para `s = s + x`, con `s` una variable o un campo, y para un elemento de una lista: `l[i] += x`. Escribir un texto a trozos en un bucle cuesta lo que ocupa. Con `l += otra`, entre listas, pasa lo mismo; y si los elementos llevan memoria, lo que llevan no se toca: solo cambian de lista.
- **`t.bytes()` y `l.utf8()` solo copian si se nota:** si los bytes solo se miran y `t` no cambia mientras tanto, son los de `t`; y si `t` o `l` ya no se usan más, se aprovecha su memoria. Lo decide el compilador, y el programa da siempre lo mismo que si se copiara. En la firma sigue haciendo falta `alloc`.
- **`l[a..b]` tampoco:** si el trozo solo se mira y `l` no cambia mientras tanto, son los elementos de `l`. Así, `da += l[a..b]` y `for x in l[a..b]` no reservan una lista para el trozo.
- **Una lista escrita que no cambia, tampoco:** si `[1, 2, 3]`, `["a", "b"]` o `[Nota { … }, Nota { … }]` llevan solo valores escritos (números, `Bool`, textos, y registros, casos, `Option`, `Result` y listas de ellos), y nadie los cambia ni los entrega, son una tabla del programa. Así, `for t in ["a", "b"]`, `x in l` o `l[k % 3]` no reservan una lista cada vez. También lo decide el compilador, y en la firma sigue haciendo falta `alloc`. Si no debe hacer falta, es una constante (`const L: List[Text] = …;`).
- **Una lista escrita que no cambia de tamaño, tampoco:** si nadie le mete ni le quita nada, ni la entrega, lo que lleva `[x, y]` está en la pila, mientras quepa en 512 bytes entre todas las de la función. Las que no quepan reservan, como siempre. Se puede mirar, prestar con `ref` y cambiar por dentro: `f(ref [x, y])`, `for t in [a, b]`, `l[0] = 3`. En `l += [x, y]` solo reserva `l`, si tiene que crecer, y cuesta lo mismo que `l.push(x); l.push(y);`. Con `l += [v for x in y]` pasa igual: cada valor va derecho a `l`, salvo que para calcularlo se mire `l` o se pueda salir de la función con un `?` o un `return`. Prestarla con `mut` a una función ya no vale, porque podría meterle algo. También hace falta `alloc` en la firma.
- **Reservan:** una lista con elementos (`[1, 2]`, `[0; n]`), salvo en los dos casos de antes, `push`, `insert`, `+` entre textos o entre listas, `l[a..b]`, `l[a..]`, `to_text`, `to_upper`, `to_lower`, `join` (una sola vez), `bytes`, `utf8`, `.copy()` de algo que lleva dentro un texto, una lista o una variante con datos (copiar un `Array` o un registro de números no reserva), `lines` y `split` (la lista de trozos), los métodos de llave que dan un texto o una lista nuevos (`read_text`, `read_bytes`, `list`, `read_line`), y convertir en texto, para una llave, lo que no es un número, un `Bool` ni un texto.
- **No reservan:** `[]`, mover, prestar, leer, construir registros y variantes, `pop`, `remove`, `truncate`, `len`, `contains`, `trim`, `Array` y escribir con `print` un número, un `Bool` o un texto.
- Un contrato no puede reservar (E0202), como no puede tener ningún otro efecto. Eso incluye `old(x)` de algo que no se copia solo, que lo copiaría entero al entrar: se escribe `old(l.len())` o el campo que haga falta.
- Si el programa se para por un fallo, el mensaje puede reservar memoria: el programa ya se está acabando. El arranque tampoco cuenta: ocurre una vez, antes de `main`.

## Código de fuera: `extern` y `unsafe`

Desde F7 un programa puede usar bibliotecas de C. El diseño, con sus porqués, está en `superpowers/specs/2026-12-22-bibliotecas-externas-design.md`; `bibliotecas/sqlite.pacto` es el ejemplo completo.

```
extern "C" lib "sqlite3" {
    type Conexion drop sqlite3_close_v2;
    fn sqlite3_open_v2(ruta: ref Text, db: mut Option[Conexion], modo: I32, vfs: CPtr[U8]) -> I32 effects { alloc, fs.read, fs.write };
}
```

- **Un bloque `extern` nunca es `pub`.** Los demás módulos usan las funciones de Pacto que lo envuelven.
- **`unsafe "motivo" { }`** es el único sitio donde se llama a una función externa (E1301). El motivo es obligatorio (E1307) y sale en `pacto resumen` y en `pacto modelo`. No apaga ninguna otra regla, y solo vale en un módulo con un bloque `extern`.
- **El efecto `extern`**, sin llave, lo declara toda función que llegue a código de fuera. Los demás efectos de una función externa los dice quien la declara: el compilador los propaga, pero no puede comprobar que sean ciertos.
- **Un recurso** (`type X drop f;`) es un puntero que nunca es nulo, se mueve, no se copia (E0506) y se cierra con `f` al morir. La función donde puede morir declara `extern`. Donde C puede dar un nulo se escribe `Option[X]`; si llega uno sin `Option`, R0011.
- **Lo que cruza** (E1302 si no): enteros, `F32`, `F64`, `Bool`, recursos, `Option` de un recurso y `CPtr[T]`; `mut` de cualquiera de ellos, como puntero; y `ref Text`, `ref`/`mut` de una `List` o un `Array` de números, como puntero a sus datos. El largo se pasa aparte.
- **`CPtr[T]`** es un puntero crudo, que puede ser nulo (`CPtr.nulo()`, `p.es_nulo()`). No sale de su módulo: ni en una firma `pub`, ni en un campo, ni en una lista (E1303).
- **Textos.** `t.byte_len()` da los bytes (`len()` cuenta caracteres). `t.con_cero()` da una copia acabada en cero, o `None` si ya lleva uno dentro. `Text.de_c(p)` y `Text.de_c_n(p, n)` copian lo que hay en C y dan `None` si es nulo o no es UTF-8.
- **`llave.ruta_c(nombre)`**, en `Key[FsRead]` y `Key[FsWrite]` y solo en `unsafe`, da la ruta real de un fichero de la carpeta de la llave, para una biblioteca que abre los ficheros por su cuenta. Rechaza lo que sale de la carpeta; la biblioteca tiene que abrir sin seguir enlaces.
- **`pacto.toml`**, en la raíz del proyecto, dice de cada biblioteca su nivel (`"c"`), su `motivo`, cómo se encuentra (`pkg-config`, `version`), su `cabecera` y los `trozos` en C que se compilan con el programa.
- **Las declaraciones se comparan con la cabecera** al compilar (E1304). Un texto, una lista o un `Array` prestados con `ref` solo van a un puntero a `const`. `pacto enlazar sqlite3 sqlite3_step …` escribe el bloque a partir de ella.
- `pacto run` compila el programa y lo ejecuta. `pacto traza`, el estudio y el patio no lo ejecutan, y para WASM no compila (E1306).

`o.take()`, en cualquier `mut Option[T]`, saca lo que hay sin copiarlo y deja `None`.

## Hilos: `par for`

`par for` (desde F6) reparte las vueltas de un rango entre los núcleos del procesador:

```
fn cuadrados(salida: mut List[U64]) effects { par } {
    par for i in 0..salida.len() with mut salida {
        salida[i] = i * i;
    }
}
```

Da siempre lo mismo que un `for`, solo que antes. Lo aseguran cuatro reglas dentro del cuerpo:

- **Lo de fuera solo se lee** (E1201).
- **Una lista de `with mut` solo se usa como `lista[i]`**, con la `i` del bucle, o `lista.len()` (E1202). Tampoco a través de una vista guardada antes.
- **Sin más efectos que `alloc` y `par`** (E1203): nada de consola ni de disco.
- **Sin salir del bucle**: ni `return`, ni `break`, ni `?` (E1204). `continue` sí: solo acaba esa vuelta. Y de un bucle de dentro se sale con `break`.

Usar varios núcleos es el efecto `par`, sin llave, como `alloc`. Si fallan varias vueltas, el programa para con el fallo de la primera. `PACTO_HILOS` dice cuántos hilos usar; si no, tantos como núcleos. `pacto run` y WASM hacen las vueltas en orden. Un `par for` dentro de otro no abre más hilos. `par` y `with` solo son palabras clave en ese sitio.

## Contratos

Un contrato es la parte de la firma que lee la persona: qué exige la función al llamarla y qué promete al terminar. Se comprueban al ejecutar, salvo los que el compilador demuestra; `pacto prueba` los prueba con miles de entradas, y la prueba formal llegará en el nivel 3.

```
fn bump(c: mut Counter, by: U32)
    requires by > 0
    ensures c.count == old(c.count) + by
{
    c.count = c.count + by;
}
```

- **`requires`** se evalúa al entrar. Si falla, la culpa es de quien llama: R0001.
- **`ensures`** se evalúa al salir. Puede usar `result` (el valor devuelto) y `old(expr)` (el valor de `expr` al entrar). Si falla, la culpa es de la función: R0002. Un parámetro que el cuerpo entrega ya no existe al salir, y leerlo ahí es E0501: de él se guarda al entrar lo que haga falta, `old(t.byte_len())`.
- **Los contratos son puros** (E0202). No pueden llamar a nada con efectos: un contrato que escribe en pantalla o lee del disco no compila.
- **Puede haber varios** `requires` y `ensures`; todos deben cumplirse.
- **Nivel del módulo.** `module tienda level 1` en la cabecera. En 0.2: nivel 0, sin contratos al ejecutar; nivel 1 (por defecto), contratos al ejecutar, quitados si se demuestran. En el 2, `pacto prueba` tiene que poder probar todos sus `ensures`. El 3 (prueba formal) se acepta pero aún se comporta como el 2.

| Nivel | Qué hace en 0.2 | Qué hará |
| --- | --- | --- |
| 0 | Tipos, efectos, llaves y préstamos al compilar | Igual |
| 1 | Lo anterior y contratos al ejecutar | Igual |
| 2 | Lo anterior, y `pacto prueba` falla si algún `ensures` se queda sin probar | Igual |
| 3 | Como el 2 | Prueba formal con un solucionador SMT; sin comprobaciones en ejecución |

**Comprobaciones demostradas.** El ejecutable de `pacto build` comprueba en cada operación los desbordamientos, las divisiones por cero, los índices y los rangos de enteros. Las que el compilador demuestra que nunca fallan, las quita. También los `if` de los que siempre se sale por el mismo lado, como `if i > 9` dentro de `for i in 0..5`. Para eso usa las condiciones de `if`, `while` y `for`, `and`, `len()`, los `requires` y los refinados cuyo `where` compara `value` con números. Por ejemplo, dentro de `while i < xs.len()` el índice `xs[i]` no se comprueba, y `requires a.len() == de.len()` sirve para indexar `a` con lo que vale para `de`. De cada lista que es una variable se sigue lo menos que mide: tras `if d.len() < 8 { return 0; }` no se comprueba `d[7]`, ni `l[0]` tras `if l.is_empty() { return; }`, ni `l[2]` si antes se ha mirado `l[3]`. Un `push` o un `insert` suma uno, y un `pop` o un `remove` lo quita. Lo que se sabe de una copia, como la `n` de `let n = d.len();`, o del número que nombra un `match`, vale también para lo que se copió. Los enteros y las listas de dentro de un registro, como `x.reloj.va` o `x.voces`, se siguen igual que una variable, hasta que algo puede cambiarlos: `f(mut x)` o `x = y`, pero no `f(mut x.otra)`. Lo de dentro de un elemento de una lista, como `x.voces[i].notas`, no se sigue. Ante la duda, la comprobación se queda. `pacto modelo programa.pacto --comprobaciones` dice cuántas se quitaron y dónde quedan las demás. `pacto run` las hace todas.

**Probar los contratos.** `pacto prueba programa.pacto` llama a cada función que tenga un `ensures` con 10.000 entradas inventadas y mira que lo cumpla y que no pare. Si alguna falla, busca la entrada más sencilla que falla igual:

```
$ pacto prueba ejemplos/contadores.pacto
bump: FALLA con
  c = Counter { name: "", count: 1 }
  by = 4294967295
fallo en ejecución[R0003] desbordamiento: 4294967296 se sale del rango de U32 (0..4294967295)
```

- **Qué se prueba.** Las funciones de ese fichero, no las de los módulos que usa. Una que pide una llave no se puede probar, y lo dice; las demás no pueden tocar nada de fuera, así que da igual con qué se las llame. Tampoco las genéricas, ni un programa con código de C.
- **Qué entradas.** De cualquier tipo: textos, listas, registros, enumeraciones y tipos con condición, que siempre la cumplen. Salen sobre todo números pequeños, los que están en el borde de su tipo y los números y textos que lleva escritos el programa. Un número con decimales nunca es infinito ni `NaN`. La que no cumple el `requires` no cuenta.
- **Qué es un fallo.** No cumplir el `ensures`, y también parar por cualquier otra cosa: si una función no vale para todo, lo tiene que decir en su `requires`.
- **Si hay pocas entradas distintas, pasan todas.** Una función que recibe un `U8` tiene 256, y con dos `Bool` más, 1024: entonces dice `bien, los 256 casos que hay`, y ahí sí queda demostrado. Los textos, las listas y los números de 32 bits o más tienen demasiadas.
- **Una propiedad de varias funciones** se escribe como una función más: `fn va_y_vuelve(j: Json) -> Bool ensures result { ... }`.
- **Un caso que no acaba pronto**, o que reserva más de 16 MB, se deja a medias y se cuenta aparte.
- **Siempre salen las mismas entradas**, así que un fallo se repite. `--semilla N` da otras, y `--casos N` dice cuántas. Se reparten entre los núcleos, y da igual cuántos haya.
- **Que no falle no demuestra que esté bien**, salvo si han pasado todas. Si lo que se quiere probar pide una entrada muy rara, puede no salir ninguna. Se ve pronto prometiendo lo contrario: tiene que fallar.

**Romper el programa.** Un `ensures` que promete poco se cumple siempre. `pacto prueba programa.pacto --rompe fichero.pacto` prueba primero los contratos y, si se cumplen, estropea ese fichero a propósito, un sitio cada vez, y mira si alguno deja de cumplirse. Escribe lo que no ha notado nadie:

```
fn rebaja(precio: U64) -> U64
    ensures result <= precio
{
    if precio >= 50 { return precio - 10; }
    precio
}

$ pacto prueba caja.pacto --rompe caja.pacto
rebaja: bien, 10000 casos
caja.pacto, roto de 6 maneras: 5 no las nota nadie
  caja.pacto:6: 49 en vez de 50, '>' en vez de '>=', el 'if' no entra nunca, 9 en vez de 10, sin hacer '-'
```

- **Qué rompe.** Deja una cuenta sin hacer, cambia una comparación por la que solo se distingue al ser iguales, un número o un texto por otro, entra siempre o nunca en un `if`, y quita un caso de un `match`, cualquiera de los dos lados de un `and` o un `or`, un `not`, el `-` de delante, una asignación, un `break`, un `continue`, un `push` o la llamada a una función que no devuelve nada. Cambia `any` por `all`, `max` por `min`, `is_some` por `is_none` y `starts_with` por `ends_with`, y al revés; un `count` los cuenta todos y un `first` no se para en el primero. No toca los contratos ni los textos con espacios, que casi siempre son mensajes.
- **Qué fichero.** El del programa o el de cualquiera de los módulos que usa. Así un fichero de propiedades prueba una biblioteca: `pacto prueba propiedades.pacto --rompe bibliotecas/json.pacto`.
- **Qué quiere decir una línea.** Que ahí el contrato promete poco, que falta una propiedad o que ese código sobra. También puede ser un cambio que da lo mismo: `a > b` y `a >= b` devuelven igual el mayor de los dos. Por eso no cuenta como fallo.
- **Por dónde no se pasa.** Si ningún caso llega a un sitio, dice `por aquí no pasa ninguna prueba`. Al final van las funciones a las que no llega ninguna.
- **Cuánto tarda.** Cada rotura se prueba con 1000 casos de cada función (menos, si se pide con `--casos`), pero solo con los que pasan por ese sitio: los demás harían lo mismo que antes. Se reparten entre los núcleos. Con `bibliotecas/http.pacto`, 1074 roturas y 32 propiedades, tarda alrededor de un minuto con 16.

La anotación de coste (`cost time O(n), memory 512`) del diseño general queda para una versión posterior.

## Memoria: propiedad y préstamos

Cada valor tiene un único dueño y no hay recolector de basura. Las reglas son más simples que las de Rust: un préstamo nunca se guarda en un registro, y solo sale de una función si su firma escribe la región (ver abajo).

| En la firma | En la llamada | Qué significa |
| --- | --- | --- |
| `x: T` | `f(x)` | Se entrega: quien llama ya no puede usar `x` (salvo tipos que se copian) |
| `x: ref T` | `f(ref x)` | Se presta para leer |
| `x: mut T` | `f(mut x)` | Se presta para modificar; `x` debe ser `let mut` |

- **La llamada repite el modo** (E0403). `deposit(acc, 500)` no compila si la firma dice `a: mut Account`: hay que escribir `deposit(mut acc, 500)`. Leyendo solo la llamada se sabe qué cambia.
- **Uso tras mover** (E0501). Un valor entregado ya no se puede usar; el arreglo sugerido es prestarlo con `ref`. Tampoco se escribe en una parte suya: `l[0] = come(l)` entrega `l` antes de escribir en ella.
- **Nada se entrega dentro de un bucle** (E0504) si se definió fuera: en la segunda vuelta ya no existiría.
- **Un préstamo no se devuelve sin región** (E0503) **ni se entrega** (E0502). Para eso están los valores propios.
- **Algo recién hecho se presta con `ref`** sin guardarlo antes: `largo(ref nombre(3))`, `suma(ref [1, 2, 3])`, `mira(ref None)`. Es como `let t = nombre(3); largo(ref t)`, y `t` se libera al acabar la sentencia. Por eso, si la función devuelve algo que mira dentro de ese argumento (los dos llevan la misma región), es E0507: `let v = limpio(ref nombre(3));` se escribe con su `let`. Con `mut` no vale (E0403): lo que cambiara no lo vería nadie.
- **Lo que se presta con `mut` no se presta a la vez de otra forma** (E0505). En una llamada, lo prestado con `mut` no se presta ni se entrega en ningún otro argumento, ni entero ni una parte: `crece(mut l, ref l)`, `mm(mut l, mut l)` y `dos(mut r, ref r.a)` no compilan. Dos `ref` de lo mismo sí, y dos campos distintos también, porque no se tocan: `sube(mut r.a[i], ref r.b)`. Lo que se copia solo y va sin `ref` también, porque ya está leído cuando empieza la llamada: `suma(mut r, r.b)`, con `r.b` un número. Y dentro de `for x in l`, que presta `l` para leerla, `l` no cambia: ni se asigna, ni `push`/`pop`, ni se presta con `mut`. Así una función nunca ve cambiar lo que lee por otro camino, y el compilador marca todos sus préstamos como que no se solapan (`noalias`), lo que le deja optimizar como en Fortran o en Rust. Dos posiciones de una lista cuentan como la misma: `cambia(mut l[i], mut l[j])` no compila.
- **Lo que una expresión está mirando no cambia hasta que acaba** (E0505). Las partes de una expresión se calculan de izquierda a derecha, y mientras se calcula una, las anteriores siguen mirando lo suyo: en `a[1] + borra(mut a)`, `f(ref t, cambia(mut t))` o `junta(t, { t = "x"; … })`, ni `a` ni `t` se pueden cambiar ni entregar en medio. Se guarda antes en una variable: `let b = borra(mut a);`. Lo que se copia solo (un número, un `Bool`) ya está leído, y no cuenta; tampoco dos campos distintos (`r.lista.push(sigue(mut r.otro))`) ni lo que hay a los lados de un `and` o un `or`.
- **Mutabilidad explícita** (E0401, E0402). Solo se asigna, se usa un método que lo cambia (`push`, `pop`, `insert`, `take`…) o se presta con `mut` lo declarado `let mut` o recibido como `mut`.

### Sin copias escondidas, vistas y regiones

Nada que no se copie solo (enteros, decimales, `Bool` y lo que solo los lleva) se copia sin que el programa lo escriba.

- **Vistas de texto.** `t.lines()`, `t.split(s)` y `t.trim()` no copian: dan trozos que apuntan dentro de `t`. Mientras la variable que guarda un trozo siga viva, `t` no se cambia, no se entrega, no se presta con `mut` ni se le hace `push`/`pop` (E0505). Un trozo de un trozo cuelga del texto original.
- **Una vista vive hasta lo último que la nombra.** Detrás de la última sentencia de su bloque que la usa, o que usa algo que cuelga de ella, lo que miraba vuelve a cambiarse y a entregarse: `let v = ref l[0]; let n = v.alto; l.push(voz(n));`. Si esa sentencia es un `if`, un `match` o un bloque, cada rama va por su lado: en la que no la nombra, ya no está. En un bucle sigue viva hasta que acaba, porque puede nombrarla la vuelta siguiente; la que nace dentro, no. Vale para un `let … = ref`, un trozo de texto, lo que liga un patrón y un sitio prestado con `mut`. La variable de un `for` vive lo que el `for`. Dentro de una misma sentencia no se mira qué va antes: `l.push(voz(v.alto))` es E0505, y se guarda antes `v.alto`. El mensaje dice en qué línea se usa después.
- **Una vista no se guarda sin copiarla** (E0506). Para meterla en un registro, una variante o una lista, entregarla a un parámetro propio o devolverla, se escribe `.copy()` (o `.to_text()`, que en un texto hace lo mismo).
- **Salir a medias no deja nada suelto.** En `Dato { nombre: lee(a)?, valor: lee(b)? }`, si el segundo `?` sale de la función, el primer nombre se libera ahí; si es un recurso, se cierra. Lo mismo con `return`, `break` y `continue`, y en una llamada, una lista o una variante. Todo se entrega a la vez, cuando ya está calculado.
- **No hay vista de un temporal** (E0507): `(a + b).trim()` no compila, porque el texto se liberaría con el trozo vivo. Se guarda antes en una variable. Un literal sí vale: está en memoria fija.
- **Leer un campo que no se copia** donde se consume (un `let`, un argumento propio, un campo, `push`, `return`) lo mueve si el registro es una variable propia: el registro queda deshecho y usarlo después es E0501. Si el registro es prestado, es E0506, con dos arreglos: `let x = ref r.campo;` para leerlo, o `r.campo.copy()` para tener una copia propia.
- **Hacer un registro** sin repetir nombres: `Punto { x, y }` es `Punto { x: x, y: y }`, y se pueden mezclar, `Punto { x, y: 0 }`. `x` tiene que ser una variable, así que un nombre con mayúscula lleva siempre su valor. En un `requires` o un `ensures`, un registro con un solo campo también: en `requires i < N { i }`, la llave abre el cuerpo.
- **Abrir un registro** saca todos sus campos a la vez, sin copiar: `let Par { primero, mut segundo } = p;`. `campo: nombre` lo llama de otra forma y `campo: _` lo descarta. Se nombran todos (E0704) y el registro queda entregado.
- **De una lista no se saca nada** (E0506): `let x = l[i];` con un elemento que no se copia no compila; `let x = ref l[i];` o `l[i].copy()`.
- **`let x = ref lugar;`** guarda un préstamo de solo lectura. Mientras viva, el lugar no cambia. Con un texto vale también `let mut x = ref lugar;`: cambiar `x` hace un texto nuevo y no toca el lugar.
- **`for` y `match` no copian.** La variable de un `for` sobre una lista y lo que liga un `match` sobre un lugar son préstamos; si un brazo cambia lo que se mira antes de dejar de usarlo, es E0505. Un `match` sobre lo que devuelve una llamada saca lo ligado sin copiarlo. Por un préstamo solo se lee: `let mut p = ref q;` es E0401.
- **Una vista mira una parte, no la variable entera.** Mientras viva `let v = ref banda.voces[0];` no cambia `banda.voces`, ni `banda` entera, pero sí lo demás: `banda.tono += v.alto;`, `banda.nombres.push(v.nombre.copy());`. Vale igual para la variable de un `for`, lo que liga un `match` o un `if let`, un trozo de texto y lo que devuelve prestado una función: `primera(ref banda.voces)` solo mira `banda.voces`. Cuenta el campo que se escribe: dos posiciones de una lista son la misma, así que `banda.voces[1].alto = 2;` es E0505. Y la variable entera no se entrega mientras algo mire una parte de ella.
- **Sacar lo que lleva dentro una variable.** En un `match` sobre una variable propia, o un campo suyo, un caso puede entregar lo que liga: `match t { Some(x) => l.push(x), None => {} }`. Ese caso se queda la variable entera al empezar: lo que no entrega se suelta, y usarla después es E0501. Por eso el caso no puede nombrarla (E0506). Los que solo leen lo que ligan no se la quedan. `let mut y = x;` también la entrega, si no es un texto. Vale igual en `if let`, `while let` y `let … else`.
- **`.copy()`** hace una copia a fondo de cualquier valor. Es el único sitio donde se copia algo que no se copia solo.
- **Regiones.** Una función devuelve algo prestado de sus parámetros si escribe la región tras su nombre, en esos parámetros y en el retorno, siempre explícita:

```
fn mayor['a](gastos: ref['a] List[Expense]) -> ref['a] Expense {
    let mut m: U64 = 0;
    for i in 0..gastos.len() {
        if gastos[i].cents > gastos[m].cents { m = i; }
    }
    ref gastos[m]
}
```

  Lo devuelto tiene que colgar de un parámetro de esa región (E0503 si no; E0508 si la región no está declarada). En la llamada (`let g = mayor(ref gastos);`) el resultado es un préstamo: mientras viva, `gastos` no cambia. Un texto prestado se devuelve también por ramas de `if` o `match`; cualquier otro préstamo, con `return` en cada rama. Sin región, devolver un préstamo sigue siendo E0503, como en `f08`.

Reservado para versiones posteriores: `region` (memoria que se libera de golpe, con tamaño declarado) y `unsafe "motivo" { }` (acceso a registros de hardware, solo con nivel 3 o firma humana). El analizador ya rechaza estas palabras como nombres para que nadie las ocupe.

## Módulos y programa principal

Un archivo es un módulo y empieza por su nombre y, si quiere, su nivel: `module ejemplos.gastos level 1`.

Un programa puede repartirse en varios archivos (desde F5, solo en el compilador de Rust):

```
module informe

use util.texto                    // lo público de util/texto.pacto, como texto.nombre
use util.forma.{Forma, area}      // esos nombres, sin prefijo

fn main(out: Key[Console]) effects { alloc, console.print } {
    out.print(texto.euros(1205));
    let f = Forma.Cuadrado(3);
    out.print(area(ref f).to_text());
}
```

- **El nombre de un módulo es su ruta** desde la raíz del proyecto: `util.texto` vive en `util/texto.pacto` (E1101 si no está, E1102 si su cabecera dice otro nombre). La raíz es la carpeta del archivo de entrada menos tantas carpetas como tramos tenga su nombre antes del último: `ejemplos/informe.pacto` con `module ejemplos.informe` tiene la raíz arriba de `ejemplos/`.
- **Los `use` van tras la cabecera.** `use a.b.c` deja usar lo público de `c` como `c.nombre` (funciones, constantes, tipos, `c.Color.Rojo`, `c.Punto { x: 1 }`); `use a.b.c.{x, Y}` trae esos nombres sin prefijo.
- **Solo lo `pub` se ve desde fuera** (E1103; el arreglo, poner `pub`, pide revisión). Los campos de un registro público se ven todos.
- **Un módulo no ve lo del archivo de entrada** (E0101), ni aunque sea `pub`: compilaría con ese programa y no con otro. Lo que usen los dos va en otro módulo. Tampoco vale la ruta entera, `a.b.c.Punto`: es `c.Punto`, con su `use`.
- **Sin ciclos entre módulos** (E1104) y **`main` solo en el archivo de entrada** (E1105). Las llaves siguen naciendo en `main` y pasan a otros módulos como parámetros.
- **Un nombre local no tapa un módulo** (E1106), ni una declaración, algo traído con `use`. Una variable sí puede llamarse como una función, de este módulo o traída: en `let doble = doble(3);`, lo que se llama es la función.
- Dentro del compilador, lo de otro módulo lleva su nombre completo (`util.texto.euros`), y así sale en los mensajes. Un fallo en otro módulo cita su archivo: `util/texto.pacto:6:16`.
- `pacto resumen` da un bloque por módulo con su **hash de contenido** (SHA-256 de sus tokens: no cambia al reformatearlo ni al tocar sus comentarios); `pacto modelo` lo da en `modulos`. El almacén de hashes y las dependencias fijas entre paquetes llegarán con los paquetes.
- El nivel de verificación que cuenta es el del archivo de entrada.

La firma de `main` es el manifiesto del programa:

- **Solo recibe llaves** (E0801). Cada parámetro de `main` es un `Key[...]`, y esa lista es exactamente lo que el programa pide al sistema.
- **Y, si quiere, lo que se escribe detrás del programa**, en un `args: List[Text]`: `programa --root datos uno dos` da `["uno", "dos"]`. Lo primero que no sea `--root`, `--deny` ni `--allow` ya es del programa, y con `--` delante, también eso. No es una llave: una ruta en `args` solo se abre con la llave de disco que toque. Un programa que no pide `args` no arranca si sobra algo.
- **Devuelve `()`, `U8`, `Result[(), E]` o `Result[U8, E]`.** El `U8` es el código con el que acaba el programa; con `()` es 0. Si devuelve `Err`, el programa termina con código 1 y muestra el error.
- **El sistema puede negarse.** Si no concede una llave, el programa no arranca (R0007). Con `pacto run` o el ejecutable de `pacto build` se simula con `--deny FsRead`. `Run` se niega siempre, salvo con `--allow Run`.

`pacto resumen` muestra ese manifiesto y la firma de cada función, que es lo que una persona revisa:

```
módulo ejemplos.gastos · nivel 1
llaves que pide al sistema: Console, FsRead
  fn parse_line(line: ref Text) -> Result[Expense, ParseError]  · efectos: alloc
  fn total(expenses: ref List[Expense]) -> U64  · efectos: pura
  fn two_digits(n: U64) -> Text  · efectos: alloc · 1 requires, 0 ensures
  fn main(out: Key[Console], disk: Key[FsRead]) -> Result[(), IoError]  · efectos: alloc, console.print, fs.read
```

## Diagnósticos

Cada error sale en dos formas: texto para la persona y JSON (`--json`) para el agente, con arreglos que el agente puede aplicar sin interpretar frases. Un arreglo marcado `pide_revision` amplía permisos y debe verlo una persona.

```
error[E0201] 'print' sobre una llave Console usa el efecto 'console.print', que 'greet' no declara
  --> fallos/f01_efecto_no_declarado.pacto:5:8 (en greet)
   |     out.print("Hola, " + name);
   |        ^
  arreglo: añade 'console.print' a effects {...} de 'greet'
  arreglo: quita la llamada
```

```json
{
  "codigo": "E0201",
  "gravedad": "error",
  "tipo": "efecto_no_declarado",
  "mensaje": "'print' sobre una llave Console usa el efecto 'console.print', que 'greet' no declara",
  "donde": { "archivo": "fallos/f01_efecto_no_declarado.pacto", "linea": 5, "columna": 8, "funcion": "greet" },
  "arreglos": [
    { "accion": "declarar_efecto", "descripcion": "añade 'console.print' a effects {...} de 'greet'", "riesgo": "pide_revision" },
    { "accion": "quitar_llamada", "descripcion": "quita la llamada", "riesgo": "ninguno" }
  ]
}
```

| Código | Cuándo |
| --- | --- |
| E0001–E0003 | Sintaxis, palabra reservada, nivel no válido, símbolo que Pacto escribe con palabras |
| E0101, E0102 | Nombre no definido o duplicado |
| E0201–E0204 | Efecto no declarado (también `alloc`), efecto en un contrato, efecto desconocido, `old` fuera de `ensures` |
| E0301–E0304 | Llave fabricada o nombre del sistema redefinido, llave guardada en un registro o escondida en una lista, `Option` o `Result`, llave mutable, llave devuelta |
| E0401–E0403 | Asignar a algo inmutable, prestar con `mut` algo inmutable, modo de paso distinto de la firma |
| E0501–E0505 | Uso tras mover, entregar un préstamo, devolver un préstamo, mover dentro de un bucle, prestar con `mut` algo que también se lee o se recorre (o que tiene una vista viva), cambiar o entregar algo que otra parte de la misma expresión está mirando, cambiar algo en la condición de un caso |
| E0506–E0508 | Copia escondida (guardar una vista, o sacar algo de una lista, de un préstamo o en la condición de un caso), vista de un temporal, región sin declarar |
| E0601 | `match` incompleto (un caso con `if` no cuenta) |
| E0602 | Un nombre entre los casos de `a \| b` |
| E0701–E0714 | Número de argumentos, campos, tipo desconocido, `?` mal usado, falta el retorno, tipos incompatibles, desplazar tantos bits como tiene el tipo, cambiar el signo de un entero sin signo, `break` o `continue` fuera de un bucle, un tipo que se contiene a sí mismo, dividir un entero entre un 0 escrito, una constante cuyo valor no se puede calcular al compilar, o que depende de sí misma |
| E0801 | `main` mal formado |
| E0901 | Tipo que no se puede saber (una lista vacía en la que no se mete nada, `Array.fill` donde nada dice cuántos elementos lleva), o dos que no se convierten sin copiar algo entero (`List[U8]` donde se pide `List[U64]`). Lo dice `check`, pero solo cuando ya no hay otros errores. También en una función genérica que nadie llama, que se mira con unos tipos cualesquiera: `Text`, `I16` donde se pide `Copy` o `Num`, y 2 para un `Size` |
| E1101–E1106 | Módulos: no se encuentra, su nombre no es su ruta, algo que no es `pub`, ciclo, `main` fuera del archivo de entrada, nombre local que tapa un módulo |
| E1201–E1204 | `par for`: cambiar algo de fuera, usar una posición que no es la de la vuelta, un efecto de fuera, salir del bucle |
| E1301–E1307 | Código de fuera: llamada sin `unsafe`, tipo que no cruza, `CPtr` que se escapa, declaración distinta de la cabecera, biblioteca sin declarar o que no se encuentra, no disponible para ese destino, `unsafe` sin motivo |
| E1401–E1406 | Genéricos: un parámetro de tipo repetido, sin usar o con el nombre de otro tipo; una operación que `T` no permite; copias sin fin; un tipo que no se copia o no se ordena donde se pide `T: Copy` o `T: Ord`, o que no es un número donde se pide `T: Num` |
| W0201–W0301 | Avisos: efecto declarado que no se usa (W0201), variable que no se usa (W0202), `mut` que no hace falta (W0203), caso de un `match` al que no se llega nunca (W0204), copia que no hace falta (W0205), función pública sin documentación (W0301) |
| R0001–R0009 | En ejecución: `requires`, `ensures`, desbordamiento, índice fuera, división por cero, tipo refinado, llave denegada o ampliada, tipos incompatibles, recursión demasiado honda (más de 10.000 llamadas anidadas de funciones que acaban llamándose a sí mismas, 2000 en WebAssembly, o la pila llena) |
| R0010, R0011 | En ejecución: pasó del límite de tiempo pedido; C dio un puntero nulo donde se declaró que no podía |
| R0013 | En ejecución: desplazar un entero más bits de los que tiene |
| R0014 | En ejecución: el `step` de un `for` es 0 o negativo |

Códigos de salida de `pacto run`: 0 bien, 1 error al compilar o `main` devolvió `Err`, 3 fallo en ejecución.

## Formato

`pacto fmt` reescribe un programa siempre de la misma forma, esté como esté escrito. Solo cambia espacios, saltos de línea y la coma de detrás de lo último de una lista. Está escrito en Pacto (`propio/formato.pacto`).

- **Medidas.** Líneas de 120 letras y sangría de 4 espacios. Un texto que no cabe se queda entero.
- **Bloques.** Un bloque va en una línea si cabe, lleva una sola cosa y dentro no hay más de un bloque. Si se parte, se parten todos los de su `if`. El cuerpo de una función con contratos se parte siempre, y cada contrato va en su línea.
- **Escaleras.** Un `if` con `else if` que solo da valores y no cabe salta delante de cada `else`.
- **`match`.** En una línea si cabe y tiene uno o dos casos sin bloques; si no, un caso por línea, y solo si aun así no cabe se parte lo que se mira. Los de `a | b` llenan la línea, y al saltar el `|` va delante.
- **Tipos.** Los campos de un `type`, uno por línea. Las variantes de un `enum`, también, salvo que quepan y ninguna lleve nada.
- **Listas.** Lo que no cabe entre paréntesis, corchetes o llaves va uno por línea, con coma detrás del último. Una lista de números o de textos llena las líneas. Si una llamada lleva un solo argumento y ese ya se parte por dentro, va pegado a su paréntesis.
- **Cuentas.** La que no cabe salta delante de cada signo de los que menos unen.
- **Líneas en blanco.** Se respeta una entre sentencias, campos, casos y declaraciones, y no dos. Una declaración de varias líneas la lleva siempre delante y detrás, y `module`, detrás.
- **Comentarios.** Se quedan donde estaban: detrás de lo que tenían delante en su línea, o en la suya. Su texto no se toca.

`pacto fmt RUTA ...` acepta ficheros `.pacto` y carpetas (sin entrar en `target`, `node_modules` ni en lo oculto) y dice cuáles ha cambiado. Con `--check` no escribe: dice cuáles cambiarían y acaba con 1 si hay alguno. Con `--ver` enseña cómo quedarían. Un programa con un error de sintaxis no se toca. Solo llega a lo que hay bajo su carpeta, la actual o la de `--root`.

**Los errores que se arreglan solos.** `pacto arregla RUTA ...` arregla los errores que solo se pueden arreglar de una manera, y dice cuáles. Está escrita en Pacto (`propio/arregla.pacto`) y acepta lo mismo que `pacto fmt`. Con `--ver` no escribe nada.

```
$ pacto arregla tienda.pacto
tienda.pacto:12: añade 'alloc' a effects de 'nombra'
tienda.pacto:20: 'caja' se pasa con 'ref'
tienda.pacto: 1 error(es) sin arreglar: míralos con pacto check tienda.pacto
```

| Error | Qué hace |
|---|---|
| La función usa `alloc` o `par` y no lo declara (E0201) | Lo añade a `effects`, y a los de quien la llama, hasta `main` |
| La función pide el argumento con `ref` o con `mut`, y la llamada no lo dice (E0403) | Lo pone. Si pone `mut` y se pide `ref`, lo cambia |
| Cambia una variable que no nació con `mut` (E0401, E0402) | Lo pone donde nace: `let mut x`, `Some(mut x)`, `let P { mut n, l } = p;` o `for mut x in l` |
| Cambia un número que recibe la función (E0401, E0402) | Empieza la función con `let mut n = n;` |
| Un caso sin su enumeración, `Rojo` (E0101) | `Color.Rojo`, si solo la tiene una de las de su fichero, o si es la de lo que mira el `match` |

Los demás efectos no los añade: son los que dejan a una función leer, escribir o salir a la red, y eso lo decide quien escribe el programa. Tampoco hace nada si hay más de una salida: un texto que ya se entregó se puede prestar antes o copiar, y una lista que recibe la función se puede cambiar solo ahí o para quien llama. Un arreglo se queda solo si su error se va y no deja otro en su línea. Acaba con 1 si queda algún error, y entonces lo que se ha arreglado se guarda igual.

**Las formas nuevas.** `pacto mejora RUTA ...` cambia los bucles escritos a mano que se pueden decir en una línea, los `if` que son un `min` o un `max` y los `match` de dos casos que se escriben mejor de otra forma, y dice cuáles. Está escrita en Pacto (`propio/mejora.pacto`) y acepta lo mismo que `pacto fmt`. Con `--ver` no escribe nada.

```
$ pacto mejora tienda.pacto
tienda.pacto:12: any(c.lleva for c in cajas)
tienda.pacto:20: let peso: U64 = sum(c.peso for c in cajas);
tienda.pacto:27: precios += otros;
```

| Antes | Después |
|---|---|
| `for x in l { if c { return true; } } false` | `any(c for x in l)` |
| `for x in l { if c { return false; } } true` | `all(…)` con lo contrario de `c`, o `not any(c for x in l)` |
| `let mut hay = false; for x in l { if c { hay = true; break; } }` | `let hay = any(c for x in l);` |
| `for x in l { if c { return Some(v); } } None` | `first(v for x in l if c)` |
| `for x in l { if c { return v; } } 0` | `first(v for x in l if c).unwrap_or(0)`, si `v` depende de `x` |
| `let mut m: U64 = 0; for x in l { if v > m { m = v; } }` | `let m: U64 = max(v for x in l).unwrap_or(0);`, si `v` no tiene signo |
| `let mut n: U64 = 0; for x in l { if c { n += 1; } }` | `let n = count(c for x in l);` |
| `let mut n: T = 0; for x in l { n += v; }` | `let n: T = sum(v for x in l);` |
| `let mut m: List[T] = []; for x in l { m.push(v); }` | `let m: List[T] = [v for x in l];`, y con un rango, `[v; n]` o `l[..n]` |
| `for x in otra { l.push(x); }` | `l += otra;` |
| `for x in otra { if c { l.push(v); } }` | `l += [v for x in otra if c];`, si `v` y `c` no miran `l` |
| `l.push(a); l.push(b);` | `l += [a, b];`, si `b` no mira `l` y cabe en una línea |
| `let mut l: List[T] = []; l.push(a); l.push(b);` | `let l: List[T] = [a, b];` |
| `let mut m: List[T] = []; for x in l { m.push(x); }` | `let m: List[T] = l.copy();` |

Un bucle que cuenta solo para recorrer una lista pasa a recorrerla, también dentro de `[…]`, `any(…)` y los demás:

| Antes | Después |
|---|---|
| `for i in 0..voces.len() { suma(voces[i].nota); }` | `for voz in voces { suma(voz.nota); }` |
| `for i in 0..voces.len() { voces[i].nota += i; }` | `for i, mut voz in voces { voz.nota += i; }` |
| `for i in 0..voces.len() { let v = ref voces[i]; … v.nota … }` | `for v in voces { … v.nota … }` |
| `[l[i] * 2 for i in 0..l.len()]` | `[x * 2 for x in l]` |

Uno que cuenta hacia atrás pasa a `reversed`, y si con la `i` solo se mira `l[i]`, recorre la lista:

| Antes | Después |
|---|---|
| `let mut i = n; while i > 0 { i -= 1; … }` | `for i in 0..n reversed { … }` |
| `let mut i = n; while i > k { i -= 1; … }` | `for i in k..n reversed { … }` |
| `for i in 0..n { … l[n - 1 - i] … }` | `for i in 0..n reversed { … l[i] … }` |
| `let mut quedan = n; while quedan > 0 { quedan -= 1; … }` | `for _quedan in 0..n { … }`, si dentro no se mira `quedan` |

Uno que suma al final de cada vuelta pasa a un `for`, con `step` si no va de uno en uno:

| Antes | Después |
|---|---|
| `let mut i = a; while i < n { …; i += 1; }` | `for i in a..n { … }` |
| `let mut i = a; while i < n { …; i += 4; }` | `for i in a..n step 4 { … }` |
| `while hecho < n { let k = (n - hecho).min(64); …; hecho += k; }` | `for hecho in 0..n step 64 { let k = (n - hecho).min(64); … }` |

Un `while` se queda como está si su variable cambia más veces dentro, si hace falta después del bucle o si cambia su tope. Tampoco pasa el que suma al final si lleva un `continue`, que se salta la suma; si la variable sería de otro tipo, como en `let mut i: U64 = 0; while i < 16`, que en `for i in 0..16` es un `I64`; ni si es de un tipo de menos de 64 bits y va de varios en varios, porque al sumar se podía pasar de su mayor.

El nombre sale del de la lista: `voces` da `voz`, y `canales`, `canal`. Si no acaba en `s`, o ese nombre ya sale en la función, es `x`, `y` o `z`. El bucle se queda como está si con la `i` se mira también otra lista, si dentro cambia el largo de la lista o cuál es, o si se cambia con un índice que no es `i`.

Antes arregla los avisos que se arreglan solos:

| Aviso | Qué hace |
|---|---|
| Copia que no hace falta (W0205) | `guarda(t.copy())` pasa a `guarda(t)`, y `let n = c.nombre.copy();`, a `let n = ref c.nombre;` |
| `mut` que no hace falta (W0203) | Lo quita, o pone `ref`. El de un parámetro se queda: habría que cambiar también a quien llama |
| Efecto que no se usa (W0201) | Lo borra de `effects` |

Uno lleva a otro: sin sus copias, una función puede no necesitar ya `alloc`, y entonces tampoco quien la llama. Sigue hasta que no queda ninguno.

Y escribe más corto lo que se cuenta desde el final de una lista, si la lista es un sitio y no lo que da una llamada, lo que se le hace a una variable, y si algo está vacío:

| Antes | Después |
|---|---|
| `l[l.len() - 1]` | `l[-1]` |
| `l[a..l.len()]` | `l[a..]` |
| `l[0..b]` | `l[..b]` |
| `l[0..l.len() - 1]` | `l[..-1]` |
| `x = x + y;` | `x += y;`, y lo mismo con los demás signos, con un campo y con `l[i]` |
| `l.len() == 0` | `l.is_empty()`, también con `< 1` y con el número delante |
| `l.len() > 0` | `not l.is_empty()`, también con `!= 0` y `>= 1` |

`x = x + a + b` se queda como está: con decimales, `x += a + b` no da lo mismo. Con textos sí, y cambia.

Una suma de textos pasa a un `f"…"`:

| Antes | Después |
|---|---|
| `"pista " + n.to_text()` | `f"pista {n}"` |
| `"(" + t + ")"` | `f"({t})"`, si son tres o más y alguno está escrito |
| `t = t + " " + n.to_text();` | `t += f" {n}";` |

Lo que dentro de las comillas se lee mal se sigue sumando: lo que lleva otras comillas, unas llaves, un salto de línea o un `mut`. `"a" + n.to_text() + (if c { "x" } else { "y" })` es `f"a{n}" + (if c { "x" } else { "y" })`. Una suma partida en varias líneas solo cambia si cabe en una. `"a" + t` no cambia.

Y los `if` que se quedan con el menor o con el mayor de dos números del mismo tipo:

| Antes | Después |
|---|---|
| `if a < b { a } else { b }` | `a.min(b)` |
| `if x > 9 { x = 9; }` | `x = x.min(9);` |
| `if x < 0 { x = 0; } if x > 9 { x = 9; }` | `x = x.max(0).min(9);`, y si delante va `let mut x = v;`, `let x = v.max(0).min(9);` |
| `if x < 0 { 0 } else if x > 9 { 9 } else { x }` | `x.max(0).min(9)`, con los dos topes escritos y el de abajo menor que el de arriba |
| `if x < 0 { -x } else { x }`, con `x` entero con signo | `x.abs()` |
| `if x < 0 { x = -x; }` | `x = x.abs();` |

Solo si se comparan variables, campos, números y cuentas: si se llama a una función, se llamaría una vez en lugar de dos. Con decimales mira también qué da cuando uno no es un número: `if x > 1.0 { 1.0 } else { x }` es `x.min(1.0)`, pero `if x < 1.0 { x } else { 1.0 }` se queda como está, porque con un `NaN` da 1.0. Y `if x < 0.0 { -x } else { x }` no cambia: de un -0.0 da -0.0, y `x.abs()`, 0.0.

Los bits bajos de un entero que se leen con su signo, con 8, 16 o 32 bits:

| Antes | Después |
|---|---|
| `let y: I32 = n & 65535; if y > 32767 { y - 65536 } else { y }` | `n.wrap_i16()` |
| `let b: I32 = d[i]; let x = if b > 127 { b - 256 } else { b };` | `let x: I32 = d[i].wrap_i8();` |
| `(v ^ 128) - 128`, con `v` entre 0 y 255 | `v.wrap_i8()` |

Solo si se sabe que el número no se sale de esos bits: por su tipo, por un `& 255`, por la cuenta de la que sale o por lo que puede dar la función que lo calcula. Con un `I32` cualquiera no darían lo mismo: de 1000, `if x > 127 { x - 256 } else { x }` da 744, y `x.wrap_i8()`, -24. Y solo donde la cuenta de alrededor se sigue haciendo en el tipo de antes: `(if y > 127 { y - 256 } else { y }) * 100` se queda como está, porque `y.wrap_i8() * 100` se haría en un `I8`.

Lo que se asigna en todos los casos se dice una vez, y un campo que se llama como lo que lleva, también:

| Antes | Después |
|---|---|
| `if c { x = a; } else { x = b; }` | `x = if c { a } else { b };`, también con varios `else if`, con un campo o con una posición |
| `match v { 0 => { x = 1; }, _ => { x = 2; } }` | `x = match v { 0 => 1, _ => 2 };` |
| `let mut x = 0; if c { x = 5; }` | `let x = if c { 5 } else { 0 };`, si `x` no cambia después y cabe en una línea |
| `let mut x = 0; match v { 1 => { x = 5; }, _ => {} }` | `let x = match v { 1 => 5, _ => 0 };` |
| `Punto { x: x, y: 2 }` | `Punto { x, y: 2 }`, y lo mismo en `let Punto { x: x } = p;` |

Cada caso solo puede asignar, o salir con `return`, `break` o `continue`; delante puede llevar algún `let`. Si `let mut x = 0;` no dice su tipo y sin él saldría otro, se escribe: `let x: I64 = if c { un_u8 } else { 0 };`. Lo que valía `x` al principio tiene que ser un valor escrito, una variable o un campo, y no puede cambiar al mirar la condición.

Y los `match` de dos casos, y los `if` que van uno dentro de otro:

| Antes | Después |
|---|---|
| `let x = match v { Some(x) => x, None => { return None; } };` | `let x = v?;`, y lo mismo con `Err(e) => { return Err(e); }` |
| `let x = match v { Some(x) => x, None => { continue; } };` | `let Some(x) = v else { continue; };` |
| `let x = match f() { Some(x) => x, None => 0 };` | `let x = f().unwrap_or(0);` |
| `match v { Some(x) => { … }, None => {} }` | `if let Some(x) = v { … }` |
| `match v { Ok(_) => true, Err(_) => false }` | `v.is_ok()`, y lo mismo con `is_err`, `is_some` e `is_none` |
| `match t { Tecla.Uno => { … }, _ => {} }` | `if t == Tecla.Uno { … }` |
| `match v { None => { return 0; }, Some(x) => { … } }` | `let Some(x) = v else { return 0; };`, y lo del otro caso, detrás y sin su sangría |
| `if a { if b { … } }` | `if a and b { … }`, si cabe en una línea; también con `if let Some(x) = v` en cualquiera de los dos |
| `if a { … } else { if b { … } }` | `if a { … } else if b { … }` |

El `let … else` vale también si el `match` es lo que da la función, aunque el caso corto no lleve `return`: `None => 0`. Un caso que empieza por `let mut y = x;` pasa a `Some(mut y)`, también en los `match` que se quedan en `match`. Un `match` se queda como está si lo de detrás usa otra variable que se llama igual que una de las de dentro, y si el caso que se va usa el error: `Err(e) => { return Err(e.to_text()); }`.

Y al final, lo que pregunta varias veces por lo mismo:

| Antes | Después |
|---|---|
| `x >= a and x <= b` | `x in a..=b`; con `x < b`, `x in a..b` |
| `x > 0 and x < n`, entre enteros | `x in 1..n` |
| `x < a or x > b`, entre enteros | `x not in a..=b` |
| `x == 3 or x == 5 or x == 7` | `x in [3, 5, 7]` |
| `x != 3 and x != 5` | `x not in [3, 5]` |
| `not (x == 3 or x == 5)` | `x not in [3, 5]`; los paréntesis que sobran se van |

Las comparaciones tienen que ir seguidas, y `x` y los extremos no pueden llamar a una función. Con decimales, `x < a or x > b` se queda como está: si `x` no es un número, es falso, y `x not in a..=b`, cierto. `x >= a - 8 and x < b` tampoco cambia, porque se leería peor, ni lo que solo deja un valor, como `x >= 3 and x < 4`.

El compilador prueba cada cambio: solo se queda si el programa sigue sin errores y sin más avisos que antes. No toca un programa con errores ni un trozo con un comentario que se perdería. El programa hace lo mismo, con una salvedad: un `sum` se desborda en 64 bits, así que puede no pararse a medias donde antes se paraba, y mira si cabe al acabar. Si el fichero estaba con su formato, sigue con él; si no, solo cambia eso.

## Pacto para personas

Pacto lo escribe sobre todo un agente, pero lo revisa y lo dirige una persona. Por eso el lenguaje y sus herramientas están pensados para que la persona entienda qué hace un programa sin leer su código línea a línea: qué llaves pide, qué promete y qué ha pasado al ejecutarlo.

### En el lenguaje (ya en el prototipo)

- **Contratos con frase.** Cada `requires` y `ensures` puede llevar su explicación, que aparece en los errores, en la revisión y en las explicaciones:

  ```
  fn apply_discount(price: U64, discount: Percent) -> U64
      requires price > 0 "el precio no puede ser cero"
      ensures result <= price "nunca cobra más que el precio original"
  ```

  Si falla: `no se cumple 'requires' de 'bump' al llamarla: hay que sumar al menos 1`.
- **Palabras en vez de símbolos.** `and`, `or` y `not` sustituyen a `&&`, `||` y `!`. Se leen mejor, funcionan mejor con lectores de pantalla y los modelos las conocen de Python. Si alguien escribe `&&`, el error E0004 le dice cómo se escribe en Pacto.
- **Quien viene de otro lenguaje recibe la forma de Pacto.** El error de lo que se escribe por costumbre lleva cómo se hace aquí: `loop {` dice "un bucle sin final es while true { … }"; `l[:3]`, "un trozo es l[a..b], l[a..] o l[..b]"; `let x: i32`, "es I32"; `t.chars()`, "t.bytes() da sus bytes"; `Punto(1, 2)`, los campos de `Punto`. Vale para la sintaxis, los tipos, los métodos, las funciones y los valores de Rust, Python, JavaScript, C, Go y otros.
- **Un nombre mal escrito recibe el que se le parece.** `contdor` dice "¿querías decir 'contador'?", y lo mismo una función, un tipo, un campo, un método, una variante o lo que se pide a un módulo. Se buscan en lo que se ve desde ahí y declara ese fichero, y se aconseja uno si cambia como mucho una letra de cada tres; las mayúsculas, los acentos y los `_` no cuentan. También se dice qué falta o qué sobra: `l.len` es un método y lleva paréntesis, `gato.vidas()` es un campo y no los lleva, `Rojo` es `Color.Rojo`, y `gato.maulla(3)` es la función `maulla(mut x, …)`.
- **Lo que llega de otro tipo dice cómo se pasa al que se pide.** El consejo llama `x` a lo que llega: `let n: I64 = o;`, con un `Option`, dice "es x?, x.unwrap_or(…), o let Some(v) = x else { … };", y lo de `x?` solo donde vale. Un valor suelto donde va un `Option` es `Some(x)`; un número donde va un texto, `f"{x}"`; un texto donde va un número, `x.parse_i64()`; una lista de otra cosa, `[v.to_f64() for v in x]`. Al comparar se dice la cuenta entera: `a == Some(b)`, o `if let Some(v) = a and v > b { … }`. También se dice la firma de una función a la que le faltan argumentos, la forma de un caso de una enumeración, el `;` que sobra al final de una función, y que `not a == b` es `not (a == b)`. Si no se sabe qué se quería, no se aconseja nada.
- **Un fallo, un error.** Un tipo que no existe se dice una vez por cada sitio en que está escrito. Los demás errores que lo nombran no salen: se van al arreglarlo.
- **Lo que no hace falta se dice.** Una variable que nadie lee da el aviso W0202, aunque se le den valores, se cambie algo de lo que lleva o se le metan cosas (`p.x = 2;`, `n += 1;`, `l.push(3);`); también la de un `for`, la de un patrón y la de un campo al abrir un registro: ahí va `_`. Un `mut` por el que no se cambia nada da W0203, en un `let` y en un parámetro: quien lee la firma cree que le van a cambiar lo suyo. De un nombre que empieza por `_` no se avisa. Un parámetro sin usar tampoco avisa: la firma puede venir dada. Un caso de un `match` al que no se llega nunca da W0204. Solo se mira en las funciones sin errores.
- **Una copia que no hace falta también se dice** (W0205). Una copia sobra si sin ella la función sigue sin errores, y así se sabe: se quita y se comprueba otra vez. En `guarda(t.copy())`, si `t` ya no se usa más, basta con entregarlo: `guarda(t)`. En `let n = c.nombre.copy();`, si `n` solo se lee, basta con verlo donde está: `let n = ref c.nombre;`. Si sobra una de dos, se dice cuál. Quitarla no cambia lo que hace el programa, y `pacto mejora` lo hace sola.
- **Lo público se explica.** Un comentario `///` encima de una función es su documentación. Una función `pub` sin ella genera el aviso W0301.

### Herramientas (ya en el prototipo)

- **`pacto explica`** escribe en español qué hace cada función a partir de su firma, sus efectos y sus contratos. No usa ningún modelo de IA, así que es exacta y siempre da lo mismo:

  ```
  main
    Lee datos/gastos.csv, avisa de las líneas malas y escribe el total.
    Recibe out, una llave de la consola y disk, una llave de lectura de disco.
    Devuelve Result[(), IoError].
    Puede escribir en pantalla y leer archivos.
    Limita su llave de lectura de disco a la carpeta datos/.
    Usa parse_line, total y two_digits.
  ```
- **`pacto modelo`** da en JSON las funciones, sus llaves, efectos, contratos y llamadas.
- **`pacto traza`** ejecuta el programa y graba cada evento: llamadas, contratos comprobados, usos de llave, restricciones, cambios de valor y fallos.

### Pacto Estudio

[Pacto Estudio](https://claude.ai/artifact/F9LNaw2CQN28Qzkwz331qp) es la primera versión de la interfaz visual, construida sobre ejecuciones reales del prototipo. Tiene cuatro piezas:

1. **Mapa de llaves.** Qué llaves concede el sistema, por qué funciones pasan y qué parte del exterior toca cada una, con las carpetas a las que se restringen.
2. **Depurador por eventos.** Los puntos de parada no son líneas de código, sino momentos con significado: cuando se usa una llave, cuando se restringe, cuando se comprueba un contrato, cuando algo falla, al entrar en una función o cuando cambia una variable. Se avanza y se retrocede, porque la ejecución está grabada.
3. **Explicaciones.** Las de `pacto explica`, junto al mapa; al pulsar una función en el mapa se ilumina su ficha.
4. **Vista en español.** El código se guarda con palabras clave en inglés y puede mostrarse en español: `fn` como `función`, `requires` como `exige`, `ensures` como `garantiza`, `and` como `y`.

### Diseñado, por construir

- **Desarrollo visual.** Crear y cambiar programas desde el mapa: añadir una función como una ficha, arrastrar una llave de una función a otra, escribir un contrato como frase. El estudio genera el código canónico, y la persona o el agente pueden seguir trabajando en texto: las dos vistas son el mismo programa.
- **Depuración en vivo.** Pasar de reproducir ejecuciones grabadas a pausar un programa que está corriendo, con los mismos puntos de parada por evento.
- **Diferencias por significado.** Al revisar un cambio, frases como "ahora puede usar la red", "el contrato de pay se ha relajado" o "esta función ha dejado de ser pura" en lugar de líneas cambiadas.
- **Patio de juegos.** El estudio y el prototipo en el navegador con WASM, con los ejemplos y los fallos como lecciones.

## Plataformas

Pacto no depende de PactoOS. Lo que comprueba el compilador vale en cualquier sistema; lo que cambia es quién hace cumplir las llaves al ejecutar. El primer destino fuera de PactoOS es WASM con WASI, porque WASI ya funciona con capacidades: un módulo solo ve las carpetas y conexiones que se le pasan al arrancar, igual que las llaves de `main`.

| Plataforma | Quién hace cumplir las llaves al ejecutar | Garantías | Orden |
| --- | --- | --- | --- |
| PactoOS | El kernel: cada `Key` es una llave del kernel | Completas: compilador y kernel comprueban lo mismo | Objetivo final |
| WASM con WASI (cualquier sistema) | El entorno WASI: cada llave se traduce en una carpeta o conexión concedida al arrancar | Altas: el módulo no puede llegar a nada que no se le dio | Primero |
| Linux | La biblioteca de Pacto, apoyada en Landlock | Las del compilador, más el aislamiento que ofrezca el sistema | Después |
| macOS | La biblioteca de Pacto, apoyada en App Sandbox | Ídem | Después |
| Windows | La biblioteca de Pacto, apoyada en AppContainer | Ídem | Después |

En todas las plataformas se mantiene lo que comprueba el compilador: efectos declarados, llaves que no se fabrican, contratos y memoria segura. Lo que no se mantiene fuera de PactoOS es la segunda comprobación: si el sistema de debajo está comprometido, Pacto no puede impedirlo, y la documentación de cada plataforma lo dirá así.

Esto permite que Pacto tenga usuarios antes de que exista PactoOS: agentes, herramientas y proveedores escritos hoy en Pacto funcionarán en PactoOS sin cambios y con todas las garantías. El prototipo 0.1 ya funciona en Linux, macOS y Windows; sus llaves de disco se limitan a la carpeta de `--root`.

## Gramática

Esta es la gramática de 0.2 (la del prototipo es la de 0.1, sin regiones, `ref` en expresiones ni tamaños en los tipos). Precedencia de menor a mayor: `or`, `and`, comparaciones e `in` (sin encadenar), `|`, `^`, `&`, `<< >>`, `+ - +% -%`, `* / % *%`, unarios `not - ~`, y por último llamada, campo, índice y `?`.

```
program    = "module" path [ "level" INT ] { item } ;
path       = IDENT { "." IDENT } ;
item       = [ "pub" ] ( fn | record | refined | enum | const ) | extern ;
const      = "const" IDENT ":" type "=" expr ";" ;
extern     = "extern" STRING "lib" STRING "{" { ( "type" IDENT "drop" IDENT | extern_fn ) ";" } "}" ;
             (* extern_fn: una fn sin regiones, contratos ni bloque *)

fn         = "fn" IDENT [ "[" ( REGION | tparam ) { "," ( REGION | tparam ) } "]" ] "(" [ param { "," param } ] ")"
             [ "->" [ "ref" "[" REGION "]" ] type ]
             [ "effects" "{" [ effect { "," effect } ] "}" ]
             { ( "requires" | "ensures" ) expr [ STRING ] } block ;
param      = IDENT ":" [ ( "ref" | "mut" ) [ "[" REGION "]" ] ] type ;
effect     = IDENT [ "." IDENT ] ;                 (* alloc, console.print *)
                                                   (* entre corchetes, las regiones y luego los parámetros de tipo *)
tparam     = IDENT [ ":" ( "Size" | cond { "+" cond } ) ] ;
cond       = "Copy" | "Ord" | "Num" ;
params     = "[" IDENT { "," IDENT } "]" ;
record     = "type" IDENT [ params ] "{" [ field { "," field } [ "," ] ] "}" ;
refined    = "type" IDENT "=" type "where" expr ;
enum       = "enum" IDENT [ params ] "{" variant { "," variant } [ "," ] "}" ;
variant    = IDENT [ "(" field { "," field } ")" ] ;
field      = IDENT ":" type ;
type       = "(" ")" | INT | IDENT [ "[" type { "," type } "]" ] ;   (* INT: el tamaño de Array *)

given      = IDENT [ ":" expr ] ;              (* sin valor, la variable que se llama como el campo *)
block      = "{" { stmt } [ expr ] "}" ;
stmt       = "let" [ "mut" ] IDENT [ ":" type ] "=" expr ";"
           | "let" IDENT "=" "mut" expr ";"                             (* un sitio con nombre, para cambiarlo *)
           | "let" path "{" [ opened { "," opened } [ "," ] ] "}" "=" expr ";"   (* abre un registro *)
           | place asigna expr ";"
           | "let" pattern "=" expr "else" block ";"   (* una variante, con mut si se quiere: let Some(mut x) = … *)
           | "return" [ expr ] ";"
           | "break" ";" | "continue" ";"
           | "while" expr block
           | "for" [ IDENT "," ] [ "mut" ] IDENT "in" expr [ ".." expr ] block
           | expr ";" | if | match | block ;
opened     = [ "mut" ] IDENT | IDENT ":" [ "mut" ] ( IDENT | "_" ) ;
place      = IDENT { "." IDENT | "[" expr "]" } ;
asigna     = "=" | "+=" | "-=" | "*=" | "/=" | "%=" | "+%=" | "-%=" | "*%=" | "&=" | "|=" | "^=" | "<<=" | ">>=" ;

expr       = or ;
or         = and { "or" and } ;
and        = cmp { "and" cmp } ;
cmp        = bor [ ( "==" | "!=" | "<" | "<=" | ">" | ">=" ) bor ] ;
bor        = bxor { "|" bxor } ;
bxor       = band { "^" band } ;
band       = shift { "&" shift } ;
shift      = sum { ( "<<" | ">>" ) sum } ;
sum        = prod { ( "+" | "-" | "+%" | "-%" ) prod } ;
prod       = unary { ( "*" | "/" | "%" | "*%" ) unary } ;
unary      = ( "not" | "-" | "~" | "ref" ) unary | postfix ;      (* ref: en un let o al devolver con región *)
postfix    = primary { "(" args ")" | "(" cada ")" | "." IDENT [ "(" args ")" ] | "[" expr [ ".." expr ] "]" | "?" } ;
args       = [ arg { "," arg } ] ;
cada       = expr "for" [ IDENT "," ] IDENT "in" expr [ ".." expr ] [ "if" expr ] ;   (* entre paréntesis, solo tras any, all, count, sum, first, max o min *)
arg        = [ "ref" | "mut" ] expr ;
primary    = INT | STRING | FSTRING | "true" | "false" | "(" ")" | "(" expr ")"
           | "[" [ expr { "," expr } ] "]"
           | "[" expr ";" expr "]"
           | "[" cada "]"
           | [ IDENT "." ] IDENT "{" given { "," given } [ "," ] "}"   (* registro *)
           | IDENT | "result" | "value" | "old" "(" expr ")"
           | block | "unsafe" STRING block | if | match ;
if         = "if" expr block [ "else" ( if | block ) ] ;
match      = "match" expr "{" arm { "," arm } [ "," ] "}" ;
arm        = pattern "=>" ( expr | place asigna expr | "return" [ expr ] | "break" | "continue" ) ;
pattern    = case { "|" case } ;
case       = one [ ( ".." | "..=" ) one ] ;   (* con un rango, a los dos lados un entero o una constante *)
one        = "_" | INT | "-" INT | STRING | "true" | "false" | [ "mut" ] IDENT   (* un nombre, que con mut se puede cambiar *)
           | [ IDENT "." ] IDENT [ "(" pattern { "," pattern } ")" ] ;
```

`FSTRING` es `f"…"` con expresiones entre llaves, y detrás de cada una, si acaso, `":" [ "<" | ">" | "0" ] [ cuanto ] [ "." cuanto | "x" | "X" | "b" ]`, donde `cuanto` es `INT` o `"{" expr "}"`. `REGION` es un apóstrofo seguido de un nombre (`'a`). Un registro literal solo se reconoce cuando el nombre empieza por mayúscula y tras `{` viene `nombre:`. Dentro de la condición de `if`, `while`, `for` y `match` no se reconoce, para no confundirlo con el bloque.

## Programas de ejemplo

Los programas de `ejemplos/` y `fallos/` dan el resultado esperado en el compilador de Rust, igual que lo daban en el prototipo de Python (`cargo tareas probar`). Cinco funcionan con normalidad; los otros trece ponen a prueba las reglas y muestran qué detiene Pacto.

| Programa | Qué muestra | Resultado |
| --- | --- | --- |
| `hola` | La llave mínima: solo consola | Escribe "Hola desde Pacto" |
| `descuentos` | Tipo refinado `Percent`, `requires` y `ensures` | "Precio final: 2000 céntimos" |
| `figuras` | Enumeración con datos y `match` exhaustivo | "Área total: 351" |
| `contadores` | Préstamo `mut` y `old()` en `ensures` | "visitas: 5" |
| `gastos` | Lectura de disco con llave restringida, `Result` y `?` | "3 gastos, total 50,25 €" |
| `f01` a `f08` | Efecto no declarado, llave fabricada, uso tras mover, `match` incompleto, modo de paso, llave en registro, efecto en contrato, préstamo devuelto | No compilan: E0201, E0301, E0501, E0601, E0403, E0302, E0202, E0503 |
| `f09` a `f11`, `f13`, `f15` | `requires`, tipo refinado, `ensures`, desbordamiento de `U8`, recursión que nunca llega a su caso final | Se detienen al ejecutar: R0001, R0006, R0002, R0003, R0009 |
| `f12` | Programa hostil que intenta leer `../secreto.txt` con una llave limitada a `datos/` | Recibe `Err(IoError.Denied)` y no lee nada |
| `f17`, `f18` | Una función que devuelve la llave amplia en lugar de la limitada; dos llaves escondidas en una lista | No compilan: E0304, E0302 |
| `f19` | Presta la misma lista para cambiarla y para leerla en la misma llamada | No compila: E0505 |

El ejemplo más completo, `gastos.pacto`:

```
module ejemplos.gastos

type Expense {
    concept: Text,
    cents: U64,
}

enum ParseError {
    BadLine(line: Text),
    BadAmount(text: Text),
}

/// Convierte una línea "Café;180" en un gasto.
fn parse_line(line: ref Text) -> Result[Expense, ParseError] effects { alloc } {
    let parts = line.split(";");
    if parts.len() != 2 {
        return Err(ParseError.BadLine(line.to_text()));
    }
    let amount = match parts[1].trim().parse_int() {
        Some(n) => n,
        None => {
            return Err(ParseError.BadAmount(parts[1].to_text()));
        },
    };
    Ok(Expense { concept: parts[0].trim().to_text(), cents: amount })
}

/// Suma de los importes en céntimos.
fn total(expenses: ref List[Expense]) -> U64 {
    let mut sum: U64 = 0;
    for e in expenses {
        sum += e.cents;
    }
    sum
}

/// Escribe un número de 0 a 99 con dos cifras, como en "05".
fn two_digits(n: U64) -> Text
    effects { alloc }
    requires n < 100 "solo números de dos cifras"
{
    f"{n:02}"
}

/// Lee datos/gastos.csv, avisa de las líneas malas y escribe el total.
fn main(out: Key[Console], disk: Key[FsRead]) -> Result[(), IoError]
    effects { alloc, console.print, fs.read }
{
    // Restringe la llave: desde aquí solo se puede leer dentro de datos/.
    let data = disk.restrict("datos");
    let text = data.read_text("gastos.csv")?;
    let mut expenses: List[Expense] = [];
    for line in text.lines() {
        if line.starts_with("#") or line.trim().is_empty() {
            out.print("(comentario)");
        } else {
            match parse_line(ref line) {
                Ok(e) => expenses.push(e),
                Err(ParseError.BadLine(l)) => out.print("Línea ignorada: " + l),
                Err(ParseError.BadAmount(t)) => out.print("Importe no válido: " + t),
            }
        }
    }
    let t = total(ref expenses);
    out.print(expenses.len().to_text() + " gastos, total " + (t / 100).to_text() + "," + two_digits(t % 100) + " €");
    Ok(())
}
```

Salida con un archivo que tiene un comentario, tres líneas buenas y dos malas:

```
(comentario)
Línea ignorada: esta línea está mal
Importe no válido: abc
3 gastos, total 50,25 €
```

## El compilador

El compilador está en Rust (`compilador/`). `pacto check`, `run`, `resumen`, `explica`, `modelo` y `traza` hacen lo mismo que en el prototipo; `pacto build` compila con LLVM (a través de `clang -O2`) a un ejecutable de x86-64 o ARM64, o a WebAssembly con WASI (`--target wasm32-wasip1`).

```
pacto check   programa.pacto [--json]
pacto run     programa.pacto [--json] [--root CARPETA] [--deny LLAVE] [--allow Run]
pacto build   programa.pacto [-o SALIDA] [--target x86_64|aarch64|wasm32-wasip1] [--emit-llvm] [--deprisa]
pacto modelo  programa.pacto [--comprobaciones]
```

| Qué | Al compilar | Al ejecutar |
| --- | --- | --- |
| Efectos declarados, puros y `alloc` | Sí | — |
| Llaves no fabricadas, guardadas ni devueltas | Sí | La carpeta de la llave se respeta |
| Modos de paso, mutabilidad, uso tras mover, préstamos, vistas y regiones | Sí | — |
| `match` exhaustivo, también anidado | Sí | — |
| Tipos | Sí | Rangos de enteros y refinados |
| Contratos | Que sean puros; quitados si se demuestran | `requires` y `ensures` en nivel 1 o más |
| Desbordamiento, índices, división por cero | Quitados si se demuestran | Los demás, en cada operación |

**Lo que Pacto sabe, se lo dice a LLVM.** Como dos préstamos de lo mismo con `mut` no pueden ir a la vez (E0505), todos los parámetros prestados llevan `noalias`, y los prestados con `ref`, además `readonly`. Una lista prestada con `ref` no cambia mientras dura la llamada, así que su cabecera (dónde están sus datos y cuántos hay) se lee una vez al entrar; y un `for` lee una vez el largo de la lista que recorre, porque el cuerpo no puede cambiarla. Nada de eso añade comportamiento indefinido: ni `fast-math`, ni `nsw`/`nuw`/`inbounds` sin demostración.

**Cambiar el signo o no, sin saltar.** `if c { -v } else { v }` hace los dos lados y se queda con el que toca. Con `c` a cara o cruz, como en una onda que va arriba y abajo, el procesador fallaría la mitad de los saltos. Hace lo mismo que saltando: que `-v` no quepa para el programa solo si toca ese lado (R0003). Vale también si un lado copia otro número o no hace nada (`if c { v = -v; }`); con más cuentas, salta.

**El prototipo de Python**, de 0.1 (`especificacion-pacto-0.1.md`), ya no está en el repositorio (desde F4). Lo que respondía a cada programa sigue en `compilador/oro/casos/`, y el compilador da lo mismo.

**Compilar deprisa.** `pacto build --deprisa` reparte un programa grande en trozos y los compila a la vez, uno por núcleo. El programa hace lo mismo, pero va algo más lento. Es para mientras se trabaja; lo que se publica, sin ella. `PACTO_TROZOS` dice en cuántos trozos. Con un programa corto no cambia nada. `pacto run` lo hace siempre que tiene que compilar, que es cuando el programa usa código de fuera.

**La pila** de un programa compilado es de 256 MB, también la de cada hilo de un `par for`, y solo ocupa memoria lo que se usa. Ahí viven los `Array` y lo que guarda cada llamada. Un registro o una enumeración que ocupa más de 256 MB no cabe nunca: es E0702. Para el tope de 10.000 llamadas anidadas solo cuentan las funciones que acaban llamándose a sí mismas, solas o por medio de otras, también desde un `requires` o un `ensures`, y las que se llaman en la condición de un tipo: una recursión sin fin pasa siempre por ellas, y las demás no pagan la cuenta. Si la pila se llena antes, el programa para con R0009, sin línea: ni se cae ni escribe donde no es suyo. `pacto run` cuenta de otra manera: un programa con muchos `Array` grandes en llamadas anidadas puede acabar bien interpretado y parar compilado, y uno con decenas de expresiones entre una llamada y la siguiente, al revés. En WebAssembly son 8 MB y 2000 llamadas, porque la pila de quien lo ejecuta no se puede agrandar; si se llena, quien para el programa es el motor que lo ejecuta, con su propio error.

**En WebAssembly**, las llaves de disco se comprueban en la propia biblioteca de ejecución, nombre a nombre y sin seguir a ciegas los enlaces, porque no todos los entornos WASI impiden salir de la carpeta abierta (el de node no lo impide). El patio de juegos corre el intérprete en el navegador; allí la pila la pone el navegador, así que una recursión para con R0009 antes que en nativo, tanto antes cuanto más anidadas estén sus expresiones.

Límites conocidos:

- **Genéricos con tres condiciones, `Copy`, `Ord` y `Num`.** No se puede poner una condición o un tamaño (`N: Size`) en un `type`. Tampoco hay rasgos ni paquetes: los módulos de un programa están en su carpeta.
- **El patio de juegos** solo tiene un archivo.
- **El nivel 3** se acepta pero funciona como el 2.
- **Un fallo en ejecución** termina el programa sin liberar lo que tenía reservado.

## Preguntas abiertas

- ¿Los efectos deben admitir comodines, como `fs.*`, o siempre uno por uno? Uno por uno es más revisable; el comodín, más cómodo.
- ¿Las palabras `result` y `value` deben estar reservadas en todo el lenguaje o solo dentro de contratos?
- ¿Un préstamo `mut` que se devuelve con región (`-> mut['a] T`)? Hoy solo se devuelven préstamos `ref`.
- ¿`alloc` con presupuesto (`alloc(4096)`), para que PactoCode diga cuánta memoria puede llegar a reservar una función?
