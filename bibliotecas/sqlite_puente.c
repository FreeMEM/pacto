// Lo que la cabecera de SQLite da como macro o con argumentos variables, para bibliotecas/sqlite.pacto.
#include <sqlite3.h>
#include <stdint.h>

// SQLITE_TRANSIENT: SQLite copia el texto antes de volver, así que no guarda punteros de Pacto.
int32_t pacto_sqlite_texto(sqlite3_stmt *s, int32_t i, const uint8_t *p, uint64_t n) {
    return sqlite3_bind_text64(s, i, (const char *)p, n, SQLITE_TRANSIENT, SQLITE_UTF8);
}

// Cierra lo que se escapa de la carpeta de la llave: sin ATTACH ni VACUUM INTO, sin extensiones, y sin fiarse del
// esquema de un fichero ajeno.
int32_t pacto_sqlite_encierra(sqlite3 *db) {
    sqlite3_limit(db, SQLITE_LIMIT_ATTACHED, 0);
    int r = sqlite3_db_config(db, SQLITE_DBCONFIG_ENABLE_LOAD_EXTENSION, 0, (int *)0);
    if (r == SQLITE_OK) r = sqlite3_db_config(db, SQLITE_DBCONFIG_DEFENSIVE, 1, (int *)0);
    if (r == SQLITE_OK) r = sqlite3_db_config(db, SQLITE_DBCONFIG_TRUSTED_SCHEMA, 0, (int *)0);
    if (r == SQLITE_OK) r = sqlite3_busy_timeout(db, 5000);
    return r;
}
