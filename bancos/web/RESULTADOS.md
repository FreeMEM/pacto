# Resultados de bancos/web

- Máquina: AMD Ryzen 9 9955HX 16-Core Processor, 32 hilos, Linux 7.4.0-1-cachyos. Carga al empezar: 22.86
- Fecha: 2026-12-31 03:23. Compilador de C: clang version 23.1.7
- Peticiones por segundo, y lo que tardan la mitad y el 99 %, en microsegundos. La mediana de 3 vueltas de un segundo, alternadas. Quien pide está en la misma máquina, con 8 hilos.
- El servidor en C tiene un hilo; Pacto, uno o los que haya.

| Qué | Conexiones | C | tarda | Pacto, un hilo | tarda | Pacto | tarda |
|---|---|---|---|---|---|---|---|
| /estilo.css | 1 | 84488 | 10 / 22 | 67767 | 11 / 37 | 68365 | 13 / 25 |
| /estilo.css | 64 | 183387 | 311 / 649 | 145234 | 410 / 841 | 115228 | 514 / 1245 |
| /estilo.css | 512 | 227025 | 2146 / 3666 | 142515 | 3480 / 5919 | 136140 | 3696 / 5690 |
| /notas | 1 | 43858 | 21 / 40 | 19366 | 48 / 87 | 17240 | 54 / 95 |
| /notas | 64 | 95813 | 597 / 1187 | 21829 | 2920 / 3509 | 68546 | 885 / 1771 |
| /notas | 512 | 80880 | 6055 / 9520 | 43600 | 11796 / 17003 | 134225 | 3762 / 6713 |
