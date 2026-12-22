//! Código de fuera (F7): las funciones y los recursos de los bloques `extern`.
//!
//! - E1301: una función externa solo se llama dentro de `unsafe "motivo" { }`, y `unsafe` solo vale en un módulo con
//!   un bloque `extern`.
//! - E1302: lo que no sabe cruzar a C.
//! - E1303: un `CPtr` no sale de la capa de abajo (ni a una firma `pub`, ni a un campo, ni a otro módulo).
//!
//! Llamar a código de fuera es el efecto `extern`, sin llave: se propaga como los demás, así que tampoco cabe en un
//! contrato (E0202) ni en un `par for` (E1203). Lo pide también lo que puede cerrar un recurso.

use crate::tipos::*;
use crate::{Comprobador, FnCtx};
use pacto_sintaxis::ast::*;
use pacto_sintaxis::{Arreglo, Pos};
use std::collections::HashSet;

impl<'a> Comprobador<'a> {
    pub(crate) fn es_recurso(&self, n: &str) -> bool {
        self.recursos.contains(n)
    }

    /// ¿Lleva dentro algún recurso (y al tirarlo hay que llamar a C)?
    pub(crate) fn tiene_recurso(&self, t: &T) -> bool {
        fn mira(c: &Comprobador, t: &T, vistos: &mut HashSet<String>) -> bool {
            let Some(x) = t else { return false };
            if c.recursos.contains(&x.name) {
                return true;
            }
            if x.args.iter().any(|a| mira(c, a, vistos)) {
                return true;
            }
            if !vistos.insert(x.name.clone()) {
                return false;
            }
            if let Some(r) = c.records.get(&x.name) {
                return r.campos.iter().any(|f| mira(c, &Some(from_node(&f.tipo)), vistos));
            }
            c.enums.get(&x.name).is_some_and(|vs| vs.iter().flat_map(|(_, f)| f).any(|(_, t)| mira(c, t, vistos)))
        }
        !self.recursos.is_empty() && mira(self, t, &mut HashSet::new())
    }

    /// Tirar un valor de este tipo llama a la función que cierra el recurso: pide `extern`.
    pub(crate) fn puede_cerrar(&mut self, t: &T, pos: Pos) {
        if self.tiene_recurso(t) {
            self.need_effect("extern", pos, &format!("cerrar {}", rep(t)));
        }
    }

    /// Un recurso no se copia: habría que cerrarlo dos veces.
    pub(crate) fn recurso_copiado(&mut self, t: &T, que: &str, pos: Pos) {
        if self.tiene_recurso(t) {
            self.err_con("E0506", "copia_escondida", format!("{que} copiaría {}, y un recurso de fuera no se copia", rep(t)), pos,
                         vec![Arreglo::nuevo("prestar", "préstalo con ref o mut, o entrégalo")]);
        }
    }

    pub(crate) fn hay_extern(&self, pos: Pos) -> bool {
        self.con_extern.contains(&pos.fichero)
    }

    /// Algo que solo vale dentro de `unsafe`.
    pub(crate) fn pide_unsafe(&mut self, que: &str, pos: Pos) {
        if !self.ctx().en_unsafe {
            self.err_con("E1301", "falta_unsafe", format!("{que} no la comprueba nadie: solo vale dentro de unsafe \"motivo\" {{ }}"), pos,
                         vec![Arreglo::con_riesgo("envolver", "escribe unsafe \"por qué es correcto\" { ... }", "pide_revision")]);
        }
    }

    pub(crate) fn unsafe_fuera(&mut self, pos: Pos) {
        if !self.hay_extern(pos) {
            self.err_con("E1301", "unsafe_sin_extern", "unsafe solo vale en un módulo con un bloque extern: es la capa que habla con C", pos,
                         vec![Arreglo::nuevo("mover", "llévalo al módulo que declara la biblioteca")]);
        }
    }

    /// Dónde puede escribirse el tipo `CPtr[T]`.
    pub(crate) fn check_cptr(&mut self, tn: &Tipo, donde: Pos, dentro: bool) {
        if !self.hay_extern(donde) {
            self.cptr_escapa("CPtr solo se usa en un módulo con un bloque extern", donde);
        } else if dentro {
            self.cptr_escapa("un CPtr no se guarda en un registro, una lista, un Option ni un Result", donde);
        }
        match tn.args.as_slice() {
            [a] if a.nombre == "()" || es_entero(&a.nombre) || es_flotante(&a.nombre) => {}
            [a] if a.nombre == "CPtr" => self.check_cptr(a, donde, false),
            _ => self.err("E0702", "tipo_desconocido", "CPtr lleva un número, () (void) u otro CPtr: CPtr[U8]", donde),
        }
    }

    pub(crate) fn cptr_escapa(&mut self, msg: &str, pos: Pos) {
        self.err_con("E1303", "puntero_escapa", msg, pos,
                     vec![Arreglo::nuevo("copiar", "copia lo que apunta a un valor de Pacto (Text.de_c) y usa ese valor")]);
    }

    /// La firma de una función `pub` no lleva `CPtr`.
    pub(crate) fn check_firma_publica(&mut self, f: &Funcion) {
        for (t, pos) in f.params.iter().map(|p| (&p.tipo, p.pos)).chain([(&f.ret, f.pos)]) {
            if t.nombre == "CPtr" && f.publica {
                self.cptr_escapa(&format!("'{}' es pub y su firma lleva un CPtr", f.nombre), pos);
            }
        }
    }

    pub(crate) fn check_externa(&mut self, x: &'a Externa) {
        let f = &x.f;
        self.ctx = Some(FnCtx::new(&f.nombre, &f.efectos, from_node(&f.ret)));
        self.check_efectos(f);
        let mut vistos = HashSet::new();
        for p in &f.params {
            if !vistos.insert(&p.nombre) {
                self.err("E0102", "nombre_duplicado", format!("parámetro '{}' repetido", p.nombre), p.pos);
            }
            self.check_type_node(&p.tipo, p.pos, false, false);
            if !self.cruza(&p.tipo, p.modo) {
                self.no_cruza(&p.tipo, p.modo, p.pos);
            }
        }
        self.check_type_node(&f.ret, f.pos, false, false);
        if f.ret.nombre != "()" && !self.cruza(&f.ret, Modo::Own) {
            self.no_cruza(&f.ret, Modo::Own, f.pos);
        }
        self.ctx = None;
    }

    /// ¿Sabe pasar a C (o volver)?
    fn cruza(&self, t: &Tipo, modo: Modo) -> bool {
        let numero = |t: &Tipo| es_entero(&t.nombre) || es_flotante(&t.nombre);
        let recurso = |t: &Tipo| self.recursos.contains(&t.nombre);
        let opt = t.nombre == "Option" && t.args.first().is_some_and(recurso);
        let simple = numero(t) || t.nombre == "Bool" || t.nombre == "CPtr";
        let elementos = ["List", "Array"].contains(&t.nombre.as_str()) && t.args.first().is_some_and(numero);
        match modo {
            Modo::Own => simple || recurso(t) || opt,
            Modo::Ref => recurso(t) || t.nombre == "Text" || elementos,
            Modo::Mut => simple || recurso(t) || opt || elementos,
        }
    }

    fn no_cruza(&mut self, t: &Tipo, modo: Modo, pos: Pos) {
        let m = if modo == Modo::Own { String::new() } else { format!("{} ", modo.as_str()) };
        self.err_con("E1302", "tipo_no_cruza", format!("'{m}{}' no puede pasar a C", pacto_sintaxis::fmt_tipo(t)), pos,
                     vec![Arreglo::nuevo("usar_tipo_de_c", "usa números, Bool, CPtr, un recurso, ref Text, o ref/mut de una lista de números; lo demás, en un trozo en C")]);
    }

    /// `CPtr.nulo()`, `Text.de_c(p)` y `Text.de_c_n(p, n)`. None si no es ninguna.
    pub(crate) fn estatico_c(&mut self, tipo: &str, nombre: &str, args: &[Arg], pos: Pos) -> Option<T> {
        let aridad = match (tipo, nombre) {
            ("CPtr", "nulo") => 0,
            ("Text", "de_c") => 1,
            ("Text", "de_c_n") => 2,
            _ => return None,
        };
        if !self.hay_extern(pos) {
            self.cptr_escapa(&format!("{tipo}.{nombre} solo se usa en un módulo con un bloque extern"), pos);
        }
        if args.len() != aridad {
            self.err("E0701", "aridad", format!("'{nombre}' recibe {aridad} argumento(s)"), pos);
        }
        for (i, a) in args.iter().enumerate() {
            let t = self.expr(&a.expr, false, false);
            let quiero = if i == 0 { ty_args("CPtr", vec![None]) } else { ty("U64") };
            self.expect_type(&Some(quiero), &t, a.pos, &format!("'{nombre}'"));
        }
        if tipo == "CPtr" {
            return Some(Some(ty_args("CPtr", vec![None])));
        }
        self.pide_unsafe(&format!("leer memoria de C con {tipo}.{nombre}"), pos);
        self.need_effect("alloc", pos, &format!("'{nombre}'"));
        Some(Some(ty_args("Option", vec![Some(ty("Text"))])))
    }
}
