# Resultados de bancos/web

- Máquina: AMD Ryzen 9 9955HX 16-Core Processor, 32 hilos, Linux 7.4.0-1-cachyos-bore. Carga al empezar: 6.65
- Fecha: 2026-12-31 09:57. Compilador de C: clang version 23.1.7
- Peticiones por segundo, y lo que tardan la mitad y el 99 %, en microsegundos. La mediana de 3 vueltas de un segundo, alternadas. Quien pide está en la misma máquina, con 8 hilos.
- El servidor en C tiene un hilo; Pacto, uno o los que haya.

| Qué | Conexiones | C | tarda | Pacto, un hilo | tarda | Pacto | tarda |
|---|---|---|---|---|---|---|---|
| /estilo.css | 1 | 128053 | 7 / 16 | 111017 | 8 / 18 | 111253 | 8 / 17 |
| /estilo.css | 64 | 344688 | 183 / 236 | 247083 | 257 / 322 | 180074 | 346 / 462 |
| /estilo.css | 512 | 347516 | 1479 / 1874 | 254986 | 2026 / 2170 | 395232 | 1725 / 2331 |
| /notas | 1 | 87592 | 10 / 23 | 82049 | 11 / 24 | 80565 | 11 / 26 |
| /notas | 64 | 155753 | 408 / 466 | 139196 | 457 / 537 | 168896 | 366 / 637 |
| /notas | 512 | 144137 | 3534 / 4354 | 271288 | 737 / 3942 | 354778 | 739 / 3970 |
