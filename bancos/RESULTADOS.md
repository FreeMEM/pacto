# Resultados de bancos/

- Máquina: Intel(R) Core(TM) i5-8500 CPU @ 3.00GHz, 6 hilos, Linux 7.0.0-44-generic
- Fecha: 2026-12-19 04:58
- Compiladores: Ubuntu clang version 21.1.8 (6ubuntu1); rustc 1.100.1 (20ddd0171 2026-11-25)
- Mediana de 5 ejecuciones, en segundos, de cada programa entero (lectura de datos incluida).
- Pacto con todas sus comprobaciones (desbordamiento, índices, contratos); C con `clang -O2`; Rust con `rustc -O`.

| Prueba | Pacto | C | C afinado | Rust | Pacto/C | Pacto/C afinado |
|---|---|---|---|---|---|---|
| csv | 0.167 | 0.138 | 0.027 | 0.063 | **1.21×** | 6.19× |
| ordenar | 0.055 | 0.048 | 0.029 | 0.056 | **1.15×** | 1.90× |
| palabras | 0.246 | 0.219 | 0.403 | 0.242 | **1.12×** | 0.61× |

## Cómo leerlo

- **Pacto/C** compara con el mismo algoritmo en C. La meta de F2 es no pasar de 1,25×.
- **Pacto/C afinado** compara con C escrito a mano para correr: en `csv`, C afinado no reserva memoria por línea
  (recorre el texto una vez). Pacto 0.1 copia cada línea y cada trozo de `split` en un texto propio. Para
  acercarse a C afinado hacen falta vistas de texto sin copia (`lines` y `split` que prestan del texto
  original) y que el compilador fusione `lines` con el bucle: es trabajo de F3.
- En `palabras`, C afinado sale más lento que C: prueba las 50 palabras en cada línea con `memmem`, que en glibc
  es más lento que `strstr` para agujas tan cortas.
