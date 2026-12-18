"""Genera patio/index.html: el prototipo de Pacto corriendo en el navegador con Pyodide.

Mete en la página el código del paquete pacto/, los ejemplos y un disco virtual con datos/, y deja Pyodide en
patio/pyodide/ para servirlo junto a la página: se baja una vez y cada fichero se compara con su SHA-256 fijado aquí.
Si alguno no coincide, se para sin escribir nada. Publicar el patio es subir index.html y pyodide/.
Uso: python3 patio/construir.py
"""
import hashlib, json, pathlib, sys, urllib.request

BASE = pathlib.Path(__file__).resolve().parent.parent
EJEMPLOS = [
    ("Funcionan", "ejemplos/gastos.pacto", "Lee un CSV con una llave limitada a datos/"),
    ("Funcionan", "ejemplos/hola.pacto", "La llave mínima"),
    ("Funcionan", "ejemplos/contadores.pacto", "Préstamo mut y contrato con old()"),
    ("Funcionan", "ejemplos/descuentos.pacto", "Tipo refinado y contratos con frase"),
    ("Funcionan", "ejemplos/figuras.pacto", "Enumeración y match exhaustivo"),
    ("No compilan", "fallos/f01_efecto_no_declarado.pacto", "Efecto sin declarar"),
    ("No compilan", "fallos/f02_llave_fabricada.pacto", "Intenta fabricarse una llave"),
    ("No compilan", "fallos/f03_uso_tras_mover.pacto", "Usa un valor después de moverlo"),
    ("No compilan", "fallos/f04_match_incompleto.pacto", "match al que le falta un caso"),
    ("No compilan", "fallos/f05_modo_de_paso.pacto", "La llamada no repite el modo de paso"),
    ("No compilan", "fallos/f06_llave_en_registro.pacto", "Guarda una llave en un registro"),
    ("No compilan", "fallos/f07_efecto_en_contrato.pacto", "Un contrato con efectos"),
    ("No compilan", "fallos/f08_prestamo_devuelto.pacto", "Devuelve algo prestado"),
    ("Fallan al ejecutar", "fallos/f09_requires_en_ejecucion.pacto", "Incumple un requires"),
    ("Fallan al ejecutar", "fallos/f10_refinado_en_ejecucion.pacto", "Se sale de un tipo refinado"),
    ("Fallan al ejecutar", "fallos/f11_ensures_en_ejecucion.pacto", "Un error de lógica que atrapa el ensures"),
    ("Fallan al ejecutar", "fallos/f12_salir_de_la_carpeta.pacto", "Intenta leer fuera de su carpeta"),
    ("Fallan al ejecutar", "fallos/f13_desbordamiento.pacto", "Desbordamiento de un entero"),
    ("Fallan al ejecutar", "fallos/f16_bucle_sin_fin.pacto", "Un bucle que no acaba nunca"),
]


# Pyodide fijado: los cinco ficheros que carga (pyodide.mjs trae pyodide.asm.mjs, el .wasm, la biblioteca estándar y
# el lockfile). Hashes de jsDelivr contrastados con el paquete de npm en unpkg el 2026-12-16. Para subir de versión,
# cambia PYODIDE y pon los hashes nuevos.
PYODIDE = "314.0.8"
PYODIDE_URL = f"https://cdn.jsdelivr.net/pyodide/v{PYODIDE}/full/"
PYODIDE_SHA256 = {
    "pyodide.mjs": "1bb8cc14f9405aaa7cd4e00c12edd0a8539de9cc026618d6ee5a9663f367dc70",
    "pyodide.asm.mjs": "22514b8be6980e28a02c8b1d6387ce8dfe666fc4edf8d547cff5dce29ff4d972",
    "pyodide.asm.wasm": "e14d49ceca9b4a0e274ea918f3a898de2d3880b6e5573a6cfe1a2267ecc70329",
    "python_stdlib.zip": "2bd3394a145bfbbe5bbc9d9d6ab9136abbb986c6fef6c142b3a2962227aa5c28",
    "pyodide-lock.json": "5dc2fc119108bc148c7457dc86e7675b5c87e1cafd420b9c34c1eaef7b36c010",
}


def traer_pyodide():
    """Deja en patio/pyodide/ los ficheros de Pyodide, todos con su hash. Los que ya están bien no se bajan."""
    carpeta = BASE / "patio" / "pyodide"
    carpeta.mkdir(exist_ok=True)
    bajados = 0
    for nombre, esperado in PYODIDE_SHA256.items():
        destino = carpeta / nombre
        if destino.is_file() and hashlib.sha256(destino.read_bytes()).hexdigest() == esperado:
            continue
        with urllib.request.urlopen(PYODIDE_URL + nombre, timeout=120) as r:
            contenido = r.read()
        visto = hashlib.sha256(contenido).hexdigest()
        if visto != esperado:
            sys.exit(f"{nombre}: el hash no coincide (esperado {esperado}, llega {visto}). No se ha escrito ese fichero.")
        destino.write_bytes(contenido)
        bajados += 1
    for sobra in carpeta.iterdir():
        if sobra.name not in PYODIDE_SHA256:
            sobra.unlink()
    total = sum((carpeta / n).stat().st_size for n in PYODIDE_SHA256) / 1e6
    print(f"patio/pyodide/: Pyodide {PYODIDE}, {len(PYODIDE_SHA256)} ficheros comprobados ({bajados} bajados), {total:.1f} MB")


def leer(p):
    return p.read_text(encoding="utf-8")


def main():
    traer_pyodide()
    ejemplos = []
    for grupo, ruta, resumen in EJEMPLOS:
        p = BASE / ruta
        clave = p.stem.split("_", 1)[1] if ruta.startswith("fallos/") else p.stem
        ejemplos.append({"clave": clave, "archivo": ruta, "resumen": resumen, "grupo": grupo, "fuente": leer(p)})
    disco = {p.relative_to(BASE).as_posix(): leer(p) for p in sorted((BASE / "datos").rglob("*")) if p.is_file()}
    disco["secreto.txt"] = leer(BASE / "secreto.txt")
    datos = {
        "pacto": {p.name: leer(p) for p in sorted((BASE / "pacto").glob("*.py"))},
        "ejemplos": ejemplos,
        "disco": disco,
    }
    js = json.dumps(datos, ensure_ascii=False).replace("</", "<\\/")
    plantilla = leer(BASE / "patio" / "plantilla.html")
    assert plantilla.count("/*DATOS*/") == 1
    salida = BASE / "patio" / "index.html"
    salida.write_text(plantilla.replace("/*DATOS*/", js), encoding="utf-8")
    print(f"{salida.relative_to(BASE)}: {len(ejemplos)} ejemplos, {len(datos['pacto'])} módulos, "
          f"{len(disco)} archivos en el disco virtual")


if __name__ == "__main__":
    main()
