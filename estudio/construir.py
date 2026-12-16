"""Genera los datos de Pacto Estudio ejecutando cada programa con el prototipo."""
import json, subprocess, sys, pathlib

BASE = pathlib.Path(__file__).resolve().parent.parent
PROGRAMAS = [
    ("gastos", "ejemplos/gastos.pacto", "Lee un CSV con una llave limitada a datos/"),
    ("contadores", "ejemplos/contadores.pacto", "Préstamo mut y contrato con old()"),
    ("descuentos", "ejemplos/descuentos.pacto", "Tipo refinado y contratos con frase"),
    ("figuras", "ejemplos/figuras.pacto", "Enumeración y match exhaustivo"),
    ("hola", "ejemplos/hola.pacto", "La llave mínima"),
    ("hostil", "fallos/f12_salir_de_la_carpeta.pacto", "Intenta leer fuera de su carpeta"),
    ("requires", "fallos/f09_requires_en_ejecucion.pacto", "Incumple un requires al ejecutar"),
    ("ensures", "fallos/f11_ensures_en_ejecucion.pacto", "Un error de lógica que atrapa el ensures"),
    ("efecto", "fallos/f01_efecto_no_declarado.pacto", "No compila: efecto sin declarar"),
]
out = []
for clave, ruta, resumen in PROGRAMAS:
    r = subprocess.run([sys.executable, "-m", "pacto", "traza", ruta, "--root", "."],
                       cwd=BASE, capture_output=True, text=True)
    d = json.loads(r.stdout)
    d["clave"], d["resumen"] = clave, resumen
    out.append(d)
    print(f"{clave}: {len(d['eventos'])} eventos, código {d['codigo']}, {len(d['diagnosticos'])} diagnósticos")
(BASE / "estudio" / "datos.json").write_text(json.dumps(out, ensure_ascii=False), encoding="utf-8")
