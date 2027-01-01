//! Lo que sobra en una función que ya está bien: variables que nadie usa (W0202) y permisos para cambiar que no hacen falta
//! (W0203). Mira solo el árbol, con los nombres de cada bloque. De un nombre que empieza por `_` no se dice nada.
//! Lo mismo, en `propio/sobra.pacto`.

use pacto_sintaxis::ast::*;
use pacto_sintaxis::Pos;

/// De dónde sale un nombre.
#[derive(Clone, Copy, PartialEq)]
enum De<'a> {
    /// Un parámetro: si no se usa, no se dice, que la firma puede venir dada.
    Param,
    Let,
    /// Con lo que se queda este campo, al abrir un registro.
    Campo(&'a str),
    /// Un nombre de un patrón, o la variable de un `for`: si no se usa, va `_`.
    Hueco,
    /// Un nombre de un patrón que mira algo de una variable: con `mut` delante de ella, cambiarlo la cambiaría.
    Sacado,
    /// La `i` de un `for i, x in lista`.
    Cual,
    /// `let v = mut lugar`: es un sitio de otra cosa, y darle un valor ya es usarla.
    Sitio,
    /// Lo mismo, en un `for mut`.
    Cada,
    /// Lo mismo, en un patrón de un `match mut lugar`.
    Dentro,
    /// El `mut` de un `match mut lugar`: cambia si cambia algo de lo que sale.
    Mut,
}

struct Nombre<'a> {
    nombre: &'a str,
    de: De<'a>,
    con_mut: bool,
    usada: bool,
    cambia: bool,
    /// Cambia algo de lo que lleva: un campo, un elemento o los que hay.
    en_parte: bool,
    pos: Pos,
}

/// Lo que sobra: si es el nombre entero o solo su `mut`, y lo que hay que decir.
pub(crate) struct Sobra {
    pub entera: bool,
    pub mensaje: String,
    pub arreglo: String,
    pub pos: Pos,
}

struct Mira<'a> {
    todas: Vec<Nombre<'a>>,
    /// Los que se ven, por su sitio en `todas`.
    vivas: Vec<usize>,
}

impl<'a> Mira<'a> {
    fn declara(&mut self, nombre: &'a str, de: De<'a>, con_mut: bool, pos: Pos) {
        self.vivas.push(self.todas.len());
        self.todas.push(Nombre { nombre, de, con_mut, usada: false, cambia: false, en_parte: false, pos });
    }

    fn busca(&mut self, n: &str) -> Option<&mut Nombre<'a>> {
        let k = *self.vivas.iter().rev().find(|k| self.todas[**k].nombre == n)?;
        Some(&mut self.todas[k])
    }

    fn usa(&mut self, n: &str) {
        if let Some(x) = self.busca(n) {
            x.usada = true;
        }
    }

    /// Lo que cambia es la variable de la que cuelga.
    fn cambia(&mut self, lugar: &Expr) {
        if let Some(x) = crate::Comprobador::root_var(lugar).and_then(|n| self.busca(n)) {
            x.cambia = true;
        }
    }

    /// Un sitio al que se le da un valor, o al que se le meten o quitan cosas sin mirar cuáles. Eso no es usar la variable:
    /// alguien tiene que leerla. Sus índices sí se usan.
    fn sitio(&mut self, lugar: &'a Expr, en_parte: bool) {
        if let Some(x) = crate::Comprobador::root_var(lugar).and_then(|n| self.busca(n)) {
            x.cambia = true;
            x.en_parte |= en_parte;
        }
        let mut l = lugar;
        loop {
            match &l.k {
                ExprK::Var(_) => return,
                ExprK::Field { base, .. } => l = base,
                ExprK::Index { base, idx } => {
                    self.expr(idx);
                    l = base;
                }
                _ => return self.expr(l),
            }
        }
    }

    /// `tirado`: es una sentencia, y lo que da no lo quiere nadie.
    fn metodo(&mut self, recv: &'a Expr, nombre: &str, args: &'a [Arg], tirado: bool) {
        if !crate::tipado::CAMBIAN.contains(&nombre) {
            self.expr(recv);
        } else if tirado || ["push", "insert", "truncate", "swap"].contains(&nombre) {
            self.sitio(recv, true);
        } else {
            self.expr(recv);
            self.cambia(recv);
        }
        self.args(args);
    }

    fn bloque(&mut self, b: &'a Bloque) {
        let antes = self.vivas.len();
        for s in &b.stmts {
            self.sentencia(s);
        }
        if let Some(c) = &b.cola {
            self.expr(c);
        }
        self.vivas.truncate(antes);
    }

    fn sentencia(&mut self, s: &'a Stmt) {
        match s {
            Stmt::Let { nombre, mutable, valor, pos, .. } => {
                self.expr(valor);
                // El analizador escribe así el `mut x` de un `let Some(mut x) = …`.
                let de_patron = matches!(&valor.k, ExprK::Var(n) if n == nombre) && valor.pos == *pos;
                let de = if !de_patron { De::Let } else { self.busca(nombre).map_or(De::Hueco, |x| x.de) };
                self.declara(nombre, de, *mutable, *pos);
            }
            Stmt::Alias { nombre, lugar, pos } => {
                self.expr(lugar);
                self.cambia(lugar);
                self.declara(nombre, De::Sitio, true, *pos);
            }
            Stmt::Abre { campos, valor, .. } => {
                self.expr(valor);
                for c in campos {
                    if let Some(n) = &c.var {
                        self.declara(n, De::Campo(&c.campo), c.mutable, c.pos);
                    }
                }
            }
            Stmt::Assign { destino, valor, .. } => {
                // En `x += y` se lee `x`, pero solo para cambiarla.
                match &valor.k {
                    ExprK::Bin { der, .. } if es_a_medias(destino, valor) => self.expr(der),
                    _ => self.expr(valor),
                }
                self.sitio(destino, !matches!(destino.k, ExprK::Var(_)));
            }
            Stmt::Return { valor, .. } => {
                if let Some(v) = valor {
                    self.expr(v);
                }
            }
            Stmt::Sale { .. } => {}
            Stmt::Expr { expr, .. } => match &expr.k {
                ExprK::Method { recv, nombre, args } => self.metodo(recv, nombre, args, true),
                _ => self.expr(expr),
            },
        }
    }

    fn patron(&mut self, p: &'a Patron, de: De<'a>) {
        match &p.k {
            PatronK::Bind(n) => self.declara(n, de, false, p.pos),
            PatronK::Variant { subs, .. } | PatronK::Varios(subs) => subs.iter().for_each(|s| self.patron(s, de)),
            PatronK::Wild | PatronK::Lit(_) | PatronK::Rango(..) => {}
        }
    }

    fn args(&mut self, args: &'a [Arg]) {
        for a in args {
            self.expr(&a.expr);
            if a.modo == Modo::Mut {
                self.cambia(&a.expr);
            }
        }
    }

    fn expr(&mut self, e: &'a Expr) {
        match &e.k {
            ExprK::Var(n) => self.usa(n),
            ExprK::Old { expr: x, .. } | ExprK::Ref(x) | ExprK::Unary { expr: x, .. } | ExprK::Try(x) | ExprK::Field { base: x, .. } => self.expr(x),
            ExprK::List(v) => v.iter().for_each(|x| self.expr(x)),
            ExprK::Block(b) | ExprK::Unsafe { cuerpo: b, .. } => self.bloque(b),
            ExprK::Bin { izq, der, .. } | ExprK::Index { base: izq, idx: der } => {
                self.expr(izq);
                self.expr(der);
            }
            ExprK::RecordLit { campos, .. } => campos.iter().for_each(|(_, v, _)| self.expr(v)),
            ExprK::Call { callee, args } => {
                self.expr(callee);
                self.args(args);
            }
            ExprK::Method { recv, nombre, args } => self.metodo(recv, nombre, args, false),
            ExprK::If { cond, then, els } => {
                self.expr(cond);
                self.bloque(then);
                if let Some(b) = els {
                    self.bloque(b);
                }
            }
            ExprK::Match { subj, brazos } => {
                self.expr(subj);
                let suyo = self.todas.len();
                if let Some(l) = subj.con_mut() {
                    self.cambia(l);
                    self.todas.push(Nombre { nombre: "", de: De::Mut, con_mut: true, usada: true, cambia: false, en_parte: false, pos: subj.pos });
                }
                let de = if subj.con_mut().is_some() {
                    De::Dentro
                } else if crate::Comprobador::root_var(subj).is_some() {
                    De::Sacado
                } else {
                    De::Hueco
                };
                for b in brazos {
                    let antes = self.vivas.len();
                    self.patron(&b.patron, de);
                    let son = self.vivas[antes..].to_vec();
                    b.si.iter().for_each(|c| self.expr(c));
                    self.expr(&b.cuerpo);
                    self.vivas.truncate(antes);
                    if subj.con_mut().is_some() && son.iter().any(|k| self.todas[*k].cambia) {
                        self.todas[suyo].cambia = true;
                    }
                }
            }
            ExprK::While { cond, cuerpo } => {
                self.expr(cond);
                self.bloque(cuerpo);
            }
            ExprK::For { cual, cambia, var, inicio, fin, cuerpo, par, .. } => {
                self.expr(inicio);
                if *cambia {
                    self.cambia(inicio);
                }
                if let Some(f) = fin {
                    self.expr(f);
                }
                for (n, _) in par.iter().flatten() {
                    if let Some(x) = self.busca(n) {
                        x.usada = true;
                        x.cambia = true;
                    }
                }
                let antes = self.vivas.len();
                if let Some(n) = cual {
                    self.declara(n, De::Cual, false, e.pos);
                }
                self.declara(var, if *cambia { De::Cada } else { De::Hueco }, *cambia, e.pos);
                self.bloque(cuerpo);
                self.vivas.truncate(antes);
            }
            ExprK::Int(_) | ExprK::Float(_) | ExprK::Str(_) | ExprK::Bool(_) | ExprK::Unit | ExprK::Extremo | ExprK::Cte { .. } => {}
        }
    }
}

/// Lo que sobra en una función, en el orden en que se escribe.
pub(crate) fn sobra(f: &Funcion) -> Vec<Sobra> {
    let mut m = Mira { todas: vec![], vivas: vec![] };
    for p in &f.params {
        m.declara(&p.nombre, De::Param, p.modo == Modo::Mut, p.pos);
    }
    for c in f.requires.iter().chain(&f.ensures) {
        m.expr(&c.expr);
    }
    m.bloque(&f.cuerpo);
    let mut da = vec![];
    for x in m.todas.iter().filter(|x| !x.nombre.starts_with('_')) {
        let n = x.nombre;
        let es_un_sitio = matches!(x.de, De::Sitio | De::Cada | De::Dentro);
        let usada = x.usada || x.de == De::Param || (es_un_sitio && x.cambia);
        if !usada {
            let mensaje = match (x.cambia, x.en_parte) {
                (true, true) => format!("lo que se cambia en '{n}' no lo lee nadie"),
                (true, false) => format!("a '{n}' se le da un valor y nadie lo lee"),
                _ => format!("'{n}' no se usa"),
            };
            let arreglo = match x.de {
                De::Sacado if x.cambia => "para cambiarlo en su sitio, pon 'mut' delante de lo que mira el patrón: 'match mut …', 'if let … = mut …'".into(),
                De::Hueco | De::Sacado | De::Dentro => format!("pon '_' en lugar de '{n}'"),
                De::Cada => format!("pon '_' en lugar de 'mut {n}'"),
                De::Campo(c) => format!("si no hace falta, escribe '{c}: _'"),
                De::Cual => format!("quita '{n}, ' del for"),
                _ => format!("bórrala, o llámala '_{n}' si es a propósito"),
            };
            da.push(Sobra { entera: true, mensaje, arreglo, pos: x.pos });
        } else if x.con_mut && !x.cambia {
            let (mensaje, arreglo) = match x.de {
                De::Param => (format!("'{}' pide '{n}' con mut y no lo cambia", f.nombre), "pídelo con 'ref', o sin nada si se copia solo".into()),
                De::Sitio => (format!("'{n}' no cambia nunca: le sobra el mut"), "pon 'ref' en lugar de 'mut'".into()),
                De::Mut => ("nada de lo que sale de aquí cambia: le sobra el mut".into(), "quita el mut".into()),
                _ => (format!("'{n}' no cambia nunca: le sobra el mut"), "quita el mut".into()),
            };
            da.push(Sobra { entera: false, mensaje, arreglo, pos: x.pos });
        }
    }
    da
}
