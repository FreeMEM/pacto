//! Qué se escribe cuando lo que llega no es del tipo que se pide: cómo se saca de un `Option`, cómo se mete en él, cómo pasa un
//! número a texto. El consejo llama `x` a lo que llega, y es Pacto que compila. En Pacto, `propio/consejos.pacto`.

use crate::nombres::{arreglo, corto};
use crate::tipos::*;
use crate::Comprobador;
use pacto_sintaxis::ast::*;
use pacto_sintaxis::costumbres::lo_de_dentro;
use pacto_sintaxis::{Arreglo, Pos};

/// Lo que lleva dentro un tipo, lo primero o lo segundo.
fn dentro(t: &Ty, k: usize) -> T {
    t.args.get(k).cloned().flatten()
}

fn es_decimal(n: &str) -> bool {
    es_flotante(n) || n == "FloatLit"
}

fn es_de_enteros(n: &str) -> bool {
    es_entero(n) || n == "IntLit"
}

/// Como lo escribiría quien lo declara: un número suelto es un `I64` o un `F64`.
fn declarado(t: &T) -> String {
    match t {
        Some(x) if x.name == "IntLit" => "I64".into(),
        Some(x) if x.name == "FloatLit" => "F64".into(),
        _ => rep(t),
    }
}

impl<'a> Comprobador<'a> {
    fn base_llamada(&self, t: &T, nombre: &str) -> bool {
        self.base_of(t).is_some_and(|b| b.name == nombre)
    }

    /// Si uno de los dos vale por el otro: `3` y un `I64`.
    fn casan(&self, a: &T, b: &T) -> bool {
        a.is_some() && b.is_some() && (self.compatible(a, b) || self.compatible(b, a))
    }

    /// Lo que pasa `v`, de tipo `llega`, al que se pide, sin que pueda faltar nada.
    fn cambiado(&self, quiere: &T, llega: &T, v: &str) -> Option<String> {
        let (q, l) = (self.base_of(quiere)?, self.base_of(llega)?);
        let (n, m) = (q.name.as_str(), l.name.as_str());
        if es_de_enteros(n) {
            return match m {
                "Bool" => Some(format!("if {v} {{ 1 }} else {{ 0 }}")),
                _ => es_flotante(m).then(|| format!("{v}.to_i64()")),
            };
        }
        if es_decimal(n) {
            return (es_entero(m) || es_flotante(m)).then(|| format!("{v}.to_{}()", if n == "F32" { "f32" } else { "f64" }));
        }
        let se_escribe = es_numero(m) || ["Bool", "List", "Array"].contains(&m) || self.records.contains_key(m) || self.enums.contains_key(m);
        (n == "Text" && se_escribe && !self.tiene_param(llega)).then(|| format!("f\"{{{v}}}\""))
    }

    /// Qué se hace con `x`, de tipo `llega`, donde se pide otro.
    fn como(&self, quiere: &T, llega: &T) -> Option<String> {
        let (q, l) = (self.base_of(quiere)?, self.base_of(llega)?);
        let (n, m) = (q.name.as_str(), l.name.as_str());
        let (pide, lleva) = (dentro(&q, 0), dentro(&l, 0));
        // Sacarlo de donde va metido.
        let sale = self.ctx.as_ref().map(|c| c.ret.clone()).filter(|r| r.name == m);
        if m == "Option" {
            if n == "Result" && self.casan(&pide, &lleva) {
                return Some("es if let Some(v) = x { Ok(v) } else { Err(…) }".into());
            }
            if self.casan(quiere, &lleva) {
                return Some(format!("es {}x.unwrap_or(…), o let Some(v) = x else {{ … }};", if sale.is_some() { "x?, " } else { "" }));
            }
        }
        if m == "Result" {
            if n == "Option" && self.casan(&pide, &lleva) {
                return Some("es if let Ok(v) = x { Some(v) } else { None }".into());
            }
            if self.casan(quiere, &lleva) {
                let igual = sale.is_some_and(|r| self.casan(&dentro(&r, 1), &dentro(&l, 1)));
                return Some(format!("es {}let Ok(v) = x else {{ … }};", if igual { "x?, o " } else { "" }));
            }
        }
        // Meterlo.
        if n == "Option" && self.casan(&pide, llega) {
            return Some("es Some(x)".into());
        }
        if n == "Result" {
            return match (self.casan(&pide, llega), self.casan(&dentro(&q, 1), llega)) {
                (true, _) if m == "()" => Some("es Ok(())".into()),
                (true, true) => Some("es Ok(x), o Err(x) si es el fallo".into()),
                (true, false) => Some("es Ok(x)".into()),
                (false, true) => Some("es Err(x)".into()),
                _ => None,
            };
        }
        if n == "Bool" {
            return Some(match m {
                "Option" => "es x.is_some(), o if let Some(v) = x { … }",
                "Result" => "es x.is_ok(), o if let Ok(v) = x { … }",
                "IntLit" => "es true o false",
                "Text" | "List" | "Array" => "es not x.is_empty()",
                _ if es_entero(m) => "es x != 0",
                _ if es_decimal(m) => "es x != 0.0",
                _ => return None,
            }.into());
        }
        // Ni sacándolo vale sin más.
        for (caso, de) in [("Some", "Option"), ("Ok", "Result")] {
            if m == de {
                return self.cambiado(quiere, &lleva, "v").map(|c| format!("primero let {caso}(v) = x else {{ … }}; y luego {c}"));
            }
        }
        if m == "Text" {
            if n == "List" && self.base_llamada(&pide, "U8") {
                return Some("es x.bytes()".into());
            }
            if n == "U8" {
                return Some("es b'a' si es una letra, o x.parse_u8(), que da un Option[U8]".into());
            }
            if es_decimal(n) {
                return Some("es x.parse_float(), que da un Option[F64]".into());
            }
            if es_de_enteros(n) {
                let n = if n == "IntLit" { "I64" } else { n };
                return Some(format!("es x.parse_{}(), que da un Option[{n}]", n.to_lowercase()));
            }
        }
        if es_de_enteros(n) && m == "FloatLit" {
            return Some("un entero va sin punto: 3".into());
        }
        if es_decimal(n) && m == "IntLit" {
            return Some("un número con decimales lleva punto: 3.0".into());
        }
        if es_de_enteros(n) && es_flotante(m) {
            return Some("es x.to_i64(), que le quita los decimales".into());
        }
        if n == "Text" && (m == "IntLit" || m == "FloatLit") {
            return Some("un texto va entre comillas: \"3\"".into());
        }
        if n == "Text" && m == "List" {
            if self.base_llamada(&lleva, "U8") {
                return Some("es x.utf8(), que da un Option[Text]".into());
            }
            if self.base_llamada(&lleva, "Text") {
                return Some("es x.join(\", \")".into());
            }
        }
        if n == "List" && (m == "List" || m == "Array") {
            if es_intlit(&lleva) || es_floatlit(&lleva) {
                return self.como(&pide, &lleva);
            }
            let uno = if self.casan(&pide, &lleva) { Some("v".into()) } else { self.cambiado(&pide, &lleva, "v") };
            return uno.map(|v| format!("es [{v} for v in x]"));
        }
        if n == "List" && self.casan(&pide, llega) {
            return Some("es [x]".into());
        }
        self.cambiado(quiere, llega, "x").map(|v| format!("es {v}"))
    }

    /// De lo que llega donde se pide otro tipo.
    pub(crate) fn otra_forma(&self, quiere: &T, llega: &T) -> Vec<Arreglo> {
        self.como(quiere, llega).map_or(vec![], |c| arreglo("convertir", c))
    }

    /// De lo que va detrás de un `not` y no es un `Bool`.
    pub(crate) fn lo_contrario(&self, llega: &T) -> Vec<Arreglo> {
        let Some(l) = self.base_of(llega) else { return vec![] };
        let como = match l.name.as_str() {
            "Option" => "es x.is_none(), sin not",
            "Result" => "es x.is_err(), sin not",
            "Text" | "List" | "Array" => "es x.is_empty(), sin not",
            n if es_de_enteros(n) => "es x == 0, sin not",
            n if es_decimal(n) => "es x == 0.0, sin not",
            _ => return vec![],
        };
        arreglo("convertir", como.into())
    }

    /// De `a op b`, una comparación de dos cosas que no se comparan.
    pub(crate) fn al_comparar(&self, op: &str, a: &T, b: &T) -> Vec<Arreglo> {
        self.comparado(op, a, b).map_or(vec![], |c| arreglo("comparar", c))
    }

    fn comparado(&self, op: &str, a: &T, b: &T) -> Option<String> {
        let (x, y) = (self.base_of(a)?, self.base_of(b)?);
        let igual = op == "==" || op == "!=";
        for (caso, de) in [("Some", "Option"), ("Ok", "Result")] {
            if x.name == de && self.casan(&dentro(&x, 0), b) {
                return Some(if igual { format!("es a {op} {caso}(b)") } else { format!("es if let {caso}(v) = a and v {op} b {{ … }}") });
            }
            if y.name == de && self.casan(&dentro(&y, 0), a) {
                return Some(if igual { format!("es {caso}(a) {op} b") } else { format!("es if let {caso}(v) = b and a {op} v {{ … }}") });
            }
        }
        // De los dos, el que es así y el otro.
        let uno = |vale: fn(&str) -> bool, otro: fn(&str) -> bool| vale(&x.name) && otro(&y.name) || vale(&y.name) && otro(&x.name);
        if uno(|n| n == "Bool", |n| n == "IntLit") {
            return Some("un Bool ya es la condición: if x, o if not x".into());
        }
        if uno(|n| n == "Bool", es_entero) {
            return Some("el Bool pasa a número con if x { 1 } else { 0 }".into());
        }
        if uno(|n| n == "Text", |n| n == "U8") {
            return Some("el byte de una letra es b'a'".into());
        }
        if uno(|n| n == "Text", |n| n == "IntLit") {
            return Some("un texto va entre comillas: \"3\"".into());
        }
        if uno(|n| n == "Text", es_numero) {
            return Some("el número pasa a texto con f\"{x}\"".into());
        }
        for (l, lista, suelto) in [(&x, a, b), (&y, b, a)] {
            if !["List", "Array"].contains(&l.name.as_str()) {
                continue;
            }
            let esta = self.casan(&dentro(l, 0), suelto);
            let numero = self.base_of(suelto).is_some_and(|s| es_de_enteros(&s.name));
            return match (esta, numero) {
                (true, true) => Some("cuántos lleva es l.len(), y si lleva uno, x in l".into()),
                (true, false) => Some("si lo lleva es x in l".into()),
                (false, true) => Some("cuántos lleva es l.len()".into()),
                _ => self.como(lista, suelto),
            };
        }
        self.los_numeros(&x, &y)
    }

    /// De dos números, uno con decimales y otro sin ellos, o con otros.
    fn los_numeros(&self, x: &Ty, y: &Ty) -> Option<String> {
        if !es_numero(&x.name) || !es_numero(&y.name) {
            return None;
        }
        if x.name == "IntLit" || y.name == "IntLit" {
            return Some("un número con decimales lleva punto: 3.0".into());
        }
        let (cual, a) = if es_decimal(&x.name) && es_decimal(&y.name) { ("F32", "F64") }
            else if x.name == "F32" || y.name == "F32" { ("entero", "F32") }
            else { ("entero", "F64") };
        Some(format!("el {cual} pasa a {a} con x.to_{}()", a.to_lowercase()))
    }

    /// De dos cosas que tienen que ser del mismo tipo: las ramas de un `if` y los elementos de una lista.
    pub(crate) fn los_dos(&self, a: &T, b: &T) -> Vec<Arreglo> {
        let (Some(x), Some(y)) = (self.base_of(a), self.base_of(b)) else { return vec![] };
        let mut como = self.los_numeros(&x, &y);
        if [&x, &y].iter().any(|t| t.name == "Option" || t.name == "Result") {
            como = self.como(a, b);
        }
        // `if c { 3 } else { None }`: el que no lleva nada dice que el otro tampoco es solo un número.
        if x.name != y.name && dentro(&y, 0).is_none() {
            como = match y.name.as_str() {
                "Option" => Some("lo otro es Some(x)".into()),
                "Result" => Some("lo otro es Ok(x)".into()),
                _ => como,
            };
        }
        como.map_or(vec![], |c| arreglo("convertir", c))
    }

    /// De lo que va en una cuenta y no es un número. `otro`: lo del otro lado.
    pub(crate) fn en_una_cuenta(&self, llega: &T, otro: &T) -> Vec<Arreglo> {
        let Some(l) = self.base_of(llega) else { return vec![] };
        let suyo = self.base_of(&dentro(&l, 0)).filter(|b| es_numero(&b.name) && (l.name == "Option" || l.name == "Result"));
        let pide = suyo.or(self.base_of(otro).filter(|b| es_numero(&b.name))).unwrap_or(ty("I64"));
        self.otra_forma(&Some(pide), llega)
    }

    /// De un `for` por algo que no es una lista.
    pub(crate) fn al_recorrer(&self, t: &T) -> Vec<Arreglo> {
        let Some(b) = self.base_of(t) else { return vec![] };
        let como = match b.name.as_str() {
            "Option" => "es if let Some(v) = x { … }",
            "Result" => "es if let Ok(v) = x { … }",
            "Text" => "es for b in x.bytes(), o for l in x.lines()",
            n if es_de_enteros(n) => "es for i in 0..x",
            _ => return vec![],
        };
        arreglo("recorrer", como.into())
    }

    /// De un `a..b` con algo que no es un número entero.
    pub(crate) fn en_un_rango(&self, t: &T) -> Vec<Arreglo> {
        if self.base_of(t).is_some_and(|b| matches!(b.name.as_str(), "List" | "Array" | "Text")) {
            return arreglo("recorrer", "hasta lo que lleva es 0..x.len()".into());
        }
        self.en_una_cuenta(t, &None)
    }

    /// De un `x[i]` con una `x` que no es una lista.
    pub(crate) fn al_indexar(&self, t: &T) -> Vec<Arreglo> {
        match self.base_of(t) {
            Some(b) if b.name == "Text" => arreglo("usar_bytes", "de un texto se miran sus bytes: x.bytes()[i]".into()),
            b => lo_de_dentro(&b.map_or(String::new(), |b| b.name)),
        }
    }

    /// De un patrón de `suyo` para mirar algo de tipo `t`.
    pub(crate) fn al_abrir(&self, suyo: &str, t: &T) -> Vec<Arreglo> {
        let Some(b) = self.base_of(t) else { return vec![] };
        let como = match b.name.as_str() {
            "Option" if suyo == "Result" => "un Option se abre con Some(v) o None",
            "Result" if suyo == "Option" => "un Result se abre con Ok(v) o Err(e)",
            n @ ("Option" | "Result") => {
                let va = self.base_of(&dentro(&b, 0)).is_some_and(|d| d.name == suyo || suyo == "I64" && es_entero(&d.name));
                match (va, n) {
                    (true, "Option") => "va dentro: Some(…)",
                    (true, _) => "va dentro: Ok(…)",
                    _ => return vec![],
                }
            }
            "U8" if suyo == "Text" => "el byte de una letra es b'a'",
            _ if suyo == "Option" || suyo == "Result" => "no hay nada que abrir: ya es lo que vale",
            _ => return vec![],
        };
        arreglo("otro_patron", como.into())
    }

    /// De un `l.push(otra)`, con una lista de lo mismo: se añade entera de otra forma.
    pub(crate) fn una_lista_entera(&self, elemento: &T, llega: &T) -> Option<Vec<Arreglo>> {
        let b = self.base_of(llega).filter(|b| b.name == "List")?;
        let suma = !self.compatible(elemento, llega) && self.casan(elemento, &dentro(&b, 0));
        suma.then(|| arreglo("sumar_listas", "para añadir todos los de otra, es l += x;".into()))
    }

    /// De una llamada con más o menos argumentos: la firma.
    pub(crate) fn su_firma(&self, f: &Funcion) -> Vec<Arreglo> {
        let suyos: Vec<String> = f.params.iter().map(|p| {
            let modo = match p.modo {
                Modo::Ref => "ref ",
                Modo::Mut => "mut ",
                Modo::Own => "",
            };
            format!("{}: {modo}{}", p.nombre, rep(&Some(from_node(&p.tipo))))
        }).collect();
        arreglo("ver_firma", format!("es {}({})", corto(&f.nombre), suyos.join(", ")))
    }

    /// De un caso de una enumeración, con más o menos valores. `patron`: se abre, y no se construye.
    pub(crate) fn su_forma(&self, enumeracion: &str, caso: &str, patron: bool) -> Vec<Arreglo> {
        let de = corto(enumeracion);
        let suyo = self.enums.get(enumeracion).and_then(|vs| vs.iter().find(|v| v.0 == caso));
        let como = match suyo {
            Some((_, campos)) if campos.is_empty() => format!("es {de}.{caso}, sin paréntesis"),
            Some((_, campos)) => {
                let suyos: Vec<String> = campos.iter().map(|(n, t)| if patron { n.clone() } else { format!("{n}: {}", rep(t)) }).collect();
                format!("es {de}.{caso}({})", suyos.join(", "))
            }
            None if caso == "None" => "es None, sin paréntesis".into(),
            None => format!("es {caso}(v)"),
        };
        arreglo("ver_forma", como)
    }

    /// De lo que da una función: `llega` donde tenía que dar `quiere`. `vuelve`: con un `return`.
    pub(crate) fn lo_que_da(&self, quiere: &T, llega: &T, vuelve: bool) -> Vec<Arreglo> {
        let nombre = self.ctx.as_ref().map_or("", |c| corto(&c.nombre));
        if self.base_llamada(quiere, "()") {
            let dilo = format!("fn {nombre}(…) -> {}", declarado(llega));
            return arreglo("decir_que_da", if vuelve { format!("para que dé algo, dilo: {dilo}") } else { format!("si no se usa, ponle ';' detrás; si es lo que da, dilo: {dilo}") });
        }
        if self.base_llamada(llega, "()") && !vuelve {
            return self.sin_final(quiere, false);
        }
        self.otra_forma(quiere, llega)
    }

    /// De una función que no acaba en un valor. `sobra`: si lo último sí lo es, pero lleva un `;` detrás.
    pub(crate) fn sin_final(&self, quiere: &T, sobra: bool) -> Vec<Arreglo> {
        if sobra {
            return arreglo("quitar_punto_y_coma", "quita el ';' del final: lo último, sin él, es lo que da".into());
        }
        let nada = self.solo_falla(quiere);
        arreglo("poner_final", if nada { "acaba con Ok(())".into() } else { "acaba con lo que da, sin ';' detrás".into() })
    }

    /// De un `return` sin nada, donde la función da algo.
    pub(crate) fn vuelve_sin_nada(&self, quiere: &T) -> Vec<Arreglo> {
        let nada = self.solo_falla(quiere);
        arreglo("poner_lo_que_da", if nada { "es return Ok(());".into() } else { "detrás va lo que da: return x;".into() })
    }

    /// Si es un `Result[(), E]`: no da nada, pero puede fallar.
    fn solo_falla(&self, t: &T) -> bool {
        self.base_of(t).is_some_and(|q| q.name == "Result" && self.base_llamada(&dentro(&q, 0), "()"))
    }

    /// Si una expresión da algo, a primera vista. De un método no se sabe.
    pub(crate) fn da_algo(&self, e: &Expr) -> bool {
        match &e.k {
            ExprK::Call { callee, .. } => match &callee.k {
                ExprK::Var(n) => self.fns.get(n).is_none_or(|f| f.ret.nombre != "()"),
                _ => true,
            },
            ExprK::Bin { .. } | ExprK::Unary { .. } | ExprK::Var(_) | ExprK::Field { .. } | ExprK::Index { .. } | ExprK::Int(_) | ExprK::Float(_) | ExprK::Str(_)
            | ExprK::Bool(_) | ExprK::List(_) | ExprK::RecordLit { .. } => true,
            _ => false,
        }
    }

    /// `not a == b` es `(not a) == b`: si `a` no es un `Bool`, lo que se quería negar era la comparación. Con `in`, igual.
    pub(crate) fn niega_la_cuenta(&mut self, mut izq: &Expr, op: &str) {
        // `not a + 1 == b`.
        while let ExprK::Bin { izq: suyo, .. } = &izq.k {
            izq = suyo;
        }
        if let ExprK::Unary { op: "not", expr } = &izq.k
            && let Some(e) = self.errores.last_mut()
            && e.pos == expr.pos && e.mensaje.starts_with("'not'")
        {
            let es = if op == "in" { "a not in b".into() } else { format!("not (a {op} b)") };
            e.arreglos = arreglo("poner_parentesis", format!("not va antes que {op}: es {es}"));
        }
    }

    /// Lo que se ha dicho de entregar lo que hay en `pos`, cuando ni siquiera es del tipo que se pide.
    pub(crate) fn olvida_la_entrega(&mut self, pos: Pos) {
        self.errores.retain(|e| e.pos != pos || e.codigo != "E0502" && e.codigo != "E0503");
    }
}
