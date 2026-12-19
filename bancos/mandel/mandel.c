// El mismo cálculo que mandel.pacto, en el mismo orden (y sin contraer a fma: -ffp-contract=off en medir.sh).
#include <stdio.h>

static int dentro(double cr, double ci) {
    double zr = 0.0, zi = 0.0;
    for (unsigned long long k = 0; k < 500; k++) {
        double zr2 = zr * zr, zi2 = zi * zi;
        if (zr2 + zi2 > 4.0) return 0;
        zi = 2.0 * zr * zi + ci;
        zr = zr2 - zi2 + cr;
    }
    return 1;
}

int main(void) {
    unsigned long long n = 0;
    for (unsigned long long j = 0; j < 800; j++) {
        double ci = -1.0 + (double)j * (2.0 / 800.0);
        for (unsigned long long i = 0; i < 1200; i++) {
            double cr = -2.0 + (double)i * (2.5 / 1200.0);
            n += dentro(cr, ci);
        }
    }
    printf("%llu\n", n);
    return 0;
}
