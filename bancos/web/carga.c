// Pide lo mismo sin parar por muchas conexiones a la vez: cada una pide, espera la respuesta entera y vuelve a pedir.
// carga PUERTA RUTA CONEXIONES SEGUNDOS HILOS -> peticiones por segundo, y la mitad y el 99 % en microsegundos.
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <netinet/tcp.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>

enum { TOPE = 200000 };
typedef struct { int f; long falta, t; int k; char cabeza[1024]; } Con;
typedef struct { pthread_t h; int n; long hechas, mal; unsigned veces[TOPE]; } Hilo;

static int puerta, segundos;
static char pide[1024];

static long ahora(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1000000000L + t.tv_nsec;
}

static void manda(Con *c) {
    c->k = 0;
    c->falta = -1;
    c->t = ahora();
    if (send(c->f, pide, strlen(pide), MSG_NOSIGNAL) != (long)strlen(pide)) { perror("send"); exit(1); }
}

static void *trabaja(void *p) {
    Hilo *h = p;
    int ep = epoll_create1(0), si = 1;
    Con *cs = calloc(h->n, sizeof(Con));
    struct sockaddr_in a = {.sin_family = AF_INET, .sin_port = htons(puerta), .sin_addr.s_addr = htonl(INADDR_LOOPBACK)};
    for (int i = 0; i < h->n; i++) {
        cs[i].f = socket(AF_INET, SOCK_STREAM, 0);
        if (connect(cs[i].f, (void *)&a, sizeof a)) { perror("connect"); exit(1); }
        setsockopt(cs[i].f, IPPROTO_TCP, TCP_NODELAY, &si, sizeof si);
        struct epoll_event e = {.events = EPOLLIN, .data.ptr = &cs[i]};
        epoll_ctl(ep, EPOLL_CTL_ADD, cs[i].f, &e);
    }
    long fin = ahora() + segundos * 1000000000L;
    for (int i = 0; i < h->n; i++) manda(&cs[i]);
    static __thread char b[1 << 18];
    struct epoll_event ev[256];
    while (ahora() < fin) {
        int k = epoll_wait(ep, ev, 256, 100);
        for (int i = 0; i < k; i++) {
            Con *c = ev[i].data.ptr;
            long x = recv(c->f, b, sizeof b, 0);
            if (x <= 0) { fprintf(stderr, "se ha cerrado una conexión\n"); exit(1); }
            if (c->falta < 0) {
                long cabe = (long)sizeof c->cabeza - 1 - c->k, n = x < cabe ? x : cabe;
                memcpy(c->cabeza + c->k, b, n);
                c->cabeza[c->k + n] = 0;
                char *f = strstr(c->cabeza, "\r\n\r\n"), *l = strcasestr(c->cabeza, "content-length:");
                if (!f || !l) { c->k += n; continue; }
                if (strncmp(c->cabeza, "HTTP/1.1 200", 12)) h->mal++;
                c->falta = atol(l + 15) - (x - (f + 4 - c->cabeza - c->k));
            } else c->falta -= x;
            if (c->falta < 0) { fprintf(stderr, "ha llegado de más\n"); exit(1); }
            if (c->falta) continue;
            long us = (ahora() - c->t) / 1000;
            h->veces[us < TOPE ? us : TOPE - 1]++;
            h->hechas++;
            manda(c);
        }
    }
    return NULL;
}

int main(int n, char **v) {
    if (n != 6) return 2;
    puerta = atoi(v[1]);
    segundos = atoi(v[4]);
    int conexiones = atoi(v[3]), hilos = atoi(v[5]);
    if (hilos > conexiones) hilos = conexiones;
    snprintf(pide, sizeof pide, "GET %s HTTP/1.1\r\nHost: localhost:%d\r\nUser-Agent: carga\r\nAccept: */*\r\n\r\n", v[2], puerta);
    Hilo *h = calloc(hilos, sizeof(Hilo));
    for (int i = 0; i < hilos; i++) {
        h[i].n = conexiones / hilos + (i < conexiones % hilos);
        pthread_create(&h[i].h, NULL, trabaja, &h[i]);
    }
    long hechas = 0, mal = 0, van = 0, mitad = -1, casi = -1;
    for (int i = 0; i < hilos; i++) { pthread_join(h[i].h, NULL); hechas += h[i].hechas; mal += h[i].mal; }
    for (int us = 0; us < TOPE; us++) {
        for (int i = 0; i < hilos; i++) van += h[i].veces[us];
        if (mitad < 0 && van * 2 >= hechas) mitad = us;
        if (casi < 0 && van * 100 >= hechas * 99) casi = us;
    }
    printf("%ld %ld %ld\n", hechas / segundos, mitad, casi);
    if (mal) { fprintf(stderr, "%ld respuestas no son un 200\n", mal); return 1; }
}
