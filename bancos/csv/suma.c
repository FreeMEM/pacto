// El mismo algoritmo que suma.pacto: el texto entero, una lista de líneas, cada línea partida en una lista de
// trozos (cada uno su propia copia, como split en Pacto), trim y parse_int.
#include <ctype.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct { char *p; size_t n; } Texto;
typedef struct { Texto *v; size_t n, cap; } Lista;

static Texto copia(const char *p, size_t n) {
    Texto t = { malloc(n ? n : 1), n };
    memcpy(t.p, p, n);
    return t;
}

static void empuja(Lista *l, Texto t) {
    if (l->n == l->cap) {
        l->cap = l->cap ? l->cap * 2 : 4;
        l->v = realloc(l->v, l->cap * sizeof(Texto));
    }
    l->v[l->n++] = t;
}

static void libera(Lista *l) {
    for (size_t i = 0; i < l->n; i++) free(l->v[i].p);
    free(l->v);
}

static Lista partir(Texto t, char sep) {
    Lista l = { 0 };
    size_t ini = 0;
    for (size_t i = 0; i < t.n; i++) {
        if (t.p[i] == sep) {
            empuja(&l, copia(t.p + ini, i - ini));
            ini = i + 1;
        }
    }
    empuja(&l, copia(t.p + ini, t.n - ini));
    return l;
}

static Lista lineas(Texto t) {
    Lista l = { 0 };
    size_t ini = 0;
    for (size_t i = 0; i < t.n; i++) {
        if (t.p[i] == '\n') {
            empuja(&l, copia(t.p + ini, i - ini));
            ini = i + 1;
        }
    }
    if (ini < t.n) empuja(&l, copia(t.p + ini, t.n - ini));
    return l;
}

static Texto recorta(Texto t) {
    size_t a = 0, b = t.n;
    while (a < b && isspace((unsigned char)t.p[a])) a++;
    while (b > a && isspace((unsigned char)t.p[b - 1])) b--;
    return copia(t.p + a, b - a);
}

// 1 y el valor si es un entero (signo y cifras), 0 si no.
static int entero(Texto t, long long *v) {
    size_t i = 0;
    int neg = 0;
    if (i < t.n && (t.p[i] == '-' || t.p[i] == '+')) neg = t.p[i++] == '-';
    if (i == t.n) return 0;
    long long r = 0;
    for (; i < t.n; i++) {
        if (!isdigit((unsigned char)t.p[i])) return 0;
        r = r * 10 + (t.p[i] - '0');
    }
    *v = neg ? -r : r;
    return 1;
}

int main(int argc, char **argv) {
    FILE *f = fopen(argc > 1 ? argv[1] : "gastos.csv", "rb");
    if (!f) return 1;
    fseek(f, 0, SEEK_END);
    long n = ftell(f);
    fseek(f, 0, SEEK_SET);
    Texto text = { malloc(n), (size_t)n };
    if (fread(text.p, 1, n, f) != (size_t)n) return 1;
    fclose(f);
    unsigned long long total = 0, malas = 0;
    Lista ls = lineas(text);
    for (size_t i = 0; i < ls.n; i++) {
        Lista parts = partir(ls.v[i], ';');
        if (parts.n == 2) {
            Texto t = recorta(parts.v[1]);
            long long v;
            if (entero(t, &v)) total += v; else malas++;
            free(t.p);
        } else {
            malas++;
        }
        libera(&parts);
    }
    libera(&ls);
    free(text.p);
    printf("%llu\n%llu\n", total, malas);
    return 0;
}
