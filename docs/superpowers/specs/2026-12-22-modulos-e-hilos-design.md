# Módulos y hilos: diseño (F5 y F6)

Fecha: 2026-12-22. Sigue a F4 (`2026-12-18-compilador-rust-design.md`). Dos fases, cada una en su rama y su PR:

- **F5. Módulos.** Un programa en varios ficheros, con `use`.
- **F6. Hilos.** `par for`: repartir un bucle entre los núcleos del procesador sin poder romper nada.

La GPU queda fuera. F6 deja preparadas las reglas que le harían falta (cuerpos puros, datos sin solapar).

## Principios

- La persona sigue leyendo el qué. Un `use` y un `par` se ven en la firma y en `pacto resumen`.
- Las reglas nuevas se comprueban al compilar, con un código de error propio y un arreglo para el agente.
- `pacto run` y `pacto build` dan lo mismo. Los 63 casos del oro no cambian.

## F5. Módulos

### Qué escribe el programador

```
// ejemplos/util/texto.pacto
module ejemplos.util.texto

pub fn dos_cifras(n: U64) -> Text effects { alloc } { ... }
fn ayuda() -> U64 { ... }          // no es pub: solo se usa aquí
```

```
// ejemplos/informe.pacto
module ejemplos.informe

use ejemplos.util.texto
use ejemplos.util.numeros.{media, Resumen}

fn main(out: Key[Console]) effects { console.print, alloc } {
    out.print(texto.dos_cifras(7));
    let r: Resumen = media(...);
}
```

- **Un fichero, un módulo.** Su nombre es su ruta desde la raíz del proyecto: `ejemplos.util.texto` vive en `ejemplos/util/texto.pacto`. Si no coincide, error.
- **La raíz** es la carpeta del fichero de entrada menos tantas carpetas como puntos tenga su nombre. Con `module ejemplos.informe` en `ejemplos/informe.pacto`, la raíz es la carpeta de arriba. Sin carpetas que quitar, la raíz es la del fichero.
- **`use a.b.c`** deja usar lo público de `c` como `c.nombre`. **`use a.b.c.{x, Y}`** trae esos nombres sin prefijo. Sin `as` en esta fase.
- **Solo lo `pub` se ve desde fuera.** Funciones, `type` y `enum`. Los campos de un registro público se ven todos; no hay campos privados en esta fase.
- **Sin ciclos.** `a` usa `b` y `b` usa `a` es error, con el ciclo entero en el mensaje.
- **`main`, solo en el fichero de entrada.** Un `main` en un módulo usado es error. Las llaves siguen naciendo solo en `main` y pasan a otros módulos como parámetros, igual que entre funciones.
- **Un nombre de módulo no se tapa.** Un `let texto = ...` cuando hay `use ...texto` es error, para que `texto.f` no sea ambiguo.
- `use` deja de estar reservada.

### Errores nuevos

| Código | Cuándo |
| --- | --- |
| E1101 | El módulo no se encuentra (con la ruta que se buscó) |
| E1102 | El nombre del módulo no coincide con su ruta |
| E1103 | Se usa algo que no es `pub` (arreglo: ponerle `pub`, `pide_revision`) |
| E1104 | Ciclo entre módulos |
| E1105 | `main` fuera del fichero de entrada |
| E1106 | Un nombre local tapa un módulo o choca con un nombre traído con `{}` |

Los diagnósticos llevan el fichero cuando no es el de entrada: `ejemplos/util/texto.pacto:4:5`. En un programa de un solo fichero la salida no cambia, byte a byte.

### Cómo se hace en el compilador

1. **`sintaxis`**: `use` en el léxico y el analizador (`Item::Use`). `Pos` gana el número de fichero (0, el de entrada); lo que imprime un programa de un fichero no cambia.
2. **Carga** (nuevo, en `pacto/src/cargar.rs`): parte del fichero de entrada, sigue los `use`, lee y analiza cada módulo una vez, detecta ciclos y comprueba nombres y rutas.
3. **Juntar**: un solo `Programa` con los nombres completos (`ejemplos.util.texto.dos_cifras`) y, en cada módulo, una tabla de qué nombre corto lleva a qué nombre completo. El comprobador, la MIR, el intérprete y LLVM trabajan sobre el programa junto, como hoy. El comprobador añade la regla de `pub`.
4. **Símbolos**: en LLVM, el nombre completo entre comillas (`@"ejemplos.util.texto.dos_cifras"`).
5. **`pacto resumen`**: un bloque por módulo, con sus funciones públicas, y al principio la lista de módulos con su hash.
6. **Hash de contenido**: el de cada módulo es el SHA-256 de su texto en formato canónico (`formato.rs`), así no cambia al reformatear. Se enseña en `resumen` y en el JSON de `modelo`. El almacén de hashes y las dependencias fijas entre paquetes vienen después, con los paquetes.

PactoCode: el mapa de un `.pacto` incluye sus módulos como piezas y los `use` como conexiones. El patio sigue con un solo fichero en esta fase.

### Pruebas

- `compilador/oro/modulos/`: programas de varios ficheros con su `.esperado`, en `pacto run`, `pacto build` y WASM.
- Un caso por error nuevo, en `oro/extra/`.
- Los 63 casos del oro dan lo mismo, byte a byte.

## F6. Hilos: `par for`

### Qué escribe el programador

```
fn brillo(mut fotos: List[Imagen], k: F64) effects { par } {
    par for f in mut fotos {
        f = aclarar(ref f, k);
    }
}

fn mandel(mut filas: List[Fila]) effects { par } {
    par for i in 0..filas.len() { ... }
}
```

- **`par for`** reparte las vueltas entre los núcleos. Admite un rango (`par for i in 0..n`), una lista para leer (`par for x in lista`) y una lista para cambiar sus elementos (`par for x in mut lista`).
- **`for x in mut lista`** llega también al `for` normal: cada vuelta presta un elemento con `mut`.

### Las reglas que hacen que no se pueda romper nada

Dentro de un `par for`:

1. **Lo de fuera solo se lee.** Ninguna variable de fuera se asigna, se mueve ni se presta con `mut` (E1201). La única que cambia es el elemento de la vuelta, en `for x in mut lista`, y cada vuelta tiene el suyo.
2. **Con un rango, se escribe por índice solo en `lista[i]`**, con la `i` del propio bucle y una lista declarada en la cabecera: `par for i in 0..n with mut salida { salida[i] = ... }`. Otro índice es E1202. Así dos vueltas nunca escriben en el mismo sitio.
3. **Sin efectos de fuera.** Ni consola, ni disco, ni red (E1203). Solo `alloc` y funciones puras. El orden de las vueltas no cambia nada que se vea.
4. **Sin salir del bucle**: ni `return` ni `?` dentro (E1204).

Con estas reglas, **el resultado es el mismo que con un `for` normal**, siempre. Eso deja tres cosas:

- `pacto run` (el intérprete) ejecuta el `par for` en orden, de una vuelta en una, y da lo mismo que el ejecutable.
- WASM lo ejecuta también en orden: los hilos de WASI no están en todos los entornos. Da lo mismo, solo que más lento.
- No hace falta ningún candado ni tipo atómico en el lenguaje.

### El efecto `par`

Una función con `par for` declara el efecto `par`, sin llave, como `alloc`. Así la persona ve en la firma qué funciones usan varios núcleos, y en AliadaOS podrá llevar presupuesto (cuántos núcleos). Llamar a una función con `par` obliga a declararlo también (E0201, como el resto de efectos).

### Si falla una vuelta

Una trampa (por ejemplo, un índice fuera de rango) termina el programa con su mensaje, como hoy. Si fallan varias vueltas a la vez, se informa de la de menor índice. Así el mensaje no depende de qué hilo llegó antes y coincide con el del intérprete.

### Cómo se hace en el compilador

1. **`sintaxis`**: `par` como palabra clave; `Stmt::For` gana `par: bool`, `mut` en la lista y `with mut` en la cabecera.
2. **`comprobar`**: las reglas E1201–E1204 y el efecto `par`.
3. **`mir`**: el cuerpo de un `par for` se saca a una función aparte que recibe un trozo de vueltas `[desde, hasta)` y un puntero a las variables de fuera, que solo lee. Las comprobaciones que quita `demostrar.rs` siguen valiendo dentro.
4. **`rt`**: `pacto_par(n, cuerpo, entorno)` reparte las vueltas en trozos entre un grupo de hilos que se crea una vez (tantos como núcleos, o `PACTO_HILOS`). Con pocas vueltas o un núcleo, lo hace en el mismo hilo. La memoria del runtime pasa a contar con atómicos. En WASM, `pacto_par` hace las vueltas en orden.
5. **`llvm`**: la función del cuerpo lleva `noalias` en el entorno, que es de solo lectura, y en el trozo de la lista.

### Pruebas y medida

- `compilador/oro/par/`: programas con `par for` cuya salida debe ser igual a la del mismo programa con `for`. Una prueba los ejecuta con `PACTO_HILOS=1` y con varios hilos y compara.
- Un caso por error nuevo.
- Con `-fsanitize=thread` (`PACTO_CLANG`), los programas de `oro/par/` no dan avisos.
- `bancos/mandel` gana una versión con `par for`, medida contra C con OpenMP.

## Qué queda fuera

- GPU. Cuando haga falta, `par for` con las mismas reglas es lo que se mandaría a la GPU.
- Tareas que hablan entre sí por canales (los actores de AliadaOS). Van con el diseño de los canales del sistema.
- Reducciones (`par sum`). Primero se mide si hacen falta.
- Varios ficheros en el patio.

## Decisiones que puede cambiar Francisco

| Decisión | Propuesta | Alternativa |
| --- | --- | --- |
| Cómo se nombra lo de otro módulo | `texto.f` y, si se pide, `{f}` sin prefijo | Siempre el nombre completo, o solo `{f}` |
| El efecto de los hilos | `par`, sin llave | Sin efecto (invisible en la firma), o con llave `Key[Cpu]` |
| Efectos dentro de `par for` | Ninguno de fuera | Permitir `console.print` con orden no garantizado |
| Orden de las fases | F5 módulos, luego F6 hilos | Hilos primero (no dependen de los módulos) |
