//! Análisis sintáctico: tokens → árbol, con los mismos errores (E0001–E0003) que el prototipo.

use crate::ast::*;
use crate::medidas;
use crate::lexico::{ABRE_F, CIERRA_F, tokenize_fichero, Tk, Token, RESERVED_FUTURE};
use crate::{Arreglo, Diag, Pos};
use std::collections::HashMap;
use std::sync::OnceLock;

type R<T> = Result<T, Diag>;

/// Analiza un programa completo.
pub fn analizar(fuente: &str) -> R<Programa> {
    analizar_fichero(fuente, 0)
}

/// Analiza un fichero de un programa de varios: sus posiciones llevan su número.
pub fn analizar_fichero(fuente: &str, fichero: u16) -> R<Programa> {
    let (toks, docs) = tokenize_fichero(fuente, fichero)?;
    let mut p = Parser { t: toks, i: 0, docs, no_record: false, en_contrato: false, olds: 0, empezada: None, mutables: vec![] };
    p.programa().map_err(|d| crate::costumbres::aconseja(&p.t, d))
}

struct Parser {
    t: Vec<Token>,
    i: usize,
    docs: HashMap<u32, String>,
    no_record: bool,
    /// En un `requires` o un `ensures`: lo que sigue puede ser el cuerpo, `requires i < N { i }`.
    en_contrato: bool,
    olds: u32,
    /// El bloque con el que empieza la sentencia, ya leído: `unary` sigue desde él.
    empezada: Option<Expr>,
    /// Lo que lleva `mut` en el patrón que se acaba de leer.
    mutables: Vec<(String, Pos)>,
}

/// De menos a más fuerte. Los de bits van por encima de las comparaciones: `a & b == c` es `(a & b) == c`.
const BIN_LEVELS: [&[&str]; 9] = [
    &["or"], &["and"], &["==", "!=", "<", "<=", ">", ">="], &["|"], &["^"], &["&"], &["<<", ">>"],
    &["+", "-", "+%", "-%"], &["*", "/", "%", "*%"],
];

fn sintaxis(msg: impl Into<String>, pos: Pos) -> Diag {
    Diag::nuevo("E0001", "sintaxis", msg, pos)
}

/// Una variable, o un campo suyo: calcularla dos veces es lo mismo que una.
fn es_de_variable(e: &Expr) -> bool {
    match &e.k {
        ExprK::Var(_) => true,
        ExprK::Field { base, .. } => es_de_variable(base),
        _ => false,
    }
}

fn bloque(b: Bloque) -> Expr {
    Expr { pos: b.pos, k: ExprK::Block(b) }
}

/// Un nombre con `mut` en un patrón es un `let mut x = x;` delante de lo que se hace con él.
fn con_mut((n, pos): &(String, Pos)) -> Stmt {
    Stmt::Let { nombre: n.clone(), mutable: true, ann: OnceLock::new(), valor: Expr { k: ExprK::Var(n.clone()), pos: *pos }, pos: *pos }
}

/// En el patrón de algo que se mira con `mut` no hay otro.
fn sobra_el_mut(mutables: &[(String, Pos)]) -> R<()> {
    match mutables.first() {
        Some((_, suya)) => Err(sintaxis("lo que sale de un lugar con 'mut' ya se puede cambiar: quita este 'mut'", *suya)),
        None => Ok(()),
    }
}

/// Una de las condiciones de un `if` o un `while` que lleva algún `let`.
enum Mira {
    Cierta(Expr),
    Saca { pos: Pos, ppos: Pos, patron: Patron, mutables: Vec<(String, Pos)>, subj: Box<Expr>, si: Option<Expr> },
}

/// Cada `let` es un `match { patrón => lo de dentro, _ => otro }`, con el del siguiente dentro de su caso, y lo que se mira antes que
/// ellos, un `if`. Si no encaja uno de dentro, salta al `otro` del primero. Los `let` de los nombres con `mut` van
/// delante del cuerpo. `pos`: la del `if`; `epos`: la del `else`, o donde empieza todo si no lo hay.
fn encadena(pos: Pos, miran: Vec<Mira>, mut cuerpo: Bloque, epos: Pos, mut otro: Option<Expr>) -> Expr {
    let mut copias = vec![];
    for (k, m) in miran.iter().enumerate() {
        let Mira::Saca { mutables, .. } = m else { continue };
        let tapa = |n: &str| miran[k + 1..].iter().any(|m| matches!(m, Mira::Saca { patron, .. } if patron.liga(n)));
        copias.extend(mutables.iter().filter(|(n, _)| !tapa(n)).map(con_mut));
    }
    cuerpo.stmts.splice(0..0, copias);
    for (k, m) in miran.into_iter().enumerate().rev() {
        let no = if k == 0 { otro.take() } else { Some(bloque(Bloque { stmts: vec![Stmt::Sale { a: Salto::SiNo, pos: epos }], cola: None, pos: epos })) };
        let e = match m {
            Mira::Cierta(cond) => {
                let els = no.map(|e| if let ExprK::Block(b) = e.k { b } else { Bloque { stmts: vec![], pos: e.pos, cola: Some(Box::new(e)) } });
                Expr { k: ExprK::If { cond: Box::new(cond), then: cuerpo, els }, pos }
            }
            Mira::Saca { pos, ppos, patron, subj, si, .. } => {
                let no = no.unwrap_or_else(|| bloque(Bloque { stmts: vec![], cola: None, pos: epos }));
                let brazos = vec![
                    Brazo { patron, si, cuerpo: bloque(cuerpo), pos: ppos, puesto: false },
                    Brazo { patron: Patron { k: PatronK::Wild, pos: epos }, si: None, cuerpo: no, pos: epos, puesto: true },
                ];
                Expr { k: ExprK::Match { subj, brazos }, pos }
            }
        };
        cuerpo = Bloque { stmts: vec![], pos: e.pos, cola: Some(Box::new(e)) };
    }
    *cuerpo.cola.expect("lo que se mira")
}

/// Dónde empieza el primero de esos `let`, o `pos` si delante va otra condición.
fn empieza(miran: &[Mira], pos: Pos) -> Pos {
    if let [Mira::Saca { pos, .. }, ..] = miran { *pos } else { pos }
}

fn con_not(niega: Option<Pos>, e: Expr) -> Expr {
    match niega {
        Some(pos) => Expr { k: ExprK::Unary { op: "not", expr: Box::new(e) }, pos },
        None => e,
    }
}

impl Parser {
    fn cur(&self) -> &Token {
        &self.t[self.i]
    }

    fn peek(&self, k: usize) -> &Token {
        &self.t[(self.i + k).min(self.t.len() - 1)]
    }

    fn at_p(&self, v: &str) -> bool {
        matches!(self.cur().tk, Tk::P(p) if p == v)
    }

    fn at_kw(&self, v: &str) -> bool {
        matches!(self.cur().tk, Tk::Kw(k) if k == v)
    }

    fn eat_p(&mut self, v: &str) -> Option<Pos> {
        if self.at_p(v) {
            let p = self.cur().pos;
            self.i += 1;
            Some(p)
        } else {
            None
        }
    }

    fn eat_kw(&mut self, v: &str) -> Option<Pos> {
        if self.at_kw(v) {
            let p = self.cur().pos;
            self.i += 1;
            Some(p)
        } else {
            None
        }
    }

    fn fallo_esperado(&self, want: &str) -> Diag {
        sintaxis(format!("se esperaba {} y hay {}", crate::py::repr(want), self.cur().repr()), self.cur().pos)
    }

    fn expect_p(&mut self, v: &str) -> R<Pos> {
        self.eat_p(v).ok_or_else(|| self.fallo_esperado(v))
    }

    fn expect_kw(&mut self, v: &str) -> R<Pos> {
        self.eat_kw(v).ok_or_else(|| self.fallo_esperado(v))
    }

    fn reservada(&self) -> Option<&'static str> {
        match self.cur().tk {
            Tk::Kw(k) if RESERVED_FUTURE.contains(&k) => Some(k),
            _ => None,
        }
    }

    fn ident(&mut self, what: &str) -> R<(String, Pos)> {
        if let Some(k) = self.reservada() {
            return Err(Diag::nuevo("E0002", "palabra_reservada", format!("'{k}' está reservada para una versión futura de Pacto"),
                                   self.cur().pos));
        }
        match &self.cur().tk {
            Tk::Ident(s) => {
                let r = (s.clone(), self.cur().pos);
                self.i += 1;
                Ok(r)
            }
            _ => Err(self.fallo_esperado(what)),
        }
    }

    fn doc_above(&self, line: u32) -> String {
        let mut out = Vec::new();
        let mut l = line.wrapping_sub(1);
        while let Some(d) = self.docs.get(&l) {
            out.insert(0, d.clone());
            l = l.wrapping_sub(1);
        }
        out.join(" ")
    }

    // --- programa ---
    fn programa(&mut self) -> R<Programa> {
        let pos = self.expect_kw("module")?;
        let mut path = vec![self.ident("el nombre del módulo")?.0];
        while self.eat_p(".").is_some() {
            path.push(self.ident("un nombre")?.0);
        }
        let mut nivel = 1;
        if self.eat_kw("level").is_some() {
            nivel = match self.cur().tk {
                Tk::Int(n) => {
                    self.i += 1;
                    n
                }
                _ => return Err(self.fallo_esperado("un nivel (0 a 3)")),
            };
            if !(0..=3).contains(&nivel) {
                return Err(Diag::nuevo("E0003", "nivel", "el nivel de verificación va de 0 a 3", pos));
            }
        }
        let mut usos = Vec::new();
        while let Some(upos) = self.eat_kw("use") {
            usos.push(self.uso(upos)?);
        }
        let mut items = Vec::new();
        while self.cur().tk != Tk::Eof {
            // `extern "C" lib "x" { }` (F7): `extern` solo es palabra clave aquí, delante de un texto.
            if matches!(&self.cur().tk, Tk::Ident(n) if n == "extern") && matches!(self.peek(1).tk, Tk::Str(_)) {
                self.externo(&mut items)?;
            } else {
                items.push(self.item()?);
            }
        }
        Ok(Programa { nombre: path.join("."), nivel, usos, items, pos })
    }

    /// Lo que sigue a `use`: `a.b.c` o `a.b.c.{x, Y}`, sin punto y coma.
    fn uso(&mut self, pos: Pos) -> R<Uso> {
        let mut ruta = vec![self.ident("el nombre de un módulo")?.0];
        let mut nombres = None;
        while self.eat_p(".").is_some() {
            if self.eat_p("{").is_some() {
                let mut v = Vec::new();
                while !self.at_p("}") {
                    v.push(self.ident("un nombre")?);
                    if self.eat_p(",").is_none() {
                        break;
                    }
                }
                self.expect_p("}")?;
                nombres = Some(v);
                break;
            }
            ruta.push(self.ident("un nombre")?.0);
        }
        Ok(Uso { ruta, nombres, pos })
    }

    fn texto(&mut self, what: &str) -> R<String> {
        match &self.cur().tk {
            Tk::Str(s) => {
                let s = s.clone();
                self.i += 1;
                Ok(s)
            }
            _ => Err(self.fallo_esperado(what)),
        }
    }

    /// Una palabra que solo es clave en este sitio (`lib`, `drop`).
    fn palabra(&mut self, w: &str) -> R<()> {
        if matches!(&self.cur().tk, Tk::Ident(n) if n == w) {
            self.i += 1;
            return Ok(());
        }
        Err(self.fallo_esperado(w))
    }

    /// `extern "C" lib "nombre" { type X drop f; fn g(...) -> T effects { }; }`.
    fn externo(&mut self, items: &mut Vec<Item>) -> R<()> {
        self.i += 1;
        let pos = self.cur().pos;
        let abi = self.texto("\"C\"")?;
        if abi != "C" {
            return Err(sintaxis(format!("extern solo entiende \"C\" y dice {}", crate::py::repr(&abi)), pos));
        }
        self.palabra("lib")?;
        let lib = self.texto("el nombre de la biblioteca")?;
        self.expect_p("{")?;
        while !self.at_p("}") {
            if let Some(p) = self.eat_kw("pub") {
                return Err(sintaxis("lo de un bloque extern no es pub: se usa desde una función de este módulo", p)
                    .con(vec![Arreglo::nuevo("quitar_pub", "quita 'pub' y escribe una función pub que lo envuelva")]));
            }
            if let Some(pos) = self.eat_kw("type") {
                let nombre = self.ident("el nombre del recurso")?.0;
                self.palabra("drop")?;
                let cierre = self.ident("la función que lo cierra")?.0;
                self.expect_p(";")?;
                items.push(Item::Recurso(Recurso { nombre, lib: lib.clone(), cierre, pos }));
                continue;
            }
            let linea = self.cur().pos.linea;
            let mut f = self.firma(false)?;
            if !f.requires.is_empty() || !f.ensures.is_empty() || !f.regiones.is_empty() || !f.tipos.is_empty() {
                return Err(sintaxis("una función de extern no lleva contratos, regiones ni parámetros de tipo: van en la que la envuelve", f.pos));
            }
            self.expect_p(";")?;
            f.doc = self.doc_above(linea);
            items.push(Item::Externa(Externa { simbolo: f.nombre.clone(), f, lib: lib.clone() }));
        }
        self.expect_p("}")?;
        Ok(())
    }

    fn item(&mut self) -> R<Item> {
        let start_line = self.cur().pos.linea;
        let publica = self.eat_kw("pub").is_some();
        if self.at_kw("fn") {
            let mut f = self.fn_decl(publica)?;
            f.doc = self.doc_above(start_line);
            return Ok(Item::Fn(f));
        }
        if self.at_kw("type") {
            return self.type_decl(publica);
        }
        if self.at_kw("enum") {
            return self.enum_decl(publica).map(Item::Enum);
        }
        // `const` solo es palabra clave aquí, delante de un nombre.
        if matches!(&self.cur().tk, Tk::Ident(n) if n == "const") && matches!(self.peek(1).tk, Tk::Ident(_)) {
            return self.const_decl(publica).map(Item::Const);
        }
        if let Some(k) = self.reservada() {
            return Err(Diag::nuevo("E0002", "palabra_reservada",
                                   format!("'{k}' está reservada: llegará en una versión posterior de Pacto"), self.cur().pos));
        }
        Err(sintaxis(format!("se esperaba fn, type, enum o const y hay {}", self.valor_repr()), self.cur().pos))
    }

    /// `repr(self.cur.value)`: el fin del archivo tiene valor None en el prototipo.
    fn valor_repr(&self) -> String {
        if self.cur().tk == Tk::Eof { "None".into() } else { self.cur().repr() }
    }

    fn type_expr(&mut self) -> R<Tipo> {
        let pos = self.cur().pos;
        if self.eat_p("(").is_some() {
            self.expect_p(")")?;
            return Ok(Tipo { nombre: "()".into(), args: vec![], pos });
        }
        // El tamaño de `Array[T, N]` (0.2): un número escrito, que el comprobador valida.
        if let Tk::Int(n) = self.cur().tk {
            self.i += 1;
            return Ok(Tipo { nombre: n.to_string(), args: vec![], pos });
        }
        let mut nombre = self.ident("un tipo")?.0;
        // `texto.Resumen`: un tipo de otro módulo.
        while self.at_p(".") && matches!(self.peek(1).tk, Tk::Ident(_)) {
            self.i += 1;
            nombre = format!("{nombre}.{}", self.ident("un tipo")?.0);
        }
        let mut args = Vec::new();
        if self.eat_p("[").is_some() {
            args.push(self.type_expr()?);
            while self.eat_p(",").is_some() {
                args.push(self.type_expr()?);
            }
            self.expect_p("]")?;
        }
        Ok(Tipo { nombre, args, pos })
    }

    /// Una región, `'a`.
    fn region(&mut self) -> R<String> {
        match &self.cur().tk {
            Tk::Region(r) => {
                let r = r.clone();
                self.i += 1;
                Ok(r)
            }
            _ => Err(self.fallo_esperado("una región ('a)")),
        }
    }

    fn modo(&mut self) -> Modo {
        if self.eat_kw("ref").is_some() {
            Modo::Ref
        } else if self.eat_kw("mut").is_some() {
            Modo::Mut
        } else {
            Modo::Own
        }
    }

    fn fn_decl(&mut self, publica: bool) -> R<Funcion> {
        let mut f = self.firma(publica)?;
        f.cuerpo = self.block()?;
        Ok(f)
    }

    /// La cabecera de una función, con el cuerpo vacío.
    fn firma(&mut self, publica: bool) -> R<Funcion> {
        let pos = self.expect_kw("fn")?;
        let nombre = self.ident("el nombre de la función")?.0;
        // `['a, 'b, A, B]`: las regiones y, detrás, los parámetros de tipo (F8).
        let (mut regiones, mut tipos, mut se_copian, mut se_ordenan, mut numeros, mut tamanos) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        if self.eat_p("[").is_some() {
            loop {
                let p = self.cur().pos;
                if tipos.is_empty() && !matches!(self.cur().tk, Tk::Ident(_)) {
                    regiones.push((self.region()?, p));
                } else {
                    let t = self.ident("un parámetro de tipo")?;
                    if self.eat_p(":").is_some() {
                        let mut otra = false;
                        loop {
                            let (c, cpos) = self.ident("una condición")?;
                            match c.as_str() {
                                "Copy" => se_copian.push(t.0.clone()),
                                "Ord" => se_ordenan.push(t.0.clone()),
                                // Un número se copia y se ordena.
                                "Num" => {
                                    numeros.push(t.0.clone());
                                    se_copian.push(t.0.clone());
                                    se_ordenan.push(t.0.clone());
                                }
                                "Size" if !otra && !self.at_p("+") => tamanos.push(t.0.clone()),
                                "Size" => return Err(sintaxis("'Size' va solo: un tamaño no es un tipo", cpos)),
                                _ => return Err(sintaxis(format!("no hay ninguna condición '{c}': son 'Copy' (se copia), 'Ord' (se ordena), 'Num' (es un número) y 'Size' (es un tamaño)"), cpos)),
                            }
                            if self.eat_p("+").is_none() {
                                break;
                            }
                            otra = true;
                        }
                    }
                    tipos.push(t);
                }
                if self.eat_p(",").is_none() {
                    break;
                }
            }
            self.expect_p("]")?;
        }
        self.expect_p("(")?;
        let mut params = Vec::new();
        while !self.at_p(")") {
            let (pnombre, ppos) = self.ident("un parámetro")?;
            self.expect_p(":")?;
            let modo = self.modo();
            let region = if modo != Modo::Own && self.eat_p("[").is_some() {
                let r = self.region()?;
                self.expect_p("]")?;
                Some(r)
            } else {
                None
            };
            let tipo = self.type_expr()?;
            params.push(Param { nombre: pnombre, modo, region, tipo, pos: ppos });
            if self.eat_p(",").is_none() {
                break;
            }
        }
        self.expect_p(")")?;
        let mut ret = Tipo { nombre: "()".into(), args: vec![], pos };
        let mut ret_region = None;
        if self.eat_p("->").is_some() {
            if self.eat_kw("ref").is_some() {
                self.expect_p("[")?;
                ret_region = Some(self.region()?);
                self.expect_p("]")?;
            }
            ret = self.type_expr()?;
        }
        let mut efectos = Vec::new();
        if self.eat_kw("effects").is_some() {
            self.expect_p("{")?;
            while !self.at_p("}") {
                let epos = self.cur().pos;
                let mut parts = vec![self.ident("un efecto")?.0];
                // `alloc` (0.2) es un nombre solo; los demás, `grupo.accion`.
                if self.eat_p(".").is_some() {
                    parts.push(self.ident("un nombre")?.0);
                }
                efectos.push((parts.join("."), epos));
                if self.eat_p(",").is_none() {
                    break;
                }
            }
            self.expect_p("}")?;
        }
        let (mut requires, mut ensures) = (Vec::new(), Vec::new());
        loop {
            let cpos = self.cur().pos;
            if self.eat_kw("requires").is_some() {
                requires.push(self.contrato(cpos)?);
            } else if self.eat_kw("ensures").is_some() {
                ensures.push(self.contrato(cpos)?);
            } else {
                break;
            }
        }
        let cuerpo = Bloque { stmts: vec![], cola: None, pos };
        Ok(Funcion { nombre, publica, params, regiones, tipos, se_copian, se_ordenan, numeros, tamanos, ret, ret_region, efectos, requires, ensures, cuerpo, doc: String::new(), pos })
    }

    fn contrato(&mut self, pos: Pos) -> R<Contrato> {
        self.en_contrato = true;
        let expr = self.expr(false);
        self.en_contrato = false;
        let expr = expr?;
        let frase = match &self.cur().tk {
            Tk::Str(s) => {
                let s = s.clone();
                self.i += 1;
                Some(s)
            }
            _ => None,
        };
        Ok(Contrato { expr, frase, pos })
    }

    fn campos(&mut self, cierre: &str) -> R<Vec<Campo>> {
        let mut campos = Vec::new();
        while !self.at_p(cierre) {
            let (nombre, pos) = self.ident("un campo")?;
            self.expect_p(":")?;
            campos.push(Campo { nombre, tipo: self.type_expr()?, pos });
            if self.eat_p(",").is_none() {
                break;
            }
        }
        self.expect_p(cierre)?;
        Ok(campos)
    }

    /// `[A, B]` tras el nombre de un registro o de una enumeración (F8).
    fn params_tipo(&mut self) -> R<Vec<(String, Pos)>> {
        let mut v = Vec::new();
        if self.eat_p("[").is_some() {
            loop {
                v.push(self.ident("un parámetro de tipo")?);
                if self.at_p(":") {
                    return Err(sintaxis("las condiciones ('T: Copy', 'T: Ord', 'T: Num', 'N: Size') van en las funciones, no en los tipos", self.cur().pos));
                }
                if self.eat_p(",").is_none() {
                    break;
                }
            }
            self.expect_p("]")?;
        }
        Ok(v)
    }

    fn type_decl(&mut self, publica: bool) -> R<Item> {
        let pos = self.expect_kw("type")?;
        let nombre = self.ident("el nombre del tipo")?.0;
        let tipos = self.params_tipo()?;
        if self.at_p("=") && !tipos.is_empty() {
            return Err(sintaxis("un tipo con condición (where) no lleva parámetros de tipo", tipos[0].1));
        }
        if self.eat_p("=").is_some() {
            let base = self.type_expr()?;
            self.expect_kw("where")?;
            let pred = self.expr(false)?;
            return Ok(Item::Refinado(Refinado { nombre, publica, base, pred, pos }));
        }
        self.expect_p("{")?;
        let campos = self.campos("}")?;
        Ok(Item::Registro(Registro { nombre, publica, tipos, campos, pos }))
    }

    /// `const RELOJ: U64 = 3579545;`.
    fn const_decl(&mut self, publica: bool) -> R<Constante> {
        let pos = self.cur().pos;
        self.i += 1;
        let (nombre, npos) = self.ident("el nombre de la constante")?;
        let alto = nombre.to_uppercase();
        if alto != nombre || !nombre.starts_with(crate::lexico::es_mayuscula) {
            let a = if alto.starts_with(crate::lexico::es_mayuscula) { vec![Arreglo::nuevo("renombrar", format!("llámala {alto}"))] } else { vec![] };
            return Err(sintaxis(format!("el nombre de una constante va en mayúsculas, y '{nombre}' no"), npos).con(a));
        }
        if !self.at_p(":") {
            return Err(sintaxis(format!("a la constante {nombre} le falta el tipo: const {nombre}: U64 = ...;"), self.cur().pos));
        }
        self.i += 1;
        let tipo = self.type_expr()?;
        self.expect_p("=")?;
        let valor = self.expr(false)?;
        self.expect_p(";")?;
        Ok(Constante { nombre, publica, tipo, valor, pos })
    }

    fn enum_decl(&mut self, publica: bool) -> R<Enumeracion> {
        let pos = self.expect_kw("enum")?;
        let nombre = self.ident("el nombre de la enumeración")?.0;
        let tipos = self.params_tipo()?;
        self.expect_p("{")?;
        let mut variantes = Vec::new();
        while !self.at_p("}") {
            let (vnombre, vpos) = self.ident("una variante")?;
            let mut campos = Vec::new();
            if self.eat_p("(").is_some() {
                campos = self.campos(")")?;
            }
            variantes.push(Variante { nombre: vnombre, campos, pos: vpos });
            if self.eat_p(",").is_none() {
                break;
            }
        }
        self.expect_p("}")?;
        Ok(Enumeracion { nombre, publica, tipos, variantes, pos })
    }

    // --- bloques y sentencias ---
    fn block(&mut self) -> R<Bloque> {
        let pos = self.expect_p("{")?;
        let b = self.sentencias(pos)?;
        self.expect_p("}")?;
        Ok(b)
    }

    /// Lo que queda de un bloque, hasta su `}` (que no se come).
    fn sentencias(&mut self, pos: Pos) -> R<Bloque> {
        let (mut stmts, mut cola) = (Vec::new(), None);
        while !self.at_p("}") {
            if self.saca_variante() {
                cola = Some(Box::new(self.saca()?));
                break;
            }
            let s = self.stmt()?;
            if let Stmt::Expr { expr, semi: false, .. } = &s {
                if self.at_p("}") {
                    let Stmt::Expr { expr, .. } = s else { unreachable!() };
                    cola = Some(Box::new(expr));
                    break;
                }
                // Un `[v for x in l]` y un `any(…)` son por dentro un bloque, pero no se escriben con llaves.
                let sin_llaves = matches!(&expr.k, ExprK::Block(b) if b.cada().is_some() || b.resume().is_some());
                if expr.es_in()
                    || sin_llaves
                    || !matches!(expr.k, ExprK::If { .. } | ExprK::Match { .. } | ExprK::Block(_) | ExprK::Unsafe { .. } | ExprK::While { .. } | ExprK::For { .. })
                {
                    return Err(sintaxis("falta ';' al final de la sentencia", self.cur().pos)
                        .con(vec![Arreglo::nuevo("anadir_punto_y_coma", "añade ';'")]));
                }
            }
            stmts.push(s);
        }
        Ok(Bloque { stmts, cola, pos })
    }

    /// `let Some(` o `let Color.`.
    fn saca_variante(&self) -> bool {
        self.at_kw("let") && matches!(self.peek(1).tk, Tk::Ident(_)) && (self.peek(2).tk == Tk::P("(")
            || (self.peek(2).tk == Tk::P(".") && !(matches!(self.peek(3).tk, Tk::Ident(_)) && self.peek(4).tk == Tk::P("{"))))
    }

    /// `let Some(x) = valor else { return; };`: lo que sigue en el bloque es el brazo de esa variante, y lo del `else`,
    /// el de las demás. Así vale lo mismo que en un `match`.
    /// El patrón de un `let` y su `=`, con los nombres que llevan `mut`.
    fn patron_de_let(&mut self) -> R<(Patron, Vec<(String, Pos)>)> {
        let patron = self.patron()?;
        self.expect_p("=")?;
        Ok((patron, std::mem::take(&mut self.mutables)))
    }

    /// Lo que se mira con unos patrones. Con `mut` delante es un lugar, y lo que sale de él es él mismo: se cambia ahí.
    fn mirado(&mut self, mutables: &[(String, Pos)], nivel: usize, no_record: bool) -> R<Box<Expr>> {
        let pos = self.cur().pos;
        let con_mut = self.eat_kw("mut").is_some();
        if con_mut {
            sobra_el_mut(mutables)?;
        }
        let fuera = std::mem::replace(&mut self.no_record, no_record);
        let e = self.binary(nivel);
        self.no_record = fuera;
        let e = Box::new(e?);
        Ok(if con_mut { Box::new(Expr { k: ExprK::Unary { op: "mut", expr: e }, pos }) } else { e })
    }

    fn saca(&mut self) -> R<Expr> {
        let pos = self.expect_kw("let")?;
        let ppos = self.cur().pos;
        let (patron, mutables) = self.patron_de_let()?;
        let subj = self.mirado(&mutables, 0, false)?;
        let epos = self.expect_kw("else")?;
        let otro = self.block()?;
        if !bloque_sale(&otro) {
            return Err(sintaxis("el else de un let no deja seguir: acaba con return, break o continue", epos));
        }
        self.expect_p(";")?;
        let resto = self.sentencias(pos)?;
        Ok(encadena(pos, vec![Mira::Saca { pos, ppos, patron, mutables, subj, si: None }], resto, epos, Some(bloque(otro))))
    }

    /// Un `and` y detrás un `let`.
    fn sigue_un_let(&self) -> bool {
        self.at_kw("and") && self.peek(1).tk == Tk::Kw("let")
    }

    /// Lo que mira un `if` o un `while`: condiciones y `let Some(x) = valor`, con `and` entre ellas. Una condición de detrás de un `let`
    /// va con él.
    fn miran(&mut self, que: &str) -> R<Vec<Mira>> {
        let mut son = vec![];
        let mut detras = format!("{que} let");
        if !self.at_kw("let") {
            son.push(Mira::Cierta(self.expr(true)?));
            if !self.sigue_un_let() {
                return Ok(son);
            }
            self.i += 1;
            detras = "let".into();
        }
        loop {
            son.push(self.mira_un_let(&detras)?);
            if !self.sigue_un_let() {
                break;
            }
            self.i += 1;
            detras = "let".into();
        }
        if self.at_kw("or") {
            return Err(sintaxis("con 'or' puede no haber lo que saca el 'let': usa 'and', o pon el 'or' entre paréntesis", self.cur().pos));
        }
        Ok(son)
    }

    fn mira_un_let(&mut self, detras: &str) -> R<Mira> {
        let saca = self.saca_variante();
        let pos = self.expect_kw("let")?;
        if !saca {
            return Err(sintaxis(format!("detrás de '{detras}' va una variante con lo que lleva, como Some(x) u Ok(x)"), self.cur().pos));
        }
        let ppos = self.cur().pos;
        let (patron, mutables) = self.patron_de_let()?;
        let subj = self.mirado(&mutables, 2, true)?;
        let mut si = None;
        if !self.sigue_un_let() && self.eat_kw("and").is_some() {
            let fuera = std::mem::replace(&mut self.no_record, true);
            let e = self.binary(1);
            self.no_record = fuera;
            si = Some(e?);
        }
        Ok(Mira::Saca { pos, ppos, patron, mutables, subj, si })
    }

    /// Detrás de `let`: `Par {` o `texto.Par {`.
    fn abre_registro(&self) -> bool {
        let ident = |i: usize| matches!(self.peek(i).tk, Tk::Ident(_));
        ident(0) && (self.peek(1).tk == Tk::P("{") || (self.peek(1).tk == Tk::P(".") && ident(2) && self.peek(3).tk == Tk::P("{")))
    }

    /// `Par { primero, mut segundo, tercero: c, cuarto: _ } = valor;`
    fn abre(&mut self, pos: Pos) -> R<Stmt> {
        let mut tipo = self.ident("un registro")?.0;
        if self.eat_p(".").is_some() {
            tipo = format!("{tipo}.{}", self.ident("un registro")?.0);
        }
        self.expect_p("{")?;
        let mut campos = Vec::new();
        while !self.at_p("}") {
            let mut mutable = self.eat_kw("mut").is_some();
            let (campo, pos) = self.ident("un campo")?;
            let mut var = campo.clone();
            if !mutable && self.eat_p(":").is_some() {
                mutable = self.eat_kw("mut").is_some();
                var = self.ident("un nombre")?.0;
            }
            campos.push(CampoAbierto { campo, var: (var != "_").then_some(var), mutable, pos });
            if self.eat_p(",").is_none() {
                break;
            }
        }
        self.expect_p("}")?;
        self.expect_p("=")?;
        let valor = self.expr(false)?;
        self.expect_p(";")?;
        Ok(Stmt::Abre { tipo, campos, valor, pos })
    }

    fn stmt(&mut self) -> R<Stmt> {
        let pos = self.cur().pos;
        if self.eat_kw("let").is_some() {
            if self.abre_registro() {
                return self.abre(pos);
            }
            let mutable = self.eat_kw("mut").is_some();
            let nombre = self.ident("un nombre")?.0;
            let ann = OnceLock::new();
            if self.eat_p(":").is_some() {
                let _ = ann.set(self.type_expr()?);
            }
            self.expect_p("=")?;
            if !mutable && ann.get().is_none() && self.eat_kw("mut").is_some() {
                let lugar = self.expr(false)?;
                self.expect_p(";")?;
                return Ok(Stmt::Alias { nombre, lugar, pos });
            }
            let valor = self.expr(false)?;
            self.expect_p(";")?;
            return Ok(Stmt::Let { nombre, mutable, ann, valor, pos });
        }
        if let Some(s) = self.se_va()? {
            self.expect_p(";")?;
            return Ok(s);
        }
        if self.eat_kw("while").is_some() {
            let mut miran = self.miran("while")?;
            let cuerpo = self.block()?;
            let (cond, cuerpo) = match miran.pop() {
                Some(Mira::Cierta(cond)) => (cond, cuerpo),
                m => {
                    miran.extend(m);
                    let suya = empieza(&miran, pos);
                    let sale = bloque(Bloque { stmts: vec![Stmt::Sale { a: Salto::Rompe, pos: suya }], cola: None, pos: suya });
                    let mira = encadena(pos, miran, cuerpo, suya, Some(sale));
                    (Expr { k: ExprK::Bool(true), pos: suya }, Bloque { stmts: vec![], pos: suya, cola: Some(Box::new(mira)) })
                }
            };
            return Ok(Stmt::Expr { expr: Expr { k: ExprK::While { cond: Box::new(cond), cuerpo }, pos }, semi: false, pos });
        }
        // `par for` (F6): `par` solo es palabra clave delante de `for`, y `with` detrás del rango.
        let es_par = matches!(&self.cur().tk, Tk::Ident(n) if n == "par") && self.peek(1).tk == Tk::Kw("for");
        if es_par {
            self.i += 1;
        }
        if self.eat_kw("for").is_some() {
            let mut cambia = self.eat_kw("mut").is_some();
            let mut var = self.ident("una variable")?.0;
            let mut cual = None;
            if !cambia && self.eat_p(",").is_some() {
                cambia = self.eat_kw("mut").is_some();
                cual = Some(std::mem::replace(&mut var, self.ident("una variable")?.0));
            }
            self.expect_kw("in")?;
            let inicio = Box::new(self.expr(true)?);
            self.sin_final("un for")?;
            let mut fin = None;
            if self.eat_p("..").is_some() {
                fin = Some(Box::new(self.expr(true)?));
            }
            let suya = self.cur().pos;
            let paso = self.paso(fin.is_some(), true)?;
            if paso.is_some() && es_par {
                return Err(sintaxis("un par for va de uno en uno: quita el 'step'", suya));
            }
            let suya = self.cur().pos;
            let al_reves = self.al_reves()?;
            if al_reves && es_par {
                return Err(sintaxis("un par for no va en orden: quita 'reversed'", suya));
            }
            let mut par = None;
            if es_par {
                let mut con = Vec::new();
                if matches!(&self.cur().tk, Tk::Ident(n) if n == "with") {
                    self.i += 1;
                    self.expect_kw("mut")?;
                    con.push(self.ident("una lista")?);
                    while self.eat_p(",").is_some() {
                        con.push(self.ident("una lista")?);
                    }
                }
                par = Some(con);
            }
            let cuerpo = self.block()?;
            return Ok(Stmt::Expr { expr: Expr { k: ExprK::For { cual, cambia, var, inicio, fin, paso, al_reves, cuerpo, par }, pos }, semi: false, pos });
        }
        // Una sentencia que empieza por un bloque acaba con él: un '[', un '(' o un '-' detrás empiezan otra.
        let bloque = self.at_kw("if") || self.at_kw("match") || self.at_kw("unsafe") || self.at_p("{");
        let e = if bloque {
            let guardado = std::mem::replace(&mut self.no_record, false);
            let b = self.primary()?;
            self.no_record = guardado;
            if ["[", "(", "-", "~"].iter().any(|p| self.at_p(p)) {
                b
            } else {
                self.empezada = Some(b);
                self.expr(false)?
            }
        } else {
            self.expr(false)?
        };
        if let Some(op) = self.hay_asigna() {
            let s = self.asigna(e, op, pos)?;
            self.expect_p(";")?;
            return Ok(s);
        }
        let semi = self.eat_p(";").is_some();
        Ok(Stmt::Expr { expr: e, semi, pos })
    }

    /// `return`, `break` o `continue`, sin su `;`.
    fn se_va(&mut self) -> R<Option<Stmt>> {
        let pos = self.cur().pos;
        if self.eat_kw("return").is_some() {
            let solo = [";", ",", "}"].iter().any(|p| self.at_p(p));
            let valor = if solo { None } else { Some(self.expr(false)?) };
            return Ok(Some(Stmt::Return { valor, pos }));
        }
        let sigue = self.at_kw("continue");
        if !sigue && !self.at_kw("break") {
            return Ok(None);
        }
        self.i += 1;
        Ok(Some(Stmt::Sale { a: if sigue { Salto::Sigue } else { Salto::Rompe }, pos }))
    }

    fn hay_asigna(&self) -> Option<&'static str> {
        const OPS: [&str; 14] = ["=", "+=", "-=", "*=", "/=", "%=", "+%=", "-%=", "*%=", "&=", "|=", "^=", "<<=", ">>="];
        OPS.into_iter().find(|op| self.at_p(op))
    }

    /// Lo que va detrás de `e` en `e = valor` o `e += valor`, sin su `;`.
    fn asigna(&mut self, e: Expr, op: &str, pos: Pos) -> R<Stmt> {
        let oppos = self.expect_p(op)?;
        let mut valor = self.expr(false)?;
        if !matches!(e.k, ExprK::Var(_) | ExprK::Field { .. } | ExprK::Index { .. }) {
            return Err(sintaxis("solo se puede asignar a una variable, un campo o una posición", oppos));
        }
        if op != "=" {
            valor = Expr { k: ExprK::Bin { op: op[..op.len() - 1].into(), izq: Box::new(e.clone()), der: Box::new(valor) }, pos: oppos };
        }
        Ok(Stmt::Assign { destino: e, valor, pos })
    }

    /// Lo que va detrás del `if` de un caso.
    fn condicion_de_caso(&mut self) -> R<Expr> {
        if self.at_kw("let") {
            return Err(sintaxis("la condición de un caso no lleva 'let'", self.cur().pos)
                .con(vec![Arreglo::nuevo("dentro", "mira lo que lleva dentro en el mismo patrón, como en Some(Some(x))")]));
        }
        self.expr(false)
    }

    /// Lo que hace un brazo de un `match`: una expresión o, sin llaves, una asignación, un `return`, un `break` o un
    /// `continue`, que valen lo que un bloque con ellos.
    fn hace(&mut self) -> R<Expr> {
        let pos = self.cur().pos;
        for que in ["let", "for", "while"] {
            if self.at_kw(que) {
                return Err(sintaxis(format!("en un caso de un match, '{que}' va entre llaves"), pos)
                    .con(vec![Arreglo::nuevo("poner_llaves", "escribe entre '{' y '}' lo que hace ese caso")]));
            }
        }
        let s = if let Some(s) = self.se_va()? {
            s
        } else {
            let e = self.expr(false)?;
            let Some(op) = self.hay_asigna() else { return Ok(e) };
            self.asigna(e, op, pos)?
        };
        Ok(bloque(Bloque { stmts: vec![s], cola: None, pos }))
    }

    // --- expresiones ---
    fn expr(&mut self, no_record: bool) -> R<Expr> {
        let saved = self.no_record;
        self.no_record = no_record;
        let r = self.binary(0);
        self.no_record = saved;
        r
    }

    /// `x in` o `x not in` va con las comparaciones.
    fn hay_in(&self) -> bool {
        self.at_kw("in") || self.at_kw("not") && self.peek(1).tk == Tk::Kw("in")
    }

    /// Detrás de `x`: `in [a, b]` es `x == a or x == b`; `in a..b`, `x >= a and x < b`; `in a..=b`, `x >= a and x <= b`, y con
    /// cualquier otra cosa, `l.contains(x)`. `x` se calcula una vez: si no es una variable o un campo suyo, lo guarda un `match`
    /// con el nombre `in`, que no se puede escribir.
    fn esta(&mut self, x: Expr) -> R<Expr> {
        let niega = self.eat_kw("not");
        let pos = self.expect_kw("in")?;
        let e = |k: ExprK, pos: Pos| Expr { k, pos };
        let bin = |op: &str, a: Expr, b: Expr, pos: Pos| e(ExprK::Bin { op: op.into(), izq: Box::new(a), der: Box::new(b) }, pos);
        let suelta = es_de_variable(&x);
        let mira = if suelta { x.clone() } else { e(ExprK::Var("in".into()), pos) };
        let compara = |op: &str, v: Expr| {
            let suya = v.pos;
            bin(op, mira.clone(), v, suya)
        };
        let en = self.binary(3)?;
        let con = if self.at_p("..") { Some("<") } else if self.at_p("..=") { Some("<=") } else { None };
        let da = if let Some(op) = con {
            self.i += 1;
            let hasta = self.binary(3)?;
            bin("and", compara(">=", en), compara(op, hasta), pos)
        } else if let ExprK::List(v) = en.k {
            match v.into_iter().map(|v| compara("==", v)).reduce(|a, b| bin("or", a, b, pos)) {
                Some(da) => da,
                None => return Err(sintaxis("en una lista vacía no hay nada: escribe entre los corchetes lo que buscas", en.pos)),
            }
        } else {
            let suya = x.pos;
            let args = vec![Arg { modo: Modo::Own, expr: x.clone(), pos: suya }];
            return Ok(con_not(niega, e(ExprK::Method { recv: Box::new(en), nombre: "contains".into(), args }, pos)));
        };
        if suelta {
            return Ok(con_not(niega, da));
        }
        let brazo = Brazo { patron: Patron { k: PatronK::Bind("in".into()), pos }, si: None, cuerpo: da, pos, puesto: true };
        Ok(con_not(niega, e(ExprK::Match { subj: Box::new(x), brazos: vec![brazo] }, pos)))
    }

    fn op_actual(&self, lvl: usize) -> Option<&'static str> {
        if lvl == 2 && self.hay_in() {
            return Some("in");
        }
        match self.cur().tk {
            // Fuera de paréntesis, donde tampoco vale un registro: es otra condición del `if`.
            Tk::Kw("and") if self.no_record && self.sigue_un_let() => None,
            Tk::P(v) | Tk::Kw(v) if BIN_LEVELS[lvl].contains(&v) => Some(v),
            _ => None,
        }
    }

    fn binary(&mut self, lvl: usize) -> R<Expr> {
        if lvl == BIN_LEVELS.len() {
            return self.unary();
        }
        let mut left = self.binary(lvl + 1)?;
        while let Some(op) = self.op_actual(lvl) {
            if op == "in" {
                left = self.esta(left)?;
            } else {
                let oppos = self.cur().pos;
                self.i += 1;
                let right = self.binary(lvl + 1)?;
                left = Expr { k: ExprK::Bin { op: op.into(), izq: Box::new(left), der: Box::new(right) }, pos: oppos };
            }
            if lvl == 0 && self.no_record && self.sigue_un_let() {
                return Err(sintaxis("con 'or' puede no haber lo que saca el 'let': pon el 'or' entre paréntesis", left.pos));
            }
            if lvl == 2 && self.op_actual(2).is_some() {
                return Err(sintaxis("las comparaciones no se encadenan: usa 'and' entre ellas", self.cur().pos));
            }
        }
        Ok(left)
    }

    fn unary(&mut self) -> R<Expr> {
        if let Some(b) = self.empezada.take() {
            return self.postfix(b);
        }
        let pos = self.cur().pos;
        if self.eat_kw("not").is_some() {
            return Ok(Expr { k: ExprK::Unary { op: "not", expr: Box::new(self.unary()?) }, pos });
        }
        if self.eat_p("-").is_some() {
            return Ok(Expr { k: ExprK::Unary { op: "-", expr: Box::new(self.unary()?) }, pos });
        }
        if self.eat_p("~").is_some() {
            return Ok(Expr { k: ExprK::Unary { op: "~", expr: Box::new(self.unary()?) }, pos });
        }
        // `ref lugar` (F3.3): el comprobador solo lo deja en un `let` y al devolver un préstamo con región.
        if self.eat_kw("ref").is_some() {
            return Ok(Expr { k: ExprK::Ref(Box::new(self.unary()?)), pos });
        }
        let p = self.primary()?;
        self.postfix(p)
    }

    /// Los argumentos de una llamada y su `)`. `pregunta`: si se para en un `for` que vaya detrás del primero, y entonces da `true`.
    fn args(&mut self, pregunta: bool) -> R<(Vec<Arg>, bool)> {
        let mut args = Vec::new();
        while !self.at_p(")") {
            let pos = self.cur().pos;
            let modo = self.modo();
            args.push(Arg { modo, expr: self.expr(false)?, pos });
            if pregunta && args.len() == 1 && modo == Modo::Own && self.at_kw("for") {
                return Ok((args, true));
            }
            if self.eat_p(",").is_none() {
                break;
            }
        }
        self.expect_p(")")?;
        Ok((args, false))
    }

    /// `[v for x in l if c]`, detrás de la `v`. Es `{ let mut l = []; for x in l { if c { l.push(v); } } l }`, con una `l` que
    /// no se puede escribir.
    fn cada(&mut self, v: Expr, pos: Pos) -> R<Expr> {
        let suya = self.cur().pos;
        let args = vec![Arg { modo: Modo::Own, pos: v.pos, expr: v }];
        let mete = Expr { k: ExprK::Method { recv: Box::new(Expr { k: ExprK::Var(CADA.into()), pos }), nombre: "push".into(), args }, pos: suya };
        self.repite(CADA, Expr { k: ExprK::List(vec![]), pos }, vec![Stmt::Expr { expr: mete, semi: true, pos: suya }], "]", pos)
    }

    /// `any(c for x in l if si)`, detrás de la `c`. Es `{ let mut hay = false; for x in l { if si { if c { hay = true; break; } } }
    /// hay }`, con una `hay` que no se puede escribir. En `all`, `hay` empieza en `true` y es `false` si alguno no cumple `c`.
    fn alguno(&mut self, c: Expr, todos: bool, pos: Pos) -> R<Expr> {
        let suya = self.cur().pos;
        let sabe = Bloque {
            stmts: vec![
                Stmt::Assign { destino: Expr { k: ExprK::Var(HAY.into()), pos }, valor: Expr { k: ExprK::Bool(!todos), pos: suya }, pos: suya },
                Stmt::Sale { a: Salto::Rompe, pos: suya },
            ],
            cola: None,
            pos: suya,
        };
        let nada = Bloque { stmts: vec![], cola: None, pos: suya };
        let (then, els) = if todos { (nada, Some(sabe)) } else { (sabe, None) };
        let mira = Expr { k: ExprK::If { cond: Box::new(c), then, els }, pos: suya };
        self.repite(HAY, Expr { k: ExprK::Bool(todos), pos }, vec![Stmt::Expr { expr: mira, semi: true, pos: suya }], ")", pos)
    }

    /// `sum(v for x in l if si)`, detrás de la `v`: `{ let mut hay = 0; for x in l { if si { hay += v; } } hay }`. Y
    /// `count(c for x in l if si)`, que hace `if c { hay += 1; }`. La cuenta está en su nombre, que es `nombre`.
    fn suma(&mut self, v: Expr, cuenta: bool, nombre: Pos, pos: Pos) -> R<Expr> {
        let suya = self.cur().pos;
        let hay = Expr { k: ExprK::Var(HAY.into()), pos };
        let (cond, v) = if cuenta { (Some(v), Expr { k: ExprK::Int(1), pos }) } else { (None, v) };
        let valor = Expr { k: ExprK::Bin { op: "+".into(), izq: Box::new(hay.clone()), der: Box::new(v) }, pos: nombre };
        let mut suma = Stmt::Assign { destino: hay, valor, pos: nombre };
        if let Some(c) = cond {
            let then = Bloque { stmts: vec![suma], cola: None, pos: suya };
            suma = Stmt::Expr { expr: Expr { k: ExprK::If { cond: Box::new(c), then, els: None }, pos: suya }, semi: true, pos: suya };
        }
        self.repite(HAY, Expr { k: ExprK::Int(0), pos: suya }, vec![suma], ")", pos)
    }

    /// `first(v for x in l if si)`, detrás de la `v`: `{ let mut hay = None; for x in l { if si { hay = Some(v); break; } } hay }`. El
    /// `Some` está en su nombre, que es `nombre`, y el `None`, en el `for`.
    fn primero(&mut self, v: Expr, nombre: Pos, pos: Pos) -> R<Expr> {
        let suya = self.cur().pos;
        let valor = self.con_some(v, nombre);
        let da = Stmt::Assign { destino: Expr { k: ExprK::Var(HAY.into()), pos }, valor, pos: nombre };
        self.repite(HAY, Expr { k: ExprK::Var("None".into()), pos: suya }, vec![da, Stmt::Sale { a: Salto::Rompe, pos: suya }], ")", pos)
    }

    /// `max(v for x in l if si)`, detrás de la `v`: `{ let mut hay = None; for x in l { if si { hay = Some({ let w = v;
    /// hay.unwrap_or(w).max(w) }); } } hay }`. La `w` tampoco se puede escribir.
    fn mayor(&mut self, v: Expr, cual: &str, nombre: Pos, pos: Pos) -> R<Expr> {
        let suya = self.cur().pos;
        let donde = v.pos;
        let va = |k| Expr { k, pos: suya };
        let mirado = || vec![Arg { modo: Modo::Own, expr: va(ExprK::Var(MIRADO.into())), pos: suya }];
        let hay = Expr { k: ExprK::Var(HAY.into()), pos };
        let hasta = va(ExprK::Method { recv: Box::new(hay.clone()), nombre: "unwrap_or".into(), args: mirado() });
        let da = Expr { k: ExprK::Method { recv: Box::new(hasta), nombre: cual.into(), args: mirado() }, pos: nombre };
        let mira = Stmt::Let { nombre: MIRADO.into(), mutable: false, ann: OnceLock::new(), valor: v, pos: suya };
        let este = Expr { k: ExprK::Block(Bloque { stmts: vec![mira], cola: Some(Box::new(da)), pos: donde }), pos: donde };
        let valor = self.con_some(este, nombre);
        self.repite(HAY, va(ExprK::Var("None".into())), vec![Stmt::Assign { destino: hay, valor, pos: nombre }], ")", pos)
    }

    /// `Some(v)`, con el `Some` en `nombre`.
    fn con_some(&self, v: Expr, nombre: Pos) -> Expr {
        let args = vec![Arg { modo: Modo::Own, pos: v.pos, expr: v }];
        Expr { k: ExprK::Call { callee: Box::new(Expr { k: ExprK::Var("Some".into()), pos: nombre }), args }, pos: nombre }
    }

    /// El `for` de un `[v for x in l if c]` y lo que va detrás, hasta `cierre`: un bloque con una variable, que empieza en
    /// `nace`, el `for` que hace `que` en cada vuelta y lo que vale esa variable.
    fn repite(&mut self, nombre: &str, nace: Expr, que: Vec<Stmt>, cierre: &'static str, pos: Pos) -> R<Expr> {
        let suya = self.cur().pos;
        self.i += 1;
        let mut var = self.ident("una variable")?.0;
        let mut cual = None;
        if self.eat_p(",").is_some() {
            cual = Some(std::mem::replace(&mut var, self.ident("una variable")?.0));
        }
        self.expect_kw("in")?;
        let inicio = Box::new(self.expr(false)?);
        self.sin_final("un for")?;
        let fin = if self.eat_p("..").is_some() { Some(Box::new(self.expr(false)?)) } else { None };
        let paso = self.paso(fin.is_some(), false)?;
        let al_reves = self.al_reves()?;
        let mut cuerpo = Bloque { stmts: que, cola: None, pos: suya };
        if let Some(si) = self.eat_kw("if") {
            let k = ExprK::If { cond: Box::new(self.expr(false)?), then: Bloque { pos: si, ..cuerpo }, els: None };
            cuerpo = Bloque { stmts: vec![Stmt::Expr { expr: Expr { k, pos: si }, semi: true, pos: si }], cola: None, pos: si };
        }
        self.expect_p(cierre)?;
        let stmts = vec![
            Stmt::Let { nombre: nombre.into(), mutable: true, ann: OnceLock::new(), valor: nace, pos },
            Stmt::Expr { expr: Expr { k: ExprK::For { cual, cambia: false, var, inicio, fin, paso, al_reves, cuerpo, par: None }, pos: suya }, semi: true, pos: suya },
        ];
        Ok(bloque(Bloque { stmts, cola: Some(Box::new(Expr { k: ExprK::Var(nombre.into()), pos })), pos }))
    }

    /// El `step 4` de un `for`, si está: solo es palabra clave detrás de un rango.
    fn paso(&mut self, rango: bool, sin_registro: bool) -> R<Option<Box<Expr>>> {
        if !matches!(&self.cur().tk, Tk::Ident(n) if n == "step") {
            return Ok(None);
        }
        if !rango {
            return Err(sintaxis("'step' solo va detrás de un rango: for i in 0..l.len() step 2", self.cur().pos));
        }
        self.i += 1;
        Ok(Some(Box::new(self.expr(sin_registro)?)))
    }

    /// El `reversed` de un `for`, si está: solo es palabra clave detrás de lo que se recorre.
    fn al_reves(&mut self) -> R<bool> {
        let esta = matches!(&self.cur().tk, Tk::Ident(n) if n == "reversed");
        self.i += esta as usize;
        if esta && matches!(&self.cur().tk, Tk::Ident(n) if n == "step") {
            return Err(sintaxis("el paso va antes: for i in 0..n step 2 reversed", self.cur().pos));
        }
        Ok(esta)
    }

    /// `a..=b` solo va detrás de un `in` que pregunta y en un caso de un `match`.
    fn sin_final(&self, que: &str) -> R<()> {
        if !self.at_p("..=") {
            return Ok(());
        }
        Err(sintaxis(format!("el final de {que} no entra: escribe '..' y el final más 1"), self.cur().pos))
    }

    fn postfix(&mut self, mut e: Expr) -> R<Expr> {
        loop {
            let pos = self.cur().pos;
            if self.eat_p("(").is_some() {
                // `any(`, `all(` o cualquiera de los otros, sin nada en medio. Sin un `for` detrás de lo primero, es una llamada como otra.
                let cual = match (&e.k, &self.t[self.i - 2].tk) {
                    (ExprK::Var(n), Tk::Ident(m)) if n.as_str() == m.as_str() && RESUMEN.contains(&n.as_str()) => Some(n.clone()),
                    _ => None,
                };
                let (args, para) = self.args(cual.is_some())?;
                if let (Some(cual), true) = (cual, para) {
                    let c = args.into_iter().next().expect("hay uno").expr;
                    e = match cual.as_str() {
                        "any" | "all" => self.alguno(c, cual == "all", pos)?,
                        "first" => self.primero(c, e.pos, pos)?,
                        "max" | "min" => self.mayor(c, &cual, e.pos, pos)?,
                        _ => self.suma(c, cual == "count", e.pos, pos)?,
                    };
                    continue;
                }
                e = Expr { k: ExprK::Call { callee: Box::new(e), args }, pos };
            } else if self.eat_p(".").is_some() {
                let nombre = self.ident("un campo o un método")?.0;
                if self.eat_p("(").is_some() {
                    e = Expr { k: ExprK::Method { recv: Box::new(e), nombre, args: self.args(false)?.0 }, pos };
                } else {
                    e = Expr { k: ExprK::Field { base: Box::new(e), nombre }, pos };
                }
            } else if self.eat_p("[").is_some() {
                let suya = self.cur().pos;
                let extremo = |pos| Expr { k: ExprK::Extremo, pos };
                let idx = if self.at_p("..") || self.at_p("..=") { extremo(suya) } else { self.expr(false)? };
                self.sin_final("un trozo")?;
                if self.eat_p("..").is_some() {
                    let fin = self.cur().pos;
                    if self.at_p("]") && matches!(idx.k, ExprK::Extremo) {
                        return Err(sintaxis("[..] es la lista entera: escribe .copy()", suya));
                    }
                    let hasta = if self.at_p("]") { extremo(fin) } else { self.expr(false)? };
                    self.expect_p("]")?;
                    let args = [(idx, suya), (hasta, fin)].into_iter().map(|(expr, pos)| Arg { modo: Modo::Own, expr, pos }).collect();
                    e = Expr { k: ExprK::Method { recv: Box::new(e), nombre: TROZO.into(), args }, pos };
                    continue;
                }
                self.expect_p("]")?;
                e = Expr { k: ExprK::Index { base: Box::new(e), idx: Box::new(idx) }, pos };
            } else if self.eat_p("?").is_some() {
                e = Expr { k: ExprK::Try(Box::new(e)), pos };
            } else {
                return Ok(e);
            }
        }
    }

    /// `f"hola {nombre}, {edad} años"`: vale lo mismo que `"hola " + nombre + ", " + edad.to_text() + " años"`.
    fn texto_f(&mut self, pos: Pos) -> R<Expr> {
        let mut todo: Option<Expr> = None;
        loop {
            // El primero va detrás de `f"`; los demás, de una `}`: un texto suelto ahí no vale.
            let s = match (self.cur().tk.clone(), &todo) {
                (Tk::Str(s), None) | (Tk::Sigue(s), Some(_)) => s,
                _ => return Err(self.fallo_esperado("}")),
            };
            let tpos = self.cur().pos;
            self.i += 1;
            let suma = |todo: Option<Expr>, e: Expr| match todo {
                Some(t) => Expr { k: ExprK::Bin { op: "+".into(), izq: Box::new(t), der: Box::new(e) }, pos },
                None => e,
            };
            if todo.is_none() || !s.is_empty() {
                todo = Some(suma(todo, Expr { k: ExprK::Str(s), pos: tpos }));
            }
            if self.eat_p(CIERRA_F).is_some() {
                let mut t = todo.unwrap();
                t.pos = pos;
                return Ok(t);
            }
            let v = self.expr(false)?;
            let vpos = v.pos;
            let args = self.como()?;
            let nombre = if args.is_empty() { EN_TEXTO } else { COMO }.to_string();
            todo = Some(suma(todo, Expr { k: ExprK::Method { recv: Box::new(v), nombre, args }, pos: vpos }));
        }
    }

    /// Lo que va detrás de los dos puntos de `{x:.2}`: los trozos escritos y, entre cada dos, la expresión de entre llaves.
    fn como(&mut self) -> R<Vec<Arg>> {
        let pos = self.cur().pos;
        let suelto = |expr: Expr| Arg { modo: Modo::Own, pos: expr.pos, expr };
        let mut args = vec![];
        while let Tk::Como(s) = self.cur().tk.clone() {
            args.push(suelto(Expr { k: ExprK::Str(s), pos: self.cur().pos }));
            self.i += 1;
            if matches!(self.cur().tk, Tk::Sigue(_)) {
                let s = medidas::junta(&args);
                let s = s.strip_prefix(':').unwrap_or(&s);
                if medidas::lee(s).is_some() {
                    return Ok(args);
                }
                return Err(Diag::nuevo("E0001", "sintaxis", format!("no se entiende cómo hay que escribirlo: ':{s}'"), pos)
                    .con(vec![Arreglo::nuevo("como_escribirlo", medidas::consejo(s))]));
            }
            args.push(suelto(self.expr(false)?));
            if !matches!(self.cur().tk, Tk::Como(_)) {
                return Err(self.fallo_esperado("}"));
            }
        }
        Ok(args)
    }

    fn primary(&mut self) -> R<Expr> {
        let pos = self.cur().pos;
        if self.eat_p(ABRE_F).is_some() {
            return self.texto_f(pos);
        }
        let tk = self.cur().tk.clone();
        let simple = match &tk {
            Tk::Int(n) => Some(ExprK::Int(*n)),
            Tk::Float(x, _) => Some(ExprK::Float(*x)),
            Tk::Str(s) => Some(ExprK::Str(s.clone())),
            Tk::Kw("true") => Some(ExprK::Bool(true)),
            Tk::Kw("false") => Some(ExprK::Bool(false)),
            Tk::Kw("result") => Some(ExprK::Var("result".into())),
            Tk::Kw("value") => Some(ExprK::Var("value".into())),
            _ => None,
        };
        if let Some(k) = simple {
            self.i += 1;
            return Ok(Expr { k, pos });
        }
        if self.eat_kw("old").is_some() {
            self.expect_p("(")?;
            let e = self.expr(false)?;
            self.expect_p(")")?;
            self.olds += 1;
            return Ok(Expr { k: ExprK::Old { expr: Box::new(e), id: self.olds }, pos });
        }
        if self.at_p("(") && matches!(self.peek(1).tk, Tk::P(")")) {
            self.i += 2;
            return Ok(Expr { k: ExprK::Unit, pos });
        }
        if self.eat_p("(").is_some() {
            let e = self.expr(false)?;
            self.expect_p(")")?;
            return Ok(e);
        }
        if self.eat_p("[").is_some() {
            let mut items = Vec::new();
            while !self.at_p("]") {
                items.push(self.expr(false)?);
                if items.len() == 1 && self.eat_p(";").is_some() {
                    let suya = self.cur().pos;
                    let args = vec![Arg { modo: Modo::Own, expr: self.expr(false)?, pos: suya }];
                    self.expect_p("]")?;
                    return Ok(Expr { k: ExprK::Method { recv: Box::new(items.remove(0)), nombre: LLENA.into(), args }, pos });
                }
                if items.len() == 1 && self.at_kw("for") {
                    return self.cada(items.remove(0), pos);
                }
                if self.eat_p(",").is_none() {
                    break;
                }
            }
            self.expect_p("]")?;
            return Ok(Expr { k: ExprK::List(items), pos });
        }
        if self.at_p("{") {
            let b = self.block()?;
            return Ok(Expr { pos: b.pos, k: ExprK::Block(b) });
        }
        if self.eat_kw("unsafe").is_some() {
            let Tk::Str(motivo) = self.cur().tk.clone() else {
                return Err(Diag::nuevo("E1307", "unsafe_sin_motivo", "unsafe lleva un motivo: unsafe \"por qué es correcto\" { }", pos)
                    .con(vec![Arreglo::nuevo("escribir_motivo", "escribe por qué la llamada es correcta")]));
            };
            if motivo.trim().is_empty() {
                return Err(Diag::nuevo("E1307", "unsafe_sin_motivo", "el motivo de unsafe está vacío", pos));
            }
            self.i += 1;
            let cuerpo = self.block()?;
            return Ok(Expr { k: ExprK::Unsafe { motivo, cuerpo }, pos });
        }
        if self.eat_kw("if").is_some() {
            let miran = self.miran("if")?;
            let cuerpo = self.block()?;
            let mut epos = self.cur().pos;
            let mut otro = None;
            if self.eat_kw("else").is_none() {
                epos = empieza(&miran, pos);
            } else if self.at_kw("if") {
                otro = Some(self.primary()?);
            } else {
                otro = Some(bloque(self.block()?));
            }
            return Ok(encadena(pos, miran, cuerpo, epos, otro));
        }
        if self.at_kw("let") {
            return Err(sintaxis("aquí no va un 'let': va detrás de un 'if', de un 'while' o de un 'and' suyo que no esté entre paréntesis", pos));
        }
        if self.eat_kw("match").is_some() {
            let subj = self.mirado(&[], 0, true)?;
            self.expect_p("{")?;
            let mut brazos = Vec::new();
            while !self.at_p("}") {
                let ppos = self.cur().pos;
                let patron = self.patron()?;
                let mutables = std::mem::take(&mut self.mutables);
                if matches!(subj.k, ExprK::Unary { op: "mut", .. }) {
                    sobra_el_mut(&mutables)?;
                }
                let si = match self.eat_kw("if") {
                    Some(_) => Some(self.condicion_de_caso()?),
                    None => None,
                };
                self.expect_p("=>")?;
                let mut cuerpo = self.hace()?;
                if !mutables.is_empty() {
                    let mut b = if let ExprK::Block(b) = cuerpo.k { b } else { Bloque { stmts: vec![], pos: cuerpo.pos, cola: Some(Box::new(cuerpo)) } };
                    b.stmts.splice(0..0, mutables.iter().map(con_mut));
                    cuerpo = bloque(b);
                }
                brazos.push(Brazo { patron, si, cuerpo, pos: ppos, puesto: false });
                if self.at_p(";") {
                    return Err(sintaxis("los casos de un match se separan con ',', no con ';'", self.cur().pos)
                        .con(vec![Arreglo::nuevo("cambiar_por_coma", "cambia el ';' por ','; si el caso hace varias cosas, ponlas entre llaves")]));
                }
                if self.eat_p(",").is_none() {
                    break;
                }
            }
            self.expect_p("}")?;
            return Ok(Expr { k: ExprK::Match { subj, brazos }, pos });
        }
        if let Tk::Ident(mut nombre) = tk {
            self.i += 1;
            // `texto.Punto { x: 1 }`: un registro de otro módulo.
            let mayuscula = |t: &Tk| matches!(t, Tk::Ident(n) if n.chars().next().is_some_and(crate::lexico::es_mayuscula));
            if !self.no_record && self.at_p(".") && mayuscula(&self.peek(1).tk) && matches!(self.peek(2).tk, Tk::P("{"))
                && self.abre_campos(2)
            {
                self.i += 1;
                nombre = format!("{nombre}.{}", self.ident("un tipo")?.0);
            }
            let es_registro = nombre.rsplit('.').next().is_some_and(|n| n.chars().next().is_some_and(crate::lexico::es_mayuscula)) && !self.no_record && self.abre_campos(0);
            if es_registro {
                self.expect_p("{")?;
                let mut campos = Vec::new();
                while !self.at_p("}") {
                    let corto = self.campo_corto(0);
                    let (fnombre, fpos) = self.ident("un nombre")?;
                    let valor = if corto {
                        Expr { k: ExprK::Var(fnombre.clone()), pos: fpos }
                    } else {
                        self.expect_p(":")?;
                        self.expr(false)?
                    };
                    campos.push((fnombre, valor, fpos));
                    if self.eat_p(",").is_none() {
                        break;
                    }
                }
                self.expect_p("}")?;
                return Ok(Expr { k: ExprK::RecordLit { nombre, campos }, pos });
            }
            return Ok(Expr { k: ExprK::Var(nombre), pos });
        }
        if let Some(k) = self.reservada() {
            return Err(Diag::nuevo("E0002", "palabra_reservada", format!("'{k}' está reservada para una versión futura de Pacto"), pos));
        }
        Err(sintaxis(format!("se esperaba una expresión y hay {}", self.cur().repr()), pos))
    }

    /// ¿Hay en `i` un campo sin su valor, `x` por `x: x`? Los nombres con mayúscula no son de variables.
    fn campo_corto(&self, i: usize) -> bool {
        matches!(&self.peek(i).tk, Tk::Ident(n) if !n.chars().next().is_some_and(crate::lexico::es_mayuscula)) && matches!(self.peek(i + 1).tk, Tk::P("," | "}"))
    }

    /// ¿Hay en `i` lo que abre un registro: `{ campo:`, `{ campo,` o `{ campo }`? En un contrato, `{ campo }` es el cuerpo.
    fn abre_campos(&self, i: usize) -> bool {
        matches!(self.peek(i).tk, Tk::P("{")) && matches!(self.peek(i + 1).tk, Tk::Ident(_))
            && (matches!(self.peek(i + 2).tk, Tk::P(":")) || self.campo_corto(i + 1) && !(self.en_contrato && matches!(self.peek(i + 2).tk, Tk::P("}"))))
    }

    fn patron(&mut self) -> R<Patron> {
        let primero = self.un_patron()?;
        if !self.at_p("|") {
            return Ok(primero);
        }
        let pos = primero.pos;
        let mut varios = vec![primero];
        while self.eat_p("|").is_some() {
            varios.push(self.un_patron()?);
        }
        Ok(Patron { k: PatronK::Varios(varios), pos })
    }

    /// Uno, o un rango: `a..=b` o `a..b`.
    fn un_patron(&mut self) -> R<Patron> {
        let de = self.un_extremo()?;
        let incluido = self.at_p("..=");
        if !incluido && !self.at_p("..") {
            return Ok(de);
        }
        self.i += 1;
        let (pos, a) = (de.pos, self.un_extremo()?);
        Ok(Patron { k: PatronK::Rango(Box::new(de), Box::new(a), incluido), pos })
    }

    fn un_extremo(&mut self) -> R<Patron> {
        let pos = self.cur().pos;
        let lit = match &self.cur().tk {
            Tk::Int(n) => Some(Lit::Int(*n)),
            Tk::Str(s) => Some(Lit::Str(s.clone())),
            Tk::Kw("true") => Some(Lit::Bool(true)),
            Tk::Kw("false") => Some(Lit::Bool(false)),
            _ => None,
        };
        if let Some(l) = lit {
            self.i += 1;
            return Ok(Patron { k: PatronK::Lit(l), pos });
        }
        if self.eat_p("-").is_some() {
            return match self.cur().tk {
                Tk::Int(n) => {
                    self.i += 1;
                    Ok(Patron { k: PatronK::Lit(Lit::Int(-n)), pos })
                }
                _ => Err(self.fallo_esperado("INT")),
            };
        }
        if self.eat_kw("mut").is_some() {
            let (n, pos) = self.ident("un nombre")?;
            self.mutables.push((n.clone(), pos));
            return Ok(Patron { k: PatronK::Bind(n), pos });
        }
        let mut nombre = self.ident("un patrón")?.0;
        if nombre == "_" {
            return Ok(Patron { k: PatronK::Wild, pos });
        }
        let mut enumeracion = None;
        // `Color.Rojo` o, de otro módulo, `texto.Color.Rojo`.
        while self.eat_p(".").is_some() {
            enumeracion = Some(match enumeracion {
                None => nombre,
                Some(e) => format!("{e}.{nombre}"),
            });
            nombre = self.ident("una variante")?.0;
        }
        if enumeracion.is_none() && !["Some", "None", "Ok", "Err"].contains(&nombre.as_str())
            && !nombre.chars().next().is_some_and(crate::lexico::es_mayuscula)
        {
            return Ok(Patron { k: PatronK::Bind(nombre), pos });
        }
        let mut subs = Vec::new();
        if self.eat_p("(").is_some() {
            while !self.at_p(")") {
                subs.push(self.patron()?);
                if self.eat_p(",").is_none() {
                    break;
                }
            }
            self.expect_p(")")?;
        }
        Ok(Patron { k: PatronK::Variant { enumeracion, nombre, subs }, pos })
    }
}
