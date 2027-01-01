//! El árbol con tipos de un programa, un nodo por línea, como lo escribe `propio/tipado.pacto`.

use pacto_comprobar::tipado::*;
use pacto_sintaxis::ast::{Lit, Modo, Salto};
use pacto_sintaxis::Pos;

struct Vuelca {
    s: String,
    /// Los `old(…)` de la función, en el orden en que se guardan.
    viejos: Vec<u32>,
}

fn sitio(p: Pos) -> String {
    format!("{}:{}:{}", p.fichero, p.linea, p.columna)
}

fn modo(m: Modo) -> &'static str {
    match m {
        Modo::Own => "own",
        Modo::Ref => "ref",
        Modo::Mut => "mut",
    }
}

/// Los registros y las enumeraciones, con las copias de los genéricos por orden alfabético.
fn tipos(v: &mut Vuelca, p: &TPrograma) {
    for (n, campos) in &p.registros {
        let suyos: String = campos.iter().map(|(c, t)| format!(" {c}: {}", t.nombre())).collect();
        v.en(0, format!("registro {n}{suyos}"));
    }
    for (n, variantes) in &p.enums {
        let suyas: String = variantes.iter()
            .map(|(x, ts)| format!(" {x}{}", ts.iter().map(|t| format!(" ({})", t.nombre())).collect::<String>())).collect();
        v.en(0, format!("enum {n}{suyas}"));
    }
}

pub fn programa(p: &TPrograma) -> String {
    let mut v = Vuelca { s: String::new(), viejos: vec![] };
    tipos(&mut v, p);
    for (k, f) in p.fijas.iter().enumerate() {
        v.en(0, format!("fija {k} {} {}", f.nombre, f.ty.nombre()));
    }
    for r in &p.refinados {
        v.en(0, format!("refinado {} {}", r.nombre, r.base.nombre()));
        v.variables(&r.locales);
        v.expr(1, &r.pred);
    }
    for f in &p.funciones {
        v.viejos = f.olds.iter().map(|x| x.0).collect();
        let presta = if f.ret_prestado { " presta" } else { "" };
        v.en(0, format!("{} {} fn {} -> {}{presta} {}", sitio(f.pos), sitio(f.pos_ret), f.nombre, f.ret.nombre(), f.resultado.map_or(0, |r| r + 1)));
        v.variables(&f.locales);
        for (que, suyos) in [("requiere", &f.requires), ("asegura", &f.ensures)] {
            for x in suyos {
                v.en(1, format!("{que} {:?}", x.texto.as_bytes()));
                v.expr(2, &x.expr);
            }
        }
        for (_, x) in &f.olds {
            v.en(1, "viejo");
            v.expr(2, x);
        }
        v.bloque(1, &f.cuerpo);
    }
    v.s
}

impl Vuelca {
    fn en(&mut self, prof: usize, que: impl AsRef<str>) {
        self.s += &format!("{prof} {}\n", que.as_ref());
    }

    fn variables(&mut self, v: &[Local]) {
        for l in v {
            let clase = match l.clase {
                Clase::Propia => "propia",
                Clase::Ref => "ref",
                Clase::Mut => "mut",
                Clase::Vista => "vista",
            };
            let fija = l.fija.map_or(String::new(), |k| format!(" fija {k}"));
            self.en(1, format!("{} variable {}: {} {} {clase}{fija}", sitio(l.pos), l.nombre, l.ty.nombre(), l.mutable));
        }
    }

    fn bloque(&mut self, prof: usize, b: &TBloque) {
        self.en(prof, format!("bloque {}", b.ty.nombre()));
        self.dentro(prof + 1, b);
    }

    fn dentro(&mut self, prof: usize, b: &TBloque) {
        for s in &b.stmts {
            self.sentencia(prof, s);
        }
        if let Some(x) = &b.cola {
            self.expr(prof, x);
        }
    }

    fn sentencia(&mut self, prof: usize, s: &TStmt) {
        match s {
            TStmt::Abre(campos, x) => {
                self.en(prof, "abre");
                self.expr(prof + 1, x);
                for (campo, var) in campos {
                    self.en(prof + 1, format!("toma {campo} {var}"));
                }
            }
            TStmt::Let(v, x) => {
                self.en(prof, format!("let {v}"));
                self.expr(prof + 1, x);
            }
            TStmt::Asigna(d, x, pos) => {
                self.en(prof, format!("{} asigna", sitio(*pos)));
                self.expr(prof + 1, d);
                self.expr(prof + 1, x);
            }
            TStmt::Devuelve(x, pos) => {
                self.en(prof, format!("{} devuelve", sitio(*pos)));
                if let Some(x) = x {
                    self.expr(prof + 1, x);
                }
            }
            TStmt::Sale(a) => self.en(prof, match a {
                Salto::Rompe => "break",
                Salto::Sigue => "continue",
                Salto::SiNo => "si no",
            }),
            TStmt::Expr(x) => {
                self.en(prof, "suelta");
                self.expr(prof + 1, x);
            }
        }
    }

    fn patron(&mut self, prof: usize, p: &TPatron) {
        match p {
            TPatron::Comodin => self.en(prof, "comodin"),
            TPatron::Liga(v) => self.en(prof, format!("liga {v}")),
            TPatron::Lit(Lit::Int(n)) => self.en(prof, format!("es entero {n}")),
            TPatron::Lit(Lit::Str(s)) => self.en(prof, format!("es texto {:?}", s.as_bytes())),
            TPatron::Lit(Lit::Bool(b)) => self.en(prof, format!("es logico {}", *b as u8)),
            TPatron::Rango(de, a) => self.en(prof, format!("va de {de} a {a}")),
            TPatron::Varios(v) => {
                self.en(prof, "varios");
                v.iter().for_each(|s| self.patron(prof + 1, s));
            }
            TPatron::Variante(k, subs) => {
                self.en(prof, format!("es variante {k}"));
                for s in subs {
                    self.patron(prof + 1, s);
                }
            }
        }
    }

    fn expr(&mut self, prof: usize, e: &TExpr) {
        let mut hijos: Vec<&TExpr> = Vec::new();
        let que = match &e.k {
            TK::Int(n) => format!("entero {n}"),
            TK::DelFinal(k, _) => format!("del_final {k}"),
            TK::Float(x) => format!("decimal #{x}#"),
            TK::Str(s) => format!("texto {:?}", s.as_bytes()),
            TK::Bool(b) => format!("logico {}", *b as u8),
            TK::Unit => "unidad".into(),
            TK::Local(v, uso) => format!("local {v} {}", *uso as u8),
            TK::Old(k) => format!("viejo {}", self.viejos.iter().position(|x| x == k).unwrap()),
            TK::Bloque(_) => "bloque".into(),
            TK::Arit(op, ..) => format!("cuenta {op}"),
            TK::Cmp(op, ..) => format!("compara {op}"),
            TK::Campo(_, k) => format!("campo {k}"),
            TK::Carga(_, v, k) => format!("carga {v} {k}"),
            TK::Variante(k, _) => format!("variante {k}"),
            TK::Llamada(f, _) => format!("llamada {f}"),
            TK::Llave { metodo, .. } => format!("llave {metodo}"),
            TK::Metodo { nombre, .. } => format!("metodo {nombre}"),
            TK::Segun { copia, mueve, .. } => format!("segun {} {}", *copia as u8, *mueve as u8),
            TK::ParaRango(v, .., orden) => format!("para_rango {v}{}", if orden.al_reves { " reversed" } else { "" }),
            TK::ParRango { var, .. } => format!("par_rango {var}"),
            TK::ParaLista { var, copia, al_reves, .. } => format!("para_lista {var} {}{}", *copia as u8, if *al_reves { " reversed" } else { "" }),
            TK::Lista(_) => "lista".into(),
            TK::No(_) => "no".into(),
            TK::Neg(_) => "neg".into(),
            TK::Y(..) => "y".into(),
            TK::O(..) => "o".into(),
            TK::Concat(..) => "junta".into(),
            TK::Indice(..) => "indice".into(),
            TK::Copia(_) => "copia".into(),
            TK::Mover(_) => "mueve".into(),
            TK::Ref(_) => "presta".into(),
            TK::VistaDe(_) => "vista".into(),
            TK::Conv(_) => "convierte".into(),
            TK::Prueba(_) => "intenta".into(),
            TK::Registro(..) => "registro".into(),
            TK::Si(..) => "si".into(),
            TK::Mientras(..) => "mientras".into(),
            TK::ATexto(_) => "en_texto".into(),
            TK::Relleno(_) => "rellena".into(),
            TK::Nulo => "nulo".into(),
            TK::Par(..) => unreachable!("lo pone la MIR"),
        };
        self.en(prof, format!("{} {} {que}", sitio(e.pos), e.ty.nombre()));
        let prof = prof + 1;
        match &e.k {
            TK::Int(_) | TK::Float(_) | TK::Str(_) | TK::Bool(_) | TK::Unit | TK::Local(..) | TK::Old(_) | TK::Nulo | TK::Par(..) => {}
            TK::Lista(v) | TK::Variante(_, v) => hijos.extend(v),
            TK::DelFinal(_, l) => hijos.extend(l.as_deref()),
            TK::No(a) | TK::Neg(a) | TK::Campo(a, _) | TK::Carga(a, ..) | TK::Copia(a) | TK::Mover(a) | TK::Ref(a) | TK::VistaDe(a) | TK::Conv(a)
            | TK::Prueba(a) | TK::ATexto(a) | TK::Relleno(a) => hijos.push(a),
            TK::Arit(_, a, b) | TK::Cmp(_, a, b) | TK::Y(a, b) | TK::O(a, b) | TK::Concat(a, b) | TK::Indice(a, b) => hijos.extend([&**a, &**b]),
            TK::Llave { recv, args, .. } | TK::Metodo { recv, args, .. } => {
                hijos.push(recv);
                hijos.extend(args);
            }
            TK::Bloque(b) => self.dentro(prof, b),
            TK::Registro(_, v) => {
                for (k, x) in v {
                    self.en(prof, format!("parte {k}"));
                    self.expr(prof + 1, x);
                }
            }
            TK::Llamada(_, v) => {
                for a in v {
                    self.en(prof, format!("argumento {}", modo(a.modo)));
                    self.expr(prof + 1, &a.e);
                }
            }
            TK::Si(c, a, b) => {
                self.expr(prof, c);
                self.bloque(prof, a);
                if let Some(b) = b {
                    self.bloque(prof, b);
                }
            }
            TK::Segun { subj, brazos, toma, .. } => {
                self.expr(prof, subj);
                for ((p, x, si), toma) in brazos.iter().zip(toma) {
                    self.en(prof, if *toma { "brazo toma" } else { "brazo" });
                    self.patron(prof + 1, p);
                    self.expr(prof + 1, x);
                    si.iter().for_each(|c| self.expr(prof + 1, c));
                }
            }
            TK::Mientras(c, b) => {
                self.expr(prof, c);
                self.bloque(prof, b);
            }
            TK::ParaRango(_, a, b, c, orden) => {
                self.expr(prof, a);
                self.expr(prof, b);
                self.bloque(prof, c);
                orden.paso.iter().for_each(|p| self.expr(prof, p));
            }
            TK::ParRango { desde, hasta, cuerpo, con, .. } => {
                self.expr(prof, desde);
                self.expr(prof, hasta);
                self.bloque(prof, cuerpo);
                for v in con {
                    self.en(prof, format!("con {v}"));
                }
            }
            TK::ParaLista { cual, lista, cuerpo, .. } => {
                self.expr(prof, lista);
                self.bloque(prof, cuerpo);
                if let Some(c) = cual {
                    self.en(prof, format!("con {c}"));
                }
            }
        }
        for x in hijos {
            self.expr(prof, x);
        }
    }
}
