// Lo mismo que ejemplos/web.pacto, en C y con un hilo: recoge lo que ha llegado con epoll, contesta y vuelve a empezar.
// Los ficheros se leen del disco en cada petición, sin poder salir de la carpeta, y el JSON de las notas se escribe cada vez.
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <linux/openat2.h>
#include <netinet/tcp.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <strings.h>
#include <sys/epoll.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

enum { CABEZA = 16384, CUERPO = 1 << 20, NOTAS = 1000 };

typedef struct { char *p; size_t n, cap; } Bytes;
typedef struct { Bytes entra, sale; size_t salido; bool cierra; } Con;

static Con *cons[65536];
static char *notas[NOTAS];
static int n_notas, carpeta, ep;
static char hoy[64];

static void pon(Bytes *b, const void *p, size_t n) {
    if (b->n + n > b->cap) {
        b->cap = (b->n + n) * 2;
        b->p = realloc(b->p, b->cap);
        if (!b->p) abort();
    }
    memcpy(b->p + b->n, p, n);
    b->n += n;
}
static void pon_t(Bytes *b, const char *t) { pon(b, t, strlen(t)); }

static const char *frase(int c) {
    switch (c) {
    case 200: return "OK";
    case 201: return "Created";
    case 400: return "Bad Request";
    case 404: return "Not Found";
    case 405: return "Method Not Allowed";
    case 409: return "Conflict";
    case 413: return "Content Too Large";
    default: return "Request Header Fields Too Large";
    }
}

static void contesta(Con *c, int codigo, const char *tipo, const char *cuerpo, size_t n, bool head) {
    char t[512];
    int k = snprintf(t, sizeof t, "HTTP/1.1 %d %s\r\nContent-Type: %s\r\nDate: %s\r\nContent-Length: %zu\r\n%s\r\n",
                     codigo, frase(codigo), tipo, hoy, n, c->cierra ? "Connection: close\r\n" : "");
    pon(&c->sale, t, k);
    if (!head) pon(&c->sale, cuerpo, n);
}
static void texto(Con *c, int codigo, const char *t, bool head) { contesta(c, codigo, "text/plain; charset=utf-8", t, strlen(t), head); }

static const char *tipo(const char *ruta) {
    static const char *const t[][2] = {{"html", "text/html; charset=utf-8"}, {"css", "text/css; charset=utf-8"}, {"js", "text/javascript; charset=utf-8"},
        {"txt", "text/plain; charset=utf-8"}, {"json", "application/json"}, {"svg", "image/svg+xml"}, {"png", "image/png"}, {"jpg", "image/jpeg"}};
    const char *p = strrchr(ruta, '.');
    for (size_t i = 0; p && i < sizeof t / sizeof *t; i++) if (!strcmp(p + 1, t[i][0])) return t[i][1];
    return "application/octet-stream";
}

static int hexa(int c) { return c >= '0' && c <= '9' ? c - '0' : (c | 32) >= 'a' && (c | 32) <= 'f' ? (c | 32) - 'a' + 10 : -1; }

static void fichero(Con *c, const char *r, size_t n, bool head) {
    char ruta[CABEZA + 16];
    size_t k = 0;
    for (size_t i = 1; i < n; i++) {
        int x = (unsigned char)r[i];
        if (x == '%') {
            int a = i + 2 < n ? hexa(r[i + 1]) : -1, b = i + 2 < n ? hexa(r[i + 2]) : -1;
            if (a < 0 || b < 0 || (x = a * 16 + b) == '/' || x == '\\' || x < 32) goto nada;
            i += 2;
        }
        if (x == '.' && (k == 0 || ruta[k - 1] == '/')) goto nada;
        ruta[k++] = x;
    }
    if (k == 0 || ruta[k - 1] == '/') { memcpy(ruta + k, "index.html", 10); k += 10; }
    ruta[k] = 0;
    struct open_how como = {.flags = O_RDONLY | O_CLOEXEC, .resolve = RESOLVE_BENEATH};
    int f = syscall(SYS_openat2, carpeta, ruta, &como, sizeof como);
    if (f < 0) goto nada;
    struct stat s;
    if (fstat(f, &s) || !S_ISREG(s.st_mode)) { close(f); goto nada; }
    char *b = malloc(s.st_size + 1);
    ssize_t va = 0, x;
    while (va < s.st_size && (x = read(f, b + va, s.st_size - va)) > 0) va += x;
    close(f);
    contesta(c, 200, tipo(ruta), b, va, head);
    free(b);
    return;
nada:
    texto(c, 404, "aquí no hay nada\n", head);
}

static void ensena(Con *c, bool head) {
    Bytes j = {0};
    pon(&j, "[", 1);
    for (int i = 0; i < n_notas; i++) {
        pon_t(&j, i ? ",\n \"" : "\n \"");
        for (const char *p = notas[i]; *p; p++) {
            unsigned char x = *p;
            char e[8];
            if (x == '"' || x == '\\') { e[0] = '\\'; e[1] = x; pon(&j, e, 2); }
            else if (x < 32) pon(&j, e, snprintf(e, sizeof e, "\\u%04x", x));
            else pon(&j, p, 1);
        }
        pon(&j, "\"", 1);
    }
    pon_t(&j, n_notas ? "\n]" : "]");
    contesta(c, 200, "application/json", j.p, j.n, head);
    free(j.p);
}

static void apunta(Con *c, const char *t, size_t n) {
    while (n && strchr(" \t\r\n", t[0])) t++, n--;
    while (n && strchr(" \t\r\n", t[n - 1])) n--;
    if (!n || n > 500) { texto(c, 400, "una nota tiene de 1 a 500 letras\n", false); return; }
    if (n_notas == NOTAS) { texto(c, 409, "no caben más notas\n", false); return; }
    notas[n_notas++] = strndup(t, n);
    texto(c, 201, "apuntada\n", false);
}

static void mal(Con *c, int codigo) { c->cierra = true; texto(c, codigo, frase(codigo), false); }

// Las cabeceras se miran una a una, como en Pacto. Da cuánto ocupa la petición, o 0 si no está entera.
static size_t una(Con *c, char *b, size_t n) {
    char *fin = memmem(b, n, "\r\n\r\n", 4);
    if (!fin) { if (n > CABEZA) mal(c, 431); return 0; }
    size_t cabeza = fin + 4 - b;
    char *l = memchr(b, '\r', cabeza), *a = memchr(b, ' ', l - b), *d = a ? memchr(a + 1, ' ', l - a - 1) : NULL;
    if (!d || a == b || a[1] != '/' || l - d != 9 || memcmp(d + 1, "HTTP/1.", 7)) { mal(c, 400); return 0; }
    if (d[8] == '0') c->cierra = true;
    size_t largo = 0;
    int sitios = 0, largos = 0;
    for (char *p = l + 2; p < fin + 2;) {
        char *e = memchr(p, '\r', fin + 4 - p), *k = memchr(p, ':', e - p);
        if (!k || k == p || e[1] != '\n') { mal(c, 400); return 0; }
        for (char *x = p; x < k; x++) if (*x <= ' ' || *x == 127) { mal(c, 400); return 0; }
        char *v = k + 1;
        while (v < e && (*v == ' ' || *v == '\t')) v++;
        if (k - p == 4 && !strncasecmp(p, "host", 4)) sitios++;
        else if (k - p == 14 && !strncasecmp(p, "content-length", 14)) {
            largos++;
            for (char *x = v; x < e; x++) { if (*x < '0' || *x > '9') { mal(c, 400); return 0; } if (largo <= CUERPO) largo = largo * 10 + (*x - '0'); }
        } else if (k - p == 17 && !strncasecmp(p, "transfer-encoding", 17)) { mal(c, 400); return 0; }
        else if (k - p == 10 && !strncasecmp(p, "connection", 10) && e - v == 5 && !strncasecmp(v, "close", 5)) c->cierra = true;
        p = e + 2;
    }
    if (largos > 1 || sitios > 1 || (!sitios && d[8] != '0')) { mal(c, 400); return 0; }
    if (largo > CUERPO) { mal(c, 413); return 0; }
    if (n < cabeza + largo) return 0;
    char *q = memchr(a + 1, '?', d - a - 1);
    size_t r = (q ? q : d) - a - 1, m = a - b;
    bool head = m == 4 && !memcmp(b, "HEAD", 4), get = head || (m == 3 && !memcmp(b, "GET", 3)), post = m == 4 && !memcmp(b, "POST", 4);
    bool de_notas = r == 6 && !memcmp(a + 1, "/notas", 6);
    if (de_notas && post) apunta(c, b + cabeza, largo);
    else if (!get) texto(c, 405, "eso no se puede hacer aquí\n", false);
    else if (de_notas) ensena(c, head);
    else fichero(c, a + 1, r, head);
    return cabeza + largo;
}

static void suelta(int f) {
    free(cons[f]->entra.p);
    free(cons[f]->sale.p);
    free(cons[f]);
    cons[f] = NULL;
    close(f);
}

static bool manda(int f, Con *c) {
    while (c->salido < c->sale.n) {
        ssize_t k = send(f, c->sale.p + c->salido, c->sale.n - c->salido, MSG_NOSIGNAL);
        if (k < 0) {
            if (errno != EAGAIN) return false;
            struct epoll_event e = {.events = EPOLLIN | EPOLLOUT, .data.fd = f};
            epoll_ctl(ep, EPOLL_CTL_MOD, f, &e);
            return true;
        }
        c->salido += k;
    }
    c->sale.n = c->salido = 0;
    return !c->cierra;
}

int main(int n, char **v) {
    if (n != 3) return 2;
    carpeta = open(v[2], O_PATH | O_DIRECTORY);
    int oye = socket(AF_INET, SOCK_STREAM | SOCK_NONBLOCK, 0), si = 1;
    setsockopt(oye, SOL_SOCKET, SO_REUSEADDR, &si, sizeof si);
    struct sockaddr_in a = {.sin_family = AF_INET, .sin_port = htons(atoi(v[1])), .sin_addr.s_addr = htonl(INADDR_LOOPBACK)};
    if (carpeta < 0 || bind(oye, (void *)&a, sizeof a) || listen(oye, 1024)) { perror("web"); return 1; }
    ep = epoll_create1(0);
    struct epoll_event e = {.events = EPOLLIN, .data.fd = oye}, ev[1024];
    epoll_ctl(ep, EPOLL_CTL_ADD, oye, &e);
    static char b[65536];
    for (;;) {
        int k = epoll_wait(ep, ev, 1024, 1000);
        time_t t = time(NULL);
        struct tm g;
        strftime(hoy, sizeof hoy, "%a, %d %b %Y %H:%M:%S GMT", gmtime_r(&t, &g));
        for (int i = 0; i < k; i++) {
            int f = ev[i].data.fd;
            if (f == oye) {
                while ((f = accept4(oye, NULL, NULL, SOCK_NONBLOCK)) >= 0) {
                    setsockopt(f, IPPROTO_TCP, TCP_NODELAY, &si, sizeof si);
                    cons[f] = calloc(1, sizeof(Con));
                    e = (struct epoll_event){.events = EPOLLIN, .data.fd = f};
                    epoll_ctl(ep, EPOLL_CTL_ADD, f, &e);
                }
                continue;
            }
            Con *c = cons[f];
            if (ev[i].events & (EPOLLIN | EPOLLHUP | EPOLLERR)) {
                ssize_t x = recv(f, b, sizeof b, 0);
                if (x == 0 || (x < 0 && errno != EAGAIN)) { suelta(f); continue; }
                if (x > 0) pon(&c->entra, b, x);
                size_t va = 0, u;
                while (va < c->entra.n && !c->cierra && (u = una(c, c->entra.p + va, c->entra.n - va))) va += u;
                memmove(c->entra.p, c->entra.p + va, c->entra.n - va);
                c->entra.n -= va;
            }
            if (!manda(f, c)) suelta(f);
        }
    }
}
