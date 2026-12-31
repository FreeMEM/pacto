// Prueba el patio en Chrome sin ventana: un bucle sin fin lo para el propio intérprete (R0010, con su línea) antes
// de que el vigilante tenga que matar el worker, y un ejemplo normal sigue dando su resultado.
// Sirve patio/ solo en 127.0.0.1 y abre Chrome con un perfil temporal. Necesita node 22+ y Google Chrome o Chromium.
// Uso: node patio/probar.mjs   (antes, en compilador/: cargo tareas patio). Sale con 0 si pasa, 1 si falla, 2 si no puede probar.
import {spawn, execFileSync} from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';

const DIR = path.dirname(new URL(import.meta.url).pathname);
const espera = ms => new Promise(r => setTimeout(r, ms));
const noSePuede = msg => { console.log('sin probar: ' + msg); process.exit(2); };

if (!fs.existsSync(path.join(DIR, 'index.html')) || !fs.existsSync(path.join(DIR, 'pacto.wasm')))
  noSePuede('falta patio/index.html o patio/pacto.wasm (cargo tareas patio, en compilador/)');
const CHROME = ['google-chrome', 'google-chrome-stable', 'chromium', 'chromium-browser'].find(c => {
  try { execFileSync('which', [c], {stdio: 'ignore'}); return true; } catch { return false; }
});
if (!CHROME) noSePuede('no hay Chrome ni Chromium');
if (typeof WebSocket === 'undefined') noSePuede('este node no trae WebSocket (hace falta node 22 o más)');

// ---------- servidor de patio/, solo en 127.0.0.1 ----------
const TIPOS = {'.html': 'text/html; charset=utf-8', '.mjs': 'text/javascript', '.js': 'text/javascript',
  '.wasm': 'application/wasm', '.json': 'application/json', '.zip': 'application/zip'};
const servidor = http.createServer((q, r) => {
  const rel = decodeURIComponent(new URL(q.url, 'http://x').pathname).replace(/^\/+/, '') || 'index.html';
  const f = path.resolve(DIR, rel);
  if (!f.startsWith(DIR + path.sep) || !fs.existsSync(f) || !fs.statSync(f).isFile()) { r.writeHead(404); r.end(); return; }
  r.writeHead(200, {'Content-Type': TIPOS[path.extname(f)] || 'application/octet-stream'});
  fs.createReadStream(f).pipe(r);
});
await new Promise(r => servidor.listen(0, '127.0.0.1', r));
const BASE = `http://127.0.0.1:${servidor.address().port}/`;

// ---------- Chrome por CDP ----------
const perfil = fs.mkdtempSync(path.join(os.tmpdir(), 'patio-prueba-'));
const chrome = spawn(CHROME, ['--headless=new', '--remote-debugging-port=0', `--user-data-dir=${perfil}`,
  '--no-first-run', '--no-default-browser-check', 'about:blank'],
  {stdio: 'ignore', env: {...process.env, TMPDIR: perfil}});   // (sus temporales, también en el perfil: al pararlo no los borra)
const cerrar = code => {
  try { chrome.kill(); } catch {}
  servidor.close();
  setTimeout(() => { fs.rmSync(perfil, {recursive: true, force: true, maxRetries: 5}); process.exit(code); }, 500);
};
process.on('uncaughtException', e => { console.log('FALLA  la prueba se rompió: ' + (e.stack || e)); cerrar(1); });
for (const s of ['SIGTERM', 'SIGINT', 'SIGHUP']) process.on(s, () => cerrar(130));   // si la cortan, que no quede el perfil

let puerto;
for (let i = 0; i < 100 && !puerto; i++) {
  await espera(100);
  try { puerto = fs.readFileSync(path.join(perfil, 'DevToolsActivePort'), 'utf8').split('\n')[0]; } catch {}
}
if (!puerto) { console.log('sin probar: Chrome no arrancó'); cerrar(2); await espera(1e9); }
let pagina;
for (let i = 0; i < 50 && !pagina; i++) {
  try { pagina = (await (await fetch(`http://127.0.0.1:${puerto}/json/list`)).json()).find(p => p.type === 'page'); } catch {}
  if (!pagina) await espera(100);
}
const ws = new WebSocket(pagina.webSocketDebuggerUrl);
await new Promise(r => ws.onopen = r);
let n = 0; const pend = {}; const errores = [];
ws.onmessage = m => {
  const v = JSON.parse(m.data);
  if (v.method === 'Runtime.exceptionThrown') errores.push(v.params.exceptionDetails.exception?.description || v.params.exceptionDetails.text);
  pend[v.id]?.(v);
};
const cdp = (method, params = {}) => new Promise(r => { const id = ++n; pend[id] = r; ws.send(JSON.stringify({id, method, params})); });
const ev = async e => (await cdp('Runtime.evaluate', {expression: e, returnByValue: true, awaitPromise: true})).result?.result?.value;
await cdp('Runtime.enable'); await cdp('Page.enable');

async function hasta(expr, ms, cada = 100) {
  const t0 = Date.now();
  while (Date.now() - t0 < ms) { const v = await ev(expr); if (v) return v; await espera(cada); }
  return null;
}

let fallos = 0;
const comprobar = (bien, que, detalle = '') => { fallos += !bien; console.log((bien ? 'ok     ' : 'FALLA  ') + que + (detalle ? ` (${detalle})` : '')); };
const listo = `document.getElementById('estado').textContent.startsWith('Listo')`;
const salida = `document.getElementById('salida').textContent`;

// 1. Un bucle sin fin: lo para el intérprete con R0010 y la línea, el worker no se recarga.
await cdp('Page.navigate', {url: BASE + '#bucle_sin_fin'});
comprobar(!!await hasta(listo, 60000, 250), 'pacto.wasm carga en el navegador');
comprobar(await ev(`document.getElementById('ej').value`) === 'bucle_sin_fin', 'el ejemplo "Un bucle que no acaba nunca" está en la lista');
await hasta(`document.querySelector('#diags .ok-box, #diags .diag')`, 10000);
await ev(`window.__cargas = 0; document.getElementById('run').click()`);
const t0 = Date.now();
const fin = await hasta(`${salida} !== 'Ejecutando…' && ${salida}`, 20000, 100);
const tarda = (Date.now() - t0) / 1000;
comprobar(!!fin && fin.includes('R0010'), 'el bucle para con R0010', fin ? fin.slice(0, 120) : 'no terminó en 20 s');
comprobar(tarda > 7 && tarda < 11, 'para con el plazo del intérprete (8 s), antes que el vigilante (12 s)', `${tarda.toFixed(1)} s`);
comprobar(!(fin || '').includes('desde fuera'), 'no hizo falta matar el worker');
const linea = await ev(`document.querySelector('#diags .diag .ir')?.dataset.l`);
comprobar(!!linea, 'el fallo dice en qué línea estaba', linea ? `línea ${linea}` : 'sin línea');
comprobar(await ev(listo), 'Pacto sigue listo, sin recargarse');

// 2. Un ejemplo normal da su resultado.
await ev(`(() => { const s = document.getElementById('ej'); s.value = 'gastos'; s.onchange(); })()`);
await espera(500);
await ev(`document.getElementById('run').click()`);
const gastos = await hasta(`${salida} !== 'Ejecutando…' && ${salida}.includes('total') && ${salida}`, 15000);
comprobar(!!gastos && gastos.includes('3 gastos, total 50,25 €'), 'el ejemplo de gastos da su resultado', gastos ? '' : 'sin salida');

// 3. La recursión sin fin para con R0009 a las 2000 llamadas: la pila de WASM en el worker da para tanto.
const f15 = fs.readFileSync(path.join(DIR, '..', 'fallos', 'f15_recursion_sin_fin.pacto'), 'utf8');
await ev(`(() => { const c = document.getElementById('code'); c.value = ${JSON.stringify(f15)}; c.dispatchEvent(new Event('input')); })()`);
await espera(500);
await ev(`document.getElementById('salida').textContent = 'Ejecutando…'; document.getElementById('run').click()`);
const rec = await hasta(`${salida} !== 'Ejecutando…' && ${salida}`, 15000);
comprobar(!!rec && rec.includes('R0009'), 'la recursión sin fin para con R0009', rec ? rec.slice(0, 120) : 'sin salida');

comprobar(!errores.length, 'sin errores de JavaScript', errores.join(' | ').slice(0, 200));
console.log(fallos ? `\n${fallos} comprobaciones fallan` : '\nEl patio pasa');
ws.close();
cerrar(fallos ? 1 : 0);
