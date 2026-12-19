// Afinado a mano: una pasada sobre el texto, sin copias ni reservas.
#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
    FILE *f = fopen(argc > 1 ? argv[1] : "gastos.csv", "rb");
    if (!f) return 1;
    fseek(f, 0, SEEK_END);
    long n = ftell(f);
    fseek(f, 0, SEEK_SET);
    char *p = malloc(n + 1);
    if (fread(p, 1, n, f) != (size_t)n) return 1;
    fclose(f);
    p[n] = '\n';
    unsigned long long total = 0, malas = 0;
    char *fin = p + n;
    while (p < fin) {
        char *sep = NULL;
        char *q = p;
        int partes = 1;
        for (; *q != '\n'; q++)
            if (*q == ';') { partes++; sep = q; }
        if (partes == 2) {
            char *a = sep + 1;
            while (a < q && (*a == ' ' || *a == '\t' || *a == '\r')) a++;
            int neg = 0;
            if (a < q && (*a == '-' || *a == '+')) neg = *a++ == '-';
            char *b = q;
            while (b > a && (b[-1] == ' ' || b[-1] == '\t' || b[-1] == '\r')) b--;
            long long r = 0;
            int ok = a < b;
            for (char *c = a; c < b; c++) {
                if (*c < '0' || *c > '9') { ok = 0; break; }
                r = r * 10 + (*c - '0');
            }
            if (ok) total += neg ? -r : r; else malas++;
        } else {
            malas++;
        }
        p = q + 1;
    }
    printf("%llu\n%llu\n", total, malas);
    return 0;
}
