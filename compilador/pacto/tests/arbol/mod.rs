//! El árbol de un programa, un nodo por línea, como lo escribe `propio/arbol.pacto`: cuánto de hondo está, su sitio y qué es.

use pacto_sintaxis::ast::*;
use pacto_sintaxis::{Diag, Pos, analizar, fmt_tipo};

struct Vuelca(String);

/// Los arreglos de un error, como los escribe `propio/lexico.pacto` en una línea.
pub fn arreglos(e: &Diag) -> String {
    e.arreglos.iter().map(|a| format!(" | {}: {} ({})", a.accion, a.descripcion, a.riesgo.as_deref().unwrap_or(""))).collect()
}

/// Lo que se escribe por costumbre de otros lenguajes (`arbol/costumbres.txt`): el programa, y los errores que da, separados por `⏐`,
/// con su consejo detrás de `▸`. Lo de `dentro` va en una función.
pub fn costumbres() -> Vec<(String, String)> {
    include_str!("costumbres.txt").lines().map(|l| {
        let (codigo, dice) = l.split_once(" ⇒ ").unwrap();
        let (donde, codigo) = codigo.split_once(' ').unwrap();
        let codigo = codigo.replace('⏎', "\n");
        let codigo = match donde {
            "dentro" => format!("fn f(l: mut List[I64], n: mut I64, o: Option[I64], r: Result[(), Text]) effects {{ alloc }} {{\n    {codigo}\n}}"),
            _ => codigo,
        };
        (format!("module m\n\n{codigo}\n\nfn main() {{}}\n"), dice.to_string())
    }).collect()
}

/// Lo que tiene que escribir `propio/arbol.pacto` de un programa, o su error.
pub fn arbol(fuente: &str) -> String {
    let p = match analizar(fuente) {
        Ok(p) => p,
        Err(e) => {
            return format!("{}:{} error {} {}{}\n", e.pos.linea, e.pos.columna, e.codigo, e.mensaje, arreglos(&e));
        }
    };
    let mut v = Vuelca(String::new());
    v.en(0, p.pos, format!("module {} #{}#", p.nombre, p.nivel));
    for u in &p.usos {
        v.en(1, u.pos, format!("use {}{}", u.modulo(), if u.nombres.is_some() { " elige" } else { "" }));
        v.nombres(2, u.nombres.as_deref().unwrap_or(&[]), "nombre");
    }
    for i in &p.items {
        v.item(i);
    }
    v.0
}

impl Vuelca {
    fn en(&mut self, prof: usize, pos: Pos, que: impl AsRef<str>) {
        self.0 += &format!("{prof} {}:{} {}\n", pos.linea, pos.columna, que.as_ref());
    }

    fn sin_sitio(&mut self, prof: usize, que: impl AsRef<str>) {
        self.0 += &format!("{prof} {}\n", que.as_ref());
    }

    fn nombres(&mut self, prof: usize, v: &[(String, Pos)], que: &str) {
        for (n, pos) in v {
            self.en(prof, *pos, format!("{que} {n}"));
        }
    }

    fn item(&mut self, i: &Item) {
        match i {
            Item::Fn(f) => self.funcion(1, f),
            Item::Externa(x) => {
                self.sin_sitio(1, format!("externa {:?}", x.lib.as_bytes()));
                self.funcion(2, &x.f);
            }
            Item::Recurso(r) => self.en(1, r.pos, format!("recurso {} {} {:?}", r.nombre, r.cierre, r.lib.as_bytes())),
            Item::Registro(r) => {
                self.en(1, r.pos, format!("type {} {}", r.publica as u8, r.nombre));
                self.nombres(2, &r.tipos, "param_tipo");
                self.campos(2, &r.campos);
            }
            Item::Const(c) => {
                self.en(1, c.pos, format!("const {} {}", c.publica as u8, c.nombre));
                self.tipo(2, &c.tipo);
                self.expr(2, &c.valor);
            }
            Item::Refinado(r) => {
                self.en(1, r.pos, format!("refinado {} {}", r.publica as u8, r.nombre));
                self.tipo(2, &r.base);
                self.expr(2, &r.pred);
            }
            Item::Enum(e) => {
                self.en(1, e.pos, format!("enum {} {}", e.publica as u8, e.nombre));
                self.nombres(2, &e.tipos, "param_tipo");
                for x in &e.variantes {
                    self.en(2, x.pos, format!("variante {}", x.nombre));
                    self.campos(3, &x.campos);
                }
            }
        }
    }

    fn campos(&mut self, prof: usize, v: &[Campo]) {
        for c in v {
            self.en(prof, c.pos, format!("campo {}", c.nombre));
            self.tipo(prof + 1, &c.tipo);
        }
    }

    fn funcion(&mut self, prof: usize, f: &Funcion) {
        self.en(prof, f.pos, format!("fn {} {}", f.publica as u8, f.nombre));
        let p = prof + 1;
        self.nombres(p, &f.regiones, "region");
        self.nombres(p, &f.tipos, "param_tipo");
        for (que, v) in [("Copy", &f.se_copian), ("Ord", &f.se_ordenan), ("Num", &f.numeros), ("Size", &f.tamanos)] {
            for n in v {
                self.sin_sitio(p, format!("{que} {n}"));
            }
        }
        for x in &f.params {
            self.en(p, x.pos, format!("param {} {} {}", x.nombre, x.modo.as_str(), x.region.as_deref().unwrap_or("-")));
            self.tipo(p + 1, &x.tipo);
        }
        self.sin_sitio(p, format!("da {}", f.ret_region.as_deref().unwrap_or("-")));
        self.tipo(p + 1, &f.ret);
        self.nombres(p, &f.efectos, "efecto");
        for (que, v) in [("requires", &f.requires), ("ensures", &f.ensures)] {
            for c in v {
                self.en(p, c.pos, format!("{que} {}", c.frase.as_ref().map_or("-".into(), |x| format!("{:?}", x.as_bytes()))));
                self.expr(p + 1, &c.expr);
            }
        }
        self.bloque(p, &f.cuerpo);
        self.sin_sitio(p, format!("doc {:?}", f.doc.as_bytes()));
    }

    fn tipo(&mut self, prof: usize, t: &Tipo) {
        self.en(prof, t.pos, format!("tipo {}", fmt_tipo(&Tipo { args: vec![], ..t.clone() })));
        for a in &t.args {
            self.tipo(prof + 1, a);
        }
    }

    fn bloque(&mut self, prof: usize, b: &Bloque) {
        self.en(prof, b.pos, "bloque");
        for s in &b.stmts {
            self.sentencia(prof + 1, s);
        }
        if let Some(c) = &b.cola {
            self.sin_sitio(prof + 1, "vale");
            self.expr(prof + 2, c);
        }
    }

    fn sentencia(&mut self, prof: usize, s: &Stmt) {
        let p = prof + 1;
        match s {
            Stmt::Let { nombre, mutable, ann, valor, pos } => {
                self.en(prof, *pos, format!("let {}{nombre}", if *mutable { "mut " } else { "" }));
                if let Some(t) = ann.get() {
                    self.tipo(p, t);
                }
                self.expr(p, valor);
            }
            Stmt::Alias { nombre, lugar, pos } => {
                self.en(prof, *pos, format!("alias {nombre}"));
                self.expr(p, lugar);
            }
            Stmt::Abre { tipo, campos, valor, pos } => {
                self.en(prof, *pos, format!("abre {tipo}"));
                for c in campos {
                    self.en(p, c.pos, format!("campo {} {}{}", c.campo, if c.mutable { "mut " } else { "" }, c.var.as_deref().unwrap_or("_")));
                }
                self.expr(p, valor);
            }
            Stmt::Assign { destino, valor, pos } => {
                self.en(prof, *pos, "asigna");
                self.expr(p, destino);
                self.expr(p, valor);
            }
            Stmt::Return { valor, pos } => {
                self.en(prof, *pos, "retorna");
                valor.iter().for_each(|v| self.expr(p, v));
            }
            Stmt::Sale { a, pos } => self.en(prof, *pos, match a {
                Salto::Rompe => "rompe",
                Salto::Sigue => "continua",
                Salto::SiNo => "si no",
            }),
            Stmt::Expr { expr, semi, pos } => {
                self.en(prof, *pos, format!("suelta {}", *semi as u8));
                self.expr(p, expr);
            }
        }
    }

    fn args(&mut self, prof: usize, v: &[Arg]) {
        for a in v {
            self.en(prof, a.pos, format!("argumento {}", a.modo.as_str()));
            self.expr(prof + 1, &a.expr);
        }
    }

    fn expr(&mut self, prof: usize, e: &Expr) {
        let p = prof + 1;
        let (que, hijos): (String, Vec<&Expr>) = match &e.k {
            ExprK::Block(b) => {
                // Su sitio es el de su bloque.
                assert_eq!(e.pos, b.pos);
                return self.bloque(prof, b);
            }
            ExprK::Int(n) => (format!("entero #{n}#"), vec![]),
            ExprK::Float(x) => (format!("decimal #{x}#"), vec![]),
            ExprK::Str(s) => (format!("texto {:?}", s.as_bytes()), vec![]),
            ExprK::Bool(b) => (format!("logico {b}"), vec![]),
            ExprK::Unit => ("unidad".into(), vec![]),
            ExprK::Extremo => ("extremo".into(), vec![]),
            ExprK::Var(n) => (format!("variable {n}"), vec![]),
            ExprK::Cte { .. } => unreachable!("las constantes se ponen al juntar los módulos"),
            ExprK::Old { expr, .. } => ("viejo".into(), vec![expr]),
            ExprK::Ref(x) => ("presta".into(), vec![x]),
            ExprK::List(v) => ("elementos".into(), v.iter().collect()),
            ExprK::Unary { op, expr } => (format!("unario {op}"), vec![expr]),
            ExprK::Bin { op, izq, der } => (format!("binario {op}"), vec![izq, der]),
            ExprK::Field { base, nombre } => (format!("miembro {nombre}"), vec![base]),
            ExprK::Index { base, idx } => ("indice".into(), vec![base, idx]),
            ExprK::Try(x) => ("intenta".into(), vec![x]),
            ExprK::Call { callee, .. } => ("llamada".into(), vec![callee]),
            ExprK::Method { recv, nombre, .. } => (format!("metodo {nombre}"), vec![recv]),
            ExprK::Unsafe { motivo, .. } => (format!("inseguro {:?}", motivo.as_bytes()), vec![]),
            ExprK::RecordLit { nombre, .. } => (format!("registro {nombre}"), vec![]),
            ExprK::If { cond, .. } => ("si".into(), vec![cond]),
            ExprK::Match { subj, .. } => ("segun".into(), vec![subj]),
            ExprK::While { cond, .. } => ("mientras".into(), vec![cond]),
            ExprK::For { cual, cambia, var, inicio, fin, paso, al_reves, .. } => {
                let cual = cual.as_ref().map_or(String::new(), |c| format!("{c}, "));
                let atras = if *al_reves { " reversed" } else { "" };
                (format!("para {cual}{}{var}{atras}", if *cambia { "mut " } else { "" }), std::iter::once(&**inicio).chain(fin.as_deref()).chain(paso.as_deref()).collect())
            }
        };
        self.en(prof, e.pos, que);
        for h in hijos {
            self.expr(p, h);
        }
        match &e.k {
            ExprK::Call { args, .. } | ExprK::Method { args, .. } => self.args(p, args),
            ExprK::Unsafe { cuerpo, .. } | ExprK::While { cuerpo, .. } => self.bloque(p, cuerpo),
            ExprK::RecordLit { campos, .. } => {
                for (n, x, pos) in campos {
                    self.en(p, *pos, format!("campo {n}"));
                    self.expr(p + 1, x);
                }
            }
            ExprK::If { then, els, .. } => {
                self.bloque(p, then);
                els.iter().for_each(|b| self.bloque(p, b));
            }
            ExprK::Match { brazos, .. } => {
                for b in brazos {
                    self.en(p, b.pos, "brazo");
                    self.patron(p + 1, &b.patron);
                    self.expr(p + 1, &b.cuerpo);
                    b.si.iter().for_each(|c| self.expr(p + 1, c));
                }
            }
            ExprK::For { cuerpo, par, .. } => {
                self.bloque(p, cuerpo);
                if let Some(v) = par {
                    self.sin_sitio(p, "par");
                    self.nombres(p + 1, v, "con");
                }
            }
            _ => {}
        }
    }

    fn patron(&mut self, prof: usize, x: &Patron) {
        let que = match &x.k {
            PatronK::Wild => "comodin".into(),
            PatronK::Bind(n) => format!("liga {n}"),
            PatronK::Varios(_) => "varios".into(),
            PatronK::Rango(_, _, incluido) => if *incluido { "rango entero" } else { "rango" }.into(),
            PatronK::Lit(Lit::Int(n)) => format!("entero #{n}#"),
            PatronK::Lit(Lit::Str(s)) => format!("texto {:?}", s.as_bytes()),
            PatronK::Lit(Lit::Bool(b)) => format!("logico {b}"),
            PatronK::Variant { enumeracion, nombre, .. } => {
                format!("variante {}{nombre}", enumeracion.as_ref().map_or(String::new(), |e| format!("{e}.")))
            }
        };
        self.en(prof, x.pos, que);
        if let PatronK::Variant { subs, .. } | PatronK::Varios(subs) = &x.k {
            subs.iter().for_each(|s| self.patron(prof + 1, s));
        }
        if let PatronK::Rango(de, a, _) = &x.k {
            self.patron(prof + 1, de);
            self.patron(prof + 1, a);
        }
    }
}
