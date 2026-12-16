"""Ejecuta todos los ejemplos y comprueba que cada uno da el resultado esperado."""
import json, subprocess, sys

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
]

fails = 0
for path, code, diag, out, *entrada in CASES:
    r = subprocess.run([sys.executable, "-m", "pacto", "run", path, "--root", ".", "--json"],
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
print(f"\n{len(CASES) - fails} de {len(CASES)} casos correctos")
sys.exit(1 if fails else 0)
