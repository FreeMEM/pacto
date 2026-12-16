"""Convierte nodos de Pacto otra vez en texto (para contratos, explicaciones y trazas)."""

PREC = {"or": 1, "and": 2, "==": 3, "!=": 3, "<": 3, "<=": 3, ">": 3, ">=": 3,
        "+": 4, "-": 4, "*": 5, "/": 5, "%": 5}


def fmt_type(t):
    if t is None:
        return "?"
    return t.name + (f"[{', '.join(fmt_type(a) for a in t.args)}]" if t.args else "")


def fmt(e, parent=0):
    k = e.kind
    if k == "int":
        return str(e.value)
    if k == "str":
        return '"' + e.value.replace("\\", "\\\\").replace('"', '\\"') + '"'
    if k == "bool":
        return "true" if e.value else "false"
    if k == "unit":
        return "()"
    if k == "var":
        return e.name
    if k == "old":
        return f"old({fmt(e.expr)})"
    if k == "bin":
        p = PREC[e.op]
        s = f"{fmt(e.left, p)} {e.op} {fmt(e.right, p + 1)}"
        return f"({s})" if p < parent else s
    if k == "unary":
        return ("not " if e.op == "not" else "-") + fmt(e.expr, 6)
    if k == "field":
        return f"{fmt(e.base, 7)}.{e.name}"
    if k == "index":
        return f"{fmt(e.base, 7)}[{fmt(e.idx)}]"
    if k == "call":
        return f"{fmt(e.callee, 7)}({', '.join(fmt_arg(a) for a in e.args)})"
    if k == "method":
        return f"{fmt(e.recv, 7)}.{e.name}({', '.join(fmt_arg(a) for a in e.args)})"
    if k == "try":
        return fmt(e.expr, 7) + "?"
    if k == "list":
        return "[" + ", ".join(fmt(i) for i in e.items) + "]"
    if k == "recordlit":
        return e.name + " { " + ", ".join(f"{n}: {fmt(v)}" for n, v, _ in e.fields) + " }"
    return "…"


def fmt_arg(a):
    return ("" if a.mode == "own" else a.mode + " ") + fmt(a.expr)
