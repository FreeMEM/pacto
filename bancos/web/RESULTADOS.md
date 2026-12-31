# Resultados de bancos/web

- Máquina: AMD Ryzen 9 9955HX 16-Core Processor, 32 hilos, Linux 7.4.0-1-cachyos. Carga al empezar: 44.21
- Fecha: 2026-12-31 03:05. Compilador de C: clang version 23.1.7
- Peticiones por segundo, y lo que tardan la mitad y el 99 %, en microsegundos. La mediana de 3 vueltas de un segundo, alternadas. Quien pide está en la misma máquina, con 8 hilos.
- El servidor en C tiene un hilo; Pacto, uno o los que haya.

| Qué | Conexiones | C | tarda | Pacto, un hilo | tarda | Pacto | tarda |
|---|---|---|---|---|---|---|---|
| /estilo.css | 1 | 69958 | 9 / 33 | 46258 | 13 / 120 | 48798 | 12 / 73 |
| /estilo.css | 64 | 183908 | 283 / 1404 | 104789 | 496 / 1800 | 76784 | 645 / 2937 |
| /estilo.css | 512 | 142655 | 3286 / 9789 | 184101 | 2394 / 7571 | 145171 | 3167 / 8044 |
| /notas | 1 | 32574 | 18 / 409 | 10119 | 60 / 934 | 10562 | 63 / 844 |
| /notas | 64 | 86003 | 580 / 2183 | 15962 | 3307 / 9072 | 40687 | 1139 / 6079 |
| /notas | 512 | 69220 | 6191 / 15523 | 30819 | 16133 / 37818 | 85542 | 5149 / 20329 |
