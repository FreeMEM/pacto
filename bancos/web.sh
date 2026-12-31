#!/bin/bash
# Mide ejemplos/web.pacto contra un servidor igual en C (web/web.c, con un hilo): un fichero pequeño y cien notas en JSON.
# Escribe web/RESULTADOS.md. Necesita clang y curl. Uso: bancos/web.sh [VECES]
set -euo pipefail
cd "$(dirname "$0")"
VECES=${1:-3}
(cd ../compilador && cargo build --release -q -p pacto -p pacto-rt)
mkdir -p bin
clang -O2 -Wall -Wextra web/web.c -o bin/web_c
clang -O2 -Wall -Wextra -pthread web/carga.c -o bin/carga
../compilador/target/release/pacto build ../ejemplos/web.pacto -o bin/web

P=28640
bin/web_c $P ../ejemplos/web &
PACTO_HILOS=1 bin/web --root .. --allow Listen=$((P + 1)) $((P + 1)) ejemplos/web > /dev/null &
bin/web --root .. --allow Listen=$((P + 2)) $((P + 2)) ejemplos/web > /dev/null &
trap 'kill $(jobs -p) 2> /dev/null' EXIT
for p in $P $((P + 1)) $((P + 2)); do
  curl -s -o /dev/null --retry 20 --retry-connrefused --retry-delay 1 http://localhost:$p/
  for i in $(seq 100); do curl -s -o /dev/null -d "La nota número $i, con \"comillas\" y alguna letra más" http://localhost:$p/notas; done
done
for r in / /estilo.css /notas; do
  for k in 1 2; do
    cmp -s <(curl -s http://localhost:$P$r) <(curl -s http://localhost:$((P + k))$r) || { echo "$r: Pacto y C no dan lo mismo" >&2; exit 1; }
  done
done

# De "peticiones mitad 99%" por línea, la línea del medio.
medio() { sort -n | awk '{v[NR]=$0} END {split(v[int((NR+1)/2)], x, " "); printf "%d | %d / %d", x[1], x[2], x[3]}'; }

{
  echo "# Resultados de bancos/web"
  echo
  echo "- Máquina: $(grep -m1 'model name' /proc/cpuinfo | cut -d: -f2 | sed 's/^ //'), $(nproc) hilos, $(uname -sr). Carga al empezar: $(cut -d' ' -f1 /proc/loadavg)"
  echo "- Fecha: $(date '+%Y-%m-%d %H:%M'). Compilador de C: $(clang --version | head -1)"
  echo "- Peticiones por segundo, y lo que tardan la mitad y el 99 %, en microsegundos. La mediana de $VECES vueltas de un segundo, alternadas. Quien pide está en la misma máquina, con 8 hilos."
  echo "- El servidor en C tiene un hilo; Pacto, uno o los que haya."
  echo
  echo "| Qué | Conexiones | C | tarda | Pacto, un hilo | tarda | Pacto | tarda |"
  echo "|---|---|---|---|---|---|---|---|"
  for r in /estilo.css /notas; do
    for c in 1 64 512; do
      for k in 0 1 2; do : > bin/web$k.txt; done
      for _ in $(seq "$VECES"); do for k in 0 1 2; do bin/carga $((P + k)) $r $c 1 8 >> bin/web$k.txt; done; done
      echo "| $r | $c | $(medio < bin/web0.txt) | $(medio < bin/web1.txt) | $(medio < bin/web2.txt) |"
    done
  done
} > web/RESULTADOS.md
cat web/RESULTADOS.md
