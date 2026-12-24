#include <stdint.h>
typedef struct Caja Caja;
int32_t uno(int64_t a) { return (int32_t)a; }
uint32_t sin_signo(void) { return 1; }
void dos(int a, int b) { (void)a; (void)b; }
int varios(const char *f, ...) { return f != 0; }
void cierra(Caja *c) { (void)c; }
double real(float *x) { return *x; }
typedef const char *Fijo;
void pisa(char *s) { s[0] = 'X'; }
void pisa_lista(int64_t *const p, void *q) { p[0] = 0; (void)q; }
void lee(const char *s, char const *t, Fijo u, const void *v, const int64_t *const p) { (void)s; (void)t; (void)u; (void)v; (void)p; }
