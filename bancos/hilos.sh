#!/bin/bash
# Mide `par for` con 1, 2, 4… hilos: mandel contra C con OpenMP, y textos (reserva memoria en cada vuelta).
# Escribe hilos/RESULTADOS.md. Necesita gcc (trae OpenMP). Uso: bancos/hilos.sh [VECES]
set -euo pipefail
cd "$(dirname "$0")"
VECES=${1:-5}
(cd ../compilador && cargo build --release -q -p pacto -p pacto-rt)
NUCLEOS=$(nproc) # antes de OMP_NUM_THREADS, que nproc obedece
mkdir -p bin
for x in mandel_par textos_par; do ../compilador/target/release/pacto build hilos/$x.pacto -o bin/$x; done
gcc -O2 -fopenmp -ffp-contract=off hilos/mandel_par.c -o bin/mandel_par_c
[ "$(bin/mandel_par)" = "$(bin/mandel_par_c)" ] || { echo "Pacto y C no dan lo mismo" >&2; exit 1; }

# La mediana, en milisegundos con un decimal.
mediana() {
  for _ in $(seq "$VECES"); do
    local a b
    a=$(date +%s%N); "$@" > /dev/null; b=$(date +%s%N)
    echo $(((b - a) / 1000))
  done | sort -n | awk '{v[NR]=$1} END {printf "%.1f", v[int((NR+1)/2)] / 1000}'
}

{
  echo "# Resultados de bancos/hilos"
  echo
  echo "- Máquina: $(grep -m1 'model name' /proc/cpuinfo | cut -d: -f2 | sed 's/^ //'), $NUCLEOS hilos, $(uname -sr)"
  echo "- Fecha: $(date '+%Y-%m-%d %H:%M'). Compiladores: $(clang --version | head -1); $(gcc --version | head -1)"
  echo "- Mediana de $VECES ejecuciones del programa entero, en milisegundos. C lleva OpenMP con reparto dinámico."
  echo
  echo "| Hilos | mandel, Pacto | mandel, C | textos, Pacto |"
  echo "|---|---|---|---|"
  h=1
  while [ "$h" -le "$NUCLEOS" ]; do
    export PACTO_HILOS=$h OMP_NUM_THREADS=$h
    echo "| $h | $(mediana bin/mandel_par) | $(mediana bin/mandel_par_c) | $(mediana bin/textos_par) |"
    h=$((h * 2))
  done
} > hilos/RESULTADOS.md
cat hilos/RESULTADOS.md
