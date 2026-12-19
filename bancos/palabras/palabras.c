// El mismo algoritmo que palabras.pacto: una lista de líneas (cada una su copia) y, por palabra, strstr en cada
// línea.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static const char *PALABRAS[50] = { "p0", "p3", "p6", "p9", "p12", "p15", "p18", "p21", "p24", "p27", "p30", "p33", "p36", "p39", "p42", "p45", "p48", "p51", "p54", "p57", "p60", "p63", "p66", "p69", "p72", "p75", "p78", "p81", "p84", "p87", "p90", "p93", "p96", "p99", "p102", "p105", "p108", "p111", "p114", "p117", "p120", "p123", "p126", "p129", "p132", "p135", "p138", "p141", "p144", "p147" };

int main(int argc, char **argv) {
    FILE *f = fopen(argc > 1 ? argv[1] : "texto.txt", "rb");
    if (!f) return 1;
    fseek(f, 0, SEEK_END);
    long n = ftell(f);
    fseek(f, 0, SEEK_SET);
    char *t = malloc(n);
    if (fread(t, 1, n, f) != (size_t)n) return 1;
    fclose(f);
    char **lineas = NULL;
    size_t nl = 0, cap = 0, ini = 0;
    for (long i = 0; i <= n; i++) {
        if (i == n || t[i] == '\n') {
            if (i == n && ini == (size_t)n) break;
            char *l = malloc(i - ini + 1);
            memcpy(l, t + ini, i - ini);
            l[i - ini] = 0;
            if (nl == cap) { cap = cap ? cap * 2 : 4; lineas = realloc(lineas, cap * sizeof *lineas); }
            lineas[nl++] = l;
            ini = i + 1;
        }
    }
    for (int p = 0; p < 50; p++) {
        unsigned long long c = 0;
        for (size_t i = 0; i < nl; i++)
            if (strstr(lineas[i], PALABRAS[p])) c++;
        printf("%s %llu\n", PALABRAS[p], c);
    }
    for (size_t i = 0; i < nl; i++) free(lineas[i]);
    free(lineas);
    free(t);
    return 0;
}
