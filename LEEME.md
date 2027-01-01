# Pacto

*[Read it in English](README.md) · [Pruébalo en el navegador](https://freemem.github.io/pacto/)*

Un lenguaje que escribe una IA y revisa una persona: la persona lee el *qué* (firma, efectos, llaves, contratos) y la máquina demuestra el *cómo*. La especificación vigente es [la 0.2](docs/especificacion-pacto-0.2.md).

El compilador está en Rust, en `compilador/`. Compila a ejecutables de x86-64 y ARM64 y a WebAssembly con WASI, con LLVM a través de `clang`.

## Uso

```
cd compilador && cargo build --release      # deja target/release/pacto

pacto check   programa.pacto [--json]
pacto run     programa.pacto [--json] [--root CARPETA] [--deny LLAVE ...] [--limite SEGUNDOS] [[--] OPCIONES DEL PROGRAMA]
pacto resumen programa.pacto
pacto explica programa.pacto
pacto modelo  programa.pacto [--comprobaciones]
pacto traza   programa.pacto [--root CARPETA] [--deny LLAVE ...] [--stdin] [--sin-ejecutar]
pacto prueba  programa.pacto ... [--casos N] [--semilla N] [--rompe FICHERO.pacto]
pacto fmt     [--root CARPETA] [--check | --ver] RUTA ...
pacto mejora  [--ver] RUTA ...
pacto arregla [--ver] RUTA ...
pacto build   programa.pacto [-o SALIDA] [--target x86_64|aarch64|wasm32-wasip1] [--emit-llvm]
```

- `check` comprueba sin ejecutar: efectos, llaves, préstamos, `match` exhaustivo y tipos.
- `run` comprueba y ejecuta con el intérprete, con los contratos activos (nivel 1 o más).
- `resumen` muestra las llaves que pide `main` y la firma de cada función.
- `explica` describe en español cada función a partir de su firma y sus contratos, sin IA.
- `modelo` y `traza` dan en JSON el modelo del programa y los eventos de una ejecución.
- `build` compila a un ejecutable, que acepta `--root` y `--deny` como `run`. Con `--target wasm32-wasip1` da un `.wasm` para un entorno WASI con la carpeta abierta: `wasmtime --dir . programa.wasm`.
- `prueba` llama a cada función que promete algo con `ensures` con 10.000 entradas inventadas y, si una falla, busca la más sencilla que falla igual. Está escrito en Pacto y se construye con `cargo tareas propio`.
- `fmt` reescribe programas de su única forma. Con `--check` solo dice cuáles cambiarían, y con `--ver` enseña cómo quedarían. Está escrito en Pacto y se construye aparte, con `cargo tareas fmt`.
- `mejora` cambia lo que se puede escribir mejor, como un bucle que es un `any`, sin cambiar lo que hace el programa. `arregla` arregla los errores que solo tienen un arreglo: un `alloc` que falta en `effects`, el `ref` de una llamada o un `let` que tiene que ser `let mut`. Se construyen con `prueba`.
- `--json` da los diagnósticos en JSON, para agentes. `--root` es la carpeta a la que llegan las llaves de disco (por defecto, la actual). `--deny FsRead` simula que el sistema niega una llave.

- Lo que se escriba detrás llega al programa si su `main` lo pide con `args: List[Text]`. Las opciones de `pacto` van delante; tras `--`, todo es del programa. Si no lo pide y sobra algo, no arranca.

Ejecuta los ejemplos desde esta carpeta, por ejemplo: `compilador/target/release/pacto run ejemplos/gastos.pacto`.

## Hecho con Pacto

- [Chipnotik](https://github.com/FreeMEM/chipnotik) toca música de ordenadores de 8 y 16 bits. Los formatos, los chips de sonido y los procesadores están escritos en Pacto.
- [Retinotik](https://github.com/FreeMEM/retinotik) es un reproductor de vídeo sobre FFmpeg y libass.
- El propio compilador: el de `propio/` comprueba y compila programas, también a sí mismo, y unas pruebas comparan cada paso con el de Rust. Sigue necesitando `clang` y la pequeña biblioteca de ejecución en Rust.

## Tareas del repositorio

Desde `compilador/`:

```
cargo tareas probar    # todas las pruebas: cargo test y el patio en Chrome sin ventana
cargo tareas patio     # patio/index.html y patio/pacto.wasm
cargo tareas fmt       # pacto y, a su lado, pacto-fmt
cargo tareas propio    # y pacto-orden: con PACTO_PROPIO=1, las órdenes las hace el compilador escrito en Pacto
cargo tareas estudio   # estudio/datos.json y estudio/index.html
```

`probar` salta, diciéndolo, lo que necesita algo que falta: ARM64 (la libc de aarch64 y qemu) y WASM y el patio (node 20 o más, y Chrome o Chromium para el patio).

## Contenido

- `compilador/`: el compilador (sintaxis, comprobador, intérprete, MIR, LLVM y la biblioteca de ejecución) y sus pruebas. `compilador/oro/casos/` guarda lo que respondía el prototipo en Python a cada programa: el compilador sigue dando lo mismo.
- `propio/`: el compilador escrito en Pacto. Comprueba y compila programas, y también a sí mismo.
- `ejemplos/`: programas que funcionan. `fallos/`: programas que ponen a prueba las reglas.
- `patio/`: patio de juegos. El compilador, compilado a WebAssembly (`pacto.wasm`), corre en el navegador con un disco en memoria. Para probarlo en local, sirve la carpeta con cualquier servidor web y abre su dirección.
- `estudio/`: Pacto Estudio, la interfaz visual (`index.html` se genera desde `plantilla.html` y `datos.json`).
- `bancos/`: Pacto contra C y Rust (`bancos/medir.sh`).
- `bibliotecas/`: capas sobre bibliotecas de C, como SQLite.
- `docs/`: especificaciones y arquitectura.

## Licencia

Con doble licencia, a tu elección: [MIT](LICENSE-MIT) o [Apache 2.0](LICENSE-APACHE).
