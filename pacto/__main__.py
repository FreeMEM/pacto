"""Uso:
  python3 -m pacto check   programa.pacto [--json]
  python3 -m pacto run     programa.pacto [--json] [--root CARPETA] [--deny LLAVE ...] [--limite SEGUNDOS]
  python3 -m pacto resumen programa.pacto
  python3 -m pacto explica programa.pacto
  python3 -m pacto modelo  programa.pacto
  python3 -m pacto traza   programa.pacto [--root CARPETA] [--deny LLAVE ...] [--stdin] [--limite SEGUNDOS]

--limite corta con R0010 el programa que pase de esos segundos sin terminar. run no tiene plazo si no se pide;
traza, 10 s (como el patio de juegos).
"""
import io
import json
import sys

from .sintaxis import parse, PactoError
from .comprobador import check
from .interprete import Interp, Trap, show
from .modelo import program_model, explain_text


def diag_dict(d, filename, severity):
    out = {"codigo": d.code, "gravedad": severity, "tipo": d.kind, "mensaje": d.message,
           "donde": {"archivo": filename, "linea": d.line, "columna": d.col}}
    if d.func:
        out["donde"]["funcion"] = d.func
    if d.fixes:
        out["arreglos"] = d.fixes
    return out


def print_text(d, filename, severity, src_lines):
    label = {"error": "error", "aviso": "aviso", "ejecucion": "fallo en ejecución"}[severity]
    where = f"{filename}:{d.line}:{d.col}" + (f" (en {d.func})" if d.func else "")
    print(f"{label}[{d.code}] {d.message}\n  --> {where}", file=sys.stderr)
    if 0 < d.line <= len(src_lines):
        line = src_lines[d.line - 1]
        print(f"   | {line}\n   | {' ' * (d.col - 1)}^", file=sys.stderr)
    for f in d.fixes or []:
        print(f"  arreglo: {f['descripcion']}", file=sys.stderr)


def load(path):
    with open(path, encoding="utf-8") as f:
        return f.read()


def front(path):
    return front_src(load(path), path)


def front_src(src, path):
    try:
        prog = parse(src)
    except PactoError as e:
        return src, None, [e], []
    errors, warnings = check(prog, path)
    return src, prog, errors, warnings


def report(path, src, errors, warnings, as_json, extra=None):
    lines = src.splitlines()
    if as_json:
        diags = [diag_dict(e, path, "error") for e in errors] + [diag_dict(w, path, "aviso") for w in warnings]
        out = {"archivo": path, "ok": not errors, "diagnosticos": diags}
        if extra:
            out.update(extra)
        print(json.dumps(out, ensure_ascii=False, indent=2))
    else:
        for e in sorted(errors, key=lambda d: (d.line, d.col)):
            print_text(e, path, "error", lines)
        for w in sorted(warnings, key=lambda d: (d.line, d.col)):
            print_text(w, path, "aviso", lines)


def cmd_resumen(path):
    src, prog, errors, warnings = front(path)
    if prog is None:
        report(path, src, errors, warnings, False)
        return 1
    print(f"módulo {prog.name} · nivel {prog.level}")
    main = next((i for i in prog.items if i.kind == "fn" and i.name == "main"), None)
    if main:
        keys = [p.type.args[0].name for p in main.params if p.type.args]
        print("llaves que pide al sistema: " + (", ".join(keys) if keys else "ninguna"))
    for it in prog.items:
        if it.kind != "fn":
            continue
        effs = ", ".join(e[0] for e in it.effects) or "pura"
        modes = ", ".join(f"{p.name}: {'' if p.mode == 'own' else p.mode + ' '}{show_type(p.type)}" for p in it.params)
        print(f"  {'pub ' if it.pub else ''}fn {it.name}({modes}) -> {show_type(it.ret)}  · efectos: {effs}"
              + (f" · {len(it.requires)} requires, {len(it.ensures)} ensures" if it.requires or it.ensures else ""))
    return 0 if not errors else 1


def cmd_human(cmd, path, root, deny, entrada="", limite=None):
    src, prog, errors, warnings = front(path)
    if prog is None and cmd != "traza":
        report(path, src, errors, warnings, False)
        return 1
    if cmd == "explica":
        print(explain_text(program_model(prog)))
        return 0
    if cmd == "modelo":
        print(json.dumps(program_model(prog), ensure_ascii=False, indent=2))
        return 0
    data = trace_src(src, path, root, deny, entrada, limite=LIMITE_TRAZA if limite is None else limite)
    print(json.dumps(data, ensure_ascii=False, indent=1))
    return 1 if prog is None else 0


LIMITE_TRAZA = 10


def trace_src(src, path, root=".", deny=(), entrada="", run=True, limite=LIMITE_TRAZA):
    """Comprueba y, si se puede, ejecuta; devuelve fuente, modelo, eventos, salida y diagnósticos.
    Con run=False solo comprueba (lo usa el patio de juegos mientras se escribe)."""
    _, prog, errors, warnings = front_src(src, path)
    if prog is None:
        return {"archivo": path, "fuente": src, "modelo": None, "eventos": [], "salida": "",
                "diagnosticos": [diag_dict(e, path, "error") for e in errors]}
    model = program_model(prog)
    diags = [diag_dict(e, path, "error") for e in errors] + [diag_dict(w, path, "aviso") for w in warnings]
    out = io.StringIO()
    events, code = [], None
    if errors:
        code = 1
    elif run:
        interp = Interp(prog, root=root, out=out, inp=io.StringIO(entrada), limite=limite)
        try:
            code, res = interp.run_main(deny=deny)
            if code:
                out.write(f"main terminó con error: {show(res.vals[0])}\n")
        except Trap as t:
            diags.append(diag_dict(t, path, "ejecucion"))
            code = 3
        events = interp.events
    return {"archivo": path, "fuente": src, "modelo": model, "eventos": events,
            "salida": out.getvalue(), "codigo": code, "diagnosticos": diags}


def show_type(t):
    return t.name + (f"[{', '.join(show_type(a) for a in t.args)}]" if t.args else "")


def main(argv):
    if len(argv) < 2 or argv[0] not in ("check", "run", "resumen", "explica", "modelo", "traza"):
        print(__doc__, file=sys.stderr)
        return 2
    cmd, path = argv[0], argv[1]
    as_json = "--json" in argv
    root, deny, limite = ".", [], None
    i = 2
    while i < len(argv):
        if argv[i] == "--root":
            root = argv[i + 1]; i += 2
        elif argv[i] == "--limite":
            try:
                limite = float(argv[i + 1])
            except (IndexError, ValueError):
                print("--limite pide un número de segundos", file=sys.stderr)
                return 2
            i += 2
        elif argv[i] == "--deny":
            deny.append(argv[i + 1]); i += 2
        else:
            i += 1
    if cmd == "resumen":
        return cmd_resumen(path)
    if cmd in ("explica", "modelo", "traza"):
        # Con --stdin, la traza lee de la entrada estándar lo que el programa leerá por teclado (read_line).
        return cmd_human(cmd, path, root, deny, sys.stdin.read() if "--stdin" in argv else "", limite)
    src, prog, errors, warnings = front(path)
    if errors or cmd == "check":
        report(path, src, errors, warnings, as_json)
        if not as_json and not errors:
            print(f"{path}: correcto" + (f" ({len(warnings)} aviso(s))" if warnings else ""), file=sys.stderr)
        return 1 if errors else 0
    if warnings and not as_json:
        report(path, src, [], warnings, False)
    interp = Interp(prog, root=root, limite=limite)
    try:
        code, res = interp.run_main(deny=deny)
    except Trap as t:
        if as_json:
            print(json.dumps({"archivo": path, "ok": False, "diagnosticos": [diag_dict(t, path, "ejecucion")]},
                             ensure_ascii=False, indent=2))
        else:
            print_text(t, path, "ejecucion", src.splitlines())
        return 3
    if code:
        print(f"main terminó con error: {show(res.vals[0])}", file=sys.stderr)
    return code


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
