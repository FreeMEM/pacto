"""Intérprete del prototipo de Pacto 0.1: ejecuta contratos (nivel 1) y llaves."""
import copy
import os
import sys
import time

from .sintaxis import PactoError
from .tipos import INT_RANGES, KEY_METHODS, PRELUDE_ENUMS
from .formato import fmt

ANY_INT = (-2**63, 2**64 - 1)


class Trap(PactoError):
    pass


class Unit:
    def __repr__(self):
        return "()"

    def __eq__(self, o):
        return isinstance(o, Unit)

    def __hash__(self):
        return 0


UNIT = Unit()


class Rec:
    def __init__(self, name, fields):
        self.name, self.fields = name, fields

    def __eq__(self, o):
        return isinstance(o, Rec) and self.name == o.name and self.fields == o.fields


class EnumV:
    def __init__(self, enum, variant, vals=()):
        self.enum, self.variant, self.vals = enum, variant, tuple(vals)

    def __eq__(self, o):
        return isinstance(o, EnumV) and (self.enum, self.variant, self.vals) == (o.enum, o.variant, o.vals)


class KeyV:
    def __init__(self, kind, root):
        self.kind, self.root = kind, root

    def __deepcopy__(self, memo):
        return self


def has_key(v):
    """¿Lleva una llave dentro, a cualquier profundidad? Segunda capa de E0302 y E0304."""
    if isinstance(v, KeyV):
        return True
    if isinstance(v, (list, tuple)):
        return any(has_key(x) for x in v)
    if isinstance(v, EnumV):
        return any(has_key(x) for x in v.vals)
    if isinstance(v, Rec):
        return any(has_key(x) for x in (v.fields.values() if isinstance(v.fields, dict) else v.fields))
    return False


def some(v):
    return EnumV("Option", "Some", (v,))


NONE = EnumV("Option", "None")


def ok(v):
    return EnumV("Result", "Ok", (v,))


def err(v):
    return EnumV("Result", "Err", (v,))


def show(v):
    if isinstance(v, bool):
        return "true" if v else "false"
    if isinstance(v, (int, str)):
        return str(v)
    if isinstance(v, Unit):
        return "()"
    if isinstance(v, list):
        return "[" + ", ".join(show_inner(x) for x in v) + "]"
    if isinstance(v, Rec):
        return v.name + " { " + ", ".join(f"{k}: {show_inner(x)}" for k, x in v.fields.items()) + " }"
    if isinstance(v, EnumV):
        prefix = "" if v.enum in ("Option", "Result") else v.enum + "."
        return prefix + v.variant + ("(" + ", ".join(show_inner(x) for x in v.vals) + ")" if v.vals else "")
    if isinstance(v, KeyV):
        return f"<llave {v.kind}>"
    return repr(v)


def short(s, n=90):
    return s if len(s) <= n else s[:n - 1] + "…"


def show_inner(v):
    return '"' + v + '"' if isinstance(v, str) else show(v)


class Cell:
    __slots__ = ("v",)

    def __init__(self, v):
        self.v = v

    def get(self):
        return self.v

    def set(self, v):
        self.v = v


class PlaceCell:
    def __init__(self, getter, setter):
        self.get, self.set = getter, setter


class ReturnSig(Exception):
    def __init__(self, v):
        self.v = v


class Interp:
    def __init__(self, prog, root=".", out=None, inp=None, limite=None):
        self.prog = prog
        # Resuelta: con los enlaces seguidos, para comparar con lo mismo en resolve().
        self.root = os.path.realpath(root)
        self.out = out or sys.stdout
        self.inp = inp or sys.stdin
        self.fns = {i.name: i for i in prog.items if i.kind == "fn"}
        self.records = {i.name: i for i in prog.items if i.kind == "record"}
        self.refined = {i.name: i for i in prog.items if i.kind == "refined"}
        self.enums = {i.name: [v.name for v in i.variants] for i in prog.items if i.kind == "enum"}
        for n, vs in PRELUDE_ENUMS.items():
            self.enums[n] = [v for v, _ in vs]
        self.contracts = prog.level >= 1
        self.fn_stack = []
        self.events = []
        self.max_events = 3000
        # Llamadas anidadas como máximo. Cada una gasta unos 6 niveles de Python: run_main sube su límite lo justo.
        self.max_depth = 2000
        # Plazo en segundos (None: sin plazo). Lo miran los bucles y las llamadas: un bucle sin fin para con R0010.
        self.limite = limite
        self.hasta = None if limite is None else time.monotonic() + limite

    def emit(self, t, **kw):
        # El fallo con que termina el programa entra siempre, aunque los eventos ya estén en su tope (un bucle sin fin
        # los llena con sus cambios): si no, la traza acabaría sin decir por qué se paró.
        if len(self.events) < self.max_events or t == "fallo":
            ev = {"id": len(self.events), "t": t, "nivel": len(self.fn_stack)}
            ev.update(kw)
            self.events.append(ev)

    def key_label(self, k):
        rel = os.path.relpath(k.root, self.root)
        where = "" if k.kind in ("Console", "Clock") else (": " + ("raíz" if rel == "." else rel + "/"))
        return f"<llave {k.kind}{where}>"

    def label(self, v):
        return self.key_label(v) if isinstance(v, KeyV) else short(show_inner(v))

    # --- trampas ---
    def trap(self, code, kind, msg, node):
        fn = self.fn_stack[-1] if self.fn_stack else None
        self.emit("fallo", fn=fn, codigo=code, mensaje=msg)
        raise Trap(code, kind, msg, node.line if node else 0, node.col if node else 0, None, fn)

    def check_int(self, v, node, typename=None):
        lo, hi = INT_RANGES.get(typename, ANY_INT)
        if not (lo <= v <= hi):
            what = f"del rango de {typename} ({lo}..{hi})" if typename else "de los enteros de 64 bits"
            self.trap("R0003", "desbordamiento", f"desbordamiento: {v} se sale {what}", node)
        return v

    def check_value(self, tnode, v, node):
        """Comprueba rangos de enteros y tipos refinados en las fronteras."""
        if tnode is None:
            return v
        name = tnode.name
        if name in INT_RANGES and isinstance(v, int) and not isinstance(v, bool):
            return self.check_int(v, node, name)
        if name in self.refined:
            r = self.refined[name]
            self.check_value(r.base, v, node)
            env = [{"value": Cell(v)}]
            if not self.eval(r.pred, env):
                self.trap("R0006", "tipo_refinado", f"el valor {show_inner(v)} no cumple la condición de {name}", node)
        return v

    # --- ejecución ---
    def run_main(self, deny=()):
        main = self.fns.get("main")
        if main is None:
            raise Trap("E0801", "main", "el programa no tiene fn main", 0, 0)
        args = []
        for p in main.params:
            kind = p.type.args[0].name
            if kind in deny:
                raise Trap("R0007", "llave_denegada", f"el sistema no concede la llave {kind}", p.line, p.col, None, "main")
            args.append(KeyV(kind, self.root))
        old_limit = sys.getrecursionlimit()
        sys.setrecursionlimit(max(old_limit, self.max_depth * 12 + 1000))
        try:
            res = self.call(main, [Cell(a) for a in args], main)
        except RecursionError:
            # Lo que el límite de llamadas no ve (una expresión muy anidada, una pila más corta, como la del navegador).
            self.trap("R0009", "recursion_profunda",
                      f"el programa se hunde demasiado ({len(self.fn_stack)} llamadas anidadas y no queda pila); "
                      "mira el caso que corta la recursión", None)
        finally:
            sys.setrecursionlimit(old_limit)
        if isinstance(res, EnumV) and res.enum == "Result" and res.variant == "Err":
            return 1, res
        return 0, res

    def call(self, fn, cells, node):
        self.plazo(node)
        caller = self.fn_stack[-1] if self.fn_stack else None
        if len(self.fn_stack) >= self.max_depth:
            self.trap("R0009", "recursion_profunda",
                      f"'{fn.name}' va por {len(self.fn_stack)} llamadas anidadas, el máximo; "
                      "mira el caso que corta la recursión", node)
        self.emit("llamada", fn=fn.name, desde=caller,
                  args={p.name: {"modo": p.mode, "valor": self.label(c.get())} for p, c in zip(fn.params, cells)})
        self.fn_stack.append(fn.name)
        env = [{}]
        for p, c in zip(fn.params, cells):
            if p.mode == "own":
                c = Cell(c.get())
            self.check_value(p.type, c.get(), node)
            env[0][p.name] = c
        olds = {}
        if self.contracts:
            for r in fn.requires:
                okv = bool(self.eval(r.expr, env))
                self.emit("contrato", fn=fn.name, clase="requires", texto=r.msg or fmt(r.expr), ok=okv)
                if not okv:
                    why = f": {r.msg}" if r.msg else ""
                    self.trap("R0001", "requires_incumplido",
                              f"no se cumple 'requires' de '{fn.name}' al llamarla{why}", r.expr)
            for e in fn.ensures:
                self.collect_olds(e.expr, env, olds)
        try:
            v = self.eval_block(fn.body, env)
        except ReturnSig as rs:
            v = rs.v
        if has_key(v):
            self.trap("R0007", "llave_devuelta", f"'{fn.name}' intenta devolver una llave: las llaves solo bajan", fn)
        self.check_value(fn.ret, v, fn.body.tail or fn)
        if self.contracts:
            cenv = env + [{"result": Cell(v), "__olds__": Cell(olds)}]
            for e in fn.ensures:
                okv = bool(self.eval(e.expr, cenv))
                self.emit("contrato", fn=fn.name, clase="ensures", texto=e.msg or fmt(e.expr), ok=okv)
                if not okv:
                    why = f": {e.msg}" if e.msg else ""
                    self.trap("R0002", "ensures_incumplido",
                              f"'{fn.name}' devolvió {show_inner(v)} y no cumple su 'ensures'{why}", e.expr)
        self.fn_stack.pop()
        self.emit("retorno", fn=fn.name, valor=self.label(v))
        return v

    def collect_olds(self, e, env, olds):
        if type(e).__name__ != "Node":
            return
        if e.kind == "old":
            olds[id(e)] = copy.deepcopy(self.eval(e.expr, env))
            return
        for k, v in vars(e).items():
            if isinstance(v, list):
                for x in v:
                    if type(x).__name__ == "Node":
                        self.collect_olds(x, env, olds)
                    elif isinstance(x, tuple):
                        for y in x:
                            if type(y).__name__ == "Node":
                                self.collect_olds(y, env, olds)
            elif type(v).__name__ == "Node" and k not in ("type", "ret", "ann"):
                self.collect_olds(v, env, olds)

    def lookup(self, env, name, node):
        for s in reversed(env):
            if name in s:
                return s[name]
        self.trap("R0099", "interno", f"'{name}' no está definido", node)

    def eval_block(self, b, env):
        env.append({})
        try:
            for s in b.stmts:
                self.exec(s, env)
            return self.eval(b.tail, env) if b.tail is not None else UNIT
        finally:
            env.pop()

    def exec(self, s, env):
        k = s.kind
        if k == "let":
            v = self.eval(s.value, env)
            if s.value.kind in ("field", "index"):
                v = copy.deepcopy(v)
            if s.ann is not None:
                self.check_value(s.ann, v, s)
            env[-1][s.name] = Cell(v)
        elif k == "assign":
            v = self.eval(s.value, env)
            if s.value.kind in ("field", "index"):
                v = copy.deepcopy(v)
            self.place(s.target, env).set(v)
            root = s.target
            while root.kind in ("field", "index"):
                root = root.base
            self.emit("cambio", fn=self.fn_stack[-1], var=root.name, destino=fmt(s.target),
                      valor=self.label(self.lookup(env, root.name, s).get()))
        elif k == "return":
            raise ReturnSig(self.eval(s.value, env) if s.value is not None else UNIT)
        elif k == "exprstmt":
            self.eval(s.expr, env)

    def place(self, e, env):
        if e.kind == "var":
            return self.lookup(env, e.name, e)
        if e.kind == "field":
            base = self.place(e.base, env)

            def g():
                return base.get().fields[e.name]

            def st(v):
                base.get().fields[e.name] = v
            return PlaceCell(g, st)
        if e.kind == "index":
            base = self.place(e.base, env)
            i = self.eval(e.idx, env)

            def g():
                lst = base.get()
                if not (0 <= i < len(lst)):
                    self.trap("R0004", "indice_fuera", f"índice {i} fuera de la lista de {len(lst)} elementos", e)
                return lst[i]

            def st(v):
                lst = base.get()
                if not (0 <= i < len(lst)):
                    self.trap("R0004", "indice_fuera", f"índice {i} fuera de la lista de {len(lst)} elementos", e)
                lst[i] = v
            return PlaceCell(g, st)
        c = Cell(self.eval(e, env))
        return c

    def eval(self, e, env):
        return getattr(self, "e_" + e.kind)(e, env)

    def e_int(self, e, env):
        return e.value

    def e_str(self, e, env):
        return e.value

    def e_bool(self, e, env):
        return e.value

    def e_unit(self, e, env):
        return UNIT

    def e_var(self, e, env):
        if e.name == "None":
            return NONE
        return self.lookup(env, e.name, e).get()

    def e_old(self, e, env):
        return self.lookup(env, "__olds__", e).get()[id(e)]

    def e_list(self, e, env):
        return [self.eval(i, env) for i in e.items]

    def e_block(self, e, env):
        return self.eval_block(e, env)

    def e_unary(self, e, env):
        v = self.eval(e.expr, env)
        if e.op == "not":
            return not v
        return self.check_int(-v, e)

    def e_bin(self, e, env):
        op = e.op
        if op == "and":
            return bool(self.eval(e.left, env)) and bool(self.eval(e.right, env))
        if op == "or":
            return bool(self.eval(e.left, env)) or bool(self.eval(e.right, env))
        a, b = self.eval(e.left, env), self.eval(e.right, env)
        if op == "==":
            return a == b
        if op == "!=":
            return a != b
        if op in ("<", "<=", ">", ">="):
            if type(a) is not type(b):
                self.trap("R0008", "tipos_incompatibles", f"no se puede comparar {show_inner(a)} con {show_inner(b)}", e)
            return {"<": a < b, "<=": a <= b, ">": a > b, ">=": a >= b}[op]
        if op == "+" and isinstance(a, str) and isinstance(b, str):
            return a + b
        if not (isinstance(a, int) and isinstance(b, int)) or isinstance(a, bool) or isinstance(b, bool):
            self.trap("R0008", "tipos_incompatibles", f"'{op}' entre {show_inner(a)} y {show_inner(b)}", e)
        if op in ("/", "%") and b == 0:
            self.trap("R0005", "division_por_cero", "división por cero", e)
        if op == "+":
            r = a + b
        elif op == "-":
            r = a - b
        elif op == "*":
            r = a * b
        elif op == "/":
            q = abs(a) // abs(b)
            r = q if (a >= 0) == (b > 0) else -q
        else:
            q = abs(a) // abs(b)
            q = q if (a >= 0) == (b > 0) else -q
            r = a - b * q
        return self.check_int(r, e)

    def e_field(self, e, env):
        if e.base.kind == "var" and e.base.name in self.enums and not any(e.base.name in s for s in env):
            return EnumV(e.base.name, e.name)
        return self.eval(e.base, env).fields[e.name]

    def e_index(self, e, env):
        return self.place(e, env).get()

    def e_try(self, e, env):
        v = self.eval(e.expr, env)
        if v.variant in ("Some", "Ok"):
            return v.vals[0]
        raise ReturnSig(v)

    def e_recordlit(self, e, env):
        rec = self.records[e.name]
        types = {f.name: f.type for f in rec.fields}
        vals = {}
        for fname, fe, ftok in e.fields:
            v = self.eval(fe, env)
            self.check_value(types.get(fname), v, fe)
            vals[fname] = v
        return Rec(e.name, {f.name: vals[f.name] for f in rec.fields})

    def arg_cell(self, a, env):
        if a.mode == "mut":
            return self.place(a.expr, env)
        return Cell(self.eval(a.expr, env))

    def e_call(self, e, env):
        c = e.callee
        if c.kind == "field":
            enum_node = next((i for i in self.prog.items if i.kind == "enum" and i.name == c.base.name), None)
            vals = [self.eval(a.expr, env) for a in e.args]
            if enum_node:
                var = next(v for v in enum_node.variants if v.name == c.name)
                for f, v in zip(var.fields, vals):
                    self.check_value(f.type, v, e)
            return EnumV(c.base.name, c.name, vals)
        name = c.name
        if name == "Some":
            return some(self.eval(e.args[0].expr, env))
        if name == "Ok":
            return ok(self.eval(e.args[0].expr, env))
        if name == "Err":
            return err(self.eval(e.args[0].expr, env))
        if name in self.refined:
            v = self.eval(e.args[0].expr, env)
            return self.check_value(type("TN", (), {"name": name})(), v, e)
        fn = self.fns[name]
        cells = [self.arg_cell(a, env) for a in e.args]
        return self.call(fn, cells, e)

    def e_method(self, e, env):
        if e.recv.kind == "var" and e.recv.name in self.enums and not any(e.recv.name in s for s in env):
            enum_node = next((i for i in self.prog.items if i.kind == "enum" and i.name == e.recv.name), None)
            vals = [self.eval(a.expr, env) for a in e.args]
            if enum_node:
                var = next(v for v in enum_node.variants if v.name == e.name)
                for f, v in zip(var.fields, vals):
                    self.check_value(f.type, v, e)
            return EnumV(e.recv.name, e.name, vals)
        recv_place = self.place(e.recv, env) if e.recv.kind in ("var", "field", "index") else Cell(self.eval(e.recv, env))
        r = recv_place.get()
        args = [self.eval(a.expr, env) for a in e.args]
        if isinstance(r, KeyV):
            res = self.key_method(r, e.name, args, e)
            from .tipos import KEY_METHODS
            eff = KEY_METHODS.get((r.kind, e.name), (None,))[0]
            if e.name == "restrict":
                self.emit("restriccion", fn=self.fn_stack[-1], llave=self.key_label(r),
                          variable=fmt(e.recv), nueva=self.key_label(res))
            else:
                self.emit("efecto", fn=self.fn_stack[-1], efecto=eff, metodo=e.name, llave=self.key_label(r),
                          variable=fmt(e.recv), detalle=[self.label(a) for a in args], resultado=self.label(res))
            return res
        n = e.name
        if n == "to_text":
            return show(r)
        if n == "len":
            return len(r)
        if n == "is_empty":
            return len(r) == 0
        if n == "push":
            r.append(args[0])
            self.emit("cambio", fn=self.fn_stack[-1], var=fmt(e.recv), destino=fmt(e.recv) + ".push(…)",
                      valor=self.label(r))
            return UNIT
        if n == "pop":
            res = some(r.pop()) if r else NONE
            self.emit("cambio", fn=self.fn_stack[-1], var=fmt(e.recv), destino=fmt(e.recv) + ".pop()",
                      valor=self.label(r))
            return res
        if n == "get":
            i = args[0]
            return some(r[i]) if 0 <= i < len(r) else NONE
        if n == "contains":
            return args[0] in r
        if n == "split":
            return r.split(args[0])
        if n == "lines":
            return r.splitlines()
        if n == "trim":
            return r.strip()
        if n == "to_upper":
            return r.upper()
        if n == "starts_with":
            return r.startswith(args[0])
        if n == "parse_int":
            try:
                return some(self.check_int(int(r.strip()), e, "I64"))
            except ValueError:
                return NONE
        if n == "is_some":
            return r.variant == "Some"
        if n == "is_none":
            return r.variant == "None"
        if n == "unwrap_or":
            return r.vals[0] if r.variant == "Some" else args[0]
        if n == "is_ok":
            return r.variant == "Ok"
        if n == "is_err":
            return r.variant == "Err"
        self.trap("R0099", "interno", f"método desconocido {n}", e)

    # --- llaves ---
    def resolve(self, key, path):
        # realpath sigue los enlaces simbólicos: un enlace dentro de la carpeta que lleva fuera queda fuera.
        # (abspath no los sigue, y un enlace en datos/ hacia fuera dejaba leer, listar y escribir fuera.)
        full = os.path.realpath(os.path.join(key.root, path))
        root = os.path.realpath(key.root)
        if os.path.commonpath([full, root]) != root:
            return None
        return full

    def key_method(self, k, name, args, e):
        # La llave solo hace lo que dice su tipo, aunque el comprobador no haya pasado o se equivoque: la tabla es la
        # misma que usa él (tipos.KEY_METHODS), así que las dos capas no pueden separarse.
        if (k.kind, name) not in KEY_METHODS:
            self.trap("R0007", "llave_sin_permiso", f"una llave {k.kind} no permite {name}", e)
        if name == "print":
            self.out.write(show(args[0]) + "\n"); self.out.flush()
            return UNIT
        if name == "read_line":
            line = self.inp.readline()
            return some(line.rstrip("\n")) if line else NONE
        if name == "now_ms":
            return int(time.time() * 1000)
        if name == "restrict":
            sub = self.resolve(k, args[0])
            if sub is None:
                self.trap("R0007", "llave_ampliada", "restrict no puede salir de la carpeta de la llave", e)
            return KeyV(k.kind, sub)
        if name in ("read_text", "list", "write_text"):
            full = self.resolve(k, args[0])
            if full is None:
                return err(EnumV("IoError", "Denied"))
            try:
                if name == "read_text":
                    with open(full, encoding="utf-8") as f:
                        return ok(f.read())
                if name == "list":
                    return ok(sorted(os.listdir(full)))
                with open(full, "w", encoding="utf-8") as f:
                    f.write(args[1])
                return ok(UNIT)
            except FileNotFoundError:
                return err(EnumV("IoError", "NotFound"))
            except OSError as ex:
                return err(EnumV("IoError", "Invalid", (str(ex.strerror),)))
        self.trap("R0099", "interno", f"método de llave desconocido {name}", e)

    # --- control ---
    def e_if(self, e, env):
        if self.eval(e.cond, env):
            return self.eval_block(e.then, env)
        if e.els is not None:
            return self.eval_block(e.els, env)
        return UNIT

    def plazo(self, node):
        if self.hasta is not None and time.monotonic() > self.hasta:
            self.trap("R0010", "tiempo_agotado",
                      f"el programa lleva más de {self.limite:g} s sin terminar; ¿un bucle que no acaba nunca?", node)

    def e_while(self, e, env):
        while self.eval(e.cond, env):
            self.plazo(e)
            self.eval_block(e.body, env)
        return UNIT

    def e_for(self, e, env):
        if e.end is not None:
            seq = range(self.eval(e.start, env), self.eval(e.end, env))
        else:
            seq = list(self.eval(e.start, env))
        for x in seq:
            self.plazo(e)
            env.append({e.var: Cell(x)})
            try:
                self.eval_block(e.body, env)
            finally:
                env.pop()
        return UNIT

    def e_match(self, e, env):
        v = self.eval(e.subj, env)
        for arm in e.arms:
            binds = {}
            if self.match(arm.pat, v, binds):
                env.append({k: Cell(x) for k, x in binds.items()})
                try:
                    return self.eval(arm.body, env)
                finally:
                    env.pop()
        self.trap("R0099", "interno", "ningún caso del match encaja", e)

    def match(self, p, v, binds):
        if p.kind == "pwild":
            return True
        if p.kind == "pbind":
            binds[p.name] = v
            return True
        if p.kind == "plit":
            return v == p.value and type(v) is type(p.value)
        if p.kind == "pvariant":
            if not isinstance(v, EnumV) or v.variant != p.name:
                return False
            if p.enum is not None and v.enum != p.enum:
                return False
            return all(self.match(sp, sv, binds) for sp, sv in zip(p.subs, v.vals))
        return False
