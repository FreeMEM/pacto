//! Convierte nodos otra vez en texto (para contratos, explicaciones y trazas), como `pacto/formato.py`.

use crate::ast::{Arg, EN_TEXTO, Expr, ExprK, Modo, TROZO, Tipo};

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
        ExprK::Var(n) => n.clone(),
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
        ExprK::Method { recv, nombre, args } if nombre == TROZO => format!("{}[{}..{}]", fmt(recv, 11), fmt(&args[0].expr, 0), fmt(&args[1].expr, 0)),
        ExprK::Method { recv, nombre, args } => format!("{}.{nombre}({})", fmt(recv, 11), fmt_args(args)),
        ExprK::Try(x) => format!("{}?", fmt(x, 11)),
        ExprK::List(items) => format!("[{}]", items.iter().map(|i| fmt(i, 0)).collect::<Vec<_>>().join(", ")),
        ExprK::RecordLit { nombre, campos } => {
            format!("{nombre} {{ {} }}", campos.iter().map(|(n, v, p)| if v.pos == *p { n.clone() } else { format!("{n}: {}", fmt(v, 0)) }).collect::<Vec<_>>().join(", "))
        }
        _ => "…".into(),
    }
}

fn fmt_args(args: &[Arg]) -> String {
    args.iter()
        .map(|a| format!("{}{}", if a.modo == Modo::Own { String::new() } else { format!("{} ", a.modo.as_str()) }, fmt(&a.expr, 0)))
        .collect::<Vec<_>>()
        .join(", ")
}
