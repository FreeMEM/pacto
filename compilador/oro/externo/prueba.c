// Un poco de C con cada tipo que cruza (F7.1).
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct Caja { int32_t v; } Caja;

int8_t p_i8(int8_t a, uint8_t b) { return (int8_t)(a - b); }
uint16_t p_u16(uint16_t a, int16_t b) { return (uint16_t)(a + b); }
int32_t p_i32(int32_t a) { return -a; }
uint64_t p_u64(uint64_t a, int64_t b) { return a + (uint64_t)b; }
float p_f32(float a) { return a * 0.5f; }
double p_f64(double a, float b) { return a + b; }
bool p_no(bool a) { return !a; }
void p_doble(int64_t *x, bool *b, double *d) { *x *= 2; *b = !*b; *d /= 2; }

static int abiertas = 0;
Caja *caja_abre(int32_t v) {
    if (v < 0) return NULL;
    Caja *c = malloc(sizeof *c);
    c->v = v;
    abiertas++;
    return c;
}
int caja_abre_en(int32_t v, Caja **c) { *c = caja_abre(v); return *c ? 0 : 1; }
int32_t caja_valor(const Caja *c) { return c->v; }
int32_t caja_valor_o(const Caja *c, int32_t otro) { return c ? c->v : otro; }
void caja_pon(Caja *c, int32_t v) { c->v = v; }
int caja_cierra(Caja *c) { if (c) { free(c); abiertas--; } return 0; }
int cajas_abiertas(void) { return abiertas; }

int64_t suma_bytes(const uint8_t *p, uint64_t n) { int64_t s = 0; for (uint64_t i = 0; i < n; i++) s += p[i]; return s; }
int64_t suma_enteros(const int64_t *p, uint64_t n) { int64_t s = 0; for (uint64_t i = 0; i < n; i++) s += p[i]; return s; }
void llena(float *p, uint64_t n) { for (uint64_t i = 0; i < n; i++) p[i] = (float)i / 2; }
uint64_t largo_c(const char *s) { return strlen(s); }
const char *saluda(int n) { return n == 0 ? NULL : n == 1 ? "hola, ¿qué tal?" : "\xff\xfe"; }
const char *con_nulo(void) { return "a\0b"; }
