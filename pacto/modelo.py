"""Modelo de un programa Pacto para personas: llaves, efectos, contratos y explicaciones."""
from .formato import fmt, fmt_type
from .tipos import KEY_METHODS
from .sintaxis import Node

KEY_NAMES = {"Console": "la consola", "FsRead": "lectura de disco", "FsWrite": "escritura en disco",
             "Clock": "el reloj"}
EFFECT_PHRASES = {"alloc": "reservar memoria", "console.print": "escribir en pantalla", "console.read": "leer del teclado",
                  "fs.read": "leer archivos", "fs.write": "escribir archivos", "clock.read": "consultar el reloj"}
MODE_PHRASES = {"own": "se le entrega", "ref": "prestado para leer", "mut": "prestado para modificar"}


def walk(n):
    if not isinstance(n, Node):
        return
    yield n
    for k, v in vars(n).items():
        if k in ("type", "ret", "ann", "base_type"):
            continue
        if isinstance(v, list):
            for x in v:
                if isinstance(x, Node):
                    yield from walk(x)
                elif isinstance(x, tuple):
                    for y in x:
                        if isinstance(y, Node):
                            yield from walk(y)
        elif isinstance(v, Node):
            yield from walk(v)


def fn_model(fn, fns):
    keys = {p.name: p.type.args[0].name for p in fn.params if p.type.name == "Key" and p.type.args}
    restricts, key_uses, calls = [], [], []
    for n in walk(fn.body):  # primero, las llaves nacidas de restrict
        if n.kind == "let" and n.value.kind == "method" and n.value.name == "restrict" \
                and n.value.recv.kind == "var" and n.value.recv.name in keys:
            keys[n.name] = keys[n.value.recv.name]
            arg = n.value.args[0].expr if n.value.args else None
            restricts.append({"de": n.value.recv.name, "a": n.name, "llave": keys[n.name],
                              "carpeta": arg.value if arg is not None and arg.kind == "str" else fmt(arg) if arg else "?", "linea": n.line})
    for n in walk(fn.body):
        if n.kind == "method" and n.recv.kind == "var" and n.recv.name in keys and n.name != "restrict":
            eff = KEY_METHODS.get((keys[n.recv.name], n.name), (None,))[0]
            key_uses.append({"variable": n.recv.name, "llave": keys[n.recv.name], "metodo": n.name, "efecto": eff, "linea": n.line})
        if n.kind == "call" and n.callee.kind == "var" and n.callee.name in fns:
            callee = fns[n.callee.name]
            args = []
            for a, p in zip(n.args, callee.params):
                is_key = a.expr.kind == "var" and a.expr.name in keys
                args.append({"parametro": p.name, "modo": a.mode, "expresion": fmt(a.expr), "llave": is_key,
                             "tipo_llave": keys.get(a.expr.name) if is_key else None})
            calls.append({"fn": callee.name, "args": args, "linea": n.line})
    seen, uniq_calls = set(), []
    for c in calls:
        sig = (c["fn"], tuple((a["parametro"], a["modo"], a["llave"]) for a in c["args"]))
        if sig not in seen:
            seen.add(sig); uniq_calls.append(c)
    uses = {(u["variable"], u["metodo"]): u for u in key_uses}
    return {
        "nombre": fn.name, "pub": fn.pub, "doc": getattr(fn, "doc", ""), "linea": fn.line,
        "parametros": [{"nombre": p.name, "modo": p.mode, "tipo": fmt_type(p.type)} for p in fn.params],
        "devuelve": fmt_type(fn.ret), "efectos": [e[0] for e in fn.effects], "pura": not fn.effects,
        "requires": [{"codigo": fmt(c.expr), "frase": c.msg} for c in fn.requires],
        "ensures": [{"codigo": fmt(c.expr), "frase": c.msg} for c in fn.ensures],
        "restricciones": restricts, "usos_de_llave": list(uses.values()), "llamadas": uniq_calls,
    }


def program_model(prog):
    fns = {i.name: i for i in prog.items if i.kind == "fn"}
    model = {"modulo": prog.name, "nivel": prog.level,
             "funciones": [fn_model(f, fns) for f in fns.values()],
             "tipos": [{"nombre": i.name, "clase": i.kind} for i in prog.items if i.kind != "fn"]}
    main = fns.get("main")
    model["llaves_pedidas"] = [p.type.args[0].name for p in main.params if p.type.args] if main else []
    for f in model["funciones"]:
        f["explicacion"] = explain(f)
    return model


def join_es(items):
    items = list(items)
    if len(items) <= 1:
        return "".join(items)
    return ", ".join(items[:-1]) + " y " + items[-1]


def contract_phrase(c):
    return c["frase"] if c["frase"] else c["codigo"]


def explain(f):
    lines = []
    if f["doc"]:
        lines.append(f["doc"])
    if f["parametros"]:
        parts = []
        for p in f["parametros"]:
            if p["tipo"].startswith("Key["):
                kind = p["tipo"][4:-1]
                parts.append(f"{p['nombre']}, una llave de {KEY_NAMES.get(kind, kind)}")
            else:
                parts.append(f"{p['nombre']} ({p['tipo']}, {MODE_PHRASES[p['modo']]})")
        lines.append("Recibe " + join_es(parts) + ".")
    if f["devuelve"] != "()":
        lines.append(f"Devuelve {f['devuelve']}.")
    if f["pura"]:
        lines.append("Es pura: no toca pantalla, teclado, disco ni reloj.")
    else:
        lines.append("Puede " + join_es(EFFECT_PHRASES.get(e, e) for e in f["efectos"]) + ".")
    for r in f["restricciones"]:
        lines.append(f"Limita su llave de {KEY_NAMES.get(r['llave'], r['llave'])} a la carpeta {r['carpeta']}/.")
    if f["llamadas"]:
        lines.append("Usa " + join_es(sorted({c['fn'] for c in f['llamadas']})) + ".")
    for r in f["requires"]:
        lines.append("Exige: " + contract_phrase(r) + ".")
    for e in f["ensures"]:
        lines.append("Garantiza: " + contract_phrase(e) + ".")
    return lines


def explain_text(model):
    out = [f"Módulo {model['modulo']} (nivel {model['nivel']})."]
    if model["llaves_pedidas"]:
        out.append("Pide al sistema: " + join_es(KEY_NAMES.get(k, k) for k in model["llaves_pedidas"]) + ".")
    for f in model["funciones"]:
        out.append("")
        out.append(f"{f['nombre']}")
        out += ["  " + l for l in f["explicacion"]]
    return "\n".join(out)
