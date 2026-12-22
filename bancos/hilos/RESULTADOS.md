# Resultados de bancos/hilos

- Máquina: AMD Ryzen 9 9955HX 16-Core Processor, 32 hilos, Linux 7.4.0-1-cachyos
- Fecha: 2026-12-22 11:49. Compiladores: clang version 23.1.7; gcc (GCC) 16.2.1 20261122
- Mediana de 5 ejecuciones del programa entero, en milisegundos. C lleva OpenMP con reparto dinámico.

| Hilos | mandel, Pacto | mandel, C | textos, Pacto |
|---|---|---|---|
| 1 | 1226.1 | 1178.8 | 128.5 |
| 2 | 614.3 | 592.3 | 73.1 |
| 4 | 312.5 | 300.0 | 52.2 |
| 8 | 163.4 | 153.6 | 31.2 |
| 16 | 88.0 | 81.3 | 22.9 |
| 32 | 60.8 | 59.9 | 21.1 |
