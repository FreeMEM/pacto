#!/bin/sh
# Genera los datos de entrada de la batería en bancos/datos/ (fuera de git), siempre los mismos: awk con una
# semilla fija y un generador congruencial propio (no rand(), que cambia entre versiones de awk).
set -eu
cd "$(dirname "$0")"
mkdir -p datos

# csv: 1 000 000 líneas "concepto;importe", con una línea mala de cada 1000.
awk 'BEGIN {
    x = 12345
    for (i = 0; i < 1000000; i++) {
        x = (x * 48271) % 2147483647
        if (i % 1000 == 999) { print "linea mala " i; continue }
        printf "concepto %d;%d\n", x % 5000, x % 100000
    }
}' > datos/gastos.csv

# palabras: 200 000 líneas de 4 a 12 palabras sacadas de un vocabulario de 200.
awk 'BEGIN {
    x = 777
    for (i = 0; i < 200000; i++) {
        x = (x * 48271) % 2147483647
        n = 4 + x % 9
        linea = ""
        for (j = 0; j < n; j++) {
            x = (x * 48271) % 2147483647
            linea = linea (j > 0 ? " " : "") "p" (x % 200)
        }
        print linea
    }
}' > datos/texto.txt
