"""Tipos del prototipo de Pacto 0.1 y preludio."""

INT_RANGES = {
    "U8": (0, 2**8 - 1), "U16": (0, 2**16 - 1), "U32": (0, 2**32 - 1), "U64": (0, 2**64 - 1),
    "I8": (-2**7, 2**7 - 1), "I16": (-2**15, 2**15 - 1), "I32": (-2**31, 2**31 - 1), "I64": (-2**63, 2**63 - 1),
}
INT_TYPES = set(INT_RANGES)
KEY_KINDS = {"Console", "FsRead", "FsWrite", "Clock"}
BUILTIN_TYPES = INT_TYPES | {"Bool", "Text", "()", "List", "Option", "Result", "Key"}
RESERVED_TYPE_NAMES = BUILTIN_TYPES | KEY_KINDS | {"IoError", "Some", "None", "Ok", "Err"}

# Efectos conocidos en 0.1: todos nacen de una llave.
KNOWN_EFFECTS = {"alloc", "console.print", "console.read", "fs.read", "fs.write", "clock.read"}

# Métodos de las llaves: (tipo de llave, método) -> (efecto o None, aridad, tipo devuelto)
KEY_METHODS = {
    ("Console", "print"): ("console.print", 1, ("()",)),
    ("Console", "read_line"): ("console.read", 0, ("Option", ("Text",))),
    ("FsRead", "read_text"): ("fs.read", 1, ("Result", ("Text",), ("IoError",))),
    ("FsRead", "list"): ("fs.read", 1, ("Result", ("List", ("Text",)), ("IoError",))),
    ("FsRead", "restrict"): (None, 1, ("Key", ("FsRead",))),
    ("FsWrite", "write_text"): ("fs.write", 2, ("Result", ("()",), ("IoError",))),
    ("FsWrite", "restrict"): (None, 1, ("Key", ("FsWrite",))),
    ("Clock", "now_ms"): ("clock.read", 0, ("U64",)),
}

# Preludio: enumeraciones predefinidas.
PRELUDE_ENUMS = {
    "IoError": [("NotFound", []), ("Denied", []), ("Invalid", [("reason", ("Text",))])],
}


class T:
    """Tipo estático: nombre y argumentos. None significa 'desconocido'."""
    __slots__ = ("name", "args")

    def __init__(self, name, args=()):
        self.name, self.args = name, tuple(args)

    def __repr__(self):
        if self.name == "IntLit":
            return "un número entero"
        if not self.args:
            return self.name
        return f"{self.name}[{', '.join('?' if a is None else repr(a) for a in self.args)}]"

    def __eq__(self, o):
        return isinstance(o, T) and self.name == o.name and self.args == o.args

    def __hash__(self):
        return hash((self.name, self.args))


def from_tuple(t):
    if t is None:
        return None
    return T(t[0], [from_tuple(a) for a in t[1:]])


def from_node(n):
    if n is None:
        return None
    return T(n.name, [from_node(a) for a in n.args])
