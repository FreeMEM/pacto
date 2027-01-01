//! Convierte nodos otra vez en texto (para contratos, explicaciones y trazas), como `pacto/formato.py`.

use crate::ast::{Arg, COMO, Cada, EN_TEXTO, Expr, ExprK, LLENA, Modo, TROZO, Tipo};

fn prec(op: &str) -> u8 {
    match op {
        "or" => 1,
        "and" => 2,
        "==" | "!=" | "<" | "<=" | ">" | ">=" => 3,
        "|" => 4,
        "^" => 5,
        "&" => 6,
        "<<" | ">>" => 7,
        "+" | "-" | "+%" | "-%" => 8,
        _ => 9,
    }
}

pub fn fmt_tipo(t: &Tipo) -> String {
    if t.args.is_empty() {
        t.nombre.clone()
    } else {
        format!("{}[{}]", t.nombre, t.args.iter().map(fmt_tipo).collect::<Vec<_>>().join(", "))
    }
}

pub fn fmt_expr(e: &Expr) -> String {
    fmt(e, 0)
}

fn fmt(e: &Expr, parent: u8) -> String {
    match &e.k {
        ExprK::Int(n) => n.to_string(),
        ExprK::Float(x) => format!("{x:?}"),
        ExprK::Str(s) => format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")),
        ExprK::Bool(b) => if *b { "true" } else { "false" }.into(),
        ExprK::Unit => "()".into(),
        ExprK::Var(n) | ExprK::Cte { nombre: n, .. } => n.clone(),
        ExprK::Old { expr, .. } => format!("old({})", fmt(expr, 0)),
        ExprK::Ref(x) => format!("ref {}", fmt(x, 0)),
        ExprK::Bin { op, izq, der } => {
            let p = prec(op);
            let s = format!("{} {op} {}", fmt(izq, p), fmt(der, p + 1));
            if p < parent { format!("({s})") } else { s }
        }
        ExprK::Unary { op, expr } => format!("{}{}", if *op == "not" { "not " } else { op }, fmt(expr, 10)),
        ExprK::Field { base, nombre } => format!("{}.{nombre}", fmt(base, 11)),
        ExprK::Index { base, idx } => format!("{}[{}]", fmt(base, 11), fmt(idx, 0)),
        ExprK::Call { callee, args } => format!("{}({})", fmt(callee, 11), fmt_args(args)),
        ExprK::Method { recv, nombre, .. } if nombre == EN_TEXTO => fmt(recv, 11),
        ExprK::Method { recv, nombre, args } if nombre == COMO => {
            let trozo = |(k, a): (usize, &Arg)| match &a.expr.k {
                ExprK::Str(s) if k % 2 == 0 => s.clone(),
                _ => format!("{{{}}}", fmt(&a.expr, 0)),
            };
            format!("f\"{{{}{}}}\"", fmt(recv, 0), args.iter().enumerate().map(trozo).collect::<String>())
        }
        ExprK::Method { recv, nombre, args } if nombre == TROZO => format!("{}[{}..{}]", fmt(recv, 11), fmt(&args[0].expr, 0), fmt(&args[1].expr, 0)),
        ExprK::Extremo => String::new(),
        ExprK::Method { recv, nombre, args } if nombre == LLENA => format!("[{}; {}]", fmt(recv, 0), fmt(&args[0].expr, 0)),
        ExprK::Method { recv, nombre, args } => format!("{}.{nombre}({})", fmt(recv, 11), fmt_args(args)),
        ExprK::Try(x) => format!("{}?", fmt(x, 11)),
        ExprK::List(items) => format!("[{}]", items.iter().map(|i| fmt(i, 0)).collect::<Vec<_>>().join(", ")),
        ExprK::RecordLit { nombre, campos } => {
            format!("{nombre} {{ {} }}", campos.iter().map(|(n, v, p)| if v.pos == *p { n.clone() } else { format!("{n}: {}", fmt(v, 0)) }).collect::<Vec<_>>().join(", "))
        }
        ExprK::Block(b) if let Some(c) = b.cada() => format!("[{}]", fmt_cada(&c)),
        ExprK::Block(b) if let Some((cual, c)) = b.resume() => format!("{cual}({})", fmt_cada(&c)),
        // `x in …`, si `x` no es una variable (`analizar::esta`).
        ExprK::Match { subj, brazos } if e.es_in() => {
            let s = format!("{} in {}", fmt(subj, 4), en_que(&brazos[0].cuerpo));
            if 3 < parent { format!("({s})") } else { s }
        }
        _ => "…".into(),
    }
}

/// `v for x in l if c`.
fn fmt_cada(c: &Cada) -> String {
    let mut s = format!("{} for ", fmt(c.valor, 0));
    if let ExprK::For { cual, var, inicio, fin, paso, al_reves, .. } = &c.para.k {
        s += &cual.as_ref().map_or(String::new(), |i| format!("{i}, "));
        s += &format!("{var} in {}", fmt(inicio, 0));
        s += &fin.as_ref().map_or(String::new(), |f| format!("..{}", fmt(f, 0)));
        s += &paso.as_ref().map_or(String::new(), |p| format!(" step {}", fmt(p, 0)));
        s += if *al_reves { " reversed" } else { "" };
    }
    s + &c.si.map_or(String::new(), |x| format!(" if {}", fmt(x, 0)))
}

/// Lo que va detrás de un `in`: `[a, b]`, `a..b` o `a..=b`.
fn en_que(e: &Expr) -> String {
    fn valores(e: &Expr, da: &mut Vec<String>) {
        if let ExprK::Bin { op, izq, der } = &e.k {
            if op == "or" {
                valores(izq, da);
                valores(der, da);
            } else {
                da.push(fmt(der, if op == "==" { 0 } else { 4 }));
            }
        }
    }
    if let ExprK::Bin { op, izq, der } = &e.k
        && op == "and"
    {
        let mut da = vec![];
        valores(izq, &mut da);
        valores(der, &mut da);
        let con = if matches!(&der.k, ExprK::Bin { op, .. } if op == "<=") { "..=" } else { ".." };
        return da.join(con);
    }
    let mut da = vec![];
    valores(e, &mut da);
    format!("[{}]", da.join(", "))
}

fn fmt_args(args: &[Arg]) -> String {
    args.iter()
        .map(|a| format!("{}{}", if a.modo == Modo::Own { String::new() } else { format!("{} ", a.modo.as_str()) }, fmt(&a.expr, 0)))
        .collect::<Vec<_>>()
        .join(", ")
}
