// Corre un programa de Pacto compilado con `--target wasm32-wasip1` en el WASI de node, como lo haría wasmtime:
//   node wasi.mjs PROGRAMA.wasm [--root CARPETA] [--deny LLAVE ...]
// Abre para el programa la carpeta actual (".") y, si --root es una ruta absoluta, también esa carpeta. Fuera de las
// carpetas abiertas el programa no ve nada. Sale con el código del programa. Lo usa pacto/tests/nativo.rs.
import {WASI} from 'node:wasi';
import fs from 'node:fs';
import path from 'node:path';

const [programa, ...args] = process.argv.slice(2);
const preopens = {'.': process.cwd()};
const i = args.indexOf('--root');
if (i >= 0 && args[i + 1] && path.isAbsolute(args[i + 1])) preopens[args[i + 1]] = args[i + 1];
const wasi = new WASI({version: 'preview1', args: [programa, ...args], env: {}, preopens, returnOnExit: true});
const modulo = await WebAssembly.compile(fs.readFileSync(programa));
process.exitCode = wasi.start(await WebAssembly.instantiate(modulo, wasi.getImportObject()));
