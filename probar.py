"""Ejecuta todos los ejemplos y comprueba que cada uno da el resultado esperado."""
import json, os, subprocess, sys, tempfile

CASES = [
    ("ejemplos/hola.pacto", 0, None, "Hola desde Pacto"),
    ("ejemplos/descuentos.pacto", 0, None, "Precio final: 2000 céntimos"),
    ("ejemplos/figuras.pacto", 0, None, "Área total: 351"),
    ("ejemplos/contadores.pacto", 0, None, "visitas: 5"),
    ("ejemplos/gastos.pacto", 0, None, "3 gastos, total 50,25 €"),
    ("ejemplos/saludo.pacto", 0, None, "Hola, Francisco", "Francisco\n"),
    ("fallos/f01_efecto_no_declarado.pacto", 1, "E0201", None),
    ("fallos/f02_llave_fabricada.pacto", 1, "E0301", None),
    ("fallos/f03_uso_tras_mover.pacto", 1, "E0501", None),
    ("fallos/f04_match_incompleto.pacto", 1, "E0601", None),
    ("fallos/f05_modo_de_paso.pacto", 1, "E0403", None),
    ("fallos/f06_llave_en_registro.pacto", 1, "E0302", None),
    ("fallos/f07_efecto_en_contrato.pacto", 1, "E0202", None),
    ("fallos/f08_prestamo_devuelto.pacto", 1, "E0503", None),
    ("fallos/f09_requires_en_ejecucion.pacto", 3, "R0001", None),
    ("fallos/f10_refinado_en_ejecucion.pacto", 3, "R0006", None),
    ("fallos/f11_ensures_en_ejecucion.pacto", 3, "R0002", None),
    ("fallos/f12_salir_de_la_carpeta.pacto", 0, None, "Denegado: la llave no llega ahí"),
    ("fallos/f13_desbordamiento.pacto", 3, "R0003", None),
    ("fallos/f15_recursion_sin_fin.pacto", 3, "R0009", None),
    ("fallos/f16_bucle_sin_fin.pacto", 3, "R0010", None),
    ("fallos/f17_llave_devuelta.pacto", 1, "E0304", None),
    ("fallos/f18_llave_en_lista.pacto", 1, "E0302", None),
    ("fallos/f19_prestamo_solapado.pacto", 1, "E0505", None),
]

# f14 necesita un enlace simbólico que lleve fuera de la carpeta de la llave: se monta en una carpeta temporal
# (en el repositorio no se guarda un enlace así). datos/puerta -> ../fuera sale; datos/dentro -> nota sigue dentro.
ENLACE = ("fallos/f14_enlace_hacia_fuera.pacto",
          ["Denegado: el enlace lleva fuera", "Denegado también al listar", "Dentro: hola"])

fails = 0
for path, code, diag, out, *entrada in CASES:
    # Con plazo: un caso que no termine (f16) para con R0010 en vez de colgar las pruebas.
    r = subprocess.run([sys.executable, "-m", "pacto", "run", path, "--root", ".", "--json", "--limite", "2"],
                       capture_output=True, text=True, input=entrada[0] if entrada else "")
    good = r.returncode == code
    if diag:
        data = json.loads(r.stdout)
        codes = [d["codigo"] for d in data["diagnosticos"] if d["gravedad"] != "aviso"]
        good = good and codes[:1] == [diag]
    if out:
        good = good and out in r.stdout
    fails += not good
    print(("ok   " if good else "FALLA"), path, f"(salida {r.returncode}" + (f", {diag})" if diag else ")"))
with tempfile.TemporaryDirectory() as raiz:
    os.makedirs(os.path.join(raiz, "datos", "sub")); os.makedirs(os.path.join(raiz, "fuera"))
    with open(os.path.join(raiz, "fuera", "secreto.txt"), "w") as f: f.write("contenido secreto")
    with open(os.path.join(raiz, "datos", "sub", "nota.txt"), "w") as f: f.write("hola")
    os.symlink(os.path.join("..", "fuera"), os.path.join(raiz, "datos", "puerta"))
    os.symlink("sub", os.path.join(raiz, "datos", "dentro"))
    r = subprocess.run([sys.executable, "-m", "pacto", "run", ENLACE[0], "--root", raiz], capture_output=True, text=True)
    good = r.returncode == 0 and all(x in r.stdout for x in ENLACE[1]) and "secreto" not in r.stdout
    fails += not good
    print(("ok   " if good else "FALLA"), ENLACE[0], f"(salida {r.returncode})")
# Segunda capa: el intérprete también exige el tipo de la llave. Se salta el comprobador a propósito: una FsRead que
# intenta escribir debe parar con R0007 sin crear el fichero.
from pacto.sintaxis import parse
from pacto.interprete import Interp, Trap
with tempfile.TemporaryDirectory() as raiz:
    prog = parse('module prueba.capa\nfn main(k: Key[FsRead]) effects { fs.write } {\n    let r = k.write_text("escrito.txt", "no");\n}\n')
    try:
        Interp(prog, root=raiz).run_main(); codigo = None
    except Trap as t:
        codigo = t.code
    good = codigo == "R0007" and not os.path.exists(os.path.join(raiz, "escrito.txt"))
    fails += not good
    print(("ok   " if good else "FALLA"), "FsRead no escribe aunque falte el comprobador", f"({codigo})")
# Y tampoco deja que una llave suba por la pila: sin comprobador, devolverla para con R0007 antes de que se use.
with tempfile.TemporaryDirectory() as raiz:
    with open(os.path.join(raiz, "secreto.txt"), "w") as f: f.write("contenido secreto")
    os.makedirs(os.path.join(raiz, "datos"))
    prog = parse('module prueba.sube\nfn sube(k: Key[FsRead]) -> Key[FsRead] {\n    k\n}\n'
                 'fn main(out: Key[Console], k: Key[FsRead]) effects { console.print, fs.read } {\n'
                 '    let d = k.restrict("datos");\n    let s = sube(k);\n    out.print(s.read_text("secreto.txt"));\n}\n')
    try:
        Interp(prog, root=raiz).run_main(); codigo = None
    except Trap as t:
        codigo = t.code
    good = codigo == "R0007"
    fails += not good
    print(("ok   " if good else "FALLA"), "una llave no sube por la pila aunque falte el comprobador", f"({codigo})")
total = len(CASES) + 3
# El compilador en Rust (compilador/): si está construido, cargo test compara su binario con los oros del prototipo.
import shutil
if os.path.exists("compilador/target/release/pacto") and shutil.which("cargo"):
    print("\nCompilador en Rust (cargo test en compilador/):", flush=True)
    # La prueba de ARM64 necesita la libc de aarch64 y qemu-aarch64: solo cuenta si están instalados.
    arm64 = os.path.isdir("/usr/aarch64-linux-gnu/lib") and shutil.which("qemu-aarch64")
    orden = ["cargo", "test", "-q"] + ([] if arm64 else ["--", "--skip", "aarch64_da_lo_mismo"])
    r = subprocess.run(orden, cwd="compilador", capture_output=True, text=True)
    good = r.returncode == 0
    fails += not good
    total += 1
    print(("ok   " if good else "FALLA"), "el binario de Rust da lo mismo que el prototipo, también compilado (cargo test)"
          + ("" if arm64 else "; sin ARM64: falta gcc-aarch64-linux-gnu, libc6-dev-arm64-cross o qemu-user"))
    if not good:
        print(r.stdout[-3000:] + r.stderr[-3000:])
print(f"\n{total - fails} de {total} casos correctos")
# El patio en el navegador: un bucle sin fin lo para el intérprete (8 s) antes que el vigilante (12 s). Necesita node y
# Chrome; sin ellos se dice y no cuenta como fallo.
if shutil.which("node") and os.path.exists("patio/index.html"):
    print("\nPatio en Chrome sin ventana (unos 40 s):", flush=True)
    r = subprocess.run(["node", "patio/probar.mjs"])
    if r.returncode == 1:
        fails += 1
        print("FALLA el patio (patio/probar.mjs)")
else:
    print("\nsin probar: el patio necesita node y patio/index.html (python3 patio/construir.py)")
sys.exit(1 if fails else 0)
