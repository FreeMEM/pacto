# Resultados de bancos/

- Máquina: Intel(R) Core(TM) i5-8500 CPU @ 3.00GHz, 6 hilos, Linux 7.0.0-44-generic
- Fecha: 2026-12-19 15:45
- Compiladores: Ubuntu clang version 21.1.8 (6ubuntu1); rustc 1.100.1 (20ddd0171 2026-11-25)
- Mediana de 5 ejecuciones, en segundos, de cada programa entero (lectura de datos incluida).
- Pacto con todas sus comprobaciones (desbordamiento, índices, contratos); C con `clang -O2`; Rust con `rustc -O`.

| Prueba | Pacto | C | C afinado | Rust | Pacto/C | Pacto/C afinado |
|---|---|---|---|---|---|---|
| csv | 0.166 | 0.141 | 0.028 | 0.064 | **1.18×** | 5.93× |
| ordenar | 0.059 | 0.049 | 0.030 | 0.056 | **1.20×** | 1.97× |
| palabras | 0.251 | 0.221 | 0.403 | 0.245 | **1.14×** | 0.62× |

## Cómo leerlo

- **Pacto/C** compara con el mismo algoritmo en C. La meta de F2 es no pasar de 1,25×.
- **Pacto/C afinado** compara con C escrito a mano para correr: en `csv`, C afinado no reserva memoria por línea
  (recorre el texto una vez). Pacto 0.1 copia cada línea y cada trozo de `split` en un texto propio. Para
  acercarse a C afinado hacen falta vistas de texto sin copia (`lines` y `split` que prestan del texto
  original) y que el compilador fusione `lines` con el bucle: es trabajo de F3.
- En `palabras`, C afinado sale más lento que C: prueba las 50 palabras en cada línea con `memmem`, que en glibc
  es más lento que `strstr` para agujas tan cortas.
- **Comprobaciones (F3.1).** `pacto build` quita las que demuestra; `pacto modelo bancos/ordenar/ordenar.pacto
  --comprobaciones` dice cuáles quedan. En `mezcla`, con `requires a.len() == de.len()`, el bucle interior solo
  comprueba `regs[de[i]]` y `regs[de[j]]` (dependen de los datos) y `de[j]` en la rama `else` (haría falta
  razonar sobre todo el bucle). En `csv` y `palabras` no se quita nada que importe. Quitar las comprobaciones
  no cambió los tiempos de forma medible (ordenar, mismo runtime: 56–58 ms con y sin ellas): eran saltos que
  el procesador predice bien, y lo que cuesta es la memoria.
