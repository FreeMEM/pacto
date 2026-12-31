# PowerPC: AmigaOS 4 y MorphOS

Estudio y primera versión (28/12/2026). `pacto build` da programas para AmigaOS 4 y MorphOS sin pasar por C ni por WebAssembly.

    pacto build programa.pacto --target amigaos4     (también morphos, y powerpc, que es Linux y sirve para probar con qemu-ppc)

Hacen falta `clang` y el gcc cruzado del sistema (`ppc-amigaos-gcc` o `ppc-morphos-gcc`). `PACTO_GCC_PPC` dice cuál, y puede llevar
palabras delante: `podman run --rm -v $PWD:$PWD -w $PWD IMAGEN /ruta/ppc-amigaos-gcc`.

## Cómo va

- **El generador** (`compilador/llvm`) apenas cambia: ya sabía de punteros de 32 bits por WebAssembly, y no supone el orden de los
  bytes en ningún sitio. Se añaden la disposición de los datos y la división de 128 bits, que LLVM pide y gcc no trae en 32 bits.
- **clang** da el objeto como si fuera para Linux: los dos sistemas llaman a las funciones igual. Con `-fno-pic`: MorphOS carga cada
  sección por su lado, y sin eso los textos se leen de donde no es.
- **Sin variables por hilo.** Van por r2, que en los dos sistemas es del sistema: MorphOS no carga el programa, y AmigaOS 4 sí, que
  es peor. `par for` va en orden, como en WASM. En el PowerPC de Linux funcionan, así que `qemu-ppc` no avisa.
- **La biblioteca de apoyo** es lo que cuesta: Rust no conoce estos sistemas. `compilador/rt/ppc/apoyo.c` la reescribe en C, unas 800
  líneas, y la compila el gcc de cada sistema con su libc. Va dentro de `pacto`. Al cambiar `rt/src` hay que cambiarla.
- **La pila** se pide: 16 MB, para las 2000 llamadas de R0009 (en los demás destinos son 10000, porque allí la pila crece). La del sistema es mucho menor, y al pasarse no hay aviso: AmigaOS 4
  se caía y MorphOS se quedaba atascado. `fn baja` con un `Array` de 2 KB llega a 1900 llamadas en los dos y a las 2000 para.
- **El enlazado** lo hace ese mismo gcc. El de MorphOS necesita `--allow-mixed-sdkid`, porque el objeto de LLVM no lleva la marca de su SDK.

Se pensó también en compilar `rt` con Rust y un destino a medida (`no_std`, `build-std`): obliga a un Rust de los de prueba y a rehacer
la entrada y salida igualmente. El C es más corto y lo entiende el compilador que ya hay en cada sistema.

- **Las letras.** Los dos sistemas escriben con un byte por letra (ISO 8859-1) los nombres de fichero y la consola, y Pacto, en UTF-8:
  `apoyo.c` los pasa de uno a otro. A un fichero el texto va tal cual. Una letra que allí no existe sale como "?" en la consola, y un
  nombre que la lleve da `NotFound`.
- **Los decimales** los lee y los escribe `apoyo.c` con la cuenta exacta. El `strtod` y el `printf` de MorphOS fallan en las últimas
  cifras: `0.30000000000000004` salía `0.3000000000000001`, y `5e-324`, cero. Comparado con los de glibc en dos millones de números.
- **Las bibliotecas de C** no tienen `pkg-config` allí: `[biblioteca.sqlite3.amigaos4]` en `pacto.toml` dice sus `libs` y sus `cflags`.
  Las declaraciones se comprueban con las cabeceras de aquí. Un trozo de C del proyecto que no enlaza nada no necesita la tabla.

- **El compilador escrito en Pacto** los conoce también (`propio/arranque.pacto`, `propio/genera.pacto` y `propio/orden.pacto`), y da lo
  mismo que el de Rust. Con `PACTO_PROPIO=1` el apoyo en C se lo deja `pacto` en un fichero temporal.
- **La prueba** es `powerpc_da_lo_mismo`: con `PACTO_GCC_PPC` y un gcc de PowerPC para Linux, compila todos los programas de los oros y
  comprueba en `qemu-ppc` que dan lo mismo que en x86-64. Hay que pasarla al añadir algo a `rt/src`: si a `apoyo.c` le falta, no enlaza.

## Qué falta

- En `apoyo.c`: lanzar programas y la red. Un programa que los use no enlaza, y se dice.
- A medias: las mayúsculas y las minúsculas son solo las de ASCII y las latinas, y `par for` va en orden.
- La llave de disco mira la ruta (ni `..`, ni `/` al principio, ni dispositivos), pero un enlace del disco puede llevar fuera.
