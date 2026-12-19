// C afinado a mano: dos puntos a la vez, para que el procesador solape sus cuentas (cada punto hace exactamente las
// mismas operaciones que en mandel.c, así que el resultado es el mismo).
#include <stdio.h>

int main(void) {
    unsigned long long n = 0;
    for (int j = 0; j < 800; j++) {
        double ci = -1.0 + (double)j * (2.0 / 800.0);
        for (int i = 0; i < 1200; i += 2) {
            double cr0 = -2.0 + (double)i * (2.5 / 1200.0), cr1 = -2.0 + (double)(i + 1) * (2.5 / 1200.0);
            double zr0 = 0, zi0 = 0, zr1 = 0, zi1 = 0;
            int vivo0 = 1, vivo1 = 1;
            for (int k = 0; k < 500 && (vivo0 | vivo1); k++) {
                double a0 = zr0 * zr0, b0 = zi0 * zi0, a1 = zr1 * zr1, b1 = zi1 * zi1;
                if (vivo0) {
                    if (a0 + b0 > 4.0) vivo0 = 0;
                    else { zi0 = 2.0 * zr0 * zi0 + ci; zr0 = a0 - b0 + cr0; }
                }
                if (vivo1) {
                    if (a1 + b1 > 4.0) vivo1 = 0;
                    else { zi1 = 2.0 * zr1 * zi1 + ci; zr1 = a1 - b1 + cr1; }
                }
            }
            n += vivo0 + vivo1;
        }
    }
    printf("%llu\n", n);
    return 0;
}
