"""Genera patio/index.html: el prototipo de Pacto corriendo en el navegador con Pyodide.

Mete en la página el código del paquete pacto/, los ejemplos y un disco virtual con datos/.
Uso: python3 patio/construir.py
"""
import json, pathlib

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
]


def leer(p):
    return p.read_text(encoding="utf-8")


def main():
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
