//! La MIR en texto, para las pruebas y para mirarla (`pacto build --emit-mir`).

use crate::*;

fn lugar(f: &FuncionMir, prog: &TPrograma, l: &Lugar) -> String {
    let mut s = f.locales[l.local].nombre.clone();
    for (i, p) in l.proy.iter().enumerate() {
        let t = f.tipo(prog, &Lugar { local: l.local, proy: l.proy[..i].to_vec() });
        match (prog.base(&t), p) {
            (TN::Rec(r), Proy::Campo(i)) => s += &format!(".{}", prog.registro(&r)[*i].0),
            (_, Proy::Campo(i)) => s += &format!(".{i}"),
            (_, Proy::Indice(o)) => s += &format!("[{}]", op(f, prog, o)),
            (_, Proy::Carga(v, c)) => s += &format!(".carga({v},{c})"),
        }
    }
    s
}

fn op(f: &FuncionMir, prog: &TPrograma, o: &Op) -> String {
    match o {
        Op::Lugar(l) => lugar(f, prog, l),
        Op::Const(Const::Int(v, t)) => format!("{v}_{}", t.nombre()),
        Op::Const(Const::Float(v, b)) => format!("{v:?}_F{b}"),
        Op::Const(Const::Bool(b)) => b.to_string(),
        Op::Const(Const::Unit) => "()".into(),
        Op::Const(Const::Nulo(t)) => format!("nulo_{}", t.nombre()),
    }
}

fn ops(f: &FuncionMir, prog: &TPrograma, v: &[Op]) -> String {
    v.iter().map(|o| op(f, prog, o)).collect::<Vec<_>>().join(", ")
}

fn valor(f: &FuncionMir, prog: &TPrograma, v: &Valor) -> String {
    match v {
        Valor::Usa(o) => op(f, prog, o),
        Valor::Relleno(o) => format!("relleno {}", op(f, prog, o)),
        Valor::Arit(o, a, b, t) => format!("{} {o} {} ({})", op(f, prog, a), op(f, prog, b), t.nombre()),
        Valor::Cmp(o, a, b, _) => format!("{} {o} {}", op(f, prog, a), op(f, prog, b)),
        Valor::No(a) => format!("not {}", op(f, prog, a)),
        Valor::Recorta(a, de, h) => format!("recorta {} {}->{}", op(f, prog, a), de.nombre(), h.nombre()),
        Valor::Conv(a, de, h) => format!("conv {} {}->{}", op(f, prog, a), de.nombre(), h.nombre()),
        Valor::Texto(s) => format!("{s:?}"),
        Valor::Concat(a, b) => format!("concat {} {}", op(f, prog, a), op(f, prog, b)),
        Valor::Fija(k) => format!("&{}", prog.fijas[*k].nombre),
        Valor::Lista(_, v) => format!("[{}]", ops(f, prog, v)),
        Valor::ListaFija(_, v) => format!("fija {v:?}"),
        Valor::ListaPila(_, v) => format!("en la pila {v:?}"),
        Valor::Registro(n, v) => format!("{n} {{ {} }}", ops(f, prog, v)),
        Valor::Variante(t, i, v) => format!("{}#{i}({})", t.nombre(), ops(f, prog, v)),
        Valor::Llama(n, a) | Valor::Par(n, a) | Valor::Externa(n, a, _) => {
            let a: Vec<String> = a.iter().map(|x| match x {
                ArgM::Valor(o) => op(f, prog, o),
                ArgM::Ref(l) => format!("ref {}", lugar(f, prog, l)),
                ArgM::Mut(l) => format!("mut {}", lugar(f, prog, l)),
            }).collect();
            format!("{} {n}({})", match v { Valor::Par(..) => "par", Valor::Externa(..) => "extern", _ => "llama" }, a.join(", "))
        }
        Valor::Intr(n, a, _) => format!("{n}({})", ops(f, prog, a)),
        Valor::Copia(l) => format!("copia {}", lugar(f, prog, l)),
        Valor::Vista(l) => format!("vista {}", lugar(f, prog, l)),
        Valor::Direccion(l) => format!("&{}", lugar(f, prog, l)),
        Valor::Etiqueta(l) => format!("etiqueta {}", lugar(f, prog, l)),
        Valor::Mostrar(o) => format!("mostrar {}", op(f, prog, o)),
        Valor::AritF(o, a, b, bits) => format!("{} {o} {} (F{bits})", op(f, prog, a), op(f, prog, b)),
        Valor::NegF(a, bits) => format!("- {} (F{bits})", op(f, prog, a)),
        Valor::AFlot(a, bits) => format!("a_f{bits} {}", op(f, prog, a)),
        Valor::AEntero(a) => format!("a_i64 {}", op(f, prog, a)),
    }
}

fn check(f: &FuncionMir, prog: &TPrograma, c: &Check) -> String {
    let p = |p: &Pos| format!("@{}:{}", p.linea, p.columna);
    match c {
        Check::Desborde { op: o, a, b, t, pos } => format!("check desborde {o} {} {} {} {}", t.nombre(), p(pos), op(f, prog, a), op(f, prog, b)),
        Check::AEntero { v, pos } => format!("check aentero {} {}", p(pos), op(f, prog, v)),
        Check::DivCero { b, pos } => format!("check divcero {} {}", p(pos), op(f, prog, b)),
        Check::Paso { b, pos } => format!("check paso {} {}", p(pos), op(f, prog, b)),
        Check::Desplaza { b, t, pos } => format!("check desplaza {} {} {}", t.nombre(), p(pos), op(f, prog, b)),
        Check::Indice { lista, i, del_final, pos } => {
            format!("check indice{} {} {} {}", if *del_final { " del_final" } else { "" }, lugar(f, prog, lista), op(f, prog, i), p(pos))
        }
        Check::Trozo { lista, a, b, mete, pos } => {
            format!("check trozo{} {} {} {} {}", if *mete { " mete" } else { "" }, lugar(f, prog, lista), op(f, prog, a), op(f, prog, b), p(pos))
        }
        Check::Rango { v, de, a, pos, .. } => format!("check rango {}->{} {} {}", de.nombre(), a.nombre(), p(pos), op(f, prog, v)),
        Check::Refinado { nombre, v, pos, .. } => format!("check refinado {nombre} {} {}", p(pos), op(f, prog, v)),
        Check::Requires { f: n, cond, pos, .. } => format!("check requires {n} {} {}", p(pos), op(f, prog, cond)),
        Check::Ensures { f: n, cond, pos, .. } => format!("check ensures {n} {} {}", p(pos), op(f, prog, cond)),
        Check::Recursion { f: n, .. } => format!("check recursion {n}"),
    }
}

pub fn mostrar(m: &Mir) -> String {
    let mut s = String::new();
    let prog = &m.prog;
    for f in &m.funciones {
        let params: Vec<String> = f.locales[..f.n_params].iter().map(|l| format!("{}: {}", l.nombre, l.ty.nombre())).collect();
        s += &format!("fn {}({}) -> {}\n", f.nombre, params.join(", "), f.ret.nombre());
        for (i, b) in f.bloques.iter().enumerate() {
            s += &format!("  b{i}:\n");
            for ins in &b.instr {
                let linea = match ins {
                    Instr::Asigna(l, v) => format!("{} = {}", lugar(f, prog, l), valor(f, prog, v)),
                    Instr::Bandera(l, b) => format!("bandera {} = {}", f.locales[*l].nombre, if *b { "verdad" } else { "falso" }),
                    Instr::LiberaSi(l) => format!("libera_si {}", f.locales[*l].nombre),
                    Instr::VaciaSi(l) => format!("vacia_si {}", f.locales[*l].nombre),
                    Instr::Libera(l) => format!("libera {}", lugar(f, prog, l)),
                    Instr::Check(c) => check(f, prog, c),
                };
                s += &format!("    {linea}\n");
            }
            let fin = match &b.fin {
                Fin::Salta(d) => format!("salta b{d}"),
                Fin::Si(c, a, b) => format!("si {} b{a} b{b}", op(f, prog, c)),
                Fin::Segun(o, casos, otro) => {
                    let c: Vec<String> = casos.iter().map(|(v, d)| format!("{v}: b{d}")).collect();
                    format!("segun {} [{}] b{otro}", op(f, prog, o), c.join(", "))
                }
                Fin::Devuelve(o) => format!("devuelve {}", op(f, prog, o)),
                Fin::Inalcanzable => "inalcanzable".into(),
            };
            s += &format!("    {fin}\n");
        }
    }
    s
}
