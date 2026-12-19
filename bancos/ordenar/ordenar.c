// El mismo algoritmo que ordenar.pacto: registros con su nombre en un texto propio, índices ordenados por mezcla
// de abajo arriba.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct { char *nombre; unsigned long long importe; } Registro;

int main(void) {
    const unsigned long long n = 200000;
    Registro *regs = NULL;
    size_t nr = 0, cap = 0;
    unsigned long long x = 12345;
    for (unsigned long long i = 0; i < n; i++) {
        x = x * 48271 % 2147483647;
        char num[24];
        int l = snprintf(num, sizeof num, "%llu", x % 100000);
        char *nombre = malloc(l + 2);
        nombre[0] = 'n';
        memcpy(nombre + 1, num, l + 1);
        if (nr == cap) {
            cap = cap ? cap * 2 : 4;
            regs = realloc(regs, cap * sizeof(Registro));
        }
        regs[nr++] = (Registro){ nombre, x % 1000000 };
    }
    unsigned long long *idx = NULL, *tmp = NULL;
    size_t ni = 0, ci = 0, nt = 0, ct = 0;
    for (unsigned long long k = 0; k < n; k++) {
        if (ni == ci) { ci = ci ? ci * 2 : 4; idx = realloc(idx, ci * sizeof *idx); }
        idx[ni++] = k;
        if (nt == ct) { ct = ct ? ct * 2 : 4; tmp = realloc(tmp, ct * sizeof *tmp); }
        tmp[nt++] = 0;
    }
    for (unsigned long long ancho = 1; ancho < n; ancho *= 2) {
        for (unsigned long long izq = 0; izq < n; izq += 2 * ancho) {
            unsigned long long medio = izq + ancho < n ? izq + ancho : n;
            unsigned long long der = izq + 2 * ancho < n ? izq + 2 * ancho : n;
            unsigned long long a = izq, b = medio;
            for (unsigned long long k = izq; k < der; k++) {
                if (a < medio && (b >= der || regs[idx[a]].importe <= regs[idx[b]].importe)) tmp[k] = idx[a++];
                else tmp[k] = idx[b++];
            }
        }
        unsigned long long *t = idx;
        idx = tmp;
        tmp = t;
    }
    unsigned long long control = 0;
    for (unsigned long long k = 0; k < n; k++) control += (k + 1) * regs[idx[k]].importe;
    printf("%s\n%s\n%llu\n", regs[idx[0]].nombre, regs[idx[n - 1]].nombre, control);
    for (size_t i = 0; i < nr; i++) free(regs[i].nombre);
    free(regs);
    free(idx);
    free(tmp);
    return 0;
}
