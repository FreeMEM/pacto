# Resultados de bancos/web

- Máquina: AMD Ryzen 9 9955HX 16-Core Processor, 32 hilos, Linux 7.4.0-1-cachyos. Carga al empezar: 15.58
- Fecha: 2026-12-31 04:42. Compilador de C: clang version 23.1.7
- Peticiones por segundo, y lo que tardan la mitad y el 99 %, en microsegundos. La mediana de 3 vueltas de un segundo, alternadas. Quien pide está en la misma máquina, con 8 hilos.
- El servidor en C tiene un hilo; Pacto, uno o los que haya.

| Qué | Conexiones | C | tarda | Pacto, un hilo | tarda | Pacto | tarda |
|---|---|---|---|---|---|---|---|
| /estilo.css | 1 | 107120 | 7 / 20 | 77281 | 9 / 30 | 76791 | 9 / 32 |
| /estilo.css | 64 | 183577 | 353 / 518 | 181441 | 334 / 700 | 134796 | 453 / 943 |
| /estilo.css | 512 | 169639 | 3126 / 4490 | 315930 | 727 / 4528 | 149026 | 3291 / 5233 |
| /notas | 1 | 47329 | 18 / 43 | 23821 | 37 / 140 | 30939 | 30 / 52 |
| /notas | 64 | 105512 | 567 / 1174 | 38568 | 1585 / 3117 | 90759 | 643 / 1618 |
| /notas | 512 | 81626 | 6238 / 8711 | 65464 | 7501 / 12209 | 183269 | 2638 / 5467 |
