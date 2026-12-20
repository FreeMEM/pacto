"""Pacto 0.1 - analizador léxico y sintáctico (prototipo)."""

KEYWORDS = {
    "module", "level", "pub", "type", "enum", "fn", "let", "mut", "ref",
    "if", "else", "match", "for", "in", "while", "return", "effects",
    "requires", "ensures", "where", "true", "false", "unsafe", "region",
    "trait", "impl", "use", "old", "result", "value", "and", "or", "not",
}
# Reservadas para versiones futuras: el analizador las rechaza como nombres.
RESERVED_FUTURE = {"unsafe", "region", "trait", "impl", "use"}

PUNCT = [
    "..", "->", "=>", "==", "!=", "<=", ">=", "+=", "-=", "*=",
    "{", "}", "(", ")", "[", "]", ",", ":", ";", ".", "=", "<", ">",
    "+", "-", "*", "/", "%", "?",
]
# Símbolos de otros lenguajes que Pacto escribe con palabras.
WORD_OPS = {"&&": "and", "||": "or", "!": "not"}


class PactoError(Exception):
    def __init__(self, code, kind, message, line=0, col=0, fixes=None, func=None):
        super().__init__(message)
        self.code, self.kind, self.message = code, kind, message
        self.line, self.col = line, col
        self.fixes = fixes or []
        self.func = func


class Token:
    __slots__ = ("kind", "value", "line", "col")

    def __init__(self, kind, value, line, col):
        self.kind, self.value, self.line, self.col = kind, value, line, col

    def __repr__(self):
        return f"{self.kind}:{self.value!r}@{self.line}:{self.col}"


def tokenize(src, docs=None):
    toks, i, line, col = [], 0, 1, 1
    n = len(src)
    while i < n:
        c = src[i]
        if c == "\n":
            i += 1; line += 1; col = 1; continue
        if c in " \t\r":
            i += 1; col += 1; continue
        if src.startswith("//", i):
            j = i
            while j < n and src[j] != "\n":
                j += 1
            if src.startswith("///", i) and docs is not None:
                docs[line] = src[i + 3:j].strip()
            i = j
            continue
        for sym, word in WORD_OPS.items():
            if src.startswith(sym, i) and not (sym == "!" and src.startswith("!=", i)):
                raise PactoError("E0004", "simbolo_por_palabra",
                                 f"Pacto escribe '{word}' en lugar de '{sym}'", line, col,
                                 [{"accion": "usar_palabra", "descripcion": f"cambia '{sym}' por '{word}'"}])
        start_line, start_col = line, col
        if c.isdigit():
            j = i
            if src.startswith("0x", i):
                j = i + 2
                while j < n and (src[j] in "0123456789abcdefABCDEF_"):
                    j += 1
                val = int(src[i + 2:j].replace("_", ""), 16)
            else:
                while j < n and (src[j].isdigit() or src[j] == "_"):
                    j += 1
                val = int(src[i:j].replace("_", ""))
            toks.append(Token("INT", val, start_line, start_col))
            col += j - i; i = j; continue
        if c.isalpha() or c == "_":
            j = i
            while j < n and (src[j].isalnum() or src[j] == "_"):
                j += 1
            word = src[i:j]
            kind = "KW" if word in KEYWORDS else "IDENT"
            toks.append(Token(kind, word, start_line, start_col))
            col += j - i; i = j; continue
        if c == '"':
            j = i + 1; buf = []
            while True:
                if j >= n or src[j] == "\n":
                    raise PactoError("E0001", "sintaxis", "texto sin cerrar", start_line, start_col,
                                     [{"accion": "cerrar_texto", "descripcion": "añade la comilla de cierre"}])
                ch = src[j]
                if ch == '"':
                    break
                if ch == "\\":
                    esc = src[j + 1] if j + 1 < n else ""
                    buf.append({"n": "\n", "t": "\t", '"': '"', "\\": "\\"}.get(esc, esc))
                    j += 2; continue
                buf.append(ch); j += 1
            toks.append(Token("STR", "".join(buf), start_line, start_col))
            col += j + 1 - i; i = j + 1; continue
        for p in PUNCT:
            if src.startswith(p, i):
                toks.append(Token("P", p, start_line, start_col))
                i += len(p); col += len(p)
                break
        else:
            raise PactoError("E0001", "sintaxis", f"carácter inesperado {c!r}", line, col)
    toks.append(Token("EOF", None, line, col))
    return toks


class Node:
    def __init__(self, kind, tok=None, **kw):
        self.kind = kind
        self.line = tok.line if tok else 0
        self.col = tok.col if tok else 0
        self.__dict__.update(kw)

    def __repr__(self):
        return f"<{self.kind} {self.line}:{self.col}>"


class Parser:
    def __init__(self, toks, docs=None):
        self.t = toks
        self.i = 0
        self.docs = docs or {}

    def doc_above(self, line):
        out = []
        l = line - 1
        while l in self.docs:
            out.insert(0, self.docs[l]); l -= 1
        return " ".join(out)

    # --- utilidades ---
    @property
    def cur(self):
        return self.t[self.i]

    def peek(self, k=1):
        return self.t[min(self.i + k, len(self.t) - 1)]

    def at(self, kind, value=None):
        tok = self.cur
        if kind in ("P", "KW"):
            return tok.kind == kind and (value is None or tok.value == value)
        return tok.kind == kind

    def eat(self, kind, value=None):
        if self.at(kind, value):
            tok = self.cur; self.i += 1; return tok
        return None

    def expect(self, kind, value=None, what=None):
        tok = self.eat(kind, value)
        if tok is None:
            want = what or (value if value else kind)
            got = self.cur.value if self.cur.kind != "EOF" else "fin del archivo"
            raise PactoError("E0001", "sintaxis", f"se esperaba {want!r} y hay {got!r}",
                             self.cur.line, self.cur.col)
        return tok

    def ident(self, what="un nombre"):
        if self.cur.kind == "KW" and self.cur.value in RESERVED_FUTURE:
            raise PactoError("E0002", "palabra_reservada",
                             f"'{self.cur.value}' está reservada para una versión futura de Pacto",
                             self.cur.line, self.cur.col)
        return self.expect("IDENT", what=what)

    # --- programa ---
    def program(self):
        tok = self.expect("KW", "module")
        path = [self.ident("el nombre del módulo").value]
        while self.eat("P", "."):
            path.append(self.ident().value)
        level = 1
        if self.eat("KW", "level"):
            level = self.expect("INT", what="un nivel (0 a 3)").value
            if level not in (0, 1, 2, 3):
                raise PactoError("E0003", "nivel", "el nivel de verificación va de 0 a 3", tok.line, tok.col)
        items = []
        while not self.at("EOF"):
            items.append(self.item())
        return Node("program", tok, name=".".join(path), level=level, items=items)

    def item(self):
        start_line = self.cur.line
        pub = bool(self.eat("KW", "pub"))
        if self.at("KW", "fn"):
            f = self.fn_decl(pub)
            f.doc = self.doc_above(start_line)
            return f
        if self.at("KW", "type"):
            return self.type_decl(pub)
        if self.at("KW", "enum"):
            return self.enum_decl(pub)
        if self.cur.kind == "KW" and self.cur.value in RESERVED_FUTURE:
            raise PactoError("E0002", "palabra_reservada",
                             f"'{self.cur.value}' está reservada: llegará en una versión posterior de Pacto",
                             self.cur.line, self.cur.col)
        raise PactoError("E0001", "sintaxis", f"se esperaba fn, type o enum y hay {self.cur.value!r}",
                         self.cur.line, self.cur.col)

    def type_expr(self):
        tok = self.cur
        if self.eat("P", "("):
            self.expect("P", ")")
            return Node("type", tok, name="()", args=[])
        name = self.ident("un tipo").value
        args = []
        if self.eat("P", "["):
            args.append(self.type_expr())
            while self.eat("P", ","):
                args.append(self.type_expr())
            self.expect("P", "]")
        return Node("type", tok, name=name, args=args)

    def fn_decl(self, pub):
        tok = self.expect("KW", "fn")
        name = self.ident("el nombre de la función").value
        self.expect("P", "(")
        params = []
        while not self.at("P", ")"):
            ptok = self.cur
            pname = self.ident("un parámetro").value
            self.expect("P", ":")
            mode = "own"
            if self.eat("KW", "ref"):
                mode = "ref"
            elif self.eat("KW", "mut"):
                mode = "mut"
            ptype = self.type_expr()
            params.append(Node("param", ptok, name=pname, mode=mode, type=ptype))
            if not self.eat("P", ","):
                break
        self.expect("P", ")")
        ret = Node("type", tok, name="()", args=[])
        if self.eat("P", "->"):
            ret = self.type_expr()
        effects = []
        if self.eat("KW", "effects"):
            self.expect("P", "{")
            while not self.at("P", "}"):
                etok = self.cur
                parts = [self.ident("un efecto").value]
                # `alloc` (0.2) es un nombre solo; los demás, `grupo.accion`.
                if self.eat("P", "."):
                    parts.append(self.ident().value)
                effects.append((".".join(parts), etok.line, etok.col))
                if not self.eat("P", ","):
                    break
            self.expect("P", "}")
        requires, ensures = [], []
        while True:
            ctok = self.cur
            if self.eat("KW", "requires"):
                requires.append(self.contract(ctok))
            elif self.eat("KW", "ensures"):
                ensures.append(self.contract(ctok))
            else:
                break
        body = self.block()
        return Node("fn", tok, name=name, pub=pub, params=params, ret=ret,
                    effects=effects, requires=requires, ensures=ensures, body=body)

    def contract(self, tok):
        e = self.expr()
        msg = None
        if self.at("STR"):
            msg = self.eat("STR").value
        return Node("contract", tok, expr=e, msg=msg)

    def type_decl(self, pub):
        tok = self.expect("KW", "type")
        name = self.ident("el nombre del tipo").value
        if self.eat("P", "="):
            base = self.type_expr()
            self.expect("KW", "where")
            pred = self.expr()
            return Node("refined", tok, name=name, pub=pub, base=base, pred=pred)
        self.expect("P", "{")
        fields = []
        while not self.at("P", "}"):
            ftok = self.cur
            fname = self.ident("un campo").value
            self.expect("P", ":")
            fields.append(Node("field", ftok, name=fname, type=self.type_expr()))
            if not self.eat("P", ","):
                break
        self.expect("P", "}")
        return Node("record", tok, name=name, pub=pub, fields=fields)

    def enum_decl(self, pub):
        tok = self.expect("KW", "enum")
        name = self.ident("el nombre de la enumeración").value
        self.expect("P", "{")
        variants = []
        while not self.at("P", "}"):
            vtok = self.cur
            vname = self.ident("una variante").value
            fields = []
            if self.eat("P", "("):
                while not self.at("P", ")"):
                    ftok = self.cur
                    fname = self.ident("un campo").value
                    self.expect("P", ":")
                    fields.append(Node("field", ftok, name=fname, type=self.type_expr()))
                    if not self.eat("P", ","):
                        break
                self.expect("P", ")")
            variants.append(Node("variant", vtok, name=vname, fields=fields))
            if not self.eat("P", ","):
                break
        self.expect("P", "}")
        return Node("enum", tok, name=name, pub=pub, variants=variants)

    # --- bloques y sentencias ---
    def block(self):
        tok = self.expect("P", "{")
        stmts, tail = [], None
        while not self.at("P", "}"):
            s = self.stmt()
            if s.kind == "exprstmt" and not s.semi:
                if self.at("P", "}"):
                    tail = s.expr
                    break
                if s.expr.kind not in ("if", "match", "block", "while", "for"):
                    raise PactoError("E0001", "sintaxis", "falta ';' al final de la sentencia",
                                     self.cur.line, self.cur.col,
                                     [{"accion": "anadir_punto_y_coma", "descripcion": "añade ';'"}])
            stmts.append(s)
        self.expect("P", "}")
        return Node("block", tok, stmts=stmts, tail=tail)

    def stmt(self):
        tok = self.cur
        if self.eat("KW", "let"):
            mutable = bool(self.eat("KW", "mut"))
            name = self.ident("un nombre").value
            ann = None
            if self.eat("P", ":"):
                ann = self.type_expr()
            self.expect("P", "=")
            val = self.expr()
            self.expect("P", ";")
            return Node("let", tok, name=name, mutable=mutable, ann=ann, value=val)
        if self.eat("KW", "return"):
            val = None
            if not self.at("P", ";"):
                val = self.expr()
            self.expect("P", ";")
            return Node("return", tok, value=val)
        if self.eat("KW", "while"):
            cond = self.expr(no_record=True)
            return Node("exprstmt", tok, expr=Node("while", tok, cond=cond, body=self.block()), semi=False)
        if self.eat("KW", "for"):
            var = self.ident("una variable").value
            self.expect("KW", "in")
            start = self.expr(no_record=True)
            end = None
            if self.eat("P", ".."):
                end = self.expr(no_record=True)
            return Node("exprstmt", tok, expr=Node("for", tok, var=var, start=start, end=end, body=self.block()),
                        semi=False)
        e = self.expr()
        for op in ("=", "+=", "-=", "*="):
            if self.at("P", op):
                optok = self.eat("P", op)
                val = self.expr()
                self.expect("P", ";")
                if e.kind not in ("var", "field", "index"):
                    raise PactoError("E0001", "sintaxis", "solo se puede asignar a una variable, un campo o una posición",
                                     optok.line, optok.col)
                if op != "=":
                    val = Node("bin", optok, op=op[0], left=e, right=val)
                return Node("assign", tok, target=e, value=val)
        semi = bool(self.eat("P", ";"))
        return Node("exprstmt", tok, expr=e, semi=semi)

    # --- expresiones ---
    BIN_LEVELS = [["or"], ["and"], ["==", "!=", "<", "<=", ">", ">="], ["+", "-"], ["*", "/", "%"]]

    def expr(self, no_record=False):
        saved = getattr(self, "no_record", False)
        self.no_record = no_record
        try:
            return self.binary(0)
        finally:
            self.no_record = saved

    def binary(self, lvl):
        if lvl == len(self.BIN_LEVELS):
            return self.unary()
        left = self.binary(lvl + 1)
        while self.cur.kind in ("P", "KW") and self.cur.value in self.BIN_LEVELS[lvl]:
            optok = self.cur; self.i += 1
            right = self.binary(lvl + 1)
            left = Node("bin", optok, op=optok.value, left=left, right=right)
            if lvl == 2 and self.cur.kind == "P" and self.cur.value in self.BIN_LEVELS[2]:
                raise PactoError("E0001", "sintaxis", "las comparaciones no se encadenan: usa 'and' entre ellas",
                                 self.cur.line, self.cur.col)
        return left

    def unary(self):
        tok = self.cur
        if self.eat("KW", "not"):
            return Node("unary", tok, op="not", expr=self.unary())
        if self.eat("P", "-"):
            return Node("unary", tok, op="-", expr=self.unary())
        return self.postfix(self.primary())

    def args(self):
        args = []
        while not self.at("P", ")"):
            atok = self.cur
            mode = "own"
            if self.eat("KW", "ref"):
                mode = "ref"
            elif self.eat("KW", "mut"):
                mode = "mut"
            args.append(Node("arg", atok, mode=mode, expr=self.expr()))
            if not self.eat("P", ","):
                break
        self.expect("P", ")")
        return args

    def postfix(self, e):
        while True:
            tok = self.cur
            if self.eat("P", "("):
                e = Node("call", tok, callee=e, args=self.args())
            elif self.eat("P", "."):
                name = self.ident("un campo o un método").value
                if self.eat("P", "("):
                    e = Node("method", tok, recv=e, name=name, args=self.args())
                else:
                    e = Node("field", tok, base=e, name=name)
            elif self.eat("P", "["):
                idx = self.expr()
                self.expect("P", "]")
                e = Node("index", tok, base=e, idx=idx)
            elif self.eat("P", "?"):
                e = Node("try", tok, expr=e)
            else:
                return e

    def primary(self):
        tok = self.cur
        if self.eat("INT"):
            return Node("int", tok, value=tok.value)
        if self.eat("STR"):
            return Node("str", tok, value=tok.value)
        if self.eat("KW", "true"):
            return Node("bool", tok, value=True)
        if self.eat("KW", "false"):
            return Node("bool", tok, value=False)
        if self.eat("KW", "result"):
            return Node("var", tok, name="result")
        if self.eat("KW", "value"):
            return Node("var", tok, name="value")
        if self.eat("KW", "old"):
            self.expect("P", "(")
            e = self.expr()
            self.expect("P", ")")
            return Node("old", tok, expr=e)
        if self.at("P", "(") and self.peek().kind == "P" and self.peek().value == ")":
            self.i += 2
            return Node("unit", tok)
        if self.eat("P", "("):
            e = self.expr()
            self.expect("P", ")")
            return e
        if self.eat("P", "["):
            items = []
            while not self.at("P", "]"):
                items.append(self.expr())
                if not self.eat("P", ","):
                    break
            self.expect("P", "]")
            return Node("list", tok, items=items)
        if self.at("P", "{"):
            return self.block()
        if self.eat("KW", "if"):
            cond = self.expr(no_record=True)
            then = self.block()
            els = None
            if self.eat("KW", "else"):
                if self.at("KW", "if"):
                    inner = self.primary()
                    els = Node("block", inner, stmts=[], tail=inner)
                else:
                    els = self.block()
            return Node("if", tok, cond=cond, then=then, els=els)
        if self.eat("KW", "match"):
            subj = self.expr(no_record=True)
            self.expect("P", "{")
            arms = []
            while not self.at("P", "}"):
                ptok = self.cur
                pat = self.pattern()
                self.expect("P", "=>")
                body = self.expr()
                arms.append(Node("arm", ptok, pat=pat, body=body))
                if not self.eat("P", ","):
                    break
            self.expect("P", "}")
            return Node("match", tok, subj=subj, arms=arms)
        if self.at("IDENT"):
            name = self.eat("IDENT").value
            # registro literal: Nombre { campo: valor, ... }
            if (name[0].isupper() and not getattr(self, "no_record", False) and self.at("P", "{")
                    and self.peek().kind == "IDENT" and self.peek(2).kind == "P" and self.peek(2).value == ":"):
                self.expect("P", "{")
                fields = []
                while not self.at("P", "}"):
                    ftok = self.cur
                    fname = self.ident().value
                    self.expect("P", ":")
                    fields.append((fname, self.expr(), ftok))
                    if not self.eat("P", ","):
                        break
                self.expect("P", "}")
                return Node("recordlit", tok, name=name, fields=fields)
            return Node("var", tok, name=name)
        if self.cur.kind == "KW" and self.cur.value in RESERVED_FUTURE:
            raise PactoError("E0002", "palabra_reservada",
                             f"'{self.cur.value}' está reservada para una versión futura de Pacto",
                             tok.line, tok.col)
        got = tok.value if tok.kind != "EOF" else "fin del archivo"
        raise PactoError("E0001", "sintaxis", f"se esperaba una expresión y hay {got!r}", tok.line, tok.col)

    def pattern(self):
        tok = self.cur
        if self.eat("INT"):
            return Node("plit", tok, value=tok.value)
        if self.eat("P", "-"):
            t = self.expect("INT")
            return Node("plit", tok, value=-t.value)
        if self.eat("STR"):
            return Node("plit", tok, value=tok.value)
        if self.eat("KW", "true"):
            return Node("plit", tok, value=True)
        if self.eat("KW", "false"):
            return Node("plit", tok, value=False)
        name = self.ident("un patrón").value
        if name == "_":
            return Node("pwild", tok)
        enum = None
        if self.eat("P", "."):
            enum, name = name, self.ident("una variante").value
        if enum is None and name not in ("Some", "None", "Ok", "Err") and not name[0].isupper():
            return Node("pbind", tok, name=name)
        subs = []
        if self.eat("P", "("):
            while not self.at("P", ")"):
                subs.append(self.pattern())
                if not self.eat("P", ","):
                    break
            self.expect("P", ")")
        return Node("pvariant", tok, enum=enum, name=name, subs=subs)


def parse(src):
    docs = {}
    toks = tokenize(src, docs)
    return Parser(toks, docs).program()
