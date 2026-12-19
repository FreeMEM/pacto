// Afinado a mano: reservas de una vez, la clave copiada junto al índice para no saltar a los registros al
// comparar, y los nombres en un solo bloque.
#include <stdio.h>
#include <stdlib.h>

typedef struct { unsigned long long clave, indice; } Par;

int main(void) {
    enum { N = 200000 };
    unsigned long long *importe = malloc(N * sizeof *importe);
    unsigned *nombre = malloc(N * sizeof *nombre);
    unsigned long long x = 12345;
    for (int i = 0; i < N; i++) {
        x = x * 48271 % 2147483647;
        nombre[i] = x % 100000;
        importe[i] = x % 1000000;
    }
    Par *a = malloc(N * sizeof *a), *b = malloc(N * sizeof *b);
    for (int k = 0; k < N; k++) a[k] = (Par){ importe[k], k };
    for (int ancho = 1; ancho < N; ancho *= 2) {
        for (int izq = 0; izq < N; izq += 2 * ancho) {
            int medio = izq + ancho < N ? izq + ancho : N;
            int der = izq + 2 * ancho < N ? izq + 2 * ancho : N;
            int i = izq, j = medio, k = izq;
            while (i < medio && j < der) b[k++] = a[i].clave <= a[j].clave ? a[i++] : a[j++];
            while (i < medio) b[k++] = a[i++];
            while (j < der) b[k++] = a[j++];
        }
        Par *t = a;
        a = b;
        b = t;
    }
    unsigned long long control = 0;
    for (int k = 0; k < N; k++) control += (unsigned long long)(k + 1) * a[k].clave;
    printf("n%u\nn%u\n%llu\n", nombre[a[0].indice], nombre[a[N - 1].indice], control);
    return 0;
}
