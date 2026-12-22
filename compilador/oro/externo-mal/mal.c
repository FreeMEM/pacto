#include <stdint.h>
typedef struct Caja Caja;
int32_t uno(int64_t a) { return (int32_t)a; }
uint32_t sin_signo(void) { return 1; }
void dos(int a, int b) { (void)a; (void)b; }
int varios(const char *f, ...) { return f != 0; }
void cierra(Caja *c) { (void)c; }
double real(float *x) { return *x; }
