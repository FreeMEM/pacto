#!/usr/bin/env bash
# Guarda lo que el prototipo de Python responde a cada programa de prueba: los "oros" con los que se compara el
# compilador en Rust (compilador/pacto/tests/paridad.rs). Se lanza una vez, desde cualquier sitio, mientras el
# prototipo exista; en F4 se borra junto con él y los oros quedan como referencia.
#
# casos/<programa>/<orden>/ guarda: args (un argumento por línea; @RAIZ_F14 es la carpeta con enlaces de f14),
# entrada (lo que se da por teclado, si hay), stdout, stderr y codigo.
set -euo pipefail
cd "$(dirname "$0")/../.."
ORO=compilador/oro/casos
rm -rf "$ORO"
mkdir -p "$ORO"

# La carpeta de f14, igual que la monta probar.py: datos/puerta lleva fuera, datos/dentro sigue dentro.
RAIZ_F14=$(mktemp -d)
trap 'rm -rf "$RAIZ_F14"' EXIT
mkdir -p "$RAIZ_F14/datos/sub" "$RAIZ_F14/fuera"
printf 'contenido secreto' > "$RAIZ_F14/fuera/secreto.txt"
printf 'hola' > "$RAIZ_F14/datos/sub/nota.txt"
ln -s ../fuera "$RAIZ_F14/datos/puerta"
ln -s sub "$RAIZ_F14/datos/dentro"

# guardar <programa> <orden> <entrada> <args...>
guardar() {
    local prog=$1 orden=$2 entrada=$3; shift 3
    local dir="$ORO/${prog//\//__}/$orden"
    mkdir -p "$dir"
    printf '%s\n' "$@" > "$dir/args"
    local real=("${@//@RAIZ_F14/$RAIZ_F14}")
    if [ -n "$entrada" ]; then printf '%s' "$entrada" > "$dir/entrada"; fi
    local codigo=0
    printf '%s' "$entrada" | python3 -m pacto "${real[@]}" > "$dir/stdout" 2> "$dir/stderr" || codigo=$?
    echo "$codigo" > "$dir/codigo"
}

for p in ejemplos/*.pacto fallos/*.pacto compilador/oro/extra/*.pacto; do
    raiz=.
    [[ $p == *f14_* ]] && raiz=@RAIZ_F14
    guardar "$p" check "" check "$p"
    guardar "$p" check_json "" check "$p" --json
    guardar "$p" resumen "" resumen "$p"
    guardar "$p" explica "" explica "$p"
    guardar "$p" modelo "" modelo "$p"
    guardar "$p" traza "" traza "$p" --root "$raiz" --limite 2
    guardar "$p" run "" run "$p" --root "$raiz" --limite 2
    guardar "$p" run_json "" run "$p" --json --root "$raiz" --limite 2
done

# Con teclado y con llaves negadas.
guardar ejemplos/saludo.pacto traza_stdin $'Francisco\n' traza ejemplos/saludo.pacto --root . --limite 2 --stdin
guardar ejemplos/saludo.pacto run_stdin $'Francisco\n' run ejemplos/saludo.pacto --root . --limite 2
p=compilador/oro/extra/r0007_negada.pacto
guardar "$p" run_deny "" run "$p" --root . --deny FsRead
guardar "$p" traza_deny "" traza "$p" --root . --deny FsRead
guardar "$p" run_json_deny "" run "$p" --json --root . --deny FsRead

echo "$(ls "$ORO" | wc -l) programas, $(find "$ORO" -name codigo | wc -l) órdenes guardadas en $ORO"
