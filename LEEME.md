# Pacto 0.1 — prototipo

Prototipo del lenguaje Pacto en Python 3 (sin dependencias). Sirve para probar el diseño; el compilador definitivo se escribirá en Rust.

## Uso

```
python3 -m pacto check   programa.pacto [--json]
python3 -m pacto run     programa.pacto [--json] [--root CARPETA] [--deny LLAVE]
python3 -m pacto resumen programa.pacto
python3 -m pacto explica programa.pacto
python3 -m pacto modelo  programa.pacto
python3 -m pacto traza   programa.pacto [--root CARPETA]
python3 probar.py
python3 estudio/construir.py   # regenera los datos de Pacto Estudio
python3 patio/construir.py     # regenera el patio de juegos (patio/index.html)
```

- `check` comprueba sin ejecutar: efectos, llaves, préstamos, `match` exhaustivo y tipos cuando se conocen.
- `run` comprueba y ejecuta, con los contratos activos (nivel 1 o más).
- `resumen` muestra las llaves que pide `main` y la firma de cada función.
- `explica` describe en español cada función a partir de su firma y sus contratos, sin IA.
- `modelo` y `traza` dan en JSON el modelo del programa y los eventos de una ejecución.
- `--json` da los diagnósticos en JSON, para agentes.
- `--root` es la carpeta a la que llegan las llaves de disco (por defecto, la actual).
- `--deny FsRead` simula que el sistema niega una llave.

Ejecuta los ejemplos desde esta carpeta, por ejemplo: `python3 -m pacto run ejemplos/gastos.pacto`.

## Contenido

- `pacto/sintaxis.py`: analizador léxico y sintáctico.
- `pacto/comprobador.py`: comprobaciones estáticas.
- `pacto/interprete.py`: intérprete con contratos y llaves.
- `ejemplos/`: cinco programas que funcionan.
- `fallos/`: trece programas que ponen a prueba las reglas.
- `estudio/`: Pacto Estudio, la interfaz visual (`index.html` se genera desde `plantilla.html` y `datos.json`).
- `patio/`: patio de juegos. El prototipo corre en el navegador con Pyodide; `index.html` es una sola página estática que se genera desde `plantilla.html`. Para probarlo en local: `python3 -m http.server -d patio` y abre la dirección que indica.
- `probar.py`: ejecuta los 18 y comprueba el resultado esperado.

## Licencia

Con doble licencia, a tu elección: [MIT](LICENSE-MIT) o [Apache 2.0](LICENSE-APACHE).
