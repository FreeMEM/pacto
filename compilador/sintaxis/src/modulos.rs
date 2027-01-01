//! Programas de varios ficheros: sigue los `use` desde el fichero de entrada, analiza cada módulo una vez y lo junta
//! todo en un solo `Programa`, con los nombres de los demás módulos completos (`ejemplos.util.texto.dos_cifras`). El
//! comprobador, la MIR, el intérprete y LLVM trabajan después sobre ese programa como si fuera de un fichero.
//!
//! Aquí también se cambia cada constante por su valor (`constantes.rs`).
//!
//! Un programa sin `use` ni constantes sale tal cual: ni un nombre ni una posición cambian.

use crate::analizar::analizar_fichero;
use crate::ast::*;
use crate::constantes::{self, Constantes};
use crate::parecidos::quiere_decir;
use crate::{Arreglo, Diag, Pos};
use std::collections::{HashMap, HashSet};

/// Un fichero del programa: su ruta (como se leyó), su texto y su módulo.
#[derive(Debug, Clone)]
pub struct Fichero {
    pub ruta: String,
    pub fuente: String,
    pub modulo: String,
}

/// Lo que da la carga: el programa junto (si se pudo analizar todo), los ficheros por número y los errores.
pub struct Cargado {
    pub prog: Option<Programa>,
    pub ficheros: Vec<Fichero>,
    pub errores: Vec<Diag>,
}

/// Carga el programa que empieza en `entrada` (cuyo texto es `fuente`). `leer` lee otro fichero por su ruta.
pub fn cargar(entrada: &str, fuente: String, leer: &dyn Fn(&str) -> Result<String, String>) -> Cargado {
    let prog = analizar_fichero(&fuente, 0);
    let mut ficheros = vec![Fichero { ruta: entrada.to_string(), fuente, modulo: String::new() }];
    let prog = match prog {
        Ok(p) => p,
        Err(e) => return Cargado { prog: None, ficheros, errores: vec![e] },
    };
    ficheros[0].modulo = prog.nombre.clone();
    if prog.usos.is_empty() && !prog.items.iter().any(|i| matches!(i, Item::Const(_))) {
        return Cargado { prog: Some(prog), ficheros, errores: vec![] };
    }
    let raiz = raiz_de(entrada, &prog.nombre);
    let mut c = Carga { raiz, leer, ficheros, mods: vec![], por_nombre: HashMap::new(), errores: vec![] };
    c.mods.push(prog);
    c.por_nombre.insert(c.mods[0].nombre.clone(), 0);
    let mut camino = vec![0];
    c.seguir(0, &mut camino);
    if !c.errores.is_empty() {
        return Cargado { prog: None, ficheros: c.ficheros, errores: c.errores };
    }
    let Carga { ficheros, mods, .. } = c;
    match juntar(mods) {
        Ok(p) => Cargado { prog: Some(p), ficheros, errores: vec![] },
        Err(errores) => Cargado { prog: None, ficheros, errores },
    }
}

/// La raíz del proyecto: la carpeta del fichero de entrada menos tantas carpetas como tramos tenga el nombre de su
/// módulo antes del último, si coinciden (`ejemplos/informe.pacto` con `module ejemplos.informe` → la de arriba).
pub fn raiz_de(entrada: &str, modulo: &str) -> String {
    let carpeta = match entrada.rfind('/') {
        Some(i) => &entrada[..i],
        None => "",
    };
    let tramos: Vec<&str> = modulo.split('.').collect();
    let mut partes: Vec<&str> = if carpeta.is_empty() { vec![] } else { carpeta.split('/').collect() };
    let previos = &tramos[..tramos.len().saturating_sub(1)];
    if partes.len() >= previos.len() && partes[partes.len() - previos.len()..] == *previos {
        partes.truncate(partes.len() - previos.len());
        return partes.join("/");
    }
    carpeta.to_string()
}

fn ruta_en(raiz: &str, modulo: &str) -> String {
    let rel = format!("{}.pacto", modulo.replace('.', "/"));
    if raiz.is_empty() { rel } else { format!("{raiz}/{rel}") }
}

struct Carga<'a> {
    raiz: String,
    leer: &'a dyn Fn(&str) -> Result<String, String>,
    ficheros: Vec<Fichero>,
    mods: Vec<Programa>,
    por_nombre: HashMap<String, usize>,
    errores: Vec<Diag>,
}

impl Carga<'_> {
    /// Carga los módulos que usa `i`, en profundidad; `camino` son los que se están cargando, para ver los ciclos.
    fn seguir(&mut self, i: usize, camino: &mut Vec<usize>) {
        let usos = self.mods[i].usos.clone();
        for u in usos {
            let nombre = u.modulo();
            if let Some(&j) = self.por_nombre.get(&nombre) {
                if let Some(k) = camino.iter().position(|&x| x == j) {
                    let mut ciclo: Vec<String> = camino[k..].iter().map(|&x| self.mods[x].nombre.clone()).collect();
                    ciclo.push(nombre.clone());
                    self.errores.push(Diag::nuevo("E1104", "ciclo_modulos",
                        format!("ciclo entre módulos: {}", ciclo.join(" -> ")), u.pos)
                        .con(vec![Arreglo::nuevo("romper_ciclo", "mueve lo que comparten a un módulo que usen los dos")]));
                }
                continue;
            }
            let ruta = ruta_en(&self.raiz, &nombre);
            let fuente = match (self.leer)(&ruta) {
                Ok(s) => s,
                Err(_) => {
                    self.errores.push(Diag::nuevo("E1101", "modulo_no_encontrado",
                        format!("no encuentro el módulo {nombre}: busqué {ruta}"), u.pos));
                    continue;
                }
            };
            let n = self.ficheros.len();
            if n > u16::MAX as usize {
                self.errores.push(Diag::nuevo("E1101", "modulo_no_encontrado", "demasiados módulos", u.pos));
                return;
            }
            self.ficheros.push(Fichero { ruta: ruta.clone(), fuente, modulo: nombre.clone() });
            let p = match analizar_fichero(&self.ficheros[n].fuente, n as u16) {
                Ok(p) => p,
                Err(e) => {
                    self.errores.push(e);
                    continue;
                }
            };
            if p.nombre != nombre {
                self.errores.push(Diag::nuevo("E1102", "modulo_mal_nombrado",
                    format!("{ruta} dice ser el módulo {}, pero por su ruta es {nombre}", p.nombre), p.pos)
                    .con(vec![Arreglo::nuevo("renombrar_modulo", format!("cambia la cabecera a 'module {nombre}'"))]));
                continue;
            }
            if let Some(m) = p.items.iter().find(|it| matches!(it, Item::Fn(f) if f.nombre == "main")) {
                self.errores.push(Diag::nuevo("E1105", "main_en_modulo",
                    format!("el módulo {nombre} tiene fn main: solo puede tenerla el fichero de entrada"), m.pos())
                    .con(vec![Arreglo::nuevo("renombrar_funcion", "cambia el nombre de main o quítala")]));
            }
            let j = self.mods.len();
            self.mods.push(p);
            self.por_nombre.insert(nombre, j);
            camino.push(j);
            self.seguir(j, camino);
            camino.pop();
        }
    }
}

/// Qué hay en un módulo: cada nombre corto, con su nombre completo y si es público.
type Tabla = HashMap<String, (String, bool)>;

fn tabla(m: &Programa, entrada: bool) -> Tabla {
    m.items.iter().map(|it| {
        let corto = it.nombre().to_string();
        let completo = if entrada { corto.clone() } else { format!("{}.{corto}", m.nombre) };
        (corto, (completo, it.publica()))
    }).collect()
}

/// Junta los módulos (el 0 es el de entrada) en un programa.
fn juntar(mods: Vec<Programa>) -> Result<Programa, Vec<Diag>> {
    let tablas: HashMap<String, Tabla> = mods.iter().enumerate().map(|(i, m)| (m.nombre.clone(), tabla(m, i == 0))).collect();
    // Los tipos del fichero de entrada, que conservan su nombre corto.
    let de_entrada: HashSet<String> = mods[0].items.iter().filter(|it| !matches!(it, Item::Fn(_) | Item::Externa(_))).map(|it| it.nombre().to_string()).collect();
    let mut errores = Vec::new();
    let mut items = Vec::new();
    let (nombre, nivel, pos) = (mods[0].nombre.clone(), mods[0].nivel, mods[0].pos);
    let entrada = &nombre;
    let mut usos0 = Vec::new();
    let hechas: Constantes;
    let mut suyas = Vec::new();
    let mut listos = Vec::new();
    for mut m in mods {
        let propia = &tablas[&m.nombre];
        let mut r = Resolver { modulo: m.nombre.clone(), entrada, nombres: HashMap::new(), alias: HashMap::new(), tablas: &tablas, constantes: None, locales: vec![], tipos: vec![], apartados: HashMap::new(), errores: vec![] };
        for (corto, (completo, _)) in propia {
            r.nombres.insert(corto.clone(), completo.clone());
        }
        for u in &m.usos {
            let modulo = u.modulo();
            let Some(t) = tablas.get(&modulo) else { continue };
            match &u.nombres {
                None => {
                    let a = u.alias().to_string();
                    if propia.contains_key(&a) || r.alias.contains_key(&a) {
                        r.errores.push(e1106(&a, u.pos));
                    } else {
                        r.alias.insert(a, modulo);
                    }
                }
                Some(ns) => {
                    for (n, npos) in ns {
                        match t.get(n) {
                            None => r.errores.push(no_esta(n, &modulo, t, *npos)),
                            Some((_, false)) => r.errores.push(e1103(n, &modulo, *npos)),
                            Some((completo, true)) => {
                                if propia.contains_key(n) || r.nombres.get(n).is_some_and(|c| c != completo) {
                                    r.errores.push(e1106(n, *npos));
                                } else {
                                    r.nombres.insert(n.clone(), completo.clone());
                                }
                            }
                        }
                    }
                }
            }
        }
        for it in &mut m.items {
            if let Item::Const(c) = it {
                let antes = r.errores.len();
                r.constante(c);
                suyas.push((propia[&c.nombre].0.clone(), c.clone(), r.errores.len() == antes));
            }
        }
        errores.append(&mut r.errores);
        listos.push((m, r));
    }
    hechas = constantes::calcula(suyas, &mut errores);
    for (i, (m, mut r)) in listos.into_iter().enumerate() {
        let propia = &tablas[&m.nombre];
        r.constantes = Some(&hechas);
        for mut it in m.items {
            r.apartados.clear();
            if i > 0 {
                r.aparta(&mut it, &m.nombre, &de_entrada);
            }
            r.item(&mut it);
            if let Item::Const(c) = &mut it
                && let Some(e) = hechas.get(&propia[&c.nombre].0).and_then(|h| h.compuesta())
            {
                c.valor = e.clone();
            }
            if i > 0 {
                let completo = propia[it.nombre()].0.clone();
                renombrar(&mut it, &completo);
            }
            items.push(it);
        }
        errores.append(&mut r.errores);
        if i == 0 {
            usos0 = m.usos;
        }
    }
    if !errores.is_empty() {
        return Err(errores);
    }
    Ok(Programa { nombre, nivel, usos: usos0, items, pos })
}

fn renombrar(it: &mut Item, completo: &str) {
    let n = match it {
        Item::Fn(x) => &mut x.nombre,
        Item::Registro(x) => &mut x.nombre,
        Item::Refinado(x) => &mut x.nombre,
        Item::Enum(x) => &mut x.nombre,
        Item::Externa(x) => &mut x.f.nombre,
        Item::Recurso(x) => &mut x.nombre,
        Item::Const(x) => &mut x.nombre,
    };
    *n = completo.to_string();
}

fn e1103(n: &str, modulo: &str, pos: Pos) -> Diag {
    Diag::nuevo("E1103", "no_publico", format!("'{n}' no es pub en el módulo {modulo}"), pos)
        .con(vec![Arreglo::con_riesgo("hacer_publico", format!("pon 'pub' delante de '{n}' en {modulo}"), "pide_revision")])
}

fn e1106(n: &str, pos: Pos) -> Diag {
    Diag::nuevo("E1106", "nombre_tapado", format!("'{n}' ya es el nombre de un módulo o de algo traído con use"), pos)
        .con(vec![Arreglo::nuevo("renombrar", format!("usa otro nombre en lugar de '{n}'"))])
}

fn no_esta(n: &str, modulo: &str, hay: &Tabla, pos: Pos) -> Diag {
    Diag::nuevo("E0101", "nombre_no_definido", format!("'{n}' no está en el módulo {modulo}"), pos)
        .con(quiere_decir(n, hay.iter().filter(|x| x.1.1).map(|x| x.0.as_str())))
}

/// Pone los nombres completos en un módulo, sabiendo qué nombres son variables locales.
struct Resolver<'a> {
    /// El módulo que se mira, y el del fichero de entrada.
    modulo: String,
    entrada: &'a str,
    /// Nombre corto → completo: lo del propio módulo y lo traído con `use a.b.{x}`.
    nombres: HashMap<String, String>,
    /// Alias de módulo (`texto`) → nombre del módulo.
    alias: HashMap<String, String>,
    tablas: &'a HashMap<String, Tabla>,
    /// Lo que vale cada constante, por su nombre completo. `None` mientras se están calculando.
    constantes: Option<&'a Constantes>,
    locales: Vec<HashSet<String>>,
    /// Los parámetros de tipo de lo que se está mirando (F8): no son nombres de ningún módulo.
    tipos: Vec<String>,
    /// Los que se llaman como un tipo del fichero de entrada, y el nombre que llevan en su lugar.
    apartados: HashMap<String, String>,
    errores: Vec<Diag>,
}

impl Resolver<'_> {
    fn local(&self, n: &str) -> bool {
        self.locales.iter().any(|s| s.contains(n))
    }

    fn declarar(&mut self, n: &str, pos: Pos) {
        if self.alias.contains_key(n) {
            self.errores.push(e1106(n, pos));
        }
        if let Some(s) = self.locales.last_mut() {
            s.insert(n.to_string());
        }
    }

    /// Un parámetro de tipo de un módulo no es el tipo del fichero de entrada que se llame igual: lleva otro nombre.
    fn aparta(&mut self, it: &mut Item, modulo: &str, de_entrada: &HashSet<String>) {
        for (n, _) in it.tipos() {
            if de_entrada.contains(n) {
                self.apartados.insert(n.clone(), format!("{modulo}.{}.{n}", it.nombre()));
            }
        }
        if self.apartados.is_empty() {
            return;
        }
        let cambia = |n: &mut String| {
            if let Some(otro) = self.apartados.get(n) {
                *n = otro.clone();
            }
        };
        match it {
            Item::Fn(f) => {
                f.tipos.iter_mut().for_each(|t| cambia(&mut t.0));
                [&mut f.se_copian, &mut f.se_ordenan, &mut f.numeros, &mut f.tamanos].into_iter().flatten().for_each(cambia);
            }
            Item::Registro(r) => r.tipos.iter_mut().for_each(|t| cambia(&mut t.0)),
            Item::Enum(e) => e.tipos.iter_mut().for_each(|t| cambia(&mut t.0)),
            _ => {}
        }
    }

    /// `alias.nombre`: el nombre completo, si es público.
    fn de_modulo(&mut self, alias: &str, n: &str, pos: Pos) -> Option<String> {
        let modulo = self.alias.get(alias)?.clone();
        match self.tablas[&modulo].get(n) {
            None => {
                self.errores.push(no_esta(n, &modulo, &self.tablas[&modulo], pos));
                None
            }
            Some((_, false)) => {
                self.errores.push(e1103(n, &modulo, pos));
                None
            }
            Some((c, true)) => Some(c.clone()),
        }
    }

    /// E0101: un nombre que está en otro módulo, o escrito con la ruta de uno, y que aquí no se ve. Los del fichero de entrada van
    /// sin ruta en el programa junto, y los demás con ella entera: sin mirarlo, el comprobador los daría por buenos.
    fn ajeno(&mut self, n: &str, pos: Pos) {
        let (modulo, corto) = n.rsplit_once('.').unwrap_or((self.entrada, n));
        if !self.tablas.get(modulo).is_some_and(|t| t.contains_key(corto)) || (modulo == self.modulo && corto == n) {
            return;
        }
        let (porque, arreglo) = if modulo == self.modulo {
            ("lo de este módulo se escribe sin su ruta".into(), Arreglo::nuevo("quitar_ruta", format!("escribe '{corto}'")))
        } else if modulo == self.entrada {
            (format!("es de {modulo}, el fichero de entrada, y un módulo no ve lo suyo"),
             Arreglo::nuevo("mover_a_modulo", format!("lleva '{corto}' a un módulo que usen los dos")))
        } else {
            let ultimo = modulo.rsplit('.').next().unwrap_or(modulo);
            ("lo de otro módulo se trae con use y se escribe con su último nombre".into(),
             Arreglo::nuevo("traer_modulo", format!("con 'use {modulo}' arriba, escribe '{ultimo}.{corto}'")))
        };
        self.errores.push(Diag::nuevo("E0101", "nombre_no_definido", format!("'{n}' no está definido: {porque}"), pos).con(vec![arreglo]));
    }

    /// Un nombre de tipo, de registro o de enumeración: `T` o `texto.T`.
    fn nombre_tipo(&mut self, n: &mut String, pos: Pos) {
        if let Some(otro) = self.apartados.get(n) {
            *n = otro.clone();
            return;
        }
        if self.tipos.contains(n) {
            return;
        }
        if let Some((a, resto)) = n.split_once('.').filter(|(a, resto)| self.alias.contains_key(*a) && !resto.contains('.')) {
            let (a, resto) = (a.to_string(), resto.to_string());
            if let Some(c) = self.de_modulo(&a, &resto, pos) {
                *n = c;
            }
        } else if let Some(c) = self.nombres.get(n.as_str()) {
            *n = c.clone();
        } else {
            self.ajeno(n, pos);
        }
    }

    fn tipo(&mut self, t: &mut Tipo) {
        self.nombre_tipo(&mut t.nombre, t.pos);
        for a in &mut t.args {
            self.tipo(a);
        }
        // `Array[U8, LARGO]`. El tamaño de una genérica (`N: Size`) no es una constante, aunque haya una que se llame igual.
        if t.nombre == "Array"
            && let [_, n] = &mut t.args[..]
            && !self.tipos.contains(&n.nombre)
            && let Some(v) = self.constantes.and_then(|c| c.get(&n.nombre)).and_then(|c| c.entero())
        {
            n.nombre = v.to_string();
        }
    }

    fn constante(&mut self, c: &mut Constante) {
        self.tipos.clear();
        self.tipo(&mut c.tipo);
        self.expr(&mut c.valor);
    }

    /// Si `n`, un nombre completo, es el de una constante.
    fn es_constante(&self, n: &str) -> bool {
        self.constantes.is_some_and(|c| c.contains_key(n))
    }

    /// Lo que vale la constante `n`, si lo es, escrito en `pos`.
    fn valor_de(&self, n: &str, pos: Pos) -> Option<ExprK> {
        let c = self.constantes?.get(n)?;
        Some(ExprK::Cte { nombre: n.to_string(), tipo: c.tipo.clone(), valor: c.escrita(pos) })
    }

    fn item(&mut self, it: &mut Item) {
        self.tipos = it.tipos().iter().map(|t| t.0.clone()).collect();
        match it {
            Item::Fn(f) => {
                self.locales.push(f.tamanos.iter().cloned().collect());
                for p in &mut f.params {
                    self.tipo(&mut p.tipo);
                    let (n, pos) = (p.nombre.clone(), p.pos);
                    self.declarar(&n, pos);
                }
                self.tipo(&mut f.ret);
                for c in f.requires.iter_mut().chain(f.ensures.iter_mut()) {
                    self.expr(&mut c.expr);
                }
                self.bloque(&mut f.cuerpo);
                self.locales.pop();
            }
            Item::Externa(x) => {
                for p in &mut x.f.params {
                    self.tipo(&mut p.tipo);
                }
                self.tipo(&mut x.f.ret);
            }
            Item::Recurso(_) | Item::Const(_) => {}
            Item::Registro(r) => {
                for c in &mut r.campos {
                    self.tipo(&mut c.tipo);
                }
            }
            Item::Refinado(r) => {
                self.tipo(&mut r.base);
                self.locales.push(HashSet::new());
                self.expr(&mut r.pred);
                self.locales.pop();
            }
            Item::Enum(e) => {
                for v in &mut e.variantes {
                    for c in &mut v.campos {
                        self.tipo(&mut c.tipo);
                    }
                }
            }
        }
    }

    fn bloque(&mut self, b: &mut Bloque) {
        self.locales.push(HashSet::new());
        for s in &mut b.stmts {
            match s {
                Stmt::Let { nombre, ann, valor, pos, .. } => {
                    if let Some(t) = ann.get_mut() {
                        self.tipo(t);
                    }
                    self.expr(valor);
                    let (n, p) = (nombre.clone(), *pos);
                    self.declarar(&n, p);
                }
                Stmt::Alias { nombre, lugar, pos } => {
                    self.expr(lugar);
                    let (n, p) = (nombre.clone(), *pos);
                    self.declarar(&n, p);
                }
                Stmt::Abre { tipo, campos, valor, pos } => {
                    self.nombre_tipo(tipo, *pos);
                    self.expr(valor);
                    for c in campos {
                        if let Some(n) = &c.var {
                            self.declarar(n, c.pos);
                        }
                    }
                }
                Stmt::Assign { destino, valor, .. } => {
                    self.expr(destino);
                    let mut de = &*destino;
                    while let ExprK::Index { base, .. } | ExprK::Field { base, .. } = &de.k {
                        de = base;
                    }
                    if let ExprK::Cte { nombre, .. } = &de.k {
                        self.errores.push(Diag::nuevo("E0401", "asignacion_inmutable", format!("'{nombre}' es una constante: no cambia nunca"), de.pos));
                    }
                    self.expr(valor);
                }
                Stmt::Return { valor, .. } => {
                    if let Some(v) = valor {
                        self.expr(v);
                    }
                }
                Stmt::Sale { .. } => {}
                Stmt::Expr { expr, .. } => self.expr(expr),
            }
        }
        if let Some(c) = &mut b.cola {
            self.expr(c);
        }
        self.locales.pop();
    }

    fn patron(&mut self, p: &mut Patron) {
        match &mut p.k {
            PatronK::Bind(n) => {
                let n = n.clone();
                self.declarar(&n, p.pos);
            }
            PatronK::Variant { enumeracion, nombre, subs } => {
                if subs.is_empty()
                    && let Some(c) = self.constante_en_patron(enumeracion.as_deref(), nombre, p.pos)
                {
                    match c.literal() {
                        Ok(l) => p.k = PatronK::Lit(l),
                        Err(que) => self.errores.push(Diag::nuevo("E0713", "valor_de_constante", format!("'{nombre}' {que}: no vale como caso de un match"), p.pos)),
                    }
                    return;
                }
                if let Some(e) = enumeracion {
                    self.nombre_tipo(e, p.pos);
                }
                for s in subs {
                    self.patron(s);
                }
            }
            PatronK::Varios(v) => v.iter_mut().for_each(|s| self.patron(s)),
            PatronK::Rango(de, a, _) => {
                self.patron(de);
                self.patron(a);
            }
            PatronK::Wild | PatronK::Lit(_) => {}
        }
    }

    /// La constante que nombra un patrón, `RELOJ` o `chip.RELOJ`, si lo es.
    fn constante_en_patron(&mut self, de: Option<&str>, n: &str, pos: Pos) -> Option<&constantes::Hecha> {
        let completo = match de {
            None if self.local(n) => return None,
            None => self.nombres.get(n)?.clone(),
            Some(a) => {
                let modulo = self.alias.get(a)?;
                if !self.es_constante(&self.tablas[modulo].get(n)?.0) {
                    return None;
                }
                self.de_modulo(a, n, pos)?
            }
        };
        self.constantes?.get(&completo)
    }

    /// `alias` si `e` es el nombre de un módulo usado y no una variable.
    fn alias_de(&self, e: &Expr) -> Option<String> {
        match &e.k {
            ExprK::Var(a) if !self.local(a) && self.alias.contains_key(a) => Some(a.clone()),
            _ => None,
        }
    }

    /// Un `RELOJ()`, si `n` es el nombre completo de una constante.
    fn no_se_llama(&mut self, n: &str, pos: Pos) {
        if self.es_constante(n) {
            self.errores.push(Diag::nuevo("E0101", "nombre_no_definido", format!("'{n}' es una constante, no una función"), pos)
                .con(vec![Arreglo::nuevo("quitar_parentesis", format!("escribe {n}, sin paréntesis"))]));
        }
    }

    fn expr(&mut self, e: &mut Expr) {
        let pos = e.pos;
        // `texto.f(x)` → `ejemplos.util.texto.f(x)`.
        if let ExprK::Method { recv, nombre, args } = &mut e.k
            && ![EN_TEXTO, COMO, TROZO, LLENA].contains(&nombre.as_str())
            && let Some(a) = self.alias_de(recv)
        {
            let completo = self.de_modulo(&a, nombre, pos);
            let mut args = std::mem::take(args);
            for x in &mut args {
                self.expr(&mut x.expr);
            }
            if let Some(c) = completo {
                self.no_se_llama(&c, pos);
                e.k = ExprK::Call { callee: Box::new(Expr { k: ExprK::Var(c), pos: recv.pos }), args };
            }
            return;
        }
        // `texto.Color` (y luego `.Rojo`) → el nombre completo del tipo.
        if let ExprK::Field { base, nombre } = &e.k
            && let Some(a) = self.alias_de(base)
        {
            let n = nombre.clone();
            if let Some(c) = self.de_modulo(&a, &n, pos) {
                e.k = self.valor_de(&c, pos).unwrap_or(ExprK::Var(c));
            }
            return;
        }
        match &mut e.k {
            ExprK::Int(_) | ExprK::Float(_) | ExprK::Str(_) | ExprK::Bool(_) | ExprK::Unit | ExprK::Extremo => {}
            ExprK::Var(n) => {
                // Un tamaño apartado se usa como variable con su otro nombre.
                if let Some(otro) = self.apartados.get(n.as_str())
                    && !self.local(n)
                {
                    *n = otro.clone();
                } else if !self.local(n) {
                    if let Some(c) = self.nombres.get(n.as_str()) {
                        *n = c.clone();
                        if let Some(k) = self.valor_de(n, pos) {
                            e.k = k;
                        }
                    } else {
                        let n = n.clone();
                        self.ajeno(&n, pos);
                    }
                }
            }
            ExprK::Cte { .. } => {}
            ExprK::Old { expr, .. } | ExprK::Ref(expr) | ExprK::Try(expr) | ExprK::Unary { expr, .. } => self.expr(expr),
            ExprK::List(v) => {
                for x in v {
                    self.expr(x);
                }
            }
            ExprK::Block(b) | ExprK::Unsafe { cuerpo: b, .. } => self.bloque(b),
            ExprK::Bin { izq, der, .. } => {
                self.expr(izq);
                self.expr(der);
            }
            ExprK::Field { base, .. } => self.expr(base),
            ExprK::Index { base, idx } => {
                self.expr(base);
                self.expr(idx);
            }
            ExprK::RecordLit { nombre, campos } => {
                self.nombre_tipo(nombre, pos);
                for (_, x, p) in campos {
                    // `Punto { x }`: `x` es una variable, no algo de un módulo.
                    if x.pos != *p || matches!(&x.k, ExprK::Var(n) if self.local(n)) {
                        self.expr(x);
                    }
                }
            }
            ExprK::Call { callee, args } => {
                let donde = callee.pos;
                match &mut callee.k {
                    // Una variable puede llamarse como una función: lo que se llama es la función.
                    ExprK::Var(n) if self.local(n) || !self.apartados.contains_key(n) => match self.nombres.get(n.as_str()).cloned() {
                        Some(c) if self.es_constante(&c) => self.no_se_llama(&c, pos),
                        Some(c) => *n = c,
                        None => self.ajeno(&n.clone(), donde),
                    },
                    _ => self.expr(callee),
                }
                for x in args {
                    self.expr(&mut x.expr);
                }
            }
            ExprK::Method { recv, args, .. } => {
                self.expr(recv);
                for x in args {
                    self.expr(&mut x.expr);
                }
            }
            ExprK::If { cond, then, els } => {
                self.expr(cond);
                self.bloque(then);
                if let Some(b) = els {
                    self.bloque(b);
                }
            }
            ExprK::Match { subj, brazos } => {
                self.expr(subj);
                for b in brazos {
                    self.locales.push(HashSet::new());
                    self.patron(&mut b.patron);
                    b.si.iter_mut().for_each(|c| self.expr(c));
                    self.expr(&mut b.cuerpo);
                    self.locales.pop();
                }
            }
            ExprK::While { cond, cuerpo } => {
                self.expr(cond);
                self.bloque(cuerpo);
            }
            ExprK::For { cual, var, inicio, fin, cuerpo, .. } => {
                self.expr(inicio);
                if let Some(f) = fin {
                    self.expr(f);
                }
                self.locales.push(HashSet::new());
                if let Some(v) = cual.clone() {
                    self.declarar(&v, pos);
                }
                let v = var.clone();
                self.declarar(&v, pos);
                self.bloque(cuerpo);
                self.locales.pop();
            }
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn leer_de(ficheros: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Result<String, String> {
        move |r: &str| ficheros.iter().find(|(n, _)| *n == r).map(|(_, s)| s.to_string()).ok_or_else(|| "no existe".into())
    }

    #[test]
    fn raiz() {
        assert_eq!(raiz_de("ejemplos/informe.pacto", "ejemplos.informe"), "");
        assert_eq!(raiz_de("/x/p/ejemplos/informe.pacto", "ejemplos.informe"), "/x/p");
        assert_eq!(raiz_de("informe.pacto", "informe"), "");
        assert_eq!(raiz_de("/x/otra/informe.pacto", "ejemplos.informe"), "/x/otra");
    }

    #[test]
    fn junta_y_resuelve() {
        static F: &[(&str, &str)] = &[
            ("p/util/texto.pacto", "module util.texto\npub fn doble(n: U64) -> U64 { n * 2 }\nfn privada() -> U64 { 1 }\npub enum Color { Rojo, Verde }\n"),
        ];
        let c = cargar("p/main.pacto", "module main\nuse util.texto\nfn main() { let x = texto.doble(2); let c = texto.Color.Rojo; }\n".into(), &leer_de(F));
        assert!(c.errores.is_empty(), "{:?}", c.errores);
        let p = c.prog.unwrap();
        let nombres: Vec<&str> = p.items.iter().map(|i| i.nombre()).collect();
        assert_eq!(nombres, ["main", "util.texto.doble", "util.texto.privada", "util.texto.Color"]);
        assert_eq!(c.ficheros[1].ruta, "p/util/texto.pacto");
    }

    #[test]
    fn errores() {
        static F: &[(&str, &str)] = &[
            ("a.pacto", "module a\nuse b\npub fn f() -> U64 { 1 }\n"),
            ("b.pacto", "module b\nuse a\nfn g() -> U64 { 1 }\n"),
            ("mal.pacto", "module otro\n"),
        ];
        let codigos = |fuente: &str| -> Vec<&'static str> {
            cargar("main.pacto", fuente.to_string(), &leer_de(F)).errores.iter().map(|d| d.codigo).collect()
        };
        assert_eq!(codigos("module main\nuse nada\nfn main() {}\n"), ["E1101"]);
        assert_eq!(codigos("module main\nuse mal\nfn main() {}\n"), ["E1102"]);
        assert_eq!(codigos("module main\nuse a\nfn main() {}\n"), ["E1104"]);
        assert_eq!(codigos("module main\nuse main\nfn main() {}\n"), ["E1104"]);
    }
}
