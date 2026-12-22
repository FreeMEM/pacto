#include <inttypes.h>
#include <sqlite3.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#define OK(x) do { int r = (x); if (r != SQLITE_OK && r != SQLITE_DONE && r != SQLITE_ROW) { fprintf(stderr, "%d: %s\n", __LINE__, sqlite3_errmsg(db)); return 1; } } while (0)
int main(int argc, char **argv) {
    sqlite3 *db; sqlite3_stmt *s;
    OK(sqlite3_open(argc > 1 ? argv[1] : "banco.db", &db));
    OK(sqlite3_exec(db, "drop table if exists t; create table t (n integer, s text); begin", 0, 0, 0));
    OK(sqlite3_prepare_v2(db, "insert into t values (?, ?)", -1, &s, 0));
    for (int64_t i = 0; i < 1000000; i++) {
        sqlite3_reset(s);
        OK(sqlite3_bind_int64(s, 1, i));
        OK(sqlite3_bind_text(s, 2, "una fila cualquiera", -1, SQLITE_TRANSIENT));
        OK(sqlite3_step(s));
    }
    sqlite3_finalize(s);
    OK(sqlite3_exec(db, "commit", 0, 0, 0));
    OK(sqlite3_prepare_v2(db, "select n, s from t", -1, &s, 0));
    int64_t suma = 0; uint64_t bytes = 0;
    while (sqlite3_step(s) == SQLITE_ROW) {
        suma += sqlite3_column_int64(s, 0);
        char *t = strdup((const char *)sqlite3_column_text(s, 1));
        bytes += strlen(t);
        free(t);
    }
    printf("%" PRId64 " %" PRIu64 "\n", suma, bytes);
    sqlite3_finalize(s);
    return sqlite3_close(db);
}
