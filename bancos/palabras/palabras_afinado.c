// Afinado a mano: sin copiar las líneas; cada línea se recorre una vez y se prueban las 50 palabras en ella con
// memmem sobre el trozo.
#define _GNU_SOURCE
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
    size_t largo[50];
    unsigned long long c[50] = { 0 };
    for (int p = 0; p < 50; p++) largo[p] = strlen(PALABRAS[p]);
    char *q = t, *fin = t + n;
    while (q < fin) {
        char *e = memchr(q, '\n', fin - q);
        if (!e) e = fin;
        for (int p = 0; p < 50; p++)
            if (memmem(q, e - q, PALABRAS[p], largo[p])) c[p]++;
        q = e + 1;
    }
    for (int p = 0; p < 50; p++) printf("%s %llu\n", PALABRAS[p], c[p]);
    return 0;
}
