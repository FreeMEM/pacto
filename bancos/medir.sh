#!/bin/bash
# Compila las cuatro versiones de cada prueba (Pacto, C, C afinado y Rust), comprueba que dan la misma salida,
# mide la mediana de 5 ejecuciones y escribe RESULTADOS.md. Uso: bancos/medir.sh [VECES]
set -euo pipefail
cd "$(dirname "$0")"
VECES=${1:-5}
[ -f datos/gastos.csv ] && [ -f datos/texto.txt ] || ./datos.sh
(cd ../compilador && cargo build --release -q -p pacto -p pacto-rt)
PACTO=../compilador/target/release/pacto
mkdir -p bin

# prueba  carpeta/nombre  argumentos de Pacto  argumento de C y Rust
PRUEBAS=(
  "csv|csv/suma|--root datos|datos/gastos.csv"
  "ordenar|ordenar/ordenar||"
  "palabras|palabras/palabras|--root datos|datos/texto.txt"
  "mandel|mandel/mandel||"
)

# La mediana de VECES ejecuciones, en segundos con tres decimales.
mediana() {
  local ts=()
  for _ in $(seq "$VECES"); do
    local a b
    a=$(date +%s%N)
    "$@" > /dev/null
    b=$(date +%s%N)
    ts+=($(( (b - a) / 1000000 )))
  done
  printf '%s\n' "${ts[@]}" | sort -n | awk '{v[NR]=$1} END {m = (NR % 2) ? v[(NR+1)/2] : (v[NR/2] + v[NR/2+1]) / 2; printf "%.3f", m / 1000}'
}

FILAS=""
for p in "${PRUEBAS[@]}"; do
  IFS='|' read -r nombre base apacto ac <<< "$p"
  $PACTO build "$base.pacto" -o "bin/${nombre}_pacto" 2> "bin/${nombre}_avisos.txt" || { cat "bin/${nombre}_avisos.txt" >&2; exit 1; }
  # -ffp-contract=off: las mismas operaciones IEEE que Pacto y Rust, sin juntar multiplicar y sumar en una (fma).
  clang -O2 -ffp-contract=off "$base.c" -o "bin/${nombre}_c"
  clang -O2 -ffp-contract=off "${base}_afinado.c" -o "bin/${nombre}_afinado"
  rustc -O --edition 2021 "$base.rs" -o "bin/${nombre}_rust"
  # shellcheck disable=SC2086
  ref=$(bin/${nombre}_pacto $apacto)
  for v in c afinado rust; do
    # shellcheck disable=SC2086
    otra=$(bin/${nombre}_$v $ac)
    if [ "$otra" != "$ref" ]; then
      echo "$nombre: la versión $v no da lo mismo que Pacto" >&2
      diff <(echo "$ref") <(echo "$otra") | head >&2
      exit 1
    fi
  done
  # shellcheck disable=SC2086
  tp=$(mediana bin/${nombre}_pacto $apacto)
  # shellcheck disable=SC2086
  tc=$(mediana bin/${nombre}_c $ac)
  # shellcheck disable=SC2086
  ta=$(mediana bin/${nombre}_afinado $ac)
  # shellcheck disable=SC2086
  tr=$(mediana bin/${nombre}_rust $ac)
  razon=$(awk -v p="$tp" -v c="$tc" 'BEGIN { printf "%.2f", p / c }')
  razon_a=$(awk -v p="$tp" -v c="$ta" 'BEGIN { printf "%.2f", p / c }')
  echo "$nombre: Pacto $tp s, C $tc s, C afinado $ta s, Rust $tr s; Pacto/C $razon×, Pacto/C afinado $razon_a×"
  FILAS+="| $nombre | $tp | $tc | $ta | $tr | **$razon×** | $razon_a× |"$'\n'
done

{
  echo "# Resultados de bancos/"
  echo
  echo "- Máquina: $(grep -m1 'model name' /proc/cpuinfo | cut -d: -f2 | sed 's/^ //'), $(nproc) hilos, $(uname -sr)"
  echo "- Fecha: $(date '+%Y-%m-%d %H:%M')"
  echo "- Compiladores: $(clang --version | head -1); $(rustc --version)"
  echo "- Mediana de $VECES ejecuciones, en segundos, de cada programa entero (lectura de datos incluida)."
  echo "- Pacto con todas sus comprobaciones (desbordamiento, índices, contratos); C con \`clang -O2\`; Rust con \`rustc -O\`."
  echo
  echo "| Prueba | Pacto | C | C afinado | Rust | Pacto/C | Pacto/C afinado |"
  echo "|---|---|---|---|---|---|---|"
  printf '%s' "$FILAS"
  cat <<'NOTAS'

## Cómo leerlo

- **Pacto/C** compara con el mismo algoritmo en C. La meta de F2 es no pasar de 1,25×.
- **Pacto/C afinado** compara con C escrito a mano para correr: en `csv`, C afinado no reserva memoria por línea
  (recorre el texto una vez). Desde F3.3, `lines`, `split` y `trim` no copian: dan vistas del texto original.
  Pero cada uno aún reserva su lista de vistas; para acercarse a C afinado falta que el compilador fusione
  `lines` con el bucle.
- En `palabras`, C afinado sale más lento que C: prueba las 50 palabras en cada línea con `memmem`, que en glibc
  es más lento que `strstr` para agujas tan cortas.
- **Comprobaciones (F3.1).** `pacto build` quita las que demuestra; `pacto modelo bancos/ordenar/ordenar.pacto
  --comprobaciones` dice cuáles quedan. En `mezcla`, con `requires a.len() == de.len()`, el bucle interior solo
  comprueba `regs[de[i]]` y `regs[de[j]]` (dependen de los datos) y `de[j]` en la rama `else` (haría falta
  razonar sobre todo el bucle). En `csv` y `palabras` no se quita nada que importe. Quitar las comprobaciones
  no cambió los tiempos de forma medible (ordenar, mismo runtime: 56–58 ms con y sin ellas): eran saltos que
  el procesador predice bien, y lo que cuesta es la memoria.
- **mandel (F3.2).** Cálculo con decimales: Pacto queda a la par de C (mismo algoritmo, IEEE 754 estricto, sin
  `fast-math`). C afinado lleva dos puntos a la vez para que el procesador solape sus cuentas; el compilador
  todavía no lo hace solo.
- **Sin copias (F3.3).** Con vistas, `csv` pasa de 1,19× a 0,71× de C: el C de referencia copia cada línea y
  cada trozo, y Pacto ya no. `palabras` baja de 1,14× a 1,06×: copiaba solo las líneas, y su tiempo se va en
  buscar las palabras.
- **Lo que Pacto sabe, a LLVM (F3.4).** La cabecera (puntero y largo) de una lista prestada con `ref` se lee una
  vez al entrar en la función, y un `for` lee el largo una vez: `ordenar` pasa de 1,22× a 1,06–1,08× de C. Hacer lo
  mismo con la lista `mut` de `mezcla` ahorra una lectura en el bucle interior, pero deja a LLVM sin registros
  en el de fuera y sale un 3–6 % más lento, así que no se hace.
- **Lo que queda (F3.4).** En `ordenar`, el bucle interior de `mezcla` comprueba `regs[de[i]]` y `regs[de[j]]`
  (el índice sale de los datos, no se puede demostrar) y lee en cada vuelta dónde están los datos de `a`. En
  `csv` quedan `parts[1]` (tras `parts.len() == 2`, que el compilador aún no aprovecha), el rango de
  `parse_int` y los desbordamientos de las sumas; lo que cuesta allí es reservar en cada línea la lista de
  trozos de `split`. En `palabras` y `mandel` solo queda el desbordamiento de los contadores.
- **Memoria (F3.4).** `PACTO_RT_CONTAR=1` escribe al salir cuántas reservas quedan vivas y cuántas se hicieron.
  Una función sin `alloc` en su firma no reserva nada.
NOTAS
} > RESULTADOS.md
echo "escrito bancos/RESULTADOS.md"
