# Bibliotecas de fuera: diseño (F7)

Fecha: 2026-12-22. Sigue a F6 (`2026-12-22-modulos-e-hilos-design.md`). Estado: propuesto, sin construir.

Un programa de Pacto podrá usar bibliotecas escritas en C o en Rust. Cada subfase va en su rama y su PR:

- **F7.1. C.** Declarar, comprobar y llamar funciones de C. Prueba: SQLite.
- **F7.2. Confianza.** `pacto.toml`, niveles, firma y jaula.
- **F7.3. Rust.** Un puente generado. Prueba: una biblioteca pequeña de Rust puro.
- **F7.4. GTK.** Eventos en lugar de funciones de vuelta.
- **F7.5. WASM aislado.** Con su propio diseño; aquí solo se le reserva el sitio.

## Principios

- **Lo de fuera se ve.** Quien lee una firma sabe si debajo hay código que Pacto no ha comprobado.
- **Dos capas.** Abajo, las declaraciones de C, privadas. Arriba, funciones normales de Pacto, con llaves, efectos y contratos. El resto del programa solo ve la de arriba.
- **Enlazar es dar datos, no ejecutar un programa.** No hay nada como `build.rs` en Pacto.
- **Lo que se puede comprobar, se comprueba.** Una declaración que no coincide con la cabecera de C no compila.
- **Lo que no, se dice.** El código de fuera puede corromper la memoria o abrir ficheros sin permiso. Ninguna regla del lenguaje lo impide; solo aislarlo.

## Los cuatro niveles

| Nivel | Qué es | Qué garantiza | Firma humana |
| --- | --- | --- | --- |
| `pacto` | Pacto puro | Lo que comprueba el compilador | No |
| `wasm` | Aislado (F7.5) | Solo toca lo que se le da | Solo si amplía llaves |
| `rust` | Rust, sin C en sus dependencias | Memoria segura salvo en sus `unsafe`; efectos, no | Sí |
| `c` | C, o Rust con C debajo | Nada | Sí |

La IA usa el nivel más seguro que sirva y escribe el motivo si baja. El nivel no mide la calidad: un SQLite muy probado puede ser mejor elección que un paquete de Rust poco usado, y el motivo es el sitio donde decirlo.

## F7.1. C

### Qué escribe el programador

```
// datos/sqlite.pacto
module datos.sqlite

extern "C" lib "sqlite3" {
    type Conexion drop sqlite3_close_v2;
    type Consulta drop sqlite3_finalize;

    fn sqlite3_open_v2(ruta: CPtr[U8], db: mut Option[Conexion], modo: I32, vfs: CPtr[U8]) -> I32
        effects { alloc, fs.read, fs.write };
    fn sqlite3_step(q: mut Consulta) -> I32 effects { alloc, fs.read, fs.write };
    fn sqlite3_column_int64(q: mut Consulta, col: I32) -> I64;
}

pub type Db { con: Conexion }

/// Avanza a la fila siguiente. false: no quedan.
fn avanza(q: mut Consulta) -> Result[Bool, SqlError]
    effects { alloc, extern, fs.read, fs.write }
{
    let r = unsafe "q viene de prepare y sigue abierta" { sqlite3_step(mut q) };
    if r == 100 { Ok(true) } else { if r == 101 { Ok(false) } else { Err(SqlError.Codigo(r)) } }
}
```

El programa que la usa no ve nada de esto:

```
use datos.sqlite

let mut db = sqlite.abrir(ref leer, ref escribir, "gastos.db")?;
let total = sqlite.entero(mut db, "select sum(centimos) from gastos")?;
```

### Las reglas

1. **`extern "C" lib "nombre" { }`** declara funciones y recursos. Nunca son `pub`: otro módulo solo los alcanza por la capa de arriba.
2. **Llamar a una función externa pide `unsafe "motivo" { }`** (E1301). El motivo es obligatorio (E1307) y sale en `pacto resumen`. `unsafe` no apaga ninguna otra regla: ni tipos, ni préstamos, ni efectos.
3. **El efecto `extern`**, sin llave, como `alloc` y `par`. Lo declara toda función que llame a código de fuera, directa o indirectamente. Con las reglas que ya hay salen gratis dos cosas: no se puede llamar a C dentro de un `par for` (E1203) ni en un contrato (E0202).
4. **La función externa declara los demás efectos** (`fs.read`, `alloc`…). El compilador los propaga, pero no puede comprobar que sean ciertos: son parte de lo que se firma. Con `extern` en la firma, "sin `alloc` no reserva" pasa de garantizado a declarado.
5. `extern`, `lib` y `drop` solo son palabras clave en ese sitio. `unsafe` ya estaba reservada.

### Recursos

`type Conexion drop sqlite3_close_v2;` es un puntero del que Pacto solo sabe que hay que cerrarlo.

- Se mueve, no se copia, y al morir se llama a su `drop`. Cerrar dos veces o usarlo cerrado no compila (E0501).
- Nunca es nulo. Donde C puede dar nulo se escribe `Option[Conexion]`; si llega un nulo sin `Option`, el programa para con R0011.
- La función donde muere un recurso declara `extern`, porque ahí se llama a C.
- **El orden de cierre no lo sabe Pacto.** Una consulta no debe sobrevivir a su conexión. Aquí lo resuelve `sqlite3_close_v2`, que espera a las consultas abiertas; con `sqlite3_close` sería un fallo. La capa de arriba tiene que cuidarlo en cada biblioteca.

### Tipos que cruzan

| Pacto | C |
| --- | --- |
| `I8`…`I64`, `U8`…`U64`, `F32`, `F64` | El entero o decimal del mismo tamaño y signo |
| `Bool` | `_Bool` |
| Recurso, `Option[Recurso]` | Puntero; `None` es nulo |
| `mut x: T` de los anteriores | Puntero a `x` |
| `CPtr[T]` | Puntero crudo, puede ser nulo |

- **`CPtr[T]`** solo existe en módulos con `extern`, solo se crea o se lee dentro de `unsafe`, y no puede ir en una firma `pub`, en un campo ni en una lista (E1303).
- **Texto hacia C.** `ref t` pasa el puntero a sus bytes y `t.byte_len()` cuántos son, cuando C acepta la longitud. Igual con `ref`/`mut` de una lista o un `Array` de números. Si espera un cero final, `t.con_cero()` da una copia con él, o `None` si el texto ya lleva un cero dentro, que C leería cortado.
- **Texto desde C.** `Text.de_c(p)` y `Text.de_c_n(p, n)` copian y comprueban el UTF-8; dan `None` si es nulo o no vale.
- **Fuera de F7** (E1302): estructuras por valor, argumentos variables y funciones de vuelta.

### Trozos en C

Una biblioteca puede llevar un `.c` pequeño, que `clang` compila con el programa. Sirve para macros, estructuras por valor y argumentos variables. SQLite lo necesita: `SQLITE_TRANSIENT` es una macro. Cuenta como código de nivel `c` y entra en la firma.

### La declaración se comprueba contra la cabecera

`pacto build` pide a `clang` el árbol de la cabecera (`-Xclang -ast-dump=json`) y compara cada función: número de argumentos, tamaño, signo y si es puntero. Si no coincide, E1304, con la declaración correcta como arreglo.

`pacto enlazar sqlite3 --cabecera sqlite3.h sqlite3_open_v2 …` escribe el bloque `extern` de las funciones pedidas con la misma lectura. No adivina lo que la cabecera no dice: efectos, quién libera cada puntero ni cuáles pueden ser nulos. Los marca para que se rellenen.

Con esto no hace falta mantener a mano las declaraciones. La capa de arriba, sí.

### SQLite y las llaves

SQLite abre los ficheros por su cuenta, por nombre, y crea otros al lado. Probado con SQLite 3.55.0 en shiva:

| Prueba | Resultado |
| --- | --- |
| Abrir por `/proc/self/fd/N/…` un enlace simbólico que sale de la carpeta | **Se escapa**: crea el fichero fuera |
| Lo mismo con `SQLITE_OPEN_NOFOLLOW` | No abre nunca, ni lo legítimo |
| Ruta real de la carpeta más `SQLITE_OPEN_NOFOLLOW` | Abre lo legítimo y rechaza el enlace |
| `ATTACH 'otra.db'` y `VACUUM INTO 'copia.db'` | **Se escapan** de la carpeta con una consulta |
| Lo mismo con `SQLITE_LIMIT_ATTACHED` a 0 | Rechazados; `VACUUM` normal también deja de funcionar |

De ahí sale lo que hace la capa:

- Pide el fichero a la llave: `leer.ruta_c("gastos.db")`, método nuevo solo para `unsafe`, resuelve la carpeta como `read_text` y da la ruta real o `Denied`.
- Abre siempre con `SQLITE_OPEN_NOFOLLOW` y pone `SQLITE_LIMIT_ATTACHED` a 0. Sin `VACUUM` en esta fase.
- `abrir` pide las dos llaves, leer y escribir, y comprueba que las dos llevan a la misma carpeta. `abrir_lectura` pide solo `Key[FsRead]`.
- Queda un hueco: entre resolver la ruta y abrirla, otro proceso podría cambiarla. Lo cierra la jaula de F7.2.

Una `Db` abierta es un permiso que viaja sin su llave. Se acepta, porque cada uso declara `fs.read` o `fs.write` en la firma.

### `pacto run`, traza y destinos

- **`pacto run`**: el intérprete no sabe llamar a C. Un programa con `extern` se compila a un temporal y se ejecuta, así que da lo mismo que `pacto build` y necesita `clang`.
- **`pacto traza`, el estudio y el patio** no lo ejecutan: lo dicen y salen con código 2. Comprobar sí funciona, salvo la cabecera, que necesita `clang`.
- **Destinos**: el nativo. `aarch64`, si la biblioteca está en su sysroot. WASM, E1306.

### Errores nuevos

| Código | Cuándo |
| --- | --- |
| E1301 | Llamar a una función externa fuera de `unsafe` |
| E1302 | Tipo que no puede cruzar |
| E1303 | Un `CPtr` se escapa de la capa de abajo |
| E1304 | La declaración no coincide con la cabecera |
| E1305 | Biblioteca sin declarar en `pacto.toml`, que no se encuentra o de versión menor |
| E1306 | Biblioteca no disponible para ese destino |
| E1307 | `unsafe` sin motivo |
| W1301 | Biblioteca sin firma, o cambiada desde que se firmó |
| R0011 | Un nulo de C donde no podía haberlo |
| R0012 | Fallo dentro de una biblioteca de Rust (F7.3) |

## F7.2. Confianza

### `pacto.toml`

En la raíz del proyecto. Desde F7.1 hace falta la parte de encontrar la biblioteca:

```toml
[biblioteca.sqlite3]
nivel = "c"
pkg-config = "sqlite3"
version = "3.45"                  # la mínima
cabecera = "sqlite3.h"
trozos = ["datos/sqlite_puente.c"]
motivo = "Base de datos en un fichero. No hay ninguna en Pacto ni en Rust puro igual de probada."

[biblioteca.sqlite3.firma]        # la escribe `pacto firmar`
quien = "…"
fecha = 2026-12-22
hash = "sha256:…"
```

Un programa sin `extern` no necesita el fichero.

### La firma

`pacto firmar sqlite3` enseña en la terminal el nivel, el motivo, los efectos declarados y cada `unsafe` con su motivo, y pide confirmación. El hash cubre esos datos, el módulo de la capa, los trozos en C y, en Rust, `Cargo.lock`. Si algo cambia, la firma deja de valer.

- En local, compilar sin firma solo avisa (W1301), para que la IA pueda probar.
- `pacto build --exigir-firmas` lo convierte en error. Es lo que se pone en la integración continua, antes de fusionar.
- **Lo que no hace:** no es una firma criptográfica. Un agente con acceso al repositorio podría escribirla. Lo que protege es que el cambio se vea en el PR y lo apruebe una persona. En AliadaOS la pedirá `guardian`.
- La biblioteca del sistema puede actualizarse sin que cambie la firma. Solo se fija la versión mínima.

### Lo que hay que creerse

`pacto resumen` y `pacto modelo` (clave `confianza`) dan la lista de bibliotecas con nivel, motivo, efectos, `unsafe` y estado de la firma. Una función con `extern` dice a qué biblioteca llega. PactoCode lo enseña en el mapa; va en un PR de su repositorio.

### La jaula

En Linux, un programa con `extern` arranca dentro de Landlock: solo puede abrir lo que hay bajo `--root`, según las llaves de `main`, más la lectura de las bibliotecas del sistema. Así la llave también frena a C.

- Es del proceso entero: respeta `--root`, no un `restrict` hecho después.
- No protege la memoria. Un fallo en C sigue pudiendo corromper los datos del programa.
- Si el núcleo no tiene Landlock, avisa y sigue. `--exigir-jaula` lo convierte en error.

## F7.3. Rust

Pacto y Rust se llaman con el acuerdo de C (la ABI): el de Rust cambia entre versiones. No hay código en C por medio.

```
extern "rust" lib "resumen" {
    fn blake3_hex(datos: ref Text) -> Text effects { alloc };
}
```

- **Una declaración, dos lados.** `pacto enlazar` genera desde ella el puente en Rust: las funciones `extern "C"` y un trait que el programador rellena con tipos normales (`fn blake3_hex(datos: &str) -> String`). Si no coinciden, no compila Rust. Aquí sí cruzan `Text`, `List` de números, `Option` y `Result` de esos tipos; el generador los descompone.
- **Memoria.** Lo que vuelve se copia a memoria de Pacto y Rust libera lo suyo.
- **Un `panic`** se captura en el puente y para el programa con R0012.
- **`cargo`** hace falta solo si el programa usa una biblioteca `rust`. Se compila con `--locked --offline`; descargar es una orden aparte. Los `build.rs` y las macros de los paquetes ejecutan código al compilar: se hace en una jaula sin red y con escritura solo en `target/`.
- **El nivel se comprueba.** Si en el árbol de `cargo` hay un paquete con `links` o que use `cc`, no puede ser `rust`: es `c`. Es una buena señal, no una prueba.

Probado en shiva con `rustc` 1.100.1: una segunda biblioteca estática de Rust se enlaza junto a `libpacto_rt.a` sin choques, y `catch_unwind` captura el `panic` si el puente se compila con `panic=unwind`. **Sin probar:** que las dos vengan de versiones distintas de `rustc`, que es lo que pasará con un `pacto` instalado. Es lo primero de F7.3. Si choca, el puente se compila como biblioteca dinámica.

## F7.4. GTK

GTK avisa llamando a funciones del programa. Eso choca con Pacto: esa función necesitaría llaves, y las llaves no se guardan. La propuesta es darle la vuelta:

```
while true {
    match ventana.espera() {
        Evento.Pulsado(id) => { if id == guardar { guarda(ref escribir, ref datos)?; } },
        Evento.Cerrada => { return Ok(()); },
    }
}
```

- Un trozo en C recibe los avisos de GTK y los apunta en una cola. `espera()` da el siguiente. Las llaves siguen a la vista, en `main`.
- El lenguaje no necesita funciones de vuelta ni objetos compartidos.
- **No cubre todo.** Dibujar a mano y las listas muy largas necesitan que GTK reciba respuesta en el momento. Quedan fuera hasta que haya funciones de vuelta.
- Las declaraciones se generan de la descripción en XML que publica GTK (GObject Introspection).
- Primera prueba: una ventana con una lista, un campo de texto y un botón que guarda en SQLite.
- La jaula de F7.2 tendrá que dejar pasar lo que usa GTK: tipos de letra, iconos, Wayland y D-Bus. Hay que medir cuánto.

## Cómo se hace en el compilador (F7.1)

1. **`sintaxis`**: `Item::Externo` con sus funciones y recursos, y `ExprK::Unsafe` con el motivo.
2. **`comprobar`**: `externo.rs`, con E1301–E1303 y E1307; el efecto `extern`; los recursos, como tipos que se mueven.
3. **`mir`**: llamada externa y `drop` de recursos, por el mismo camino que ya libera textos y listas. `demostrar.rs` no supone nada de lo que devuelve C.
4. **`llvm`**: un `declare` por función, con `signext`/`zeroext` en los enteros pequeños, como pide la ABI.
5. **`rt`**: `con_cero`, `de_c`, `de_c_n` y `ruta_c`.
6. **`pacto`**: `biblioteca.rs` (`pacto.toml`, `pkg-config`, cabecera) y `enlazar.rs` (el generador).

## Pruebas

- `oro/externo/`: programas con un `.c` propio y pequeño, para no depender de lo instalado, con su `.esperado`. Uno por tipo que cruza.
- `oro/externo-mal/`: un caso por error, incluida una declaración que no coincide con su cabecera.
- SQLite: crear, insertar, consultar, un error de SQL y los tres intentos de escapar de la carpeta de la tabla de arriba. Se salta, y lo dice, si falta SQLite.
- Con `-fsanitize=address`: ni fugas ni dobles cierres.
- Los 63 casos del oro dan lo mismo, byte a byte.
- F7.2: cambiar una letra de la capa invalida la firma; un trozo en C que abre un fichero de fuera no puede.
- `bancos/`: insertar y leer un millón de filas, contra el mismo programa en C.

F7.1 está hecha cuando `ejemplos/gastos_sqlite.pacto` guarda y suma gastos, y todo lo anterior pasa.

## Qué queda fuera

- Funciones de vuelta y estructuras por valor.
- C++ directo: entra por una capa en C.
- Que otros programas llamen a Pacto como biblioteca.
- Un repositorio de paquetes. Las capas viven en cada proyecto.
- Windows y macOS.

## Decisiones que puede cambiar Francisco

| Decisión | Propuesta | Alternativa |
| --- | --- | --- |
| Marcar el código de fuera en la firma | Efecto `extern`, que se propaga hasta `main` | Solo en `resumen` y en PactoCode; firmas más limpias, pero no se ve al leer |
| Compilar sin firma | Aviso en local, error con `--exigir-firmas` | Error siempre: más estricto, pero para a la IA en cada prueba |
| `pacto run` con bibliotecas | Compila y ejecuta | Llamar a C desde el intérprete (con `libffi`): habría traza, con más código delicado |
| GTK | Cola de eventos | Funciones de vuelta en el lenguaje: cubre todo GTK, pero hay que decidir qué pasa con las llaves |
| Orden | C, confianza, Rust, GTK, WASM | WASM antes que GTK, si urge más aislar que tener ventanas |
