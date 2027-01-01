//! La MIR de un programa, como la escribe `propio/pasos.pacto`.

use pacto_mir::*;
use pacto_sintaxis::Pos;

pub fn programa(m: &Mir) -> String {
    m.funciones.iter().map(funcion).collect()
}

/// Lo mismo, las comprobaciones que quedan tras quitar las que sobran.
pub fn quedan(m: &mut Mir) -> String {
    let mut s = format!("quitadas {}\n", demostrar(m).quitadas);
    for f in &m.funciones {
        for (i, b) in f.bloques.iter().enumerate() {
            for ins in &b.instr {
                if let Instr::Check(c) = ins {
                    let (que, args) = mira(c);
                    s += &format!("queda b{i} {que}{}\n", args.iter().map(|a| format!(" {a}")).collect::<String>());
                }
            }
        }
    }
    s
}

fn sitio(p: &Pos) -> String {
    format!("@{}:{}:{}", p.fichero, p.linea, p.columna)
}

fn lugar(l: &Lugar) -> String {
    let mut s = format!("%{}", l.local);
    for p in &l.proy {
        s += &match p {
            Proy::Campo(i) => format!(".{i}"),
            Proy::Indice(o) => format!("[{}]", op(o)),
            Proy::Carga(v, f) => format!("/{v}/{f}"),
        };
    }
    s
}

fn op(o: &Op) -> String {
    match o {
        Op::Lugar(l) => lugar(l),
        Op::Const(Const::Int(v, t)) => format!("{v}:{}", t.nombre()),
        Op::Const(Const::Float(v, 32)) => format!("decimal:{}:F32", *v as f32),
        Op::Const(Const::Float(v, _)) => format!("decimal:{v}:F64"),
        Op::Const(Const::Bool(b)) => b.to_string(),
        Op::Const(Const::Unit) => "()".into(),
        Op::Const(Const::Nulo(t)) => format!("nulo:{}", t.nombre()),
    }
}

fn args(v: &[ArgM]) -> Vec<String> {
    v.iter().map(|a| match a {
        ArgM::Valor(o) => op(o),
        ArgM::Ref(l) => format!("ref {}", lugar(l)),
        ArgM::Mut(l) => format!("mut {}", lugar(l)),
    }).collect()
}

/// Lo que hace un paso y sus argumentos.
fn valor(v: &Valor) -> (String, Vec<String>) {
    let ops = |v: &[Op]| v.iter().map(op).collect();
    match v {
        Valor::Usa(o) => ("usa".into(), vec![op(o)]),
        Valor::Arit(o, a, b, t) => (format!("cuenta {o} {}", t.nombre()), vec![op(a), op(b)]),
        Valor::AritF(o, a, b, t) => (format!("cuenta {o} F{t}"), vec![op(a), op(b)]),
        Valor::Cmp(o, a, b, t) => (format!("compara {o} {}", t.nombre()), vec![op(a), op(b)]),
        Valor::No(a) => ("no".into(), vec![op(a)]),
        Valor::NegF(a, t) => (format!("niega F{t}"), vec![op(a)]),
        Valor::Recorta(a, de, h) => (format!("recorta {} {}", de.nombre(), h.nombre()), vec![op(a)]),
        Valor::Conv(a, de, h) => (format!("convierte {} {}", de.nombre(), h.nombre()), vec![op(a)]),
        Valor::AFlot(a, t) => (format!("a_decimal F{t}"), vec![op(a)]),
        Valor::AEntero(a) => ("a_entero".into(), vec![op(a)]),
        Valor::Texto(s) => (format!("texto {:?}", s.as_bytes()), vec![]),
        Valor::Concat(a, b) => ("junta".into(), vec![op(a), op(b)]),
        Valor::Fija(k) => (format!("fija {k}"), vec![]),
        Valor::Lista(t, v) => (format!("lista {}", t.nombre()), ops(v)),
        Valor::ListaFija(t, _) => (format!("lista_fija {}", t.nombre()), vec![]),
        Valor::ListaPila(t, _) => (format!("lista_pila {}", t.nombre()), vec![]),
        Valor::Relleno(a) => ("rellena".into(), vec![op(a)]),
        Valor::Registro(n, v) => (format!("registro {n}"), ops(v)),
        Valor::Variante(t, k, v) => (format!("variante {} {k}", t.nombre()), ops(v)),
        Valor::Llama(f, a) => (format!("llama {f}"), args(a)),
        Valor::Externa(f, a, pos) => (format!("llama_fuera {f} {}", sitio(pos)), args(a)),
        Valor::Par(f, a) => (format!("reparte {f}"), args(a)),
        Valor::Intr(n, a, pos) => {
            let (de, n) = n.split_once('.').unwrap();
            let de = match de {
                "llave" => "llave",
                "m" => "metodo",
                _ => "de_decimal",
            };
            (format!("{de} {n} {}", sitio(pos)), ops(a))
        }
        Valor::Copia(l) => ("copia".into(), vec![lugar(l)]),
        Valor::Direccion(l) => ("direccion".into(), vec![lugar(l)]),
        Valor::Vista(l) => ("vista".into(), vec![lugar(l)]),
        Valor::Etiqueta(l) => ("etiqueta".into(), vec![lugar(l)]),
        Valor::Mostrar(o) => ("muestra".into(), vec![op(o)]),
    }
}

fn mira(c: &Check) -> (String, Vec<String>) {
    let en = |en: &Option<String>| en.as_ref().map(|n| format!(" en {n}")).unwrap_or_default();
    let frase = |f: &Option<String>| f.as_ref().map(|s| format!("{:?}", s.as_bytes())).unwrap_or("sin frase".into());
    match c {
        Check::Desborde { op: o, a, b, t, pos } => (format!("mira_cuenta {o} {} {}", t.nombre(), sitio(pos)), vec![op(a), op(b)]),
        Check::DivCero { b, pos } => (format!("mira_cero {}", sitio(pos)), vec![op(b)]),
        Check::Paso { b, pos } => (format!("mira_paso {}", sitio(pos)), vec![op(b)]),
        Check::Desplaza { b, t, pos } => (format!("mira_desplaza {} {}", t.nombre(), sitio(pos)), vec![op(b)]),
        Check::Indice { lista, i, del_final, pos } => {
            (format!("mira_indice {}{}", sitio(pos), if *del_final { " del_final" } else { "" }), vec![lugar(lista), op(i)])
        }
        Check::Trozo { lista, a, b, mete, pos } => {
            (format!("mira_trozo {}{}", sitio(pos), if *mete { " mete" } else { "" }), vec![lugar(lista), op(a), op(b)])
        }
        Check::Rango { v, de, a, pos, en: f } => (format!("mira_rango {} {} {}{}", de.nombre(), a.nombre(), sitio(pos), en(f)), vec![op(v)]),
        Check::Refinado { nombre, v, pos, en: f } => (format!("mira_refinado {nombre} {}{}", sitio(pos), en(f)), vec![op(v)]),
        Check::Requires { cond, frase: s, pos, .. } => (format!("mira_requiere {} {}", sitio(pos), frase(s)), vec![op(cond)]),
        Check::Ensures { cond, frase: s, resultado, pos, .. } => (format!("mira_asegura {} {}", sitio(pos), frase(s)), vec![op(cond), op(resultado)]),
        Check::Recursion { f, pos } => (format!("mira_hondo {f} {}", sitio(pos)), vec![]),
        Check::AEntero { v, pos } => (format!("mira_a_entero {}", sitio(pos)), vec![op(v)]),
    }
}

fn funcion(f: &FuncionMir) -> String {
    let mut s = format!("fn {} {} {} -> {} {}\n", f.nombre, sitio(&f.pos), f.n_params, f.ret.nombre(), f.cuenta_llamadas);
    for (i, l) in f.locales.iter().enumerate() {
        // Los nombres de las que no están escritas llevan su número.
        let n = if l.nombre == format!("_t{i}") {
            "(temporal)".into()
        } else if l.nombre == format!("_p{i}") {
            "(direccion)".into()
        } else if l.nombre == "_ret" {
            "(devuelta)".into()
        } else if let Some(k) = l.nombre.strip_prefix("_old") {
            format!("(vieja {k})")
        } else {
            l.nombre.clone()
        };
        s += &format!("  %{i} {n} {} {}\n", l.ty.nombre(), if l.clase == ClaseMir::Puntero { "direccion" } else { "valor" });
    }
    for (i, b) in f.bloques.iter().enumerate() {
        s += &format!("  b{i}:\n");
        for ins in &b.instr {
            let (que, args) = match ins {
                Instr::Asigna(l, v) => {
                    let (que, args) = valor(v);
                    (format!("{} = {que}", lugar(l)), args)
                }
                Instr::Bandera(l, b) => (format!("%{l} = marca {}", *b as u8), vec![]),
                Instr::LiberaSi(l) => (format!("%{l} = suelta_si"), vec![]),
                Instr::VaciaSi(l) => (format!("%{l} = vacia_si"), vec![]),
                Instr::Libera(l) => (format!("{} = suelta", lugar(l)), vec![]),
                Instr::Check(c) => mira(c),
            };
            s += &format!("    {que}{}\n", args.iter().map(|a| format!(" {a}")).collect::<String>());
        }
        s += &match &b.fin {
            Fin::Salta(a) => format!("    salta b{a}\n"),
            Fin::Si(c, a, b) => format!("    si {} b{a} b{b}\n", op(c)),
            Fin::Segun(o, casos, no) => {
                let [(v, a)] = casos[..] else { panic!("un solo caso") };
                format!("    segun {} {v}: b{a} b{no}\n", op(o))
            }
            Fin::Devuelve(o) => format!("    devuelve {}\n", op(o)),
            Fin::Inalcanzable => "    nunca\n".into(),
        };
    }
    s
}
