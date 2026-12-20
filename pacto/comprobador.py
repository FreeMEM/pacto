"""Comprobador estático del prototipo de Pacto 0.1.

Comprueba: nombres, efectos, llaves, modos de paso (ref/mut), mutabilidad,
uso tras mover, préstamos que escapan, exhaustividad de match, aridad y
tipos cuando se conocen con seguridad.
"""
from .sintaxis import PactoError
from .tipos import (T, INT_TYPES, KEY_KINDS, BUILTIN_TYPES, RESERVED_TYPE_NAMES, KNOWN_EFFECTS,
                    KEY_METHODS, PRELUDE_ENUMS, from_tuple, from_node)

INTLIT = T("IntLit")
BOOL, TEXT, UNIT = T("Bool"), T("Text"), T("()")

# Métodos de los valores: nombre -> (tipos de receptor, aridad, muta el receptor, función de tipo devuelto)
def _elem(t):
    return t.args[0] if t and t.args else None

VALUE_METHODS = {
    "len": ({"List", "Text"}, 0, False, lambda r, a: T("U64")),
    "is_empty": ({"List", "Text"}, 0, False, lambda r, a: BOOL),
    "push": ({"List"}, 1, True, lambda r, a: UNIT),
    "pop": ({"List"}, 0, True, lambda r, a: T("Option", [_elem(r)])),
    "get": ({"List"}, 1, False, lambda r, a: T("Option", [_elem(r)])),
    "contains": ({"List", "Text"}, 1, False, lambda r, a: BOOL),
    "split": ({"Text"}, 1, False, lambda r, a: T("List", [TEXT])),
    "lines": ({"Text"}, 0, False, lambda r, a: T("List", [TEXT])),
    "trim": ({"Text"}, 0, False, lambda r, a: TEXT),
    "to_upper": ({"Text"}, 0, False, lambda r, a: TEXT),
    "starts_with": ({"Text"}, 1, False, lambda r, a: BOOL),
    "parse_int": ({"Text"}, 0, False, lambda r, a: T("Option", [T("I64")])),
    "to_text": (None, 0, False, lambda r, a: TEXT),
    "is_some": ({"Option"}, 0, False, lambda r, a: BOOL),
    "is_none": ({"Option"}, 0, False, lambda r, a: BOOL),
    "unwrap_or": ({"Option"}, 1, False, lambda r, a: _elem(r) or (a[0] if a else None)),
    "is_ok": ({"Result"}, 0, False, lambda r, a: BOOL),
    "is_err": ({"Result"}, 0, False, lambda r, a: BOOL),
}


class Var:
    __slots__ = ("name", "mutable", "mode", "type", "uid")
    _n = 0

    def __init__(self, name, mutable, mode, typ):
        Var._n += 1
        self.name, self.mutable, self.mode, self.type, self.uid = name, mutable, mode, typ, Var._n


class FnCtx:
    def __init__(self, fn):
        self.fn = fn
        self.declared = {e[0] for e in fn.effects}
        self.used = set()
        self.scopes = [{}]
        self.moved = set()       # uids movidos (estado actual)
        self.loop_depth = 0
        self.loop_outer = []     # pila: uids definidos fuera del bucle
        self.recorridas = []     # uids de las variables que un for está recorriendo
        self.in_contract = False
        self.ret = from_node(fn.ret)


class Checker:
    def __init__(self, prog, filename="programa.pacto"):
        self.prog = prog
        self.file = filename
        self.errors, self.warnings = [], []
        self.records, self.enums, self.refined, self.fns = {}, {}, {}, {}
        for name, variants in PRELUDE_ENUMS.items():
            self.enums[name] = [(v, [(f, from_tuple(t)) for f, t in fields]) for v, fields in variants]
        self.ctx = None

    # --- diagnósticos ---
    def err(self, code, kind, msg, node, fixes=None):
        self.errors.append(PactoError(code, kind, msg, node.line, node.col, fixes,
                                      self.ctx.fn.name if self.ctx else None))

    def warn(self, code, kind, msg, node, fixes=None):
        self.warnings.append(PactoError(code, kind, msg, node.line, node.col, fixes,
                                        self.ctx.fn.name if self.ctx else None))

    # --- declaración ---
    def run(self):
        for it in self.prog.items:
            if it.name in RESERVED_TYPE_NAMES and it.kind in ("record", "enum", "refined"):
                self.err("E0301", "nombre_reservado",
                         f"'{it.name}' es un nombre del sistema: no se puede redefinir (las llaves no se fabrican)", it)
                continue
            table = {"record": self.records, "enum": self.enums, "refined": self.refined, "fn": self.fns}[it.kind]
            if it.name in self.records or it.name in self.enums or it.name in self.refined or it.name in self.fns:
                self.err("E0102", "nombre_duplicado", f"'{it.name}' ya está definido", it)
                continue
            if it.kind == "enum":
                table[it.name] = [(v.name, [(f.name, from_node(f.type)) for f in v.fields]) for v in it.variants]
                self._enum_nodes = getattr(self, "_enum_nodes", {})
                self._enum_nodes[it.name] = it
            else:
                table[it.name] = it
        for it in self.prog.items:
            if it.kind == "record":
                for f in it.fields:
                    self.check_type_node(f.type, f, in_storage=True)
            elif it.kind == "enum":
                for v in it.variants:
                    for f in v.fields:
                        self.check_type_node(f.type, f, in_storage=True)
            elif it.kind == "refined":
                self.check_type_node(it.base, it)
                self.check_pure_expr(it.pred, {"value": Var("value", False, "own", from_node(it.base))}, it)
        for it in self.prog.items:
            if it.kind == "fn":
                self.check_fn(it)
        self.check_main()
        return self.errors, self.warnings

    def check_type_node(self, tn, where, in_storage=False, nested=False):
        if tn.name == "Key":
            if nested and not in_storage:
                self.key_hidden(where)
            if in_storage:
                self.err("E0302", "llave_guardada",
                         "una llave no puede guardarse en un registro ni en una enumeración: pásala como parámetro",
                         where, [{"accion": "pasar_como_parametro", "descripcion": "recibe la llave como parámetro de la función que la usa"}])
            if len(tn.args) != 1 or tn.args[0].name not in KEY_KINDS:
                self.err("E0702", "tipo_desconocido",
                         f"Key necesita un tipo de llave: {', '.join(sorted(KEY_KINDS))}", where)
            return
        if tn.name in KEY_KINDS:
            self.err("E0702", "tipo_desconocido", f"'{tn.name}' solo se usa dentro de Key[...]", where)
            return
        if tn.name not in BUILTIN_TYPES and tn.name not in self.records and tn.name not in self.enums \
                and tn.name not in self.refined:
            self.err("E0702", "tipo_desconocido", f"tipo desconocido '{tn.name}'", where)
        expected = {"List": 1, "Option": 1, "Result": 2}.get(tn.name, 0)
        if len(tn.args) != expected:
            self.err("E0702", "tipo_desconocido", f"'{tn.name}' lleva {expected} argumento(s) de tipo", where)
        for a in tn.args:
            self.check_type_node(a, where, in_storage, nested=True)

    # Las llaves solo bajan por la pila: de main a quien las usa, siempre como parámetros a la vista.
    # Ni se devuelven (E0304) ni van dentro de una lista, Option o Result (E0302), donde dejarían de verse.
    def key_hidden(self, where):
        self.err("E0302", "llave_guardada",
                 "una llave no puede ir dentro de una lista, un Option ni un Result: pásala sola, como parámetro",
                 where, [{"accion": "pasar_como_parametro", "descripcion": "pasa cada llave como un parámetro propio"}])

    def has_key(self, t):
        return t is not None and t != INTLIT and (t.name == "Key" or any(self.has_key(a) for a in t.args))

    def check_main(self):
        main = self.fns.get("main")
        if main is None:
            return
        for p in main.params:
            if p.type.name != "Key":
                self.err("E0801", "main", "main solo recibe llaves: cada parámetro debe ser Key[...]", p)
        if main.ret.name not in ("()", "Result"):
            self.err("E0801", "main", "main devuelve () o Result[(), E]", main)

    # --- utilidades de tipos ---
    def is_copy(self, t):
        if t is None or t == INTLIT:
            return True
        if t.name in INT_TYPES or t.name in ("Bool", "()"):
            return True
        if t.name in self.refined:
            return self.is_copy(from_node(self.refined[t.name].base))
        if t.name in self.enums:
            return all(not fields for _, fields in self.enums[t.name])
        if t.name in ("Option", "Result"):
            return all(self.is_copy(a) for a in t.args)
        return False

    def base_of(self, t):
        while t is not None and t.name in self.refined:
            t = from_node(self.refined[t.name].base)
        return t

    def compatible(self, exp, act):
        if exp is None or act is None:
            return True
        be, ba = self.base_of(exp), self.base_of(act)
        if act == INTLIT:
            return be.name in INT_TYPES
        if be.name in INT_TYPES and ba.name in INT_TYPES:
            return True  # el rango se comprueba en ejecución
        if be.name != ba.name:
            return False
        return all(self.compatible(x, y) for x, y in zip(be.args, ba.args))

    def expect_type(self, exp, act, node, what):
        if not self.compatible(exp, act):
            self.err("E0707", "tipos_incompatibles", f"{what}: se esperaba {exp!r} y llega {act!r}", node)

    # --- ámbitos ---
    def push(self):
        self.ctx.scopes.append({})

    def pop(self):
        self.ctx.scopes.pop()

    def declare(self, var):
        self.ctx.scopes[-1][var.name] = var
        self.ctx.moved.discard(var.uid)
        return var

    def lookup(self, name):
        for s in reversed(self.ctx.scopes):
            if name in s:
                return s[name]
        return None

    # --- funciones ---
    def check_fn(self, fn):
        self.ctx = FnCtx(fn)
        for e, line, col in fn.effects:
            if e not in KNOWN_EFFECTS:
                self.errors.append(PactoError("E0203", "efecto_desconocido",
                                              f"efecto desconocido '{e}'; los efectos son: {', '.join(sorted(KNOWN_EFFECTS))}",
                                              line, col, None, fn.name))
        self.check_type_node(fn.ret, fn)
        if self.has_key(from_node(fn.ret)):
            self.err("E0304", "llave_devuelta",
                     f"'{fn.name}' no puede devolver una llave: las llaves solo bajan, de main a quien las usa",
                     fn, [{"accion": "pasar_como_parametro",
                           "descripcion": "pasa la llave como parámetro a la función que la usa; si hay que limitarla, usa restrict allí"}])
        seen = set()
        for p in fn.params:
            self.check_type_node(p.type, p)
            if p.name in seen:
                self.err("E0102", "nombre_duplicado", f"parámetro '{p.name}' repetido", p)
            seen.add(p.name)
            self.declare(Var(p.name, p.mode == "mut", p.mode, from_node(p.type)))
        # contratos: puros
        for r in fn.requires:
            self.contract(r.expr, allow_result=False)
        for e in fn.ensures:
            self.contract(e.expr, allow_result=True)
        if fn.pub and not getattr(fn, "doc", ""):
            self.warn("W0301", "falta_documentacion",
                      f"'{fn.name}' es pública y no dice para qué sirve: añade un comentario /// encima", fn,
                      [{"accion": "documentar", "descripcion": "añade /// con una frase sobre qué hace"}])
        t, div = self.block(fn.body, consume=True, ret_ctx=True)
        if self.ctx.ret.name != "()" and not div and fn.body.tail is None:
            self.err("E0706", "falta_retorno", f"'{fn.name}' debe devolver {self.ctx.ret!r} y su cuerpo no termina en un valor", fn)
        elif fn.body.tail is not None:
            self.expect_type(self.ctx.ret, t, fn.body.tail, "valor devuelto")
        for e, line, col in fn.effects:
            # `alloc` (0.2) lo comprueba el compilador de Rust; el prototipo solo acepta el nombre.
            if e in KNOWN_EFFECTS and e != "alloc" and e not in self.ctx.used:
                self.warnings.append(PactoError("W0201", "efecto_sin_usar",
                                                f"'{fn.name}' declara '{e}' pero no lo usa: quítalo para pedir menos permisos",
                                                line, col, [{"accion": "quitar_efecto", "descripcion": f"borra '{e}' de effects"}],
                                                fn.name))
        self.ctx = None

    def contract(self, e, allow_result):
        saved = self.ctx.in_contract
        self.ctx.in_contract = True
        self.push()
        if allow_result:
            self.declare(Var("result", False, "ref", self.ctx.ret))
        t = self.expr(e, consume=False)
        self.pop()
        self.ctx.in_contract = saved
        self.expect_type(BOOL, t, e, "un contrato")

    def check_pure_expr(self, e, vars_, where):
        dummy = type("F", (), {"name": f"<predicado de {where.name}>", "effects": [], "ret": type("R", (), {"name": "()", "args": []})()})()
        self.ctx = FnCtx(dummy)
        self.ctx.in_contract = True
        for v in vars_.values():
            self.declare(v)
        t = self.expr(e, consume=False)
        self.expect_type(BOOL, t, e, "la condición del tipo")
        self.ctx = None

    # --- bloques ---
    def block(self, b, consume=True, ret_ctx=False):
        """Devuelve (tipo, diverge)."""
        self.push()
        div = False
        for s in b.stmts:
            if self.stmt(s):
                div = True
        t = None
        if b.tail is not None:
            t = self.expr(b.tail, consume=consume, returning=ret_ctx)
            if b.tail.kind == "block" or b.tail.kind in ("if", "match"):
                pass
        self.pop()
        return t, div

    def stmt(self, s):
        k = s.kind
        if k == "let":
            t = self.expr(s.value, consume=True)
            ann = None
            if s.ann is not None:
                self.check_type_node(s.ann, s)
                ann = from_node(s.ann)
                self.expect_type(ann, t, s.value, f"'{s.name}'")
            if (ann or t) is not None and (ann or t).name == "Key" and s.mutable:
                self.err("E0303", "llave_mutable", "una llave no puede ser mutable", s)
            self.declare(Var(s.name, s.mutable, "own", ann if ann is not None else (t if t != INTLIT else T("I64"))))
            return False
        if k == "assign":
            self.assign_target(s.target, s)
            t = self.expr(s.value, consume=True)
            if s.target.kind == "var":
                v = self.lookup(s.target.name)
                if v is not None:
                    self.expect_type(v.type, t, s.value, f"'{v.name}'")
                    self.ctx.moved.discard(v.uid)
            return False
        if k == "return":
            if self.ctx.in_contract:
                self.err("E0202", "efecto_en_contrato", "return no se permite aquí", s)
            if s.value is not None:
                t = self.expr(s.value, consume=True, returning=True)
                self.expect_type(self.ctx.ret, t, s.value, "valor devuelto")
            elif self.ctx.ret.name != "()":
                self.err("E0706", "falta_retorno", f"return sin valor en una función que devuelve {self.ctx.ret!r}", s)
            return True
        if k == "exprstmt":
            self.expr(s.expr, consume=True)
            return False
        raise AssertionError(k)

    def root_var(self, e):
        while e.kind in ("field", "index"):
            e = e.base
        return e if e.kind == "var" else None

    def assign_target(self, target, s):
        rv = self.root_var(target)
        if rv is None:
            self.err("E0001", "sintaxis", "destino de asignación no válido", s)
            return
        v = self.lookup(rv.name)
        if v is None:
            self.err("E0101", "nombre_no_definido", f"'{rv.name}' no está definido", rv)
            return
        if not v.mutable:
            fix = [{"accion": "declarar_mut", "descripcion": f"declara 'let mut {v.name}'"}] if v.mode == "own" else \
                  [{"accion": "pedir_mut", "descripcion": f"recibe '{v.name}' como 'mut' en lugar de 'ref'"}]
            self.err("E0401", "asignacion_inmutable", f"'{v.name}' no es mutable", s, fix)
        self.check_not_iterated(v, s)
        if target.kind != "var":
            self.check_not_moved(v, rv)
            if target.kind == "index":
                self.expr(target.idx, consume=False)

    def check_not_iterated(self, v, node):
        if v.uid in self.ctx.recorridas:
            self.err("E0505", "prestamo_solapado",
                     f"'{v.name}' se está recorriendo con for: no se puede cambiar dentro del bucle", node,
                     [{"accion": "cambiar_despues", "descripcion": "guarda los cambios en otra variable y aplícalos al salir del bucle"}])

    def check_disjoint(self, name, args):
        roots = [self.root_var(a.expr) for a in args]
        for j, a in enumerate(args):
            rj = roots[j]
            if rj is None:
                continue
            for i in range(j):
                if roots[i] is not None and roots[i].name == rj.name and "mut" in (args[i].mode, a.mode):
                    self.err("E0505", "prestamo_solapado",
                             f"'{rj.name}' se presta con 'mut' y va también en otro argumento: '{name}' vería cambiar lo que lee", a,
                             [{"accion": "separar_argumentos",
                               "descripcion": f"pasa en otra variable lo que '{name}' necesite leer de '{rj.name}'"}])
                    break

    def check_not_moved(self, v, node):
        if v.uid in self.ctx.moved:
            self.err("E0501", "uso_tras_mover",
                     f"'{v.name}' ya se entregó (se movió) antes y no se puede volver a usar", node,
                     [{"accion": "prestar", "descripcion": f"pasa 'ref {v.name}' en la llamada anterior si solo había que leerlo"}])

    def move(self, v, node, returning=False):
        if self.is_copy(v.type):
            return
        if v.mode in ("ref", "mut"):
            if returning:
                self.err("E0503", "prestamo_devuelto",
                         f"'{v.name}' es un préstamo: no se puede devolver, solo usar dentro de la función", node)
            else:
                self.err("E0502", "mover_prestamo",
                         f"'{v.name}' es un préstamo ({v.mode}): no se puede entregar; pásalo como '{v.mode} {v.name}'", node,
                         [{"accion": "pasar_prestado", "descripcion": f"usa '{v.mode} {v.name}'"}])
            return
        if self.ctx.loop_depth and self.ctx.loop_outer and v.uid in self.ctx.loop_outer[-1]:
            self.err("E0504", "mover_en_bucle",
                     f"'{v.name}' se entregaría en cada vuelta del bucle; tras la primera ya no existe", node,
                     [{"accion": "prestar", "descripcion": f"pasa 'ref {v.name}'"}])
        self.ctx.moved.add(v.uid)

    def outer_uids(self):
        return {v.uid for s in self.ctx.scopes for v in s.values()}

    # --- expresiones ---
    def expr(self, e, consume=False, returning=False):
        m = getattr(self, "x_" + e.kind)
        return m(e, consume, returning)

    def x_int(self, e, c, r):
        return INTLIT

    def x_str(self, e, c, r):
        return TEXT

    def x_bool(self, e, c, r):
        return BOOL

    def x_unit(self, e, c, r):
        return UNIT

    def x_var(self, e, consume, returning):
        if e.name in ("Key",) or e.name in KEY_KINDS:
            self.err("E0301", "llave_fabricada",
                     "las llaves no se fabrican: solo existen las que el sistema entrega a main", e,
                     [{"accion": "recibir_llave", "descripcion": "añade un parámetro Key[...] a main y pásala hasta aquí"}])
            return None
        if e.name == "None":
            return T("Option", [None])
        v = self.lookup(e.name)
        if v is None:
            if e.name == "result":
                self.err("E0101", "nombre_no_definido", "'result' solo existe dentro de ensures", e)
            elif e.name in self.fns:
                self.err("E0101", "nombre_no_definido", f"'{e.name}' es una función: llámala con ()", e)
            else:
                self.err("E0101", "nombre_no_definido", f"'{e.name}' no está definido", e)
            return None
        self.check_not_moved(v, e)
        if consume:
            self.move(v, e, returning)
        return v.type

    def x_old(self, e, c, r):
        if not self.ctx.in_contract:
            self.err("E0204", "old_fuera_de_contrato", "old(...) solo se usa en ensures", e)
        return self.expr(e.expr, consume=False)

    def x_list(self, e, consume, r):
        ts = [self.expr(i, consume=True) for i in e.items]
        for i, t in zip(e.items, ts):
            if self.has_key(t):
                self.key_hidden(i)
        elem = next((t for t in ts if t is not None), None)
        if elem == INTLIT:
            elem = T("I64")
        return T("List", [elem])

    def x_block(self, e, consume, r):
        t, _ = self.block(e, consume=consume)
        return t

    def x_unary(self, e, c, r):
        t = self.expr(e.expr, consume=False)
        if e.op == "not":
            self.expect_type(BOOL, t, e.expr, "'not'")
            return BOOL
        return t

    def x_bin(self, e, c, r):
        lt = self.expr(e.left, consume=False)
        rt = self.expr(e.right, consume=False)
        if e.op in ("and", "or"):
            self.expect_type(BOOL, lt, e.left, f"'{e.op}'")
            self.expect_type(BOOL, rt, e.right, f"'{e.op}'")
            return BOOL
        if e.op in ("==", "!=", "<", "<=", ">", ">="):
            if lt is not None and rt is not None and not (self.compatible(lt, rt) or self.compatible(rt, lt)):
                self.err("E0707", "tipos_incompatibles", f"no se puede comparar {lt!r} con {rt!r}", e)
            return BOOL
        bl, br = self.base_of(lt), self.base_of(rt)
        if e.op == "+" and (bl == TEXT or br == TEXT):
            if bl is not None and br is not None and (bl != TEXT or br != TEXT):
                self.err("E0707", "tipos_incompatibles", "solo se suma Text con Text; usa .to_text() para convertir", e,
                         [{"accion": "convertir", "descripcion": "añade .to_text() al número"}])
            return TEXT
        for side, t in ((e.left, bl), (e.right, br)):
            if t is not None and t != INTLIT and t.name not in INT_TYPES:
                self.err("E0707", "tipos_incompatibles", f"'{e.op}' necesita números y llega {t!r}", side)
        for t in (lt, rt):
            if t is not None and t != INTLIT and self.base_of(t).name in INT_TYPES:
                return self.base_of(t)
        return INTLIT if lt == INTLIT or rt == INTLIT else None

    def x_field(self, e, c, r):
        if e.base.kind == "var" and e.base.name in self.enums and self.lookup(e.base.name) is None:
            return self.enum_ctor(e.base.name, e.name, [], e)
        bt = self.base_of(self.expr(e.base, consume=False))
        if bt is None:
            return None
        if bt.name in self.records:
            for f in self.records[bt.name].fields:
                if f.name == e.name:
                    return from_node(f.type)
            self.err("E0101", "nombre_no_definido", f"'{bt.name}' no tiene el campo '{e.name}'", e)
            return None
        self.err("E0707", "tipos_incompatibles", f"{bt!r} no tiene campos", e)
        return None

    def x_index(self, e, c, r):
        bt = self.expr(e.base, consume=False)
        it = self.expr(e.idx, consume=False)
        self.expect_type(T("U64"), it, e.idx, "el índice")
        if bt is not None and bt.name != "List":
            self.err("E0707", "tipos_incompatibles", f"solo las listas se indexan con [ ] y esto es {bt!r}", e)
            return None
        return _elem(bt)

    def x_try(self, e, c, r):
        if self.ctx.ret.name not in ("Option", "Result"):
            self.err("E0705", "interrogacion", "'?' solo se usa en funciones que devuelven Option o Result", e)
        t = self.expr(e.expr, consume=True)
        if t is not None and t.name in ("Option", "Result"):
            if t.name != self.ctx.ret.name and self.ctx.ret.name in ("Option", "Result"):
                self.err("E0705", "interrogacion", f"'?' sobre {t.name} dentro de una función que devuelve {self.ctx.ret.name}", e)
            return t.args[0] if t.args else None
        return None

    def x_recordlit(self, e, consume, r):
        if e.name == "Key" or e.name in KEY_KINDS:
            self.err("E0301", "llave_fabricada", "las llaves no se fabrican", e)
            return None
        rec = self.records.get(e.name)
        if rec is None:
            self.err("E0101", "nombre_no_definido", f"no existe el registro '{e.name}'", e)
            for _, fe, _ in e.fields:
                self.expr(fe, consume=True)
            return None
        want = {f.name: from_node(f.type) for f in rec.fields}
        got = set()
        for fname, fe, ftok in e.fields:
            t = self.expr(fe, consume=True)
            if fname not in want:
                self.err("E0704", "campos", f"'{e.name}' no tiene el campo '{fname}'", fe)
            else:
                self.expect_type(want[fname], t, fe, f"el campo '{fname}'")
            if fname in got:
                self.err("E0704", "campos", f"campo '{fname}' repetido", fe)
            got.add(fname)
        missing = [f for f in want if f not in got]
        if missing:
            self.err("E0704", "campos", f"faltan campos en '{e.name}': {', '.join(missing)}", e)
        return T(e.name)

    def enum_ctor(self, enum, variant, args, e):
        for vname, fields in self.enums[enum]:
            if vname == variant:
                if len(fields) != len(args):
                    self.err("E0701", "aridad", f"{enum}.{variant} lleva {len(fields)} valor(es) y recibe {len(args)}", e)
                for (fname, ft), a in zip(fields, args):
                    if a.mode != "own":
                        self.err("E0403", "modo_de_paso", "los constructores reciben valores, sin ref ni mut", a)
                    self.expect_type(ft, self.expr(a.expr, consume=True), a, f"el campo '{fname}'")
                return T(enum)
        self.err("E0101", "nombre_no_definido", f"'{enum}' no tiene la variante '{variant}'", e)
        return None

    def check_arg(self, a, pmode, ptype, what):
        if a.mode != pmode:
            want = {"own": "sin ref ni mut", "ref": "con 'ref'", "mut": "con 'mut'"}[pmode]
            self.err("E0403", "modo_de_paso",
                     f"{what} se pasa {want}: la llamada debe decir lo mismo que la firma", a,
                     [{"accion": "ajustar_llamada", "descripcion": f"escribe el argumento {want}"}])
        if a.mode in ("ref", "mut"):
            rv = self.root_var(a.expr)
            if rv is None and a.mode == "ref" and a.expr.kind == "str":
                # Un literal de texto se presta para leer: está en memoria fija y no es de nadie.
                t = self.expr(a.expr, consume=False)
            elif rv is None:
                self.err("E0403", "modo_de_paso", "solo se presta una variable o una parte de ella", a,
                         [{"accion": "guardar_en_variable", "descripcion": "guárdalo antes en una variable: let t = …;"}])
                t = self.expr(a.expr, consume=False)
            else:
                t = self.expr(a.expr, consume=False)
                v = self.lookup(rv.name)
                if a.mode == "mut" and v is not None and not v.mutable:
                    self.err("E0402", "prestamo_mut", f"'{v.name}' no es mutable: no se puede prestar con 'mut'", a,
                             [{"accion": "declarar_mut", "descripcion": f"declara 'let mut {v.name}'"}])
                if a.mode == "mut" and v is not None:
                    self.check_not_iterated(v, a)
        else:
            t = self.expr(a.expr, consume=(pmode == "own"))
        self.expect_type(ptype, t, a, what)
        return t

    def x_call(self, e, consume, r):
        callee = e.callee
        if callee.kind == "field" and callee.base.kind == "var" and callee.base.name in self.enums:
            return self.enum_ctor(callee.base.name, callee.name, e.args, e)
        if callee.kind != "var":
            self.err("E0001", "sintaxis", "solo se llama a funciones por su nombre", e)
            return None
        name = callee.name
        if name in ("Key",) or name in KEY_KINDS:
            self.err("E0301", "llave_fabricada",
                     "las llaves no se fabrican: solo existen las que el sistema entrega a main", e,
                     [{"accion": "recibir_llave", "descripcion": "añade un parámetro Key[...] a main y pásala hasta aquí"}])
            return None
        if name in ("Some", "Ok", "Err"):
            if len(e.args) != 1:
                self.err("E0701", "aridad", f"{name} lleva un valor", e)
                return None
            t = self.expr(e.args[0].expr, consume=True)
            if t == INTLIT:
                t = T("I64")
            if self.has_key(t):
                self.key_hidden(e.args[0])
            return {"Some": T("Option", [t]), "Ok": T("Result", [t, None]), "Err": T("Result", [None, t])}[name]
        if name in self.refined:
            if len(e.args) != 1:
                self.err("E0701", "aridad", f"{name}(...) lleva un valor", e)
                return None
            t = self.expr(e.args[0].expr, consume=True)
            self.expect_type(from_node(self.refined[name].base), t, e.args[0], f"'{name}'")
            return T(name)
        fn = self.fns.get(name)
        if fn is None:
            self.err("E0101", "nombre_no_definido", f"no existe la función '{name}'", e)
            for a in e.args:
                self.expr(a.expr, consume=False)
            return None
        for eff, _, _ in fn.effects:
            self.need_effect(eff, e, f"la llamada a '{name}'")
        if len(e.args) != len(fn.params):
            self.err("E0701", "aridad", f"'{name}' recibe {len(fn.params)} argumento(s) y le llegan {len(e.args)}", e)
        for a, p in zip(e.args, fn.params):
            self.check_arg(a, p.mode, from_node(p.type), f"'{p.name}'")
        self.check_disjoint(name, e.args)
        return from_node(fn.ret)

    def need_effect(self, eff, node, why):
        if self.ctx.in_contract:
            self.err("E0202", "efecto_en_contrato", f"un contrato debe ser puro y {why} tiene el efecto '{eff}'", node)
            return
        self.ctx.used.add(eff)
        if eff not in self.ctx.declared:
            self.err("E0201", "efecto_no_declarado",
                     f"{why} usa el efecto '{eff}', que '{self.ctx.fn.name}' no declara", node,
                     [{"accion": "declarar_efecto", "descripcion": f"añade '{eff}' a effects {{...}} de '{self.ctx.fn.name}'",
                       "riesgo": "pide_revision"},
                      {"accion": "quitar_llamada", "descripcion": "quita la llamada", "riesgo": "ninguno"}])

    def x_method(self, e, consume, r):
        if e.recv.kind == "var" and e.recv.name in self.enums and self.lookup(e.recv.name) is None:
            return self.enum_ctor(e.recv.name, e.name, e.args, e)
        rt = self.expr(e.recv, consume=False)
        bt = self.base_of(rt)
        if bt is not None and bt.name == "Key":
            kind = bt.args[0].name if bt.args and bt.args[0] is not None else None
            spec = KEY_METHODS.get((kind, e.name))
            if spec is None:
                self.err("E0101", "nombre_no_definido", f"una llave {kind} no tiene el método '{e.name}'", e)
                return None
            eff, arity, ret = spec
            if eff:
                self.need_effect(eff, e, f"'{e.name}' sobre una llave {kind}")
            if len(e.args) != arity:
                self.err("E0701", "aridad", f"'{e.name}' recibe {arity} argumento(s)", e)
            for a in e.args:
                if a.mode != "own":
                    self.err("E0403", "modo_de_paso", "los métodos de las llaves reciben valores", a)
                self.expr(a.expr, consume=False)
            return from_tuple(ret)
        spec = VALUE_METHODS.get(e.name)
        if spec is None:
            self.err("E0101", "nombre_no_definido", f"no existe el método '{e.name}'", e)
            for a in e.args:
                self.expr(a.expr, consume=False)
            return None
        kinds, arity, mutates, retf = spec
        if bt is not None and kinds is not None and bt.name not in kinds:
            self.err("E0707", "tipos_incompatibles", f"{bt!r} no tiene el método '{e.name}'", e)
        if len(e.args) != arity:
            self.err("E0701", "aridad", f"'{e.name}' recibe {arity} argumento(s)", e)
        if mutates:
            rv = self.root_var(e.recv)
            v = self.lookup(rv.name) if rv else None
            if v is not None and not v.mutable:
                self.err("E0401", "asignacion_inmutable", f"'{e.name}' modifica '{v.name}', que no es mutable", e,
                         [{"accion": "declarar_mut", "descripcion": f"declara 'let mut {v.name}' o recíbelo con 'mut'"}])
            if v is not None:
                self.check_not_iterated(v, e)
        ats = []
        for a in e.args:
            if a.mode != "own":
                self.err("E0403", "modo_de_paso", "los métodos de los valores reciben valores", a)
            ats.append(self.expr(a.expr, consume=mutates))
        if e.name == "push" and ats and self.has_key(ats[0]):
            self.key_hidden(e.args[0])
        if e.name == "push" and bt is not None and bt.args and ats:
            self.expect_type(bt.args[0], ats[0], e.args[0], "el elemento")
        return retf(bt, ats)

    def x_if(self, e, consume, returning):
        ct = self.expr(e.cond, consume=False)
        self.expect_type(BOOL, ct, e.cond, "la condición de if")
        start = set(self.ctx.moved)
        t1, d1 = self.block(e.then, consume, returning)
        after_then = set(self.ctx.moved)
        self.ctx.moved = set(start)
        t2, d2 = (None, False)
        if e.els is not None:
            t2, d2 = self.block(e.els, consume, returning)
        after_else = set(self.ctx.moved)
        if d1 and not d2:
            self.ctx.moved = after_else
        elif d2 and not d1:
            self.ctx.moved = after_then
        else:
            self.ctx.moved = after_then | after_else
        return t1 if t1 is not None else t2

    def x_while(self, e, c, r):
        self.expect_type(BOOL, self.expr(e.cond, consume=False), e.cond, "la condición de while")
        self.loop_body(e.body)
        return UNIT

    def x_for(self, e, c, r):
        st = self.expr(e.start, consume=False)
        elem = INTLIT
        if e.end is not None:
            et = self.expr(e.end, consume=False)
            for side, t in ((e.start, st), (e.end, et)):
                if t is not None and t != INTLIT and self.base_of(t).name not in INT_TYPES:
                    self.err("E0707", "tipos_incompatibles", "un rango a..b necesita números", side)
            elem = st if st not in (None, INTLIT) else (et if et not in (None, INTLIT) else T("I64"))
        else:
            if st is not None and st.name != "List":
                self.err("E0707", "tipos_incompatibles", f"for recorre una lista o un rango a..b, y esto es {st!r}", e.start)
            elem = _elem(st)
        rv = self.root_var(e.start) if e.end is None else None
        iterated = self.lookup(rv.name) if rv is not None else None
        self.push()
        self.declare(Var(e.var, False, "own", elem))
        if iterated is not None:
            self.ctx.recorridas.append(iterated.uid)
        self.loop_body(e.body)
        if iterated is not None:
            self.ctx.recorridas.pop()
        self.pop()
        return UNIT

    def loop_body(self, body):
        self.ctx.loop_depth += 1
        self.ctx.loop_outer.append(self.outer_uids())
        before = set(self.ctx.moved)
        self.block(body, consume=True)
        self.ctx.moved = before | self.ctx.moved
        self.ctx.loop_outer.pop()
        self.ctx.loop_depth -= 1

    def x_match(self, e, consume, returning):
        st = self.expr(e.subj, consume=False)
        start = set(self.ctx.moved)
        results, t_out = [], None
        for arm in e.arms:
            self.ctx.moved = set(start)
            self.push()
            self.pattern(arm.pat, st)
            t = self.expr(arm.body, consume=consume, returning=returning)
            self.pop()
            if t_out is None:
                t_out = t
            results.append(set(self.ctx.moved))
        self.ctx.moved = set().union(*results) if results else start
        self.exhaustive(e, st)
        return t_out

    def variant_fields(self, enum, name, t):
        if enum == "Option" or (enum is None and name in ("Some", "None")):
            inner = t.args[0] if t is not None and t.name == "Option" and t.args else None
            return [inner] if name == "Some" else []
        if enum == "Result" or (enum is None and name in ("Ok", "Err")):
            if t is not None and t.name == "Result" and len(t.args) == 2:
                return [t.args[0]] if name == "Ok" else [t.args[1]]
            return [None]
        for vname, fields in self.enums.get(enum, []):
            if vname == name:
                return [ft for _, ft in fields]
        return None

    def pattern(self, p, t):
        if p.kind == "pbind":
            self.declare(Var(p.name, False, "own", t))
        elif p.kind == "pvariant":
            enum = p.enum
            if enum is not None and enum not in self.enums:
                self.err("E0101", "nombre_no_definido", f"no existe la enumeración '{enum}'", p)
                return
            if enum is None and p.name not in ("Some", "None", "Ok", "Err"):
                self.err("E0101", "nombre_no_definido",
                         f"'{p.name}' no es una variante conocida; escribe Enumeracion.{p.name}", p)
                return
            fields = self.variant_fields(enum, p.name, t)
            if fields is None:
                self.err("E0101", "nombre_no_definido", f"'{enum}' no tiene la variante '{p.name}'", p)
                return
            if len(fields) != len(p.subs):
                self.err("E0701", "aridad", f"la variante '{p.name}' tiene {len(fields)} valor(es) y el patrón {len(p.subs)}", p)
            for sp, ft in zip(p.subs, fields):
                self.pattern(sp, ft)

    def irrefutable(self, p):
        return p.kind in ("pwild", "pbind")

    def missing_cases(self, pats, prefix=""):
        """Devuelve los casos que faltan (lista vacía si el conjunto de patrones es exhaustivo)."""
        if not pats or any(self.irrefutable(p) for p in pats):
            return [] if pats else [prefix + "_"]
        vpats = [p for p in pats if p.kind == "pvariant"]
        if vpats:
            enum = next((p.enum for p in vpats if p.enum), None)
            names = {p.name for p in vpats}
            if enum in self.enums:
                universe = [(v, len(fs)) for v, fs in self.enums[enum]]
                label = enum + "."
            elif names & {"Some", "None"}:
                universe, label = [("Some", 1), ("None", 0)], ""
            elif names & {"Ok", "Err"}:
                universe, label = [("Ok", 1), ("Err", 1)], ""
            else:
                return [prefix + "_"]
            missing = []
            for vname, nfields in universe:
                group = [p for p in vpats if p.name == vname]
                if not group:
                    missing.append(prefix + label + vname)
                    continue
                if nfields == 0 or any(all(self.irrefutable(s) for s in p.subs) for p in group):
                    continue
                if nfields == 1:
                    missing += self.missing_cases([p.subs[0] for p in group if p.subs],
                                                  prefix + label + vname + "(")
                else:
                    missing.append(prefix + label + vname + "(...)")
            return missing
        vals = {p.value for p in pats if p.kind == "plit"}
        if vals and all(isinstance(v, bool) for v in vals):
            return [prefix + str(v).lower() for v in (True, False) if v not in vals]
        return [prefix + "_"]

    def exhaustive(self, e, st):
        missing = self.missing_cases([a.pat for a in e.arms])
        if not missing:
            return
        clean = [m + ")" * m.count("(") if not m.endswith("...)") else m for m in missing]
        if clean == ["_"]:
            self.err("E0601", "match_incompleto",
                     "este match no cubre todos los valores: añade un caso '_ =>'", e,
                     [{"accion": "anadir_caso", "descripcion": "añade '_ => ...' al final"}])
        else:
            self.err("E0601", "match_incompleto", f"faltan casos en el match: {', '.join(clean)}", e,
                     [{"accion": "anadir_caso", "descripcion": f"añade un caso para {m}"} for m in clean])


def check(prog, filename="programa.pacto"):
    return Checker(prog, filename).run()
