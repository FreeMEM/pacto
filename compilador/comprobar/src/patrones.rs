//! Patrones de `match` y exhaustividad (E0601), como en el prototipo.

use crate::generico::sustituir;
use crate::tipos::*;
use crate::{Comprobador, Viene};
use pacto_sintaxis::ast::*;
use pacto_sintaxis::{Arreglo, Pos};

/// Lo que sobra en un `match`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Sobra {
    /// El de `_` o un nombre, cuando los de antes ya los cubren todos.
    Resto,
    Caso,
    /// Uno de los de `a | b`.
    Trozo,
}

impl Sobra {
    /// Lo que se avisa y cómo se arregla.
    pub fn dice(self) -> (&'static str, &'static str) {
        match self {
            Sobra::Resto => ("este caso no hace falta: los de antes ya lo cubren todo", "quítalo"),
            Sobra::Caso => ("a este caso no se llega nunca: lo suyo ya lo cubren los de antes", "quítalo, o ponlo delante de ellos"),
            Sobra::Trozo => ("esto no encaja nunca: ya lo cubre lo de antes", "quítalo del caso"),
        }
    }
}

fn irrefutable(p: &Patron) -> bool {
    match &p.k {
        PatronK::Wild | PatronK::Bind(_) => true,
        PatronK::Varios(v) => v.iter().any(irrefutable),
        _ => false,
    }
}

/// Los patrones sueltos: los de `a | b`, uno a uno.
fn sueltos<'p>(p: &'p Patron, da: &mut Vec<&'p Patron>) {
    match &p.k {
        PatronK::Varios(v) => v.iter().for_each(|s| sueltos(s, da)),
        _ => da.push(p),
    }
}

fn vacio(p: &Patron, de: i128, a: i128) -> String {
    match &p.k {
        PatronK::Rango(_, _, false) => format!("de {de} a antes de {} no hay ningún número", a + 1),
        _ => format!("de {de} a {a} no hay ningún número"),
    }
}

/// Lo que no cubren unos números y rangos, entre `lo` y `hi`.
fn huecos(pats: &[&Patron], lo: i128, hi: i128) -> Vec<(i128, i128)> {
    let mut son: Vec<(i128, i128)> = pats.iter().filter_map(|p| p.tramo()).filter(|(de, a)| de <= a).collect();
    son.sort();
    let (mut desde, mut da) = (lo, vec![]);
    for (de, a) in son {
        if desde > hi {
            break;
        }
        if de > desde {
            da.push((desde, hi.min(de - 1)));
        }
        desde = desde.max(a + 1);
    }
    if desde <= hi {
        da.push((desde, hi));
    }
    da
}

impl<'a> Comprobador<'a> {
    fn variant_fields(&self, enumeracion: Option<&str>, name: &str, t: &T) -> Option<Vec<T>> {
        if enumeracion == Some("Option") || (enumeracion.is_none() && (name == "Some" || name == "None")) {
            let inner = match t {
                Some(x) if x.name == "Option" && !x.args.is_empty() => x.args[0].clone(),
                _ => None,
            };
            return Some(if name == "Some" { vec![inner] } else { vec![] });
        }
        if enumeracion == Some("Result") || (enumeracion.is_none() && (name == "Ok" || name == "Err")) {
            if let Some(x) = t
                && x.name == "Result" && x.args.len() == 2 {
                    return Some(vec![if name == "Ok" { x.args[0].clone() } else { x.args[1].clone() }]);
                }
            return Some(vec![None]);
        }
        let vs = self.enums.get(enumeracion?)?;
        let params = self.params_de(enumeracion?);
        let sol = self.solucion_de(t);
        vs.iter().find(|(v, _)| v == name).map(|(_, f)| f.iter().map(|(_, ft)| sustituir(ft, params, &sol)).collect())
    }

    pub(crate) fn pattern(&mut self, p: &Patron, t: &T) {
        self.patron(p, t, false);
    }

    /// `entre`: si es uno de los de `a | b`, o va dentro.
    fn patron(&mut self, p: &Patron, t: &T, entre: bool) {
        match &p.k {
            PatronK::Varios(v) => v.iter().for_each(|s| self.patron(s, t, true)),
            PatronK::Bind(n) => {
                if entre {
                    self.err_con("E0602", "nombre_entre_casos", format!("'{n}' no puede ir aquí: con '|' no se da nombre a lo que lleva cada caso"), p.pos,
                                 vec![Arreglo::nuevo("usar_comodin", format!("pon '_' en lugar de '{n}'")),
                                      Arreglo::nuevo("separar_casos", "escribe un caso para cada patrón")]);
                }
                let mut v = self.nueva_var(n, false, Modo::Own, t.clone());
                v.viene = Viene::Patron;
                self.declare(v);
            }
            PatronK::Variant { enumeracion, nombre, subs } => {
                if let Some(en) = enumeracion
                    && !self.enums.contains_key(en) {
                        self.err_con("E0101", "nombre_no_definido", format!("no existe la enumeración '{en}'"), p.pos, self.otra_enumeracion(en, p.pos));
                        return;
                    }
                if enumeracion.is_none() && !["Some", "None", "Ok", "Err"].contains(&nombre.as_str()) {
                    let mira = self.base_of(t).map_or(String::new(), |b| b.name);
                    self.err_con("E0101", "nombre_no_definido",
                                 format!("'{nombre}' no es una variante conocida; escribe Enumeracion.{nombre}"), p.pos, self.otro_patron(nombre, &mira, p.pos));
                    return;
                }
                let b = self.base_of(t);
                let Some(fields) = self.variant_fields(enumeracion.as_deref(), nombre, &b) else {
                    let en = enumeracion.clone().unwrap_or("None".into());
                    self.err_con("E0101", "nombre_no_definido", format!("'{en}' no tiene la variante '{nombre}'"), p.pos, self.otra_variante(&en, nombre));
                    return;
                };
                if fields.len() != subs.len() {
                    self.err_con("E0701", "aridad", format!("la variante '{nombre}' tiene {} valor(es) y el patrón {}", fields.len(), subs.len()), p.pos,
                                 self.su_forma(enumeracion.as_deref().unwrap_or(""), nombre, true));
                }
                let suyo = match enumeracion.as_deref() {
                    Some(en) => en,
                    None if nombre == "Some" || nombre == "None" => "Option",
                    None => "Result",
                };
                if b.as_ref().is_some_and(|x| x.name != suyo) {
                    self.patron_ajeno(&format!("la variante '{nombre}' es de {suyo}"), suyo, t, p.pos);
                }
                for (sp, ft) in subs.iter().zip(&fields) {
                    self.patron(sp, ft, entre);
                }
            }
            PatronK::Lit(l) => {
                let vale = |n: &str| match l {
                    Lit::Int(_) => es_entero(n) || n == "IntLit",
                    Lit::Str(_) => n == "Text",
                    Lit::Bool(_) => n == "Bool",
                };
                if !self.pide_param(t, "comparar con un literal", p.pos) && self.base_of(t).is_some_and(|x| !vale(&x.name)) {
                    let (que, suyo) = match l {
                        Lit::Int(_) => ("el patrón es un número entero", "I64"),
                        Lit::Str(_) => ("el patrón es un texto", "Text"),
                        Lit::Bool(_) => ("el patrón es un Bool", "Bool"),
                    };
                    self.patron_ajeno(que, suyo, t, p.pos);
                } else if let Lit::Int(v) = l
                    && let Some(x) = self.base_of(t)
                    && rango(&x.name).is_some_and(|(lo, hi)| *v < lo || *v > hi)
                {
                    self.err("E0707", "tipos_incompatibles", format!("{}: este caso no encaja nunca", no_cabe_en(*v, &x.name)), p.pos);
                }
            }
            PatronK::Rango(..) => self.patron_rango(p, t),
            PatronK::Wild => {}
        }
    }

    fn patron_rango(&mut self, p: &Patron, t: &T) {
        let Some((de, a)) = p.tramo() else {
            self.err("E0707", "tipos_incompatibles", "un caso con un rango va de un número entero a otro, escritos o en una constante", p.pos);
            return;
        };
        if self.pide_param(t, "comparar con un literal", p.pos) {
            return;
        }
        let Some(b) = self.base_of(t) else { return };
        if !es_entero(&b.name) && b.name != "IntLit" {
            self.patron_ajeno("el patrón es un rango de números enteros", "I64", t, p.pos);
        } else if a < de {
            self.err("E0707", "tipos_incompatibles", format!("{}: este caso no encaja nunca", vacio(p, de, a)), p.pos);
        } else if let Some((lo, hi)) = rango(&b.name)
            && let Some(v) = [de, a].into_iter().find(|v| *v < lo || *v > hi)
        {
            self.err("E0707", "tipos_incompatibles", format!("{}: el rango se sale", no_cabe_en(v, &b.name)), p.pos);
        }
    }

    /// E0707: el patrón es de otro tipo, `suyo`, que lo que se mira.
    fn patron_ajeno(&mut self, que: &str, suyo: &str, t: &T, pos: Pos) {
        self.err_con("E0707", "tipos_incompatibles", format!("{que}, y lo que se mira es {}", rep(t)), pos, self.al_abrir(suyo, t));
    }

    /// Los casos que faltan (vacío si el conjunto de patrones es exhaustivo). `t`: el tipo de lo que se mira.
    fn missing_cases(&self, pats: &[&Patron], prefix: &str, t: &T) -> Vec<String> {
        let t = self.base_of(t);
        let mut uno_a_uno = Vec::new();
        pats.iter().for_each(|p| sueltos(p, &mut uno_a_uno));
        let pats = uno_a_uno;
        if pats.is_empty() || pats.iter().any(|p| irrefutable(p)) {
            return if pats.is_empty() { vec![format!("{prefix}_")] } else { vec![] };
        }
        let vpats: Vec<(&Option<String>, &String, &Vec<Patron>)> = pats.iter().filter_map(|p| match &p.k {
            PatronK::Variant { enumeracion, nombre, subs } => Some((enumeracion, nombre, subs)),
            _ => None,
        }).collect();
        if !vpats.is_empty() {
            let en = vpats.iter().find_map(|(e, _, _)| e.as_ref());
            let has = |n: &str| vpats.iter().any(|(_, v, _)| *v == n);
            let (universe, label): (Vec<(String, usize)>, String) = match en.and_then(|e| self.enums.get(e).map(|vs| (e, vs))) {
                Some((e, vs)) => (vs.iter().map(|(v, f)| (v.clone(), f.len())).collect(), format!("{e}.")),
                None if has("Some") || has("None") => (vec![("Some".into(), 1), ("None".into(), 0)], String::new()),
                None if has("Ok") || has("Err") => (vec![("Ok".into(), 1), ("Err".into(), 1)], String::new()),
                None => return vec![format!("{prefix}_")],
            };
            let mut missing = Vec::new();
            for (vname, nfields) in universe {
                let group: Vec<&Vec<Patron>> = vpats.iter().filter(|(_, n, _)| **n == vname).map(|(_, _, s)| *s).collect();
                if group.is_empty() {
                    missing.push(format!("{prefix}{label}{vname}"));
                    continue;
                }
                if nfields == 0 || group.iter().any(|subs| subs.iter().all(irrefutable)) {
                    continue;
                }
                if nfields == 1 {
                    let firsts: Vec<&Patron> = group.iter().filter_map(|s| s.first()).collect();
                    let suyo = self.variant_fields(en.map(String::as_str), &vname, &t).and_then(|f| f.into_iter().next()).flatten();
                    missing.extend(self.missing_cases(&firsts, &format!("{prefix}{label}{vname}("), &suyo));
                } else {
                    missing.push(format!("{prefix}{label}{vname}(...)"));
                }
            }
            return missing;
        }
        let vals: Vec<&Lit> = pats.iter().filter_map(|p| match &p.k {
            PatronK::Lit(l) => Some(l),
            _ => None,
        }).collect();
        if !vals.is_empty() && vals.iter().all(|v| matches!(v, Lit::Bool(_))) {
            return [true, false].iter().filter(|b| !vals.contains(&&Lit::Bool(**b))).map(|b| format!("{prefix}{b}")).collect();
        }
        if let Some((lo, hi)) = t.and_then(|t| rango(&t.name)) {
            let huecos = huecos(&pats, lo, hi);
            // Quien ha puesto el primero y el último quería ponerlos todos: se le dice cuáles se le han pasado.
            let en_medio = huecos.iter().all(|h| h.0 > lo && h.1 < hi);
            if en_medio && huecos.len() < 4 {
                return huecos.iter().map(|(a, b)| if a == b { format!("{prefix}{a}") } else { format!("{prefix}{a}..={b}") }).collect();
            }
        }
        vec![format!("{prefix}_")]
    }

    /// Si a `p` no le queda nada con lo que encajar después de `antes`. De lo que lleva varias cosas solo se mira si uno de
    /// antes lo cubre entero.
    fn cubierto(&self, antes: &[&Patron], p: &Patron, t: &T) -> bool {
        if antes.iter().any(|a| irrefutable(a)) {
            return true;
        }
        match &p.k {
            PatronK::Wild | PatronK::Bind(_) => self.missing_cases(antes, "", t).is_empty(),
            PatronK::Varios(v) => v.iter().all(|x| self.cubierto(antes, x, t)),
            PatronK::Variant { enumeracion, nombre, subs } => {
                let suyos = antes.iter().filter_map(|a| match &a.k {
                    PatronK::Variant { nombre: n, subs, .. } if n == nombre => Some(subs),
                    _ => None,
                });
                let Some(sub) = subs.first() else { return suyos.count() > 0 };
                if subs.len() > 1 {
                    return suyos.into_iter().any(|s| s.iter().zip(subs).all(|(a, x)| {
                        let mut uno_a_uno = Vec::new();
                        sueltos(a, &mut uno_a_uno);
                        self.cubierto(&uno_a_uno, x, &None)
                    }));
                }
                let mut primeros = Vec::new();
                suyos.filter_map(|s| s.first()).for_each(|s| sueltos(s, &mut primeros));
                let suyo = self.variant_fields(enumeracion.as_deref(), nombre, &self.base_of(t)).and_then(|f| f.into_iter().next()).flatten();
                self.cubierto(&primeros, sub, &suyo)
            }
            _ => match p.tramo() {
                Some((de, a)) => huecos(antes, de, a).is_empty(),
                None => antes.iter().any(|x| matches!((&x.k, &p.k), (PatronK::Lit(x), PatronK::Lit(p)) if x == p)),
            },
        }
    }

    /// W0204: los casos a los que no se llega nunca. Lo que hay que decir se dice al acabar la función, si no tiene errores.
    fn de_sobra(&mut self, brazos: &[Brazo], t: &T) {
        let mut antes = Vec::new();
        for b in brazos.iter().filter(|b| !b.puesto) {
            let mut suyos = Vec::new();
            sueltos(&b.patron, &mut suyos);
            let mut sobran = Vec::new();
            for p in &suyos {
                if self.cubierto(&antes, p, t) {
                    sobran.push((p.pos, Sobra::Trozo));
                }
                // Con una condición, lo suyo puede llegar a los de detrás.
                if b.si.is_none() {
                    antes.push(*p);
                }
            }
            if sobran.len() == suyos.len() {
                sobran = vec![(b.patron.pos, if irrefutable(&b.patron) { Sobra::Resto } else { Sobra::Caso })];
            }
            for x in sobran {
                if !self.ctx().sobran.contains(&x) {
                    self.ctx().sobran.push(x);
                }
            }
        }
    }

    pub(crate) fn exhaustive(&mut self, brazos: &[Brazo], t: &T, pos: Pos) {
        // Un caso con una condición no cubre nada: puede no cumplirse.
        let pats: Vec<&Patron> = brazos.iter().filter(|b| b.si.is_none()).map(|b| &b.patron).collect();
        let con_si = if pats.len() == brazos.len() { "" } else { " (un caso con 'if' no cuenta: puede no cumplirse)" };
        let missing = self.missing_cases(&pats, "", t);
        if missing.is_empty() {
            return self.de_sobra(brazos, t);
        }
        let clean: Vec<String> = missing.iter()
            .map(|m| format!("{m}{}", ")".repeat(m.matches('(').count() - m.matches(')').count())))
            .collect();
        if clean == ["_"] {
            self.err_con("E0601", "match_incompleto", format!("este match no cubre todos los valores: añade un caso '_ =>'{con_si}"), pos,
                         vec![Arreglo::nuevo("anadir_caso", "añade '_ => ...' al final")]);
        } else {
            let a = clean.iter().map(|m| Arreglo::nuevo("anadir_caso", format!("añade un caso para {m}"))).collect();
            self.err_con("E0601", "match_incompleto", format!("faltan casos en el match: {}{con_si}", clean.join(", ")), pos, a);
        }
    }
}
