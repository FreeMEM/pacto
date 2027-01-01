/* pacto-rt (compilador/rt/src) en C, para los sistemas que Rust no conoce: AmigaOS 4 y MorphOS. Hace lo mismo y con los mismos
   mensajes; al cambiar una hay que cambiar la otra. `pacto build` la lleva dentro y la compila con el gcc de cada sistema.

   Falta, y lo dice el enlazador si un programa lo usa: lanzar programas y la red.
   Se quedan a medias: las mayúsculas y las minúsculas (ASCII y las latinas), el reloj (segundos enteros) y los hilos (`par for`
   se hace en orden, como en WebAssembly). Un enlace del disco puede llevar fuera de la carpeta.

   La llave de disco es la carpeta desde la que se lanza el programa y las de dentro. Aquí no hay `openat`: una ruta se mira por
   trozos y no se acepta nada que salga (`..` por encima, una `/` al principio y, en un Amiga, los dos puntos). */
#include <ctype.h>
#include <dirent.h>
#include <errno.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <time.h>
#include <unistd.h>
#if defined(__amigaos4__) || defined(__MORPHOS__)
#define __USE_INLINE__                                                 /* (en AmigaOS 4, llamar como siempre: sin IDOS->) */
#include <dos/dosextens.h>
#include <proto/dos.h>
#include <proto/exec.h>
#endif

typedef struct { uint8_t *ptr; uint64_t len, cap; } Texto;             /* (una List[T] es igual) */
typedef char mide24[sizeof(Texto) == 24 ? 1 : -1];
#define TXT "%.*s"
#define DE(t) (int)(t)->len, (const char *)(t)->ptr
#define FIN __attribute__((noreturn))

int64_t pacto_vivas;                                                   /* las reservas vivas: lo compilado la descuenta */
static int64_t hechas;

/* ---- salida, fallos y memoria ---- */

static int a_errores;
static void escribe(const void *p, size_t n) {
    FILE *f = a_errores ? stderr : stdout;
#if !defined(__linux__)
    /* La consola de AmigaOS y MorphOS es de un byte por letra. A un fichero va tal cual. */
    const uint8_t *q = p;
    size_t i;
    if (isatty(fileno(f))) {
        for (i = 0; i < n; i++) {
            uint8_t c = q[i];
            if (c >= 0xC0) { c = c <= 0xC3 && i + 1 < n ? (uint8_t)(c << 6 | (q[i + 1] & 0x3F)) : '?'; while (i + 1 < n && (q[i + 1] & 0xC0) == 0x80) i++; }
            putc(c, f);
        }
        return;
    }
#endif
    fwrite(p, 1, n, f);
}
void pacto_a_errores(int32_t si) { fflush(stdout); if (!si) fflush(stderr); a_errores = si != 0; }

static FIN void salir(int c) {
    const char *v = getenv("PACTO_RT_CONTAR");
    fflush(stdout);
    if (v && !strcmp(v, "1")) fprintf(stderr, "reservas vivas: %ld\nreservas hechas: %ld\n", (long)pacto_vivas, (long)hechas);
    fflush(stderr);
    exit(c);
}
FIN void pacto_salir(int32_t c) { salir(c); }
FIN void pacto_error_main(const Texto *m) { fflush(stdout); fprintf(stderr, "main terminó con error: " TXT "\n", DE(m)); salir(1); }

/* Los ficheros del programa, para citar la línea que falla. El 0 es el de entrada. */
static struct { const uint8_t *ruta, *fuente; uint64_t rl, fl; } ficheros[512];
void pacto_fichero(uint32_t n, const uint8_t *r, uint64_t rl, const uint8_t *f, uint64_t fl) {
    if (n < 512) { ficheros[n].ruta = r; ficheros[n].rl = rl; ficheros[n].fuente = f; ficheros[n].fl = fl; }
}

static FIN void trampa(const uint8_t *c, uint64_t cl, const char *m, size_t ml, uint32_t linea, uint32_t col, const uint8_t *f, uint64_t fl) {
    uint32_t n = linea >> 20, k = 1;
    uint64_t i = 0, j;
    linea &= (1u << 20) - 1;
    if (n >= 512) n = 0;
    fflush(stdout);
    fprintf(stderr, "fallo en ejecución[" TXT "] " TXT "\n  --> " TXT ":%lu:%lu", (int)cl, (const char *)c, (int)ml, m, (int)ficheros[n].rl,
            (const char *)ficheros[n].ruta, (unsigned long)linea, (unsigned long)col);
    if (f && fl) fprintf(stderr, " (en " TXT ")", (int)fl, (const char *)f);
    fputc('\n', stderr);
    while (k < linea && i < ficheros[n].fl) if (ficheros[n].fuente[i++] == '\n') k++;
    if (linea && k == linea && i < ficheros[n].fl) {
        for (j = i; j < ficheros[n].fl && ficheros[n].fuente[j] != '\n'; ) j++;
        fprintf(stderr, "   | " TXT "\n   | %*s^\n", (int)(j - i), (const char *)ficheros[n].fuente + i, (int)(col ? col - 1 : 0), "");
    }
    salir(3);
}
FIN void pacto_trampa(const uint8_t *c, uint64_t cl, const Texto *m, uint32_t li, uint32_t co, const uint8_t *f, uint64_t fl) {
    trampa(c, cl, (const char *)m->ptr, (size_t)m->len, li, co, f, fl);
}
FIN void pacto_trampa_fija(const uint8_t *c, uint64_t cl, const uint8_t *m, uint64_t ml, uint32_t li, uint32_t co, const uint8_t *f, uint64_t fl) {
    trampa(c, cl, (const char *)m, (size_t)ml, li, co, f, fl);
}

/* Un entero de 128 bits, en dos mitades, a decimal. Devuelve dónde empieza dentro de b[48]. */
static char *en128(char *b, uint64_t alto, uint64_t bajo, int signo) {
    uint32_t v[4];
    int neg = signo && (int64_t)alto < 0, i, queda;
    char *p = b + 47;
    if (neg) { bajo = ~bajo + 1; alto = ~alto + (bajo == 0); }
    v[0] = (uint32_t)(alto >> 32); v[1] = (uint32_t)alto; v[2] = (uint32_t)(bajo >> 32); v[3] = (uint32_t)bajo;
    *p = 0;
    do {
        uint64_t r = 0;
        for (i = 0, queda = 0; i < 4; i++) { r = r << 32 | v[i]; v[i] = (uint32_t)(r / 10); r %= 10; queda |= v[i] != 0; }
        *--p = (char)('0' + r);
    } while (queda);
    if (neg) *--p = '-';
    return p;
}
static FIN void desborde(const char *v, uint32_t bits, int signo, uint32_t li, uint32_t co, const uint8_t *f, uint64_t fl) {
    char m[256], a[48], z[48];
    const char *lo = "0", *hi;
    if (bits >= 64) { hi = signo ? "9223372036854775807" : "18446744073709551615"; if (signo) lo = "-9223372036854775808"; }
    else { hi = en128(z, 0, ((uint64_t)1 << (bits - (signo != 0))) - 1, 0); if (signo) lo = en128(a, ~(uint64_t)0, ~(uint64_t)0 << (bits - 1), 1); }
    snprintf(m, sizeof m, "desbordamiento: %.100s se sale del rango de %c%lu (%s..%s)", v, signo ? 'I' : 'U', (unsigned long)bits, lo, hi);
    trampa((const uint8_t *)"R0003", 5, m, strlen(m), li, co, f, fl);
}
FIN void pacto_trampa_desborde(uint64_t bajo, uint64_t alto, uint32_t bits, int32_t signo, uint32_t li, uint32_t co, const uint8_t *f, uint64_t fl) {
    char b[48];
    /* El producto de dos U64 ocupa los 128 bits, sin signo. Lo negativo, si el tipo no lleva signo, tiene la mitad alta a unos, o
       un 2 en signo: sale de un U64 y de uno que lo lleva. */
    desborde(en128(b, alto, bajo, signo || alto == ~(uint64_t)0), bits, signo & 1, li, co, f, fl);
}
FIN void pacto_trampa_recursion(const uint8_t *g, uint64_t gl, uint64_t n, uint32_t li, uint32_t co, const uint8_t *f, uint64_t fl) {
    char m[400];
    snprintf(m, sizeof m, "'" TXT "' va por %lu llamadas anidadas, el máximo; mira el caso que corta la recursión", (int)(gl < 200 ? gl : 200), (const char *)g, (unsigned long)n);
    trampa((const uint8_t *)"R0009", 5, m, strlen(m), li, co, f, fl);
}

static FIN void sin_memoria(void) { fflush(stdout); fputs("fallo en ejecución: no queda memoria\n", stderr); exit(3); }
void *pacto_reserva(uint64_t n) {
    void *p;
    if (!n) return 0;
    if (n > 0x7fffffff || !(p = malloc((size_t)n))) sin_memoria();
    pacto_vivas++; hechas++;
    return p;
}
void pacto_libera(void *p) { if (p) { pacto_vivas--; free(p); } }
void pacto_lista_crece(Texto *l, uint64_t tam) {
    uint64_t cap = l->cap * 2 < 4 ? 4 : l->cap * 2, n;
    if (tam && cap > 0x7fffffff / tam) sin_memoria();
    n = cap * tam;
    if (!n) n = 1;
    if (!l->ptr) l->ptr = pacto_reserva(n);
    else { void *p = realloc(l->ptr, (size_t)n); if (!p) sin_memoria(); l->ptr = p; }
    l->cap = cap;
}
/* Listas de lo que se copia sin reservar: `l[a..b]`, `l += otra` (que puede ser la misma) y `a + b`. */
static uint64_t ocupan(uint64_t n, uint64_t tam) { if (tam && n > 0x7fffffff / tam) sin_memoria(); return n * tam; }
void pacto_lista_trozo(Texto *o, const uint8_t *p, uint64_t n, uint64_t tam) {
    Texto l = { 0, 0, 0 };
    uint64_t b = ocupan(n, tam);
    if (n) { l.ptr = pacto_reserva(b ? b : 1); l.len = l.cap = n; if (b) memcpy(l.ptr, p, (size_t)b); }
    *o = l;
}
void pacto_lista_anade(Texto *l, const Texto *otra, uint64_t tam) {
    const uint8_t *p = otra->ptr;
    uint64_t n = otra->len, hay = l->len + n, en = ocupan(l->len, tam), b = ocupan(n, tam);
    if (!n) return;
    if (hay > l->cap) {
        uint64_t cap = hay > l->cap * 2 ? hay : l->cap * 2, k;
        uint8_t *q;
        if (cap < 4) cap = 4;
        k = ocupan(cap, tam);
        q = pacto_reserva(k ? k : 1);
        if (en) memcpy(q, l->ptr, (size_t)en);
        if (b) memcpy(q + en, p, (size_t)b);                           /* antes de soltar lo de antes: puede ser lo mismo */
        pacto_libera(l->ptr);
        l->ptr = q; l->cap = cap;
    } else if (b) memcpy(l->ptr + en, p, (size_t)b);
    l->len = hay;
}
void pacto_lista_junta(Texto *o, const Texto *a, const Texto *b, uint64_t tam) {
    Texto l = { 0, 0, 0 };
    uint64_t n = a->len + b->len, k = ocupan(n, tam);
    if (n) { l.ptr = pacto_reserva(k ? k : 1); l.cap = n; }
    pacto_lista_anade(&l, a, tam);
    pacto_lista_anade(&l, b, tam);
    *o = l;
}

/* ---- textos ---- */

static Texto copia(const void *p, uint64_t n) {
    Texto t = { 0, 0, 0 };
    if (n) { t.ptr = pacto_reserva(n); memcpy(t.ptr, p, (size_t)n); t.len = t.cap = n; }
    return t;
}
static Texto vista(const uint8_t *p, uint64_t n) { Texto t; t.ptr = (uint8_t *)p; t.len = n; t.cap = 0; return t; }
static void empuja_en(Texto *l, Texto t) { if (l->len == l->cap) pacto_lista_crece(l, sizeof t); ((Texto *)l->ptr)[l->len++] = t; }

void pacto_texto_lit(Texto *o, const uint8_t *p, uint64_t n) { *o = vista(p, n); }
void pacto_texto_copia(Texto *o, const Texto *t) { *o = copia(t->ptr, t->len); }
void pacto_texto_libera(const Texto *t) { if (t->cap) pacto_libera(t->ptr); }
void pacto_texto_con_sitio(Texto *o, uint64_t n) { Texto t = { 0, 0, 0 }; if (n) { t.ptr = pacto_reserva(n); t.cap = n; } *o = t; }
void pacto_texto_concat(Texto *o, const Texto *a, const Texto *b) {
    Texto t = { 0, 0, 0 };
    uint64_t n = a->len + b->len;
    if (n) {
        t.ptr = pacto_reserva(n); t.len = t.cap = n;
        if (a->len) memcpy(t.ptr, a->ptr, (size_t)a->len);
        if (b->len) memcpy(t.ptr + a->len, b->ptr, (size_t)b->len);
    }
    *o = t;
}
void pacto_texto_empuja(Texto *t, const uint8_t *p, uint64_t n) {
    uint64_t hace = t->len + n;
    if (!n) return;
    if (hace > t->cap) {
        uint64_t cap = t->cap * 2 > hace ? t->cap * 2 : hace;
        uint8_t *q = pacto_reserva(cap < 16 ? 16 : cap);               /* (p puede ser del mismo texto: se copia antes de soltar) */
        if (t->len) memcpy(q, t->ptr, (size_t)t->len);
        memcpy(q + t->len, p, (size_t)n);
        if (t->cap) pacto_libera(t->ptr);
        t->ptr = q; t->cap = cap < 16 ? 16 : cap;
    } else memmove(t->ptr + t->len, p, (size_t)n);
    t->len = hace;
}
void pacto_texto_empuja_t(Texto *t, const Texto *s) { pacto_texto_empuja(t, s->ptr, s->len); }

static char *entero(char *b, int64_t v, int32_t sin_signo) { return en128(b, sin_signo || v >= 0 ? 0 : ~(uint64_t)0, (uint64_t)v, !sin_signo); }
void pacto_texto_empuja_entero(Texto *t, int64_t v, int32_t s) { char b[48], *p = entero(b, v, s); pacto_texto_empuja(t, (uint8_t *)p, strlen(p)); }

/* ---- los decimales ---- */

/* Leerlos y escribirlos se hace aquí, con la cuenta exacta: el strtod y el printf de MorphOS se equivocan en las últimas cifras y no
   conocen los muy pequeños. Un número grande son sus trozos de 32 bits, el de menos valor primero. Caben de sobra: lo mayor es
   10^1101, unos 3660 bits, y se corre hasta 33 más. */
typedef struct { int n; uint32_t p[128]; } Grande;
static void por(Grande *g, uint32_t v, uint32_t mas) {
    uint64_t c = mas;
    int i;
    for (i = 0; i < g->n; i++) { c += (uint64_t)g->p[i] * v; g->p[i] = (uint32_t)c; c >>= 32; }
    if (c) g->p[g->n++] = (uint32_t)c;
}
static void por_diez(Grande *g, int veces) { for (; veces >= 9; veces -= 9) por(g, 1000000000, 0); while (veces-- > 0) por(g, 10, 0); }
static void corre(Grande *g, int bits) {
    int k = bits / 32, i;
    if (!g->n) return;
    for (i = g->n - 1; k && i >= 0; i--) g->p[i + k] = g->p[i];
    for (i = 0; i < k; i++) g->p[i] = 0;
    g->n += k;
    if (bits % 32) por(g, (uint32_t)1 << bits % 32, 0);
}
static int bits_de(const Grande *g) { int b = 0; uint32_t v; if (!g->n) return 0; for (v = g->p[g->n - 1]; v; v >>= 1) b++; return 32 * (g->n - 1) + b; }
static int compara(const Grande *a, const Grande *b) {
    int i;
    if (a->n != b->n) return a->n < b->n ? -1 : 1;
    for (i = a->n - 1; i >= 0; i--) if (a->p[i] != b->p[i]) return a->p[i] < b->p[i] ? -1 : 1;
    return 0;
}
static void resta(Grande *a, const Grande *b) {                         /* (a >= b) */
    int64_t c = 0;
    int i;
    for (i = 0; i < a->n; i++) { c += (int64_t)a->p[i] - (i < b->n ? b->p[i] : 0); a->p[i] = (uint32_t)c; c >>= 32; }
    while (a->n && !a->p[a->n - 1]) a->n--;
}
static uint32_t entre(Grande *g, uint32_t v) {                          /* (da lo que sobra) */
    uint64_t c = 0;
    int i;
    for (i = g->n - 1; i >= 0; i--) { c = c << 32 | g->p[i]; g->p[i] = (uint32_t)(c / v); c %= v; }
    while (g->n && !g->p[g->n - 1]) g->n--;
    return (uint32_t)c;
}
/* g / 2^bits, al entero más cercano; justo a la mitad, al par. */
static void parte(Grande *g, int bits) {
    int k = (bits - 1) / 32, b = (bits - 1) % 32, i, mitad, sobra = 0;
    if (k >= g->n) { g->n = 0; return; }
    for (i = 0; i < k; i++) sobra |= g->p[i] != 0;
    sobra |= (g->p[k] & (((uint32_t)1 << b) - 1)) != 0;
    mitad = g->p[k] >> b & 1;
    k = bits / 32; b = bits % 32;
    for (i = k; i < g->n; i++) g->p[i - k] = g->p[i] >> b | (b && i + 1 < g->n ? g->p[i + 1] << (32 - b) : 0);
    g->n = g->n > k ? g->n - k : 0;
    while (g->n && !g->p[g->n - 1]) g->n--;
    if (mitad && (sobra || (g->n && g->p[0] & 1))) por(g, 1, 1);
}
static double con_bits(uint64_t u) { double x; memcpy(&x, &u, 8); return x; }

/* El F64 más cercano a un número escrito con signo, cifras, punto y exponente; si hay dos, el par. De la cifra 770 en adelante solo
   cuenta si queda algo. */
static double lee_decimal(const char *s) {
    Grande a, b;
    uint64_t m = 0, signo = 0;
    int64_t e = 0, x = 0;
    int n = 0, punto = 0, sobra = 0, menos, k, p, i;
    a.n = 0; b.n = 1; b.p[0] = 1;
    if (*s == '-' || *s == '+') signo = (uint64_t)(*s++ == '-') << 63;
    for (; *s == '.' || (*s >= '0' && *s <= '9'); s++) {
        if (*s == '.') { punto = 1; continue; }
        if (n < 770) { if (n || *s != '0') { por(&a, 10, (uint32_t)(*s - '0')); n++; } e -= punto; }
        else { sobra |= *s != '0'; e += !punto; }
    }
    if (*s == 'e') {
        menos = *++s == '-';
        if (*s == '-' || *s == '+') s++;
        for (; *s >= '0' && *s <= '9'; s++) if (x < 100000000000LL) x = x * 10 + (*s - '0');
        e += menos ? -x : x;
    }
    if (sobra) { por(&a, 10, 1); n++; e--; }
    if (!n || n + e < -330) return con_bits(signo);
    if (n + e > 310) return con_bits(signo | (uint64_t)0x7ff << 52);
    if (e > 0) por_diez(&a, (int)e); else por_diez(&b, (int)-e);
    /* a / b = r * 2^k, con r de 1 a 2 */
    k = bits_de(&a) - bits_de(&b);
    if (k > 0) corre(&b, k); else corre(&a, -k);
    if (compara(&a, &b) < 0) { por(&a, 2, 0); k--; }
    p = k < -1022 ? k + 1075 : 53;                                     /* (los más pequeños tienen menos cifras) */
    if (p < 0) return con_bits(signo);
    for (i = 0; i < p; i++) { m *= 2; if (compara(&a, &b) >= 0) { resta(&a, &b); m++; } por(&a, 2, 0); }
    i = compara(&a, &b);
    if (i > 0 || (!i && m & 1)) m++;
    if (k >= -1022) m += (uint64_t)(k + 1022) << 52;                   /* (si al redondear pasa de 2^53, sube solo el exponente) */
    if (m > (uint64_t)0x7ff << 52) m = (uint64_t)0x7ff << 52;
    return con_bits(signo | m);
}

/* Las 18 primeras cifras de `x`, que no es cero, en `c`; da el exponente de la primera. `sobra`: si detrás queda algo. */
static int cifras_de(double x, char *c, int *sobra) {
    Grande a, b;
    uint64_t u;
    int e, k = 0, i;
    memcpy(&u, &x, 8);
    e = (int)(u >> 52 & 0x7ff);
    u &= ((uint64_t)1 << 52) - 1;
    if (e) u |= (uint64_t)1 << 52; else e = 1;
    a.p[0] = (uint32_t)u; a.p[1] = (uint32_t)(u >> 32); a.n = a.p[1] ? 2 : 1;
    b.n = 1; b.p[0] = 1;
    if (e > 1075) corre(&a, e - 1075); else corre(&b, 1075 - e);
    while (compara(&a, &b) < 0) { por(&a, 10, 0); k--; }
    for (;;) { Grande d = b; por(&d, 10, 0); if (compara(&a, &d) < 0) break; b = d; k++; }
    for (i = 0; i < 18; i++) { c[i] = '0'; while (compara(&a, &b) >= 0) { resta(&a, &b); c[i]++; } por(&a, 10, 0); }
    *sobra = a.n > 0;
    return k;
}

/* Un decimal como lo escribe Rust: con las cifras justas para volver a leerlo igual, y siempre con su punto. */
static void decimal(char *o, double x, int32_t bits) {
    char b[64], cif[32], todas[20];
    int n, e = 0, i, neg, k = 0, sobra = 0, de = 0;
    uint64_t u;
    if (x != x) { strcpy(o, "NaN"); return; }
    if (x - x != 0) { strcpy(o, x < 0 ? "-inf" : "inf"); return; }
    memcpy(&u, &x, 8);
    neg = (int)(u >> 63);
    if (x != 0) de = cifras_de(x, todas, &sobra); else memset(todas, '0', sizeof todas);
    for (n = 1; n <= 17; n++) {
        double y;
        int sube;
        /* Se redondea a `n` cifras; justo a la mitad, a la par. */
        for (i = n + 1; i < 18 && todas[i] == '0'; i++) {}
        sube = todas[n] > '5' || (todas[n] == '5' && (i < 18 || sobra || (todas[n - 1] & 1)));
        memcpy(cif, todas, (size_t)n);
        e = de;
        for (i = n - 1; sube && i >= 0; i--) if (cif[i] == '9') cif[i] = '0'; else { cif[i]++; sube = 0; }
        if (sube) { cif[0] = '1'; e++; }                               /* (999 pasa a 100, y uno más de exponente) */
        sprintf(b, "%s%.*se%d", neg ? "-" : "", n, cif, e - n + 1);
        y = lee_decimal(b);
        if (bits == 32 ? (float)y == (float)x : y == x) break;
    }
    if (n > 17) n = 17;
    while (n > 1 && cif[n - 1] == '0') n--;
    if (neg) o[k++] = '-';
    if (x != 0 && (e < -5 || e >= 16)) {
        o[k++] = cif[0];
        if (n > 1) { o[k++] = '.'; memcpy(o + k, cif + 1, n - 1); k += n - 1; }
        sprintf(o + k, "e%d", e);
        return;
    }
    if (e < 0) { o[k++] = '0'; o[k++] = '.'; for (i = -1; i > e; i--) o[k++] = '0'; memcpy(o + k, cif, n); k += n; }
    else {
        for (i = 0; i <= e; i++) o[k++] = i < n ? cif[i] : '0';
        o[k++] = '.';
        if (n > e + 1) { memcpy(o + k, cif + e + 1, n - e - 1); k += n - e - 1; } else o[k++] = '0';
    }
    o[k] = 0;
}
void pacto_texto_empuja_flotante(Texto *t, double x, int32_t bits) { char b[64]; decimal(b, x, bits); pacto_texto_empuja(t, (uint8_t *)b, strlen(b)); }

/* Mete n veces el byte c en el byte `en` de un texto propio. */
static void rellena(Texto *t, uint64_t en, uint64_t n, int c) {
    uint64_t hay = t->len;
    if (t->cap < hay || t->cap - hay < n) {
        uint64_t cap = hay + n < hay ? ~(uint64_t)0 : hay + n;
        uint8_t *q = pacto_reserva(cap);
        if (hay) memcpy(q, t->ptr, (size_t)hay);
        if (t->cap) pacto_libera(t->ptr);
        t->ptr = q; t->cap = cap;
    }
    memmove(t->ptr + en + n, t->ptr + en, (size_t)(hay - en));
    memset(t->ptr + en, c, (size_t)n);
    t->len = hay + n;
}
/* Un número con n decimales; justo a la mitad, a la par. Un F64 no tiene más de 1.074: los demás son ceros. */
void pacto_texto_con_decimales(Texto *o, double x, uint64_t n) {
    char b[1400], *p = b + sizeof b;                                   /* (309 cifras, su punto, su signo y 1.074 decimales) */
    Grande g;
    uint64_t u, m;
    int d = n < 1074 ? (int)n : 1074, e, i, hay = 0;
    if (x != x) { *o = copia("NaN", 3); return; }
    if (x - x != 0) { *o = x < 0 ? copia("-inf", 4) : copia("inf", 3); return; }
    memcpy(&u, &x, 8);
    e = (int)(u >> 52 & 0x7ff);
    m = u & (((uint64_t)1 << 52) - 1);
    if (e) m |= (uint64_t)1 << 52; else e = 1;
    g.p[0] = (uint32_t)m; g.p[1] = (uint32_t)(m >> 32); g.n = g.p[1] ? 2 : g.p[0] != 0;
    /* Queda en `g` el entero que forman sus cifras, sin el punto. Si no tiene decimales, los ceros se ponen aparte. */
    if (e >= 1075) { corre(&g, e - 1075); for (; hay < d; hay++) *--p = '0'; }
    else { por_diez(&g, d); parte(&g, 1075 - e); }
    do {
        uint32_t c = entre(&g, 1000000000);
        for (i = 0; i < 9 && (g.n || c || hay <= d); i++, hay++, c /= 10) {
            if (d && hay == d) *--p = '.';
            *--p = (char)('0' + c % 10);
        }
    } while (g.n || hay <= d);
    if (u >> 63) *--p = '-';
    *o = copia(p, (uint64_t)(b + sizeof b - p));
    if (n > 1074) rellena(o, o->len, n - 1074, '0');
}
/* Un entero en base 16 ('x', o 'X' con las letras mayúsculas) o en base 2 ('b'), con su signo. */
void pacto_texto_en_base(Texto *o, int64_t v, int32_t sin_signo, int32_t letra) {
    char b[72], *p = b + sizeof b;
    int neg = !sin_signo && v < 0, paso = letra == 'b' ? 1 : 4;
    uint64_t n = neg ? 0 - (uint64_t)v : (uint64_t)v;
    do { *--p = (letra == 'X' ? "0123456789ABCDEF" : "0123456789abcdef")[n & ((1u << paso) - 1)]; n >>= paso; } while (n);
    if (neg) *--p = '-';
    *o = copia(p, (uint64_t)(b + sizeof b - p));
}
/* Rellena un texto hasta que tenga `ancho` letras: con espacios detrás ('<') o delante ('>'), o con ceros entre su signo y sus cifras ('0'). */
void pacto_texto_ajusta(Texto *t, uint64_t ancho, int32_t lado) {
    uint64_t i, hay = 0, signo = t->len && *t->ptr == '-';
    for (i = 0; i < t->len; i++) hay += (t->ptr[i] & 0xC0) != 0x80;
    if (hay >= ancho) return;
    if (lado == '<') rellena(t, t->len, ancho - hay, ' ');
    else if (lado == '0' && signo < t->len && isxdigit(t->ptr[signo])) rellena(t, signo, ancho - hay, '0');
    else rellena(t, 0, ancho - hay, ' ');
}

void pacto_print(const Texto *t) { if (t->len) escribe(t->ptr, (size_t)t->len); escribe("\n", 1); }
void pacto_print_entero(int64_t v, int32_t s) { char b[48], *p = entero(b, v, s); escribe(p, strlen(p)); escribe("\n", 1); }
void pacto_print_flotante(double x, int32_t bits) { char b[64]; decimal(b, x, bits); escribe(b, strlen(b)); escribe("\n", 1); }
void pacto_print_bool(int32_t v) { escribe(v ? "true\n" : "false\n", v ? 5 : 6); }

uint64_t pacto_texto_len_chars(const Texto *t) { uint64_t i, n = 0; for (i = 0; i < t->len; i++) n += (t->ptr[i] & 0xC0) != 0x80; return n; }
int32_t pacto_texto_cmp(const Texto *a, const Texto *b) {
    uint64_t n = a->len < b->len ? a->len : b->len;
    int r = n ? memcmp(a->ptr, b->ptr, (size_t)n) : 0;
    return r ? (r < 0 ? -1 : 1) : a->len < b->len ? -1 : a->len > b->len;
}
static const uint8_t *busca(const uint8_t *p, uint64_t n, const Texto *s) {
    if (!s->len) return p;
    for (; n >= s->len; p++, n--) if (*p == *s->ptr && !memcmp(p, s->ptr, (size_t)s->len)) return p;
    return 0;
}
int32_t pacto_texto_contains(const Texto *t, const Texto *s) { return !s->len || busca(t->ptr, t->len, s) != 0; }
int32_t pacto_texto_starts_with(const Texto *t, const Texto *s) { return !s->len || (t->len >= s->len && !memcmp(t->ptr, s->ptr, (size_t)s->len)); }
int32_t pacto_texto_ends_with(const Texto *t, const Texto *s) { return !s->len || (t->len >= s->len && !memcmp(t->ptr + (t->len - s->len), s->ptr, (size_t)s->len)); }
void pacto_texto_join(Texto *o, const Texto *l, const Texto *sep) {
    const Texto *t = (const Texto *)l->ptr;
    Texto j = { 0, 0, 0 };
    uint64_t i, n = l->len ? sep->len * (l->len - 1) : 0;
    for (i = 0; i < l->len; i++) n += t[i].len;
    if (n) {
        j.ptr = pacto_reserva(n); j.cap = n;
        for (i = 0; i < l->len; i++) { if (i) pacto_texto_empuja(&j, sep->ptr, sep->len); pacto_texto_empuja(&j, t[i].ptr, t[i].len); }
    }
    *o = j;
}

/* Cuántos bytes ocupa el espacio que empieza en p, o 0: los de ASCII y los de Unicode. */
static int espacio(const uint8_t *p, uint64_t n) {
    if (n && ((*p >= 9 && *p <= 13) || *p == ' ' || (*p >= 0x1c && *p <= 0x1f))) return 1;
    if (n >= 2 && *p == 0xC2 && (p[1] == 0x85 || p[1] == 0xA0)) return 2;
    if (n >= 3 && ((*p == 0xE1 && p[1] == 0x9A && p[2] == 0x80) || (*p == 0xE3 && p[1] == 0x80 && p[2] == 0x80) ||
                   (*p == 0xE2 && ((p[1] == 0x80 && ((p[2] >= 0x80 && p[2] <= 0x8A) || p[2] == 0xA8 || p[2] == 0xA9 || p[2] == 0xAF)) || (p[1] == 0x81 && p[2] == 0x9F))))) return 3;
    return 0;
}
static Texto recorta(const Texto *t) {
    const uint8_t *p = t->ptr;
    uint64_t n = t->len;
    int k;
    while (n && (k = espacio(p, n))) { p += k; n -= k; }
    while (n) {
        for (k = 1; k < 4 && (uint64_t)k < n && (p[n - k] & 0xC0) == 0x80; ) k++;
        if (espacio(p + n - k, k) != k) break;
        n -= k;
    }
    return vista(p, n);
}
void pacto_texto_trim(Texto *o, const Texto *t) { *o = recorta(t); }
/* A minúsculas y a mayúsculas: las letras de ASCII y las latinas de U+00C0 a U+00FE. Las demás se quedan como están. */
void pacto_texto_lower(Texto *o, const Texto *t) {
    uint64_t i;
    *o = copia(t->ptr, t->len);
    for (i = 0; i < o->len; i++) {
        uint8_t *c = o->ptr + i;
        if (*c >= 'A' && *c <= 'Z') *c += 32;
        else if (*c == 0xC3 && i + 1 < o->len) { c++; i++; if (*c >= 0x80 && *c <= 0x9E && *c != 0x97) *c += 32; }
    }
}
void pacto_texto_upper(Texto *o, const Texto *t) {
    uint64_t i;
    *o = copia(t->ptr, t->len);
    for (i = 0; i < o->len; i++) {
        uint8_t *c = o->ptr + i;
        if (*c >= 'a' && *c <= 'z') *c -= 32;
        else if (*c == 0xC3 && i + 1 < o->len) { c++; i++; if (*c >= 0xA0 && *c <= 0xBE && *c != 0xB7) *c -= 32; }
    }
}
void pacto_texto_split(Texto *o, const Texto *t, const Texto *s, uint32_t li, uint32_t co, const uint8_t *f, uint64_t fl) {
    Texto l = { 0, 0, 0 };
    const uint8_t *p = t->ptr, *q;
    uint64_t n = t->len;
    if (!s->len) trampa((const uint8_t *)"R0099", 5, "separador vacío", strlen("separador vacío"), li, co, f, fl);
    while (n >= s->len && (q = busca(p, n, s))) { empuja_en(&l, vista(p, q - p)); n -= q - p + s->len; p = q + s->len; }
    empuja_en(&l, vista(p, n));
    *o = l;
}
void pacto_texto_lines(Texto *o, const Texto *t) {
    Texto l = { 0, 0, 0 };
    const uint8_t *b = t->ptr;
    uint64_t i = 0, ini = 0, n = t->len;
    while (i < n) {
        int c = 0;
        if (b[i] == '\r' && i + 1 < n && b[i + 1] == '\n') c = 2;
        else if ((b[i] >= 10 && b[i] <= 13) || (b[i] >= 0x1c && b[i] <= 0x1e)) c = 1;
        else if (b[i] == 0xC2 && i + 1 < n && b[i + 1] == 0x85) c = 2;
        else if (b[i] == 0xE2 && i + 2 < n && b[i + 1] == 0x80 && (b[i + 2] == 0xA8 || b[i + 2] == 0xA9)) c = 3;
        if (c) { empuja_en(&l, vista(b + ini, i - ini)); i += c; ini = i; } else i++;
    }
    if (ini < n) empuja_en(&l, vista(b + ini, n - ini));
    *o = l;
}
int32_t pacto_texto_entero(const Texto *t, int64_t *o, uint32_t bits, int32_t signo) {
    Texto s = recorta(t);
    uint64_t i = 0, v = 0, mayor;
    int neg = 0;
    if (s.len && (*s.ptr == '-' || *s.ptr == '+')) { neg = *s.ptr == '-'; i = 1; }
    if (i == s.len || s.ptr[i] == '_' || s.ptr[s.len - 1] == '_') return 0;
    for (; i < s.len; i++) {
        uint8_t c = s.ptr[i];
        if (c == '_') { if (s.ptr[i - 1] == '_') return 0; continue; }
        if (c < '0' || c > '9') return 0;
        if (v > (UINT64_MAX - (c - '0')) / 10) return 0;
        v = v * 10 + (c - '0');
    }
    if (signo) mayor = ((uint64_t)1 << (bits - 1)) - 1 + neg;
    else mayor = neg ? 0 : UINT64_MAX >> (64 - bits);
    if (v > mayor) return 0;
    *o = neg ? (int64_t)(~v + 1) : (int64_t)v;
    return 1;
}
/* Las cifras que hay desde `k`, sin sus `_`, que solo valen entre dos: se añaden a `b`. Da si hay alguna. */
static int cifras(const Texto *t, uint64_t *k, char *b, size_t *n) {
    uint64_t de = *k;
    const uint8_t *p = t->ptr;
#define CIFRA(i) ((i) < t->len && p[i] >= '0' && p[i] <= '9')
    while (CIFRA(*k) || (*k > de && *k < t->len && p[*k] == '_' && CIFRA(*k - 1) && CIFRA(*k + 1))) { if (p[*k] != '_') b[(*n)++] = (char)p[*k]; ++*k; }
#undef CIFRA
    return *k > de;
}
int32_t pacto_texto_parse_float(const Texto *t, double *o) {
    Texto s = recorta(t);
    uint64_t k = 0;
    size_t n = 0;
    int hay;
    double x;
    char *b;
    if (!s.len) return 0;
    if (s.len > 0x7ffffff0 || !(b = malloc((size_t)s.len + 1))) sin_memoria();
    if (*s.ptr == '-' || *s.ptr == '+') b[n++] = (char)s.ptr[k++];
    hay = cifras(&s, &k, b, &n);
    if (k < s.len && s.ptr[k] == '.') { b[n++] = '.'; k++; hay |= cifras(&s, &k, b, &n); }
    if (hay && k < s.len && (s.ptr[k] == 'e' || s.ptr[k] == 'E')) {
        b[n++] = 'e'; k++;
        if (k < s.len && (s.ptr[k] == '-' || s.ptr[k] == '+')) b[n++] = (char)s.ptr[k++];
        hay = cifras(&s, &k, b, &n);
    }
    b[n] = 0;
    x = hay && k == s.len ? lee_decimal(b) : 0;
    free(b);
    if (!hay || k != s.len || x - x != 0) return 0;                    /* (uno tan grande que no cabe, tampoco) */
    *o = x;
    return 1;
}
void pacto_texto_bytes(const Texto *t, Texto *o) { *o = copia(t->ptr, t->len); }
/* Hasta dónde es UTF-8: `n` si lo es entero. En `mide`, cuántos bytes sobran ahí, o 0 si es que falta el final. */
static uint64_t hasta(const uint8_t *p, uint64_t n, int *mide) {
    uint64_t i = 0;
    while (i < n) {
        uint32_t c = p[i];
        int k = c < 0x80 ? 0 : c >= 0xC2 && c < 0xE0 ? 1 : (c & 0xF0) == 0xE0 ? 2 : c >= 0xF0 && c < 0xF5 ? 3 : -1, j;
        *mide = 1;
        if (k < 0) return i;
        for (j = 1; j <= k; j++) {
            uint32_t d, lo = 0x80, hi = 0xBF;
            *mide = 0;
            if (i + j >= n) return i;
            d = p[i + j];
            if (j == 1) { if (c == 0xE0) lo = 0xA0; if (c == 0xED) hi = 0x9F; if (c == 0xF0) lo = 0x90; if (c == 0xF4) hi = 0x8F; }
            *mide = j;
            if (d < lo || d > hi) return i;
        }
        i += k + 1;
    }
    return n;
}
int32_t pacto_bytes_utf8(const Texto *l, Texto *o) {
    int m;
    if (hasta(l->ptr, l->len, &m) != l->len) return 0;
    *o = copia(l->ptr, l->len);
    return 1;
}
/* Lo mismo con lo que ya no se usa más: su memoria pasa al otro. Si no es suya, se copia. */
void pacto_texto_bytes_suyos(Texto *t, Texto *o) { if (!t->cap) *o = copia(t->ptr, t->len); else { *o = *t; *t = vista(0, 0); } }
int32_t pacto_bytes_utf8_suyos(Texto *l, Texto *o) {
    int m;
    if (hasta(l->ptr, l->len, &m) != l->len) return 0;
    pacto_texto_bytes_suyos(l, o);
    return 1;
}

/* Con C: textos acabados en cero, y al revés. */
int32_t pacto_texto_con_cero(const Texto *t, Texto *o) {
    Texto c;
    if (t->len && memchr(t->ptr, 0, (size_t)t->len)) return 0;
    c.ptr = pacto_reserva(t->len + 1); c.len = c.cap = t->len + 1;
    if (t->len) memcpy(c.ptr, t->ptr, (size_t)t->len);
    c.ptr[t->len] = 0;
    *o = c;
    return 1;
}
int32_t pacto_texto_de_c_n(const uint8_t *p, uint64_t n, Texto *o) {
    Texto t = vista(p, n);
    if (n && (!p || n > 0x7fffffff)) return 0;
    return pacto_bytes_utf8(&t, o);
}
int32_t pacto_texto_de_c(const uint8_t *p, Texto *o) { return p ? pacto_texto_de_c_n(p, strlen((const char *)p), o) : 0; }

/* ---- las llaves: disco, consola y reloj ---- */

enum { BIEN = 0, NO_ESTA = 1, NEGADO = 2, INVALIDO = 3, LARGO = 1024 };
#if defined(__linux__)
#define AQUI "."
#else
#define AQUI ""                                                        /* (en un Amiga, la carpeta en la que se está) */
#endif

static int32_t falla(Texto *err) {
    const char *m = strerror(errno);
    if (errno == ENOENT) return NO_ESTA;
    *err = copia(m, strlen(m));
    return INVALIDO;
}
/* AmigaOS y MorphOS escriben los nombres con un byte por letra (ISO 8859-1), y Pacto, en UTF-8. */
#if defined(__linux__)
static int de_aqui(char *s) { (void)s; return 1; }
static Texto de_disco(const char *s) { return copia(s, strlen(s)); }
#else
/* Da 0 si lleva una letra que aquí no se puede escribir: no puede haber ningún fichero con ese nombre. */
static int de_aqui(char *s) {
    char *d = s;
    for (; *s; s++) {
        uint8_t c = (uint8_t)*s;
        if (c >= 0x80) { if (c > 0xC3) return 0; c = (uint8_t)(c << 6 | (*++s & 0x3F)); }
        *d++ = (char)c;
    }
    *d = 0;
    return 1;
}
static Texto de_disco(const char *s) {
    Texto t = { 0, 0, 0 };
    for (; *s; s++) {
        uint8_t c = (uint8_t)*s, b[2] = { (uint8_t)(0xC0 | c >> 6), (uint8_t)(0x80 | (c & 0x3F)) };
        if (c < 0x80) pacto_texto_empuja(&t, &c, 1); else pacto_texto_empuja(&t, b, 2);
    }
    return t;
}
#endif

/* Las carpetas de las llaves restringidas, desde aquella en la que se está. Una llave es su puesto; la 0 es la de siempre. */
static char *carpetas[64] = { "" };
static int cuantas_carpetas = 1;

/* La ruta que pide el programa, sin "." ni "..", en `s`, desde la carpeta en la que se está. */
static int32_t ruta8(int32_t llave, const Texto *t, char *s, Texto *err) {
    uint64_t i = 0;
    size_t k = strlen(carpetas[llave]), raiz = k;
    if (t->len && memchr(t->ptr, 0, (size_t)t->len)) { *err = copia("file name contained an unexpected NUL byte", 42); return INVALIDO; }
    if (k + 1 + t->len >= LARGO) { errno = ENAMETOOLONG; return falla(err); }
    if (t->len && *t->ptr == '/') return NEGADO;
    memcpy(s, carpetas[llave], k);
    while (i < t->len) {
        uint64_t j = i;
        while (j < t->len && t->ptr[j] != '/') j++;
        if (j - i == 2 && !memcmp(t->ptr + i, "..", 2)) {
            if (k == raiz) return NEGADO;
            while (k > raiz && s[--k] != '/') {}
        } else if (j > i && !(j - i == 1 && t->ptr[i] == '.')) {
#if !defined(__linux__)
            /* (un dispositivo o un volumen, y "*", que es la consola) */
            if (memchr(t->ptr + i, ':', (size_t)(j - i)) || (j - i == 1 && t->ptr[i] == '*')) return NEGADO;
#endif
            if (k) s[k++] = '/';
            memcpy(s + k, t->ptr + i, (size_t)(j - i));
            k += (size_t)(j - i);
        }
        i = j + 1;
    }
    s[k] = 0;
    return BIEN;
}
/* Lo mismo, con el nombre como lo tiene el disco. */
static int32_t ruta(int32_t llave, const Texto *t, char *s, Texto *err) {
    int32_t mal = ruta8(llave, t, s, err);
    if (!mal && !de_aqui(s)) return NO_ESTA;
    return mal;
}
int32_t pacto_restrict(int32_t llave, const Texto *r, uint32_t li, uint32_t co, const uint8_t *f, uint64_t fl) {
    static const char m[] = "restrict no puede salir de la carpeta de la llave";
    char s[LARGO + 1], *p;
    Texto err = { 0, 0, 0 };
    int i;
    /* (una ruta que no vale es una carpeta que no existe: se da una que no puede existir) */
    switch (ruta8(llave, r, s, &err)) {
        case NEGADO: trampa((const uint8_t *)"R0007", 5, m, sizeof m - 1, li, co, f, fl);
        case INVALIDO: pacto_texto_libera(&err); strcpy(s, "\001");
    }
    for (i = 0; i < cuantas_carpetas; i++) if (!strcmp(carpetas[i], s)) return i;
    if (cuantas_carpetas == 64 || !(p = malloc(strlen(s) + 1))) sin_memoria();
    carpetas[cuantas_carpetas] = strcpy(p, s);
    return cuantas_carpetas++;
}
/* `ruta_c`: la ruta entera de un fichero, para dársela a una biblioteca de C. El fichero puede no existir todavía. */
int32_t pacto_ruta_c(int32_t llave, const Texto *r, Texto *o, Texto *err) {
    static const char m[] = "la ruta no acaba en el nombre de un fichero";
    char s[LARGO + 1], e[2 * LARGO + 2], *b;
    struct stat st;
    int32_t mal = ruta(llave, r, s, err);
    size_t k = (size_t)r->len;
    if (mal) return mal;
    if (!k || r->ptr[k - 1] == '/' || (r->ptr[k - 1] == '.' && (k == 1 || r->ptr[k - 2] == '/' || (r->ptr[k - 2] == '.' && (k == 2 || r->ptr[k - 3] == '/'))))) {
        *err = copia(m, sizeof m - 1);
        return INVALIDO;
    }
    /* (el fichero puede faltar, pero su carpeta no: hay quien pregunta así si tiene que crearla) */
    if ((b = strrchr(s, '/'))) {
        *b = 0;
        mal = stat(s, &st) ? -1 : !S_ISDIR(st.st_mode);
        *b = '/';
        if (mal < 0) return falla(err);
        if (mal) { errno = ENOTDIR; return falla(err); }
    }
    if (!stat(s, &st) && S_ISDIR(st.st_mode)) { errno = EISDIR; return falla(err); }
#if defined(__amigaos4__) || defined(__MORPHOS__)
    if (!NameFromLock(((struct Process *)FindTask(0))->pr_CurrentDir, e, LARGO) || !AddPart(e, s, sizeof e)) { errno = ENOENT; return falla(err); }
#else
    if (!getcwd(e, LARGO)) return falla(err);
    strcat(strcat(e, "/"), s);
#endif
    *o = de_disco(e);
    return BIEN;
}
int32_t pacto_read_bytes(int32_t fd, const Texto *r, Texto *o, Texto *err) {
    char s[LARGO + 1];
    struct stat st;
    Texto t = { 0, 0, 0 };
    int32_t mal = ruta(fd, r, s, err);
    FILE *f;
    long n;
    if (mal) return mal;
    if (!stat(*s ? s : AQUI, &st) && S_ISDIR(st.st_mode)) { errno = EISDIR; return falla(err); }
    if (!(f = fopen(s, "rb"))) return falla(err);
    if (fseek(f, 0, SEEK_END) || (n = ftell(f)) < 0 || fseek(f, 0, SEEK_SET)) { mal = falla(err); fclose(f); return mal; }
    if (n) {
        t.ptr = pacto_reserva((uint64_t)n); t.cap = (uint64_t)n;
        t.len = fread(t.ptr, 1, (size_t)n, f);
        if (ferror(f)) { mal = falla(err); pacto_libera(t.ptr); fclose(f); return mal; }
        if (!t.len) { pacto_libera(t.ptr); t.ptr = 0; t.cap = 0; }
    }
    fclose(f);
    *o = t;
    return BIEN;
}
/* Un texto, con los saltos de línea de cualquier sistema hechos "\n". */
int32_t pacto_read_text(int32_t fd, const Texto *r, Texto *o, Texto *err) {
    Texto t = { 0, 0, 0 };
    int32_t mal = pacto_read_bytes(fd, r, &t, err);
    uint64_t i, k;
    int m;
    if (mal) return mal;
    if ((i = hasta(t.ptr, t.len, &m)) != t.len) {
        char b[80];
        if (m) sprintf(b, "invalid utf-8 sequence of %d bytes from index %lu", m, (unsigned long)i);
        else sprintf(b, "incomplete utf-8 byte sequence from index %lu", (unsigned long)i);
        pacto_texto_libera(&t);
        *err = copia(b, strlen(b));
        return INVALIDO;
    }
    for (i = k = 0; i < t.len; i++) {
        if (t.ptr[i] == '\r') { t.ptr[k++] = '\n'; if (i + 1 < t.len && t.ptr[i + 1] == '\n') i++; }
        else t.ptr[k++] = t.ptr[i];
    }
    t.len = k;
    *o = t;
    return BIEN;
}
int32_t pacto_write_text(int32_t fd, const Texto *r, const Texto *c, Texto *err) {
    char s[LARGO + 1];
    int32_t mal = ruta(fd, r, s, err);
    FILE *f;
    if (mal) return mal;
    if (!(f = fopen(s, "wb"))) return falla(err);
    mal = c->len && fwrite(c->ptr, 1, (size_t)c->len, f) != c->len;
    if (fclose(f) || mal) return falla(err);
    return BIEN;
}
static int menor(const void *a, const void *b) { return pacto_texto_cmp(a, b); }
int32_t pacto_list(int32_t fd, const Texto *r, Texto *o, Texto *err) {
    char s[LARGO + 1];
    Texto l = { 0, 0, 0 };
    int32_t mal = ruta(fd, r, s, err);
    struct dirent *e;
    DIR *d;
    if (mal) return mal;
    if (!(d = opendir(*s ? s : AQUI))) return falla(err);
    while ((e = readdir(d))) if (strcmp(e->d_name, ".") && strcmp(e->d_name, "..")) empuja_en(&l, de_disco(e->d_name));
    closedir(d);
    if (l.len) qsort(l.ptr, (size_t)l.len, sizeof(Texto), menor);
    *o = l;
    return BIEN;
}
int32_t pacto_read_line(Texto *o) {
    Texto t = { 0, 0, 0 }, u;
    int c, algo = 0;
    int32_t bien;
    fflush(stdout);
    while ((c = getchar()) != EOF) { uint8_t b = (uint8_t)c; algo = 1; if (c == '\n') break; pacto_texto_empuja(&t, &b, 1); }
    if (!algo) return 0;
    while (t.len && t.ptr[t.len - 1] == '\r') t.len--;
    bien = pacto_bytes_utf8(&t, &u);
#if !defined(__linux__)
    /* (lo que se escribe en la consola no viene en UTF-8) */
    if (!bien && !memchr(t.ptr, 0, (size_t)t.len)) { uint8_t z = 0; pacto_texto_empuja(&t, &z, 1); u = de_disco((char *)t.ptr); bien = 1; }
#endif
    pacto_texto_libera(&t);
    if (bien) *o = u;
    return bien;
}
int64_t pacto_now_ms(void) { struct timeval t; gettimeofday(&t, 0); return (int64_t)t.tv_sec * 1000 + t.tv_usec / 1000; }

/* `par for`: sin hilos, en orden. */
void pacto_par(void (*cuerpo)(const uint8_t *, uint64_t, uint64_t), const uint8_t *entorno, uint64_t desde, uint64_t n) { cuerpo(entorno, desde, desde + n); }

/* ---- el arranque ---- */

/* La pila: caben las 2000 llamadas anidadas de R0009, como en los hilos de par.rs. La del Shell es de 64 KB o menos, y al
   pasarse no hay aviso: se pisa lo que haya debajo. Cada sistema la pide a su manera. */
#if defined(__amigaos4__)
static const char __attribute__((used)) pila[] = "$STACK: 16777216";
#elif defined(__MORPHOS__)
unsigned long __stack = 16777216;
#endif

#if defined(__MORPHOS__)
/* Con la biblioteca de C de su gcc (-noixemul), un programa sin ningún destructor se queda colgado al salir, y con él la
   máquina. Uno que no hace nada lo evita. */
static void __attribute__((destructor, used)) fin(void) { __asm__ volatile (""); }
#endif

static char **opciones;
static int cuantas;
static const char *negada[32];
static int negadas;

/* La pila ya se pide arriba, y aquí nadie la agranda: por eso las llamadas anidadas siguen en 2000. */
int32_t pacto_en_su_pila(int32_t (*principal)(int32_t, char **), int32_t argc, char **argv) { return principal(argc, argv); }

int32_t pacto_arranque(int32_t argc, char **argv, const uint8_t *fuente, uint64_t fl, const uint8_t *archivo, uint64_t al) {
    const char *raiz = 0;
    int i = 1;
    pacto_fichero(0, archivo, al, fuente, fl);
    /* `--root CARPETA`, `--deny LLAVE` y `--allow LLAVE`, solo delante; lo que siga a `--` ya es del programa. */
    for (; i < argc; i += 2) {
        if (!strcmp(argv[i], "--")) { i++; break; }
        if (!strcmp(argv[i], "--root")) raiz = i + 1 < argc ? argv[i + 1] : "";
        else if (!strcmp(argv[i], "--deny")) {
            if (negadas == 32) { fputs("sobran --deny\n", stderr); exit(2); }     /* (callarlo dejaría pasar una llave) */
            if (i + 1 < argc) negada[negadas++] = argv[i + 1];
        }
        else if (strcmp(argv[i], "--allow")) break;
    }
    if (i > argc) i = argc;
    if (raiz && chdir(raiz)) { fprintf(stderr, "no puedo abrir la carpeta %s\n", raiz); exit(2); }
    opciones = argv + i;
    cuantas = argc > i ? argc - i : 0;
    return 0;
}
void pacto_opciones(Texto *o) { Texto l = { 0, 0, 0 }; int i; for (i = 0; i < cuantas; i++) empuja_en(&l, copia(opciones[i], strlen(opciones[i]))); *o = l; }
void pacto_sin_opciones(void) { if (cuantas) { fprintf(stderr, "este programa no recibe opciones, y sobra '%s'\n", opciones[0]); exit(2); } }
/* Lanzar programas y abrir puertas, nunca: aquí no se sabe. */
int32_t pacto_negada(const uint8_t *k, uint64_t kl) {
    int i;
    for (i = 0; i < negadas; i++) if (strlen(negada[i]) == kl && !memcmp(k, negada[i], (size_t)kl)) return 1;
    return (kl == 3 && !memcmp(k, "Run", 3)) || (kl == 6 && !memcmp(k, "Listen", 6));
}
