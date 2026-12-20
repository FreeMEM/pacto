# Resultados de bancos/

- Máquina: Intel(R) Core(TM) i5-8500 CPU @ 3.00GHz, 6 hilos, Linux 7.0.0-44-generic
- Fecha: 2026-12-20 18:40
- Compiladores: Ubuntu clang version 21.1.8 (6ubuntu1); rustc 1.100.1 (20ddd0171 2026-11-25)
- Mediana de 5 ejecuciones, en segundos, de cada programa entero (lectura de datos incluida).
- Pacto con todas sus comprobaciones (desbordamiento, índices, contratos); C con `clang -O2`; Rust con `rustc -O`.

| Prueba | Pacto | C | C afinado | Rust | Pacto/C | Pacto/C afinado |
|---|---|---|---|---|---|---|
| csv | 0.097 | 0.140 | 0.028 | 0.064 | **0.69×** | 3.46× |
| ordenar | 0.052 | 0.048 | 0.030 | 0.055 | **1.08×** | 1.73× |
| palabras | 0.234 | 0.226 | 0.405 | 0.243 | **1.04×** | 0.58× |
| mandel | 0.499 | 0.503 | 0.280 | 0.514 | **0.99×** | 1.78× |

## Cómo leerlo

- **Pacto/C** compara con el mismo algoritmo en C. La meta de F2 es no pasar de 1,25×.
- **Pacto/C afinado** compara con C escrito a mano para correr: en `csv`, C afinado no reserva memoria por línea
  (recorre el texto una vez). Desde F3.3, `lines`, `split` y `trim` no copian: dan vistas del texto original.
  Pero cada uno aún reserva su lista de vistas; para acercarse a C afinado falta que el compilador fusione
  `lines` con el bucle.
- En `palabras`, C afinado sale más lento que C: prueba las 50 palabras en cada línea con `memmem`, que en glibc
  es más lento que `strstr` para agujas tan cortas.
- **Comprobaciones (F3.1).** `pacto build` quita las que demuestra; `pacto modelo bancos/ordenar/ordenar.pacto
  --comprobaciones` dice cuáles quedan. En `mezcla`, con `requires a.len() == de.len()`, el bucle interior solo
  comprueba `regs[de[i]]` y `regs[de[j]]` (dependen de los datos) y `de[j]` en la rama `else` (haría falta
  razonar sobre todo el bucle). En `csv` y `palabras` no se quita nada que importe. Quitar las comprobaciones
  no cambió los tiempos de forma medible (ordenar, mismo runtime: 56–58 ms con y sin ellas): eran saltos que
  el procesador predice bien, y lo que cuesta es la memoria.
- **mandel (F3.2).** Cálculo con decimales: Pacto queda a la par de C (mismo algoritmo, IEEE 754 estricto, sin
  `fast-math`). C afinado lleva dos puntos a la vez para que el procesador solape sus cuentas; el compilador
  todavía no lo hace solo.
- **Sin copias (F3.3).** Con vistas, `csv` pasa de 1,19× a 0,71× de C: el C de referencia copia cada línea y
  cada trozo, y Pacto ya no. `palabras` baja de 1,14× a 1,06×: copiaba solo las líneas, y su tiempo se va en
  buscar las palabras.
- **Lo que Pacto sabe, a LLVM (F3.4).** La cabecera (puntero y largo) de una lista prestada con `ref` se lee una
  vez al entrar en la función, y un `for` lee el largo una vez: `ordenar` pasa de 1,22× a 1,06–1,08× de C. Hacer lo
  mismo con la lista `mut` de `mezcla` ahorra una lectura en el bucle interior, pero deja a LLVM sin registros
  en el de fuera y sale un 3–6 % más lento, así que no se hace.
- **Lo que queda (F3.4).** En `ordenar`, el bucle interior de `mezcla` comprueba `regs[de[i]]` y `regs[de[j]]`
  (el índice sale de los datos, no se puede demostrar) y lee en cada vuelta dónde están los datos de `a`. En
  `csv` quedan `parts[1]` (tras `parts.len() == 2`, que el compilador aún no aprovecha), el rango de
  `parse_int` y los desbordamientos de las sumas; lo que cuesta allí es reservar en cada línea la lista de
  trozos de `split`. En `palabras` y `mandel` solo queda el desbordamiento de los contadores.
- **Memoria (F3.4).** `PACTO_RT_CONTAR=1` escribe al salir cuántas reservas quedan vivas y cuántas se hicieron.
  Una función sin `alloc` en su firma no reserva nada.
