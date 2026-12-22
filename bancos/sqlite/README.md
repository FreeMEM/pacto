# SQLite: Pacto contra C

Insertar un millón de filas en una transacción y leerlas todas, con la misma biblioteca debajo.

En shiva, el 2026-12-22: Pacto, unos 290 ms; C, unos 200 ms (tres ejecuciones de cada uno, a mano). La diferencia
está en la capa: cada fila que se lee es una lista de valores nueva, y en C no se reserva más que el texto.

    pacto build bancos/sqlite/filas.pacto -o /tmp/filas && /tmp/filas --root CARPETA
    clang -O2 bancos/sqlite/filas.c -o /tmp/filas_c -lsqlite3 && /tmp/filas_c CARPETA/banco.db
