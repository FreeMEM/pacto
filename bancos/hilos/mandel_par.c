// El mismo cálculo que mandel_par.pacto, con OpenMP (y sin contraer a fma: -ffp-contract=off en hilos.sh).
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
    #pragma omp parallel for schedule(dynamic, 4) reduction(+ : n)
    for (unsigned long long j = 0; j < 1600; j++) {
        double ci = -1.0 + (double)j * (2.0 / 1600.0);
        for (unsigned long long i = 0; i < 2400; i++) {
            double cr = -2.0 + (double)i * (2.5 / 2400.0);
            n += dentro(cr, ci);
        }
    }
    printf("%llu\n", n);
    return 0;
}
