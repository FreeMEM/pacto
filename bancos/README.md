# bancos/: Pacto compilado contra C y Rust

Cuatro pruebas, cada una escrita cuatro veces:

- **Pacto**: el programa tal como lo escribiría la IA, compilado con `pacto build` y con todas sus
  comprobaciones: desbordamiento en cada operación, índices, contratos y R0009.
- **C**: el mismo algoritmo y las mismas estructuras (listas que crecen, textos con su propia copia),
  con `clang -O2`. La meta de F2 es que Pacto no pase de 1,25 veces este tiempo.
- **C afinado**: lo que haría una persona que optimiza a mano, sin copias ni reservas. Sirve de techo.
- **Rust**: código idiomático con `rustc -O`.

| Prueba | Qué hace |
|---|---|
| `csv/` | Suma los importes de un CSV de 1 000 000 líneas, con una línea mala de cada 1000 (`lines`, `split`, `trim` y `parse_int`). |
| `ordenar/` | Ordena 200 000 registros `{nombre: Text, importe: U64}` por importe, con una ordenación por mezcla escrita a mano (0.1 no trae `sort`). |
| `palabras/` | Cuenta cuántas de 200 000 líneas contienen cada una de 50 palabras. |
| `mandel/` | Cálculo numérico en `F64`: cuenta los puntos de una malla de 1200 × 800 que no escapan del conjunto de Mandelbrot en 500 vueltas. Las cuatro versiones hacen las mismas operaciones IEEE en el mismo orden (el C, con `-ffp-contract=off`), así que dan el mismo número; C afinado lleva dos puntos a la vez. |

```
bancos/datos.sh        # genera bancos/datos/ (siempre los mismos datos; fuera de git)
bancos/medir.sh [N]    # compila todo, comprueba que las cuatro versiones dan lo mismo,
                       # mide la mediana de N ejecuciones (5 por defecto) y escribe RESULTADOS.md
```

`medir.sh` necesita `clang`, `rustc` y `cargo`. Los binarios quedan en `bancos/bin/` (fuera de git).

`bancos/web.sh` mide aparte el servidor web de ejemplo, `ejemplos/web.pacto`, contra uno igual en C (`web/web.c`), con un
programa que le pide lo mismo sin parar (`web/carga.c`), y escribe `web/RESULTADOS.md`. Hace falta `curl`.
