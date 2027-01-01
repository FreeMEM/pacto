//! Del árbol tipado (`pacto_comprobar::tipado`) a la MIR.
//!
//! Propiedad: cada variable propia que necesita liberarse lleva una bandera; se pone al darle valor, se quita al
//! moverla y se libera al salir de su ámbito si sigue puesta. Los valores intermedios van a temporales con la misma
//! regla, y los que nadie se queda se liberan al acabar la sentencia. Leer una variable de un tipo que se copia la
//! carga enseguida (el intérprete evalúa de izquierda a derecha y una llamada con `mut` podría cambiarla después).

use crate::*;
use pacto_comprobar::tipado::{CAMBIAN, Clase, TArg, TBloque, TExpr, TFuncion, TPatron, TStmt, TK, Uso};
use pacto_comprobar::tipos::envuelve;
use pacto_sintaxis::ast::{CADA, COMO, LLENA, Lit, Modo, Salto, TROZO};
use std::collections::HashMap;

const I32: IntT = IntT { con_signo: true, bits: 32 };
const I128: IntT = IntT { con_signo: true, bits: 128 };
const U64: IntT = IntT { con_signo: false, bits: 64 };
const I64: IntT = IntT { con_signo: true, bits: 64 };

struct B<'p> {
    prog: &'p TPrograma,
    f: FuncionMir,
    cur: BloqueId,
    /// Variables propias de cada ámbito abierto (se liberan al cerrarlo, o todas en un `return`).
    ambitos: Vec<Vec<LocalId>>,
    /// Temporales de cada sentencia abierta.
    temps: Vec<Vec<LocalId>>,
    es_temp: Vec<bool>,
    ret: LocalId,
    salida: BloqueId,
    olds: HashMap<u32, LocalId>,
    bucles: Vec<Bucle>,
    si_no: Vec<SiNo>,
    /// Lo que sacan los `let` de una condición que ya han encajado, mientras no encajen los demás: aún es de quien era.
    por_sacar: Vec<(TPatron, Lugar, TN)>,
    /// En `a[i] += x`, dónde está escrito `a[i]` y su sitio, que ya se ha calculado, hasta que se lee.
    sitio: Option<(Pos, Lugar)>,
    /// La lista de un `[v for x in y]` que no se hace aparte, y la otra en la que se mete lo que sería suyo.
    en_otra: Vec<(LocalId, Lugar)>,
}

/// Un `for` sobre una lista: la variable que dice por cuál va, si la hay; la del elemento, lo que hace, y si el elemento se copia.
struct De<'a> {
    cual: Option<usize>,
    var: usize,
    cuerpo: &'a TBloque,
    copia: bool,
}

/// A dónde se va si no encaja un `let` que va detrás de otra condición, y lo que había abierto antes de ella.
#[derive(Clone, Copy)]
struct SiNo {
    a: BloqueId,
    ambitos: usize,
    temps: usize,
}

/// Un bucle abierto: a dónde van su `break` y su `continue`, y lo que había abierto antes, que no se libera al salir.
struct Bucle {
    fuera: BloqueId,
    /// El bloque que pasa a la vuelta siguiente; se hace si hay algún `continue`.
    sigue: Option<BloqueId>,
    ambitos: usize,
    temps: usize,
}

fn rango_contiene(a: IntT, b: IntT) -> bool {
    let (alo, ahi) = a.rango();
    let (blo, bhi) = b.rango();
    alo <= blo && bhi <= ahi
}

/// Si dos expresiones son la misma variable, o el mismo campo de la misma.
fn mismo_sitio(a: &TExpr, b: &TExpr) -> bool {
    match (&a.k, &b.k) {
        (TK::Local(x, _), TK::Local(y, _)) => x == y,
        (TK::Campo(x, i), TK::Campo(y, j)) => i == j && mismo_sitio(x, y),
        (TK::Carga(x, v, i), TK::Carga(y, w, j)) => (v, i) == (w, j) && mismo_sitio(x, y),
        _ => false,
    }
}

fn con_indice(e: &TExpr) -> bool {
    match &e.k {
        TK::Campo(b, _) | TK::Carga(b, ..) => con_indice(b),
        k => matches!(k, TK::Indice(..)),
    }
}

fn sin_convertir(mut e: &TExpr) -> &TExpr {
    while let TK::Conv(x) = &e.k {
        e = x;
    }
    e
}

/// Las partes de `a + b + c` entre textos, en orden y sin las que están escritas vacías. Si no queda ninguna, ella misma.
fn partes(e: &TExpr) -> Vec<&TExpr> {
    fn mete<'a>(e: &'a TExpr, da: &mut Vec<&'a TExpr>) {
        match &e.k {
            TK::Concat(a, b) if e.ty == TN::Text => {
                mete(a, da);
                mete(b, da);
            }
            TK::Str(s) if s.is_empty() => {}
            _ => da.push(e),
        }
    }
    let mut da = vec![];
    mete(e, &mut da);
    if da.is_empty() { vec![e] } else { da }
}

/// Apunta en `da` las variables que calcularla puede cambiar o entregar. `false`, si no se sabe cuáles son todas.
fn cambiadas(e: &TExpr, da: &mut Vec<LocalId>) -> bool {
    fn apunta(e: &TExpr, da: &mut Vec<LocalId>) -> bool {
        da.extend(raiz(e));
        raiz(e).is_some()
    }
    fn en(b: &TBloque, da: &mut Vec<LocalId>) -> bool {
        b.stmts.iter().all(|s| if let TStmt::Asigna(d, ..) = s { apunta(d, da) } else { true })
    }
    let mut bien = match &e.k {
        TK::Local(_, Uso::Mueve) => apunta(e, da),
        TK::Mover(x) => apunta(x, da),
        TK::Par(..) | TK::ParRango { .. } => false,
        TK::Llamada(_, args) => args.iter().all(|a| a.modo != Modo::Mut || apunta(&a.e, da)),
        TK::Metodo { nombre, recv, .. } => !CAMBIAN.contains(&nombre.as_str()) || apunta(recv, da),
        TK::Bloque(b) | TK::Mientras(_, b) | TK::ParaRango(.., b, _) | TK::ParaLista { cuerpo: b, .. } => en(b, da),
        TK::Segun { subj, toma, .. } => !toma.contains(&true) || apunta(subj, da),
        TK::Si(_, t, o) => en(t, da) && o.as_ref().is_none_or(|o| en(o, da)),
        _ => true,
    };
    e.hijos(&mut |x| bien = bien && cambiadas(x, da));
    bien
}

/// Si en ella sale alguna de esas variables.
fn nombra(e: &TExpr, alguna: &[LocalId]) -> bool {
    let mut hay = matches!(&e.k, TK::Local(id, _) if alguna.contains(id));
    e.hijos(&mut |x| hay = hay || nombra(x, alguna));
    hay
}

/// Si calcular alguna de esas partes cambia o entrega una variable que sale en `e`. Otra variable no puede ser una vista de ella: no la
/// dejaría cambiar.
fn pisan(ps: &[&TExpr], e: &TExpr) -> bool {
    ps.iter().any(|p| {
        let mut da = vec![];
        !cambiadas(p, &mut da) || !da.is_empty() && nombra(e, &da)
    })
}

/// Si dos lugares pueden ser el mismo, o uno parte del otro.
fn se_tocan(a: &TExpr, b: &TExpr) -> bool {
    fn pasos<'e>(e: &'e TExpr, da: &mut Vec<&'e TK>) {
        if let TK::Campo(b, _) | TK::Indice(b, _) | TK::Carga(b, ..) = &e.k {
            pasos(b, da);
            da.push(&e.k);
        }
    }
    let (mut x, mut y) = (vec![], vec![]);
    pasos(a, &mut x);
    pasos(b, &mut y);
    raiz(a) == raiz(b) && !x.iter().zip(&y).any(|p| matches!(p, (TK::Campo(_, i), TK::Campo(_, j)) if i != j))
}

/// Si para calcular `e` se mira algo de lo que hay en el lugar `d`, o algo que lo lleva dentro.
fn lo_mira(e: &TExpr, d: &TExpr) -> bool {
    if raiz(e).is_some() {
        let mut va = e;
        while let TK::Campo(b, _) | TK::Indice(b, _) | TK::Carga(b, ..) = &va.k {
            if let TK::Indice(_, i) = &va.k
                && lo_mira(i, d)
            {
                return true;
            }
            va = b;
        }
        return se_tocan(e, d);
    }
    let mut hay = false;
    e.hijos(&mut |x| hay = hay || lo_mira(x, d));
    hay
}

/// Si al calcularla se puede salir de la función.
fn puede_salir(e: &TExpr) -> bool {
    let en = |b: &TBloque| b.stmts.iter().any(|s| matches!(s, TStmt::Devuelve(..)));
    let mut sale = match &e.k {
        TK::Prueba(_) => true,
        TK::Bloque(b) | TK::Mientras(_, b) | TK::ParaRango(.., b, _) | TK::ParaLista { cuerpo: b, .. } => en(b),
        TK::Si(_, t, o) => en(t) || o.as_ref().is_some_and(en),
        _ => false,
    };
    e.hijos(&mut |x| sale = sale || puede_salir(x));
    sale
}

/// Cuántos valores de una lista escrita se meten en otra de uno en uno. Si son más, sale mejor hacerla y copiarla entera.
const DE_UNO_EN_UNO: usize = 8;

/// Lo que se escribe en el texto: en `f"{x}"`, `x`.
fn pelada(e: &TExpr) -> &TExpr {
    if let TK::ATexto(x) = &e.k { x } else { e }
}

/// Si `v` es `d + a + b`, y ni `a` ni `b` cambian `d`.
fn sigue(d: &TExpr, v: &TExpr) -> bool {
    let ps = partes(v);
    ps.len() > 1 && mismo_sitio(d, pelada(ps[0])) && !pisan(&ps[1..], d)
}

/// La variable de la que es parte un lugar.
fn raiz(e: &TExpr) -> Option<LocalId> {
    match &e.k {
        TK::Local(id, _) => Some(*id),
        TK::Campo(b, _) | TK::Indice(b, _) | TK::Carga(b, ..) => raiz(b),
        _ => None,
    }
}

/// Si es el índice de un `for mut` en lo que recorre.
fn cabe(i: &TExpr) -> bool {
    matches!(i.k, TK::Local(_, Uso::Cabe))
}

/// Si es una variable que se entrega ahí, también a un sitio con otra condición o sin ella: es el mismo valor.
fn se_entrega(e: &TExpr) -> bool {
    matches!(sin_convertir(e).k, TK::Local(_, Uso::Mueve))
}

/// Si es `d += x` o parecido (`ast::es_a_medias`).
fn a_medias(d: &TExpr, v: &TExpr) -> bool {
    matches!(&sin_convertir(v).k, TK::Arit(_, a, _) | TK::Concat(a, _) if sin_convertir(a).pos == d.pos)
}

impl<'p> B<'p> {
    fn libera(&self, t: &TN) -> bool {
        necesita_liberar(self.prog, t)
    }

    /// Los bits de un tipo con decimales (64 si no lo es).
    fn bits_float(&self, t: &TN) -> u8 {
        match self.prog.base(t) {
            TN::Float(b) => b,
            _ => 64,
        }
    }

    fn base_int(&self, t: &TN) -> Option<IntT> {
        match self.prog.base(t) {
            TN::Int(i) => Some(i),
            _ => None,
        }
    }

    fn nuevo_bloque(&mut self) -> BloqueId {
        self.f.bloques.push(BloqueMir { instr: vec![], fin: Fin::Inalcanzable });
        self.f.bloques.len() - 1
    }

    fn emit(&mut self, i: Instr) {
        self.f.bloques[self.cur].instr.push(i);
    }

    fn check(&mut self, c: Check) {
        self.emit(Instr::Check(c));
    }

    /// Cierra el bloque actual y sigue en uno nuevo (al que nada salta si no se dice).
    fn terminar(&mut self, fin: Fin) {
        self.f.bloques[self.cur].fin = fin;
        self.cur = self.nuevo_bloque();
    }

    fn local(&mut self, nombre: String, ty: TN, clase: ClaseMir, temp: bool) -> LocalId {
        self.f.locales.push(LocalMir { nombre, ty, clase, escrita: false });
        self.es_temp.push(temp);
        self.f.locales.len() - 1
    }

    fn temp(&mut self, ty: TN) -> LocalId {
        let n = self.f.locales.len();
        let t = self.local(format!("_t{n}"), ty.clone(), ClaseMir::Valor, true);
        if self.libera(&ty) {
            self.temps.last_mut().expect("sentencia abierta").push(t);
        }
        t
    }

    /// Guarda un valor nuevo en un temporal (propio, con su bandera puesta si hay que liberarlo).
    fn guardar(&mut self, v: Valor, ty: TN) -> Op {
        let t = self.temp(ty.clone());
        self.emit(Instr::Asigna(Lugar::de(t), v));
        if self.libera(&ty) {
            self.emit(Instr::Bandera(t, true));
        }
        Op::Lugar(Lugar::de(t))
    }

    fn abrir_temps(&mut self) {
        self.temps.push(vec![]);
    }

    fn cerrar_temps(&mut self) {
        let ts = self.temps.pop().unwrap();
        for t in ts.into_iter().rev() {
            self.emit(Instr::LiberaSi(t));
        }
    }

    fn cerrar_ambito(&mut self) {
        let ls = self.ambitos.pop().unwrap();
        for l in ls.into_iter().rev() {
            self.emit(Instr::LiberaSi(l));
        }
    }

    /// Libera todo lo vivo (temporales y ámbitos abiertos) y salta a la salida: un `return` o un `?`.
    fn salir(&mut self) {
        let s = self.salida;
        self.salta_a(s, 0, 0);
    }

    /// Libera los temporales y los ámbitos abiertos desde esos números y salta a un bloque.
    fn salta_a(&mut self, a: BloqueId, temps: usize, ambitos: usize) {
        let mut vivos: Vec<LocalId> = self.temps[temps..].iter().flatten().copied().collect();
        vivos.extend(self.ambitos[ambitos..].iter().flatten().copied());
        for l in vivos.into_iter().rev() {
            self.emit(Instr::LiberaSi(l));
        }
        self.terminar(Fin::Salta(a));
    }

    fn sale(&mut self, a: Salto) {
        if a == Salto::SiNo {
            let SiNo { a, temps, ambitos } = *self.si_no.last().expect("dentro de otra condición");
            return self.salta_a(a, temps, ambitos);
        }
        let b = self.bucles.last().expect("dentro de un bucle (E0710)");
        let (fuera, hecho, temps, ambitos) = (b.fuera, b.sigue, b.temps, b.ambitos);
        let a = match (a == Salto::Sigue, hecho) {
            (false, _) => fuera,
            (true, Some(s)) => s,
            (true, None) => {
                let s = self.nuevo_bloque();
                self.bucles.last_mut().unwrap().sigue = Some(s);
                s
            }
        };
        self.salta_a(a, temps, ambitos);
    }

    /// Lo que hace un caso, con `no` a mano para los `let` que le sigan.
    fn con_si_no<T>(&mut self, no: SiNo, haz: impl FnOnce(&mut Self) -> T) -> T {
        self.si_no.push(no);
        let da = haz(self);
        self.si_no.pop();
        da
    }

    // --- expresiones ---

    /// El lugar de una expresión: una variable con sus campos e índices (comprobando cada índice), o, si no es un
    /// lugar, un temporal con su valor.
    fn lugar(&mut self, e: &TExpr) -> Lugar {
        if let Some((_, l)) = self.sitio.take_if(|s| s.0 == e.pos) {
            return l;
        }
        match &e.k {
            TK::Local(id, _) => self.en_otra.iter().rev().find(|(v, _)| v == id).map_or_else(|| Lugar::de(*id), |(_, l)| l.clone()),
            TK::Campo(b, i) => self.lugar(b).con(Proy::Campo(*i)),
            TK::Carga(b, v, i) => self.lugar(b).con(Proy::Carga(*v, *i)),
            TK::Indice(b, i) => {
                let l = self.lugar(b);
                if let TK::DelFinal(k, _) = i.k {
                    let io = self.del_final(&l, k, e.pos);
                    return l.con(Proy::Indice(io));
                }
                let io = self.indice(i);
                if !cabe(i) {
                    self.check(Check::Indice { lista: l.clone(), i: io.clone(), del_final: false, pos: e.pos });
                }
                l.con(Proy::Indice(io))
            }
            _ => match self.op(e) {
                Op::Lugar(l) => l,
                Op::Const(c) => {
                    let t = self.temp(e.ty.clone());
                    self.emit(Instr::Asigna(Lugar::de(t), Valor::Usa(Op::Const(c))));
                    Lugar::de(t)
                }
            },
        }
    }

    /// Un sitio que se presta para leer. Lo recién hecho que se copia solo va siempre en uno suyo: en `f(mut n, ref Poco(n))`
    /// no es el de `n`.
    fn prestar(&mut self, e: &TExpr) -> Lugar {
        let l = self.lugar(e);
        let suyo = matches!(e.k, TK::Local(..) | TK::Campo(..) | TK::Indice(..) | TK::Carga(..)) || l.proy.is_empty() && self.es_temp[l.local];
        if suyo || !self.prog.es_copia(&e.ty) {
            return l;
        }
        let t = self.temp(e.ty.clone());
        self.emit(Instr::Asigna(Lugar::de(t), Valor::Usa(Op::Lugar(l))));
        Lugar::de(t)
    }

    /// Vuelve a mirar los índices de un sitio que ya se calculó: lo que se ha hecho desde entonces puede cambiar la lista.
    fn mira_otra_vez(&mut self, e: &TExpr, l: &Lugar) -> Lugar {
        match (&e.k, l.proy.split_last()) {
            (TK::Campo(b, _) | TK::Carga(b, ..), Some((p, antes))) => {
                self.mira_otra_vez(b, &Lugar { local: l.local, proy: antes.to_vec() }).con(p.clone())
            }
            (TK::Indice(b, suyo), Some((p, antes))) => {
                let lista = self.mira_otra_vez(b, &Lugar { local: l.local, proy: antes.to_vec() });
                if let Proy::Indice(i) = p
                    && !cabe(suyo)
                {
                    self.check(Check::Indice { lista: lista.clone(), i: i.clone(), del_final: false, pos: e.pos });
                }
                lista.con(p.clone())
            }
            _ => l.clone(),
        }
    }

    /// Un número como `a`, que es uno en el que caben todos los de `de`.
    fn ensancha(&mut self, x: Op, de: IntT, a: IntT) -> Op {
        if de == a { x } else { self.guardar(Valor::Conv(x, de, a), TN::Int(a)) }
    }

    /// `==` o `!=` entre dos `Option` que llevan dos enteros de distinto tipo, o lo mismo con una condición y sin ella.
    fn compara_opciones(&mut self, o: &'static str, a: &TExpr, b: &TExpr) -> Op {
        let [a, b] = [a, b].map(|x| match self.op(x) {
            Op::Lugar(l) => l,
            c => {
                let Op::Lugar(l) = self.guardar(Valor::Usa(c), x.ty.clone()) else { unreachable!() };
                l
            }
        });
        let r = Lugar::de(self.temp(TN::Bool));
        let (x, y) = (self.guardar(Valor::Etiqueta(a.clone()), TN::Int(I32)), self.guardar(Valor::Etiqueta(b.clone()), TN::Int(I32)));
        let misma = self.guardar(Valor::Cmp("==", x.clone(), y, TN::Int(I32)), TN::Bool);
        let [sigue, llevan, no, fin] = [(); 4].map(|_| self.nuevo_bloque());
        self.f.bloques[self.cur].fin = Fin::Si(misma, sigue, no);
        self.cur = sigue;
        // Si no llevan nada, son iguales.
        self.emit(Instr::Asigna(r.clone(), Valor::Usa(Op::Const(Const::Bool(o == "==")))));
        self.f.bloques[self.cur].fin = Fin::Segun(x, vec![(1, llevan)], fin);
        self.cur = llevan;
        let (x, y) = (a.con(Proy::Carga(1, 0)), b.con(Proy::Carga(1, 0)));
        let [tx, ty] = [&x, &y].map(|l| self.prog.base(&self.f.tipo(self.prog, l)));
        let (x, y) = (Op::Lugar(x), Op::Lugar(y));
        let c = if let (TN::Int(p), TN::Int(q)) = (&tx, &ty) {
            let t = IntT::comun(*p, *q);
            let (x, y) = (self.ensancha(x, *p, t), self.ensancha(y, *q, t));
            Valor::Cmp(o, x, y, TN::Int(t))
        } else {
            Valor::Cmp(o, x, y, tx)
        };
        self.emit(Instr::Asigna(r.clone(), c));
        self.f.bloques[self.cur].fin = Fin::Salta(fin);
        self.cur = no;
        self.emit(Instr::Asigna(r.clone(), Valor::Usa(Op::Const(Const::Bool(o == "!=")))));
        self.f.bloques[self.cur].fin = Fin::Salta(fin);
        self.cur = fin;
        Op::Lugar(r)
    }

    /// Si un número de tipo `de` está en una lista de `el`, que es más estrecho. Si no cabe en él, no está.
    fn busca_ancho(&mut self, l: Lugar, x: Op, de: IntT, el: IntT, pos: Pos) -> Op {
        let suyo = self.guardar(Valor::Recorta(x.clone(), de, el), TN::Int(el));
        let t = IntT::comun(de, el);
        let (x, y) = (self.ensancha(x, de, t), self.ensancha(suyo.clone(), el, t));
        let cabe = self.guardar(Valor::Cmp("==", x, y, TN::Int(t)), TN::Bool);
        let r = Lugar::de(self.temp(TN::Bool));
        let [si, no, fin] = [(); 3].map(|_| self.nuevo_bloque());
        self.f.bloques[self.cur].fin = Fin::Si(cabe, si, no);
        self.cur = si;
        self.emit(Instr::Asigna(r.clone(), Valor::Intr("m.contains".into(), vec![Op::Lugar(l), suyo], pos)));
        self.f.bloques[self.cur].fin = Fin::Salta(fin);
        self.cur = no;
        self.emit(Instr::Asigna(r.clone(), Valor::Usa(Op::Const(Const::Bool(false)))));
        self.f.bloques[self.cur].fin = Fin::Salta(fin);
        self.cur = fin;
        Op::Lugar(r)
    }

    /// Un lado del menor o el mayor de dos, como `t`. Si es de otro, lo que se sale de `t` no cuenta, porque gana el otro lado.
    fn del_mismo(&mut self, o: &'static str, x: Op, t: IntT) -> Op {
        let Some(de) = self.base_int(&self.f.tipo_op(self.prog, &x)).filter(|de| de.con_signo != t.con_signo) else { return x };
        let tope = Op::Const(Const::Int(if o == "max" { t.rango().0 } else { t.rango().1 }, de));
        let x = self.guardar(Valor::Arit(o, x, tope, de), TN::Int(de));
        self.guardar(Valor::Conv(x, de, t), TN::Int(t))
    }

    /// El índice de lo que está a `k` del final de una lista, que tiene que tener tantos. Con 0, su largo.
    fn del_final(&mut self, l: &Lugar, k: i128, pos: Pos) -> Op {
        if k == 0 {
            return self.largo(l, pos);
        }
        self.check(Check::Indice { lista: l.clone(), i: Op::Const(Const::Int(k - 1, U64)), del_final: true, pos });
        match self.largo(l, pos) {
            Op::Const(Const::Int(n, t)) => Op::Const(Const::Int((n - k).max(0), t)),
            hay => self.guardar(Valor::Arit("-", hay, Op::Const(Const::Int(k, U64)), U64), TN::Int(U64)),
        }
    }

    /// Un índice, ya leído: si está en una variable, una copia, que no cambia con lo que se calcule después.
    fn indice(&mut self, i: &TExpr) -> Op {
        match self.op(i) {
            Op::Lugar(x) if !self.es_temp[x.local] || !x.proy.is_empty() => self.guardar(Valor::Usa(Op::Lugar(x)), i.ty.clone()),
            o => o,
        }
    }

    /// Un valor propio: mueve (quitando la bandera) o copia, según lo que dijo el tipado.
    fn tomar(&mut self, e: &TExpr) -> Op {
        let o = self.op(e);
        self.entregar(e, &o);
        o
    }

    /// Varios. Se entregan al final, todos juntos: si al calcular uno se sale de la función o del bucle (`f(a()?, b()?)`), los
    /// de antes aún son de su temporal o de su variable, que los libera.
    fn tomar_todos<'e>(&mut self, es: impl Iterator<Item = &'e TExpr>) -> Vec<Op> {
        let dan: Vec<_> = es.map(|e| (e, self.op(e))).collect();
        for (e, o) in &dan {
            self.entregar(e, o);
        }
        dan.into_iter().map(|(_, o)| o).collect()
    }

    /// Alguien se queda con lo que vale `e`, que ya está en `o`: deja de ser de su temporal o de su variable.
    fn entregar(&mut self, e: &TExpr, o: &Op) {
        if let Op::Lugar(l) = o
            && l.proy.is_empty()
            && self.f.locales[l.local].clase == ClaseMir::Valor
            && self.libera(&self.f.locales[l.local].ty.clone())
            && (self.es_temp[l.local] || se_entrega(e))
        {
            self.emit(Instr::Bandera(l.local, false));
        }
    }

    /// Lo que se da a una función, cuando ya está todo calculado (`tomar_todos`).
    fn entregar_args(&mut self, args: &[TArg], a: &[ArgM]) {
        for (x, a) in args.iter().zip(a) {
            if let ArgM::Valor(o) = a {
                self.entregar(&x.e, o);
            }
        }
    }

    /// Un valor propio también cuando la expresión solo mira algo de fuera (el valor de un bloque, un `if` o un
    /// `match`): lo copia si hace falta.
    fn propio(&mut self, e: &TExpr) -> Op {
        let o = self.tomar(e);
        if self.prog.es_copia(&e.ty) {
            return o;
        }
        match &o {
            Op::Lugar(l) if !(l.proy.is_empty() && self.es_temp[l.local]) && !se_entrega(e) => {
                let l = l.clone();
                let t = self.guardar(Valor::Copia(l), e.ty.clone());
                self.tomar_temp(&t);
                t
            }
            _ => o,
        }
    }

    /// Lo que vale un bloque o un brazo. No puede estar en algo que se libera al cerrarlo, y una variable que se
    /// entrega ahí pasa a un temporal, sin copiarla.
    fn cola(&mut self, e: &TExpr) -> Op {
        let o = self.op(e);
        let Op::Lugar(l) = &o else { return o };
        let muere = self.ambitos.last().unwrap().contains(&l.local);
        if !muere && !se_entrega(e) {
            return o;
        }
        if !l.proy.is_empty() {
            let l = l.clone();
            return self.guardar(Valor::Copia(l), e.ty.clone());
        }
        if self.libera(&e.ty) {
            let l = l.local;
            self.emit(Instr::Bandera(l, false));
        }
        self.guardar(Valor::Usa(o), e.ty.clone())
    }

    /// Lo que vale una rama, a donde va lo que vale el `if` o el `match` entero. Si solo se va a mirar, también es una
    /// copia: lo que se usa detrás podría cambiar la variable de la que sale (`oro/vistas/mirar.pacto`).
    fn deja_rama(&mut self, r: Option<LocalId>, o: Op, ty: &TN, rama: &TN) {
        let Some(r) = r else { return };
        if *rama == TN::Never {
            return;
        }
        let o = self.propio_op(o, ty);
        self.emit(Instr::Asigna(Lugar::de(r), Valor::Usa(o)));
        if self.libera(ty) {
            self.emit(Instr::Bandera(r, true));
        }
    }

    fn tomar_temp(&mut self, o: &Op) {
        if let Op::Lugar(l) = o
            && l.proy.is_empty()
            && self.es_temp[l.local]
            && self.libera(&self.f.locales[l.local].ty.clone())
        {
            self.emit(Instr::Bandera(l.local, false));
        }
    }

    /// Lo que vale una expresión, para mirarlo o usarlo enseguida.
    fn op(&mut self, e: &TExpr) -> Op {
        let ty = e.ty.clone();
        match &e.k {
            TK::DelFinal(k, l) => {
                let l = self.lugar(l.as_ref().expect("un índice apartado lleva su lista"));
                self.del_final(&l, *k, e.pos)
            }
            TK::Int(v) => {
                let t = self.base_int(&ty).unwrap_or(I128);
                Op::Const(Const::Int(*v, t))
            }
            TK::Float(x) => {
                let b = self.bits_float(&ty);
                Op::Const(Const::Float(if b == 32 { *x as f32 as f64 } else { *x }, b))
            }
            TK::Str(s) => self.guardar(Valor::Texto(s.clone()), TN::Text),
            TK::Bool(b) => Op::Const(Const::Bool(*b)),
            TK::Unit => Op::Const(Const::Unit),
            TK::Nulo => Op::Const(Const::Nulo(ty)),
            TK::Local(id, uso) => {
                let l = Lugar::de(*id);
                if *uso == Uso::Copia {
                    return self.guardar(Valor::Copia(l), ty);
                }
                if self.prog.es_copia(&ty) {
                    return self.guardar(Valor::Usa(Op::Lugar(l)), ty);
                }
                Op::Lugar(l)
            }
            TK::Old(id) => Op::Lugar(Lugar::de(self.olds[id])),
            TK::Relleno(x) => {
                let o = self.op(x);
                self.guardar(Valor::Relleno(o), ty)
            }
            TK::Lista(items) => {
                let el = match &ty {
                    TN::List(a) | TN::Array(a, _) => (**a).clone(),
                    _ => TN::Unit,
                };
                let ops = self.tomar_todos(items.iter());
                self.guardar(Valor::Lista(el, ops), ty)
            }
            TK::Bloque(b) => self.bloque(b),
            TK::No(a) => {
                let a = self.op(a);
                self.guardar(Valor::No(a), TN::Bool)
            }
            // `-literal` es una constante: `-9223372036854775808` cabe en I64 aunque el literal sin signo no.
            TK::Neg(a) if matches!(self.prog.base(&ty), TN::Float(_)) => {
                let b = self.bits_float(&ty);
                if let TK::Float(x) = a.k {
                    return Op::Const(Const::Float(if b == 32 { -x as f32 as f64 } else { -x }, b));
                }
                let a = self.op(a);
                self.guardar(Valor::NegF(a, b), ty)
            }
            TK::Neg(a) if matches!(a.k, TK::Int(_)) => {
                let TK::Int(v) = a.k else { unreachable!() };
                self.op(&TExpr { k: TK::Int(-v), ty: ty.clone(), pos: e.pos })
            }
            TK::Neg(a) => {
                let t = self.base_int(&ty).unwrap_or(I128);
                let a = self.op(a);
                let cero = Op::Const(Const::Int(0, t));
                self.check(Check::Desborde { op: "-", a: cero.clone(), b: a.clone(), t, pos: e.pos });
                self.guardar(Valor::Arit("-", cero, a, t), ty)
            }
            TK::Arit(o, a, b) if matches!(self.prog.base(&ty), TN::Float(_)) => {
                let bits = self.bits_float(&ty);
                let (a, b) = (self.op(a), self.op(b));
                self.guardar(Valor::AritF(o, a, b, bits), TN::Float(bits))
            }
            TK::Arit(o, a, b) => {
                let t = self.base_int(&ty).unwrap_or(I128);
                let (mut a, mut b) = (self.op(a), self.op(b));
                let signos = [&a, &b].map(|x| self.base_int(&self.f.tipo_op(self.prog, x)).unwrap_or(t).con_signo);
                let mezcla = signos[0] != signos[1];
                match *o {
                    "/" | "%" => {
                        self.check(Check::DivCero { b: b.clone(), pos: e.pos });
                        // El resto lleva el signo del primero, y no mide más que ninguno de los dos.
                        if if *o == "/" { t.con_signo || mezcla } else { mezcla && signos[0] && !t.con_signo } {
                            self.check(Check::Desborde { op: o, a: a.clone(), b: b.clone(), t, pos: e.pos });
                        }
                    }
                    "&" | "|" | "^" if mezcla => self.check(Check::Desborde { op: o, a: a.clone(), b: b.clone(), t, pos: e.pos }),
                    "min" | "max" => (a, b) = (self.del_mismo(o, a, t), self.del_mismo(o, b, t)),
                    "+" | "-" | "*" => self.check(Check::Desborde { op: o, a: a.clone(), b: b.clone(), t, pos: e.pos }),
                    "<<" | ">>" => self.check(Check::Desplaza { b: b.clone(), t, pos: e.pos }),
                    _ => {}
                }
                self.guardar(Valor::Arit(o, a, b, t), TN::Int(t))
            }
            TK::Cmp(o, a, b) if let (TN::Opt(x), TN::Opt(y)) = (self.prog.base(&a.ty), self.prog.base(&b.ty)) && x != y => {
                self.compara_opciones(o, a, b)
            }
            TK::Cmp(o, a, b) => {
                let t = self.prog.base(&a.ty);
                let (a, b) = (self.op(a), self.op(b));
                self.guardar(Valor::Cmp(o, a, b, t), TN::Bool)
            }
            TK::Y(a, b) | TK::O(a, b) => {
                let es_y = matches!(e.k, TK::Y(..));
                let r = self.temp(TN::Bool);
                let ao = self.op(a);
                let (sigue, corto, fin) = (self.nuevo_bloque(), self.nuevo_bloque(), self.nuevo_bloque());
                let fin_si = if es_y { Fin::Si(ao, sigue, corto) } else { Fin::Si(ao, corto, sigue) };
                self.f.bloques[self.cur].fin = fin_si;
                self.cur = sigue;
                self.abrir_temps();
                let bo = self.op(b);
                self.emit(Instr::Asigna(Lugar::de(r), Valor::Usa(bo)));
                self.cerrar_temps();
                self.f.bloques[self.cur].fin = Fin::Salta(fin);
                self.cur = corto;
                self.emit(Instr::Asigna(Lugar::de(r), Valor::Usa(Op::Const(Const::Bool(!es_y)))));
                self.f.bloques[self.cur].fin = Fin::Salta(fin);
                self.cur = fin;
                Op::Lugar(Lugar::de(r))
            }
            TK::Concat(a, b) => {
                let ps = partes(e);
                if let [p] = ps[..]
                    && (matches!(p.k, TK::ATexto(_)) || matches!(&p.k, TK::Metodo { nombre, .. } if nombre == COMO))
                {
                    return self.op(p);
                }
                if ps.len() > 2 || ps.iter().any(|p| matches!(p.k, TK::ATexto(_))) {
                    return self.une(&ps, e.pos);
                }
                // `f"{a}{b}"` es `"" + a + b`: sin el vacío, son solo dos.
                let xs = if ps.len() == 2 { self.partes_de(&ps) } else { vec![self.op(a), self.op(b)] };
                let [a, b] = xs.try_into().expect("son dos");
                self.guardar(Valor::Concat(a, b), ty)
            }
            TK::Campo(..) | TK::Indice(..) | TK::Carga(..) => {
                let l = self.lugar(e);
                if self.prog.es_copia(&ty) {
                    return self.guardar(Valor::Usa(Op::Lugar(l)), ty);
                }
                Op::Lugar(l)
            }
            TK::Copia(x) => {
                let l = self.lugar(x);
                self.guardar(Valor::Copia(l), ty)
            }
            TK::Mover(x) => {
                let l = self.lugar(x);
                let t = self.guardar(Valor::Usa(Op::Lugar(l.clone())), ty);
                self.deshacer(&l);
                t
            }
            // Lo que devuelve, prestado, una función con región que no da un texto: un puntero.
            TK::Ref(x) => {
                let l = self.lugar(x);
                self.puntero(Valor::Direccion(l), ty)
            }
            TK::VistaDe(x) => {
                let l = self.lugar(x);
                self.guardar(Valor::Vista(l), ty)
            }
            TK::Conv(x) => {
                let o = self.op(x);
                self.conv(o, &x.ty, &ty, e.pos, None)
            }
            TK::Prueba(x) => self.prueba(x, &ty),
            TK::Registro(n, campos) => {
                let mut ops = vec![Op::Const(Const::Unit); self.prog.registro(n).len()];
                for ((i, _), o) in campos.iter().zip(self.tomar_todos(campos.iter().map(|c| &c.1))) {
                    ops[*i] = o;
                }
                self.guardar(Valor::Registro(n.clone(), ops), ty)
            }
            TK::Variante(i, args) => {
                let ops = self.tomar_todos(args.iter());
                self.guardar(Valor::Variante(ty.clone(), *i, ops), ty)
            }
            TK::Llamada(n, args) if self.prog.externa(n).is_some() => {
                let a = args.iter().map(|x| match x.modo {
                    Modo::Own => ArgM::Valor(self.op(&x.e)),
                    Modo::Ref => ArgM::Ref(self.prestar(&x.e)),
                    Modo::Mut => ArgM::Mut(self.lugar(&x.e)),
                }).collect::<Vec<_>>();
                self.entregar_args(args, &a);
                let da = self.guardar(Valor::Externa(n.clone(), a.clone(), e.pos), ty);
                for (x, a) in args.iter().zip(&a) {
                    if let ArgM::Mut(l) = a {
                        self.tras_cambio(&x.e, l, true, e.pos);
                    }
                }
                da
            }
            TK::Llamada(n, args) => {
                // Como el intérprete: primero los argumentos, luego R0009 y luego, ya "dentro" de la función, la
                // comprobación de cada parámetro.
                let mut a = Vec::new();
                let mut convs = Vec::new();
                let piden = &self.prog.funcion(n).locales;
                for (k, x) in args.iter().enumerate() {
                    if x.modo != Modo::Own && matches!(piden[k].ty, TN::Refin(_)) {
                        // Lo prestado también, si no trae ya esa condición.
                        convs.push((k, x.e.ty.clone(), piden[k].ty.clone(), e.pos));
                    }
                    a.push(match (x.modo, &x.e.k) {
                        // `f(Poco(12))` ya se mira aquí: solo espera lo que se da tal cual.
                        (Modo::Own, TK::Conv(inner)) if x.e.pos == e.pos => {
                            convs.push((k, inner.ty.clone(), x.e.ty.clone(), x.e.pos));
                            ArgM::Valor(self.op(inner))
                        }
                        (Modo::Own, _) => ArgM::Valor(self.op(&x.e)),
                        (Modo::Ref, _) => ArgM::Ref(self.prestar(&x.e)),
                        (Modo::Mut, _) => ArgM::Mut(self.lugar(&x.e)),
                    });
                }
                self.entregar_args(args, &a);
                let visible = crate::nombre_visible(n);
                if self.prog.recursivas.contains(visible) {
                    self.check(Check::Recursion { f: visible.to_string(), pos: e.pos });
                }
                for (k, de, a_ty, pos) in convs {
                    match a[k].clone() {
                        ArgM::Valor(o) => a[k] = ArgM::Valor(self.conv(o, &de, &a_ty, pos, Some(n))),
                        ArgM::Ref(l) | ArgM::Mut(l) => {
                            self.conv(Op::Lugar(l), &de, &a_ty, pos, Some(n));
                        }
                    }
                }
                let v = Valor::Llama(n.clone(), a.clone());
                let da = if self.prog.devuelve_puntero(n) { self.puntero(v, ty) } else { self.guardar(v, ty) };
                for ((x, a), pide) in args.iter().zip(&a).zip(piden) {
                    if let ArgM::Mut(l) = a {
                        // Quien pide ese mismo tipo ya lo ha mirado.
                        self.tras_cambio(&x.e, l, x.e.ty != pide.ty, e.pos);
                    }
                }
                da
            }
            TK::ParRango { .. } => unreachable!("par::sacar los quita"),
            TK::Par(n, args) => {
                let a = args.iter().map(|x| match x.modo {
                    Modo::Own => {
                        let o = self.op(&x.e);
                        ArgM::Valor(self.guardar(Valor::Usa(o), x.e.ty.clone()))
                    }
                    Modo::Ref => ArgM::Ref(self.lugar(&x.e)),
                    Modo::Mut => ArgM::Mut(self.lugar(&x.e)),
                }).collect();
                self.guardar(Valor::Par(n.clone(), a), TN::Unit)
            }
            TK::Llave { metodo, recv, args, .. } => {
                let mut a = vec![self.op(recv)];
                for x in args {
                    a.push(self.op(x));
                }
                self.guardar(Valor::Intr(format!("llave.{metodo}"), a, e.pos), ty)
            }
            TK::Metodo { nombre, recv, args } => self.metodo(nombre, recv, args, &ty, e.pos),
            TK::ATexto(x) => {
                let o = self.op(x);
                self.guardar(Valor::Mostrar(o), TN::Text)
            }
            TK::Si(c, t, els) => {
                let co = self.op(c);
                let r = (!matches!(ty, TN::Unit | TN::Never)).then(|| self.temp(ty.clone()));
                let (bt, be, fin) = (self.nuevo_bloque(), self.nuevo_bloque(), self.nuevo_bloque());
                self.f.bloques[self.cur].fin = Fin::Si(co, bt, be);
                let no = SiNo { a: be, ambitos: self.ambitos.len(), temps: self.temps.len() };
                for (b, rama) in [(bt, Some(t)), (be, els.as_ref())] {
                    self.cur = b;
                    if let Some(rama) = rama {
                        let o = if b == bt { self.con_si_no(no, |s| s.bloque(rama)) } else { self.bloque(rama) };
                        self.deja_rama(r, o, &ty, &rama.ty);
                    }
                    self.f.bloques[self.cur].fin = Fin::Salta(fin);
                }
                self.cur = fin;
                match r {
                    Some(r) => Op::Lugar(Lugar::de(r)),
                    None => Op::Const(Const::Unit),
                }
            }
            TK::Segun { subj, brazos, copia, mueve, toma, une } => {
                let mut sacan = std::mem::take(&mut self.por_sacar);
                let sl = self.lugar(subj);
                let st = subj.ty.clone();
                // Lo ligado se saca del temporal sin copiarlo; si al final no es un temporal, se copia (el tipado ya
                // declaró lo ligado como propio).
                let mueve_de_verdad = *mueve && sl.proy.is_empty() && self.es_temp[sl.local];
                let copia = *copia || (*mueve && !mueve_de_verdad);
                let r = (!matches!(ty, TN::Unit | TN::Never)).then(|| self.temp(ty.clone()));
                let fin = self.nuevo_bloque();
                for (k, ((p, cuerpo, si), toma)) in brazos.iter().zip(toma).enumerate() {
                    let no = self.nuevo_bloque();
                    let si_no = SiNo { a: no, ambitos: self.ambitos.len(), temps: self.temps.len() };
                    self.ambitos.push(vec![]);
                    let saca = mueve_de_verdad || *toma;
                    self.patron(p, &sl, &st, no, copia, saca);
                    if copia && !saca {
                        self.copiar_ligado(p, &sl, &st);
                    }
                    // Antes de que el brazo se quede nada: si no se cumple, lo que se mira sigue como estaba.
                    if let Some(c) = si {
                        self.condicion_de_caso(c, no);
                    }
                    if saca {
                        sacan.push((p.clone(), sl.clone(), st.clone()));
                    }
                    if *une && k == 0 {
                        self.por_sacar = std::mem::take(&mut sacan);
                    } else {
                        // Lo que no se liga se libera ahí, y lo que se mira ya no se libera entero.
                        for (p, l, t) in sacan.drain(..) {
                            self.soltar_resto(&p, &l, &t);
                            self.deshacer(&l);
                        }
                    }
                    // El último no tiene otro detrás: su salto es para el `if` de fuera.
                    let o = if k + 1 < brazos.len() { self.con_si_no(si_no, |s| s.cola(cuerpo)) } else { self.cola(cuerpo) };
                    self.deja_rama(r, o, &ty, &cuerpo.ty);
                    self.cerrar_ambito();
                    self.f.bloques[self.cur].fin = Fin::Salta(fin);
                    self.cur = no;
                }
                self.f.bloques[self.cur].fin = Fin::Inalcanzable;
                self.cur = fin;
                match r {
                    Some(r) => Op::Lugar(Lugar::de(r)),
                    None => Op::Const(Const::Unit),
                }
            }
            TK::Mientras(c, cuerpo) => {
                let (cab, dentro, fuera) = (self.nuevo_bloque(), self.nuevo_bloque(), self.nuevo_bloque());
                self.f.bloques[self.cur].fin = Fin::Salta(cab);
                self.cur = cab;
                self.abrir_temps();
                let co = self.op(c);
                let co = self.guardar(Valor::Usa(co), TN::Bool);
                self.cerrar_temps();
                self.f.bloques[self.cur].fin = Fin::Si(co, dentro, fuera);
                self.cur = dentro;
                self.cuerpo_bucle(cuerpo, fuera, None);
                self.f.bloques[self.cur].fin = Fin::Salta(cab);
                self.cur = fuera;
                Op::Const(Const::Unit)
            }
            TK::ParaRango(v, a, b, cuerpo, orden) => {
                let t = self.base_int(&self.f.locales[*v].ty.clone()).unwrap_or(I128);
                let ao = self.op(a);
                let bo = self.op(b);
                if let Some(p) = &orden.paso {
                    return self.con_paso(*v, (ao, bo, p), orden.al_reves, t, cuerpo);
                }
                if orden.al_reves {
                    let ao = self.guardar(Valor::Usa(ao), TN::Int(t));
                    self.emit(Instr::Asigna(Lugar::de(*v), Valor::Usa(bo)));
                    return self.hacia_atras(&Lugar::de(*v), ao, t, |b, fuera| b.cuerpo_bucle(cuerpo, fuera, None));
                }
                let bo = self.guardar(Valor::Usa(bo), TN::Int(t));
                self.emit(Instr::Asigna(Lugar::de(*v), Valor::Usa(ao)));
                let (cab, dentro, fuera) = (self.nuevo_bloque(), self.nuevo_bloque(), self.nuevo_bloque());
                self.f.bloques[self.cur].fin = Fin::Salta(cab);
                self.cur = cab;
                let c = self.guardar(Valor::Cmp("<", Op::Lugar(Lugar::de(*v)), bo, TN::Int(t)), TN::Bool);
                self.f.bloques[self.cur].fin = Fin::Si(c, dentro, fuera);
                self.cur = dentro;
                self.cuerpo_bucle(cuerpo, fuera, None);
                let uno = Op::Const(Const::Int(1, t));
                self.emit(Instr::Asigna(Lugar::de(*v), Valor::Arit("+", Op::Lugar(Lugar::de(*v)), uno, t)));
                self.f.bloques[self.cur].fin = Fin::Salta(cab);
                self.cur = fuera;
                Op::Const(Const::Unit)
            }
            TK::ParaLista { cual, var, lista, cuerpo, copia, al_reves } => {
                let ll = self.lugar(lista);
                let de = De { cual: *cual, var: *var, cuerpo, copia: *copia };
                if *al_reves {
                    let n = self.largo(&ll, e.pos);
                    let i = self.guardar(Valor::Usa(n), TN::Int(U64));
                    let Op::Lugar(il) = i.clone() else { unreachable!() };
                    return self.hacia_atras(&il, Op::Const(Const::Int(0, U64)), U64, |b, fuera| {
                        // La lista puede haberse quedado corta.
                        if *copia {
                            b.check(Check::Indice { lista: ll.clone(), i: i.clone(), del_final: false, pos: e.pos });
                        }
                        b.con_elemento(&de, &ll, &i, fuera);
                    });
                }
                let i = self.guardar(Valor::Usa(Op::Const(Const::Int(0, U64))), TN::Int(U64));
                let Op::Lugar(il) = i.clone() else { unreachable!() };
                // El cuerpo no cambia la lista (E0505): su largo se lee una vez, antes del bucle.
                let n_fijo = (!*copia).then(|| self.largo(&ll, e.pos));
                let (cab, dentro, fuera) = (self.nuevo_bloque(), self.nuevo_bloque(), self.nuevo_bloque());
                self.f.bloques[self.cur].fin = Fin::Salta(cab);
                self.cur = cab;
                let n = match n_fijo {
                    Some(n) => n,
                    None => self.largo(&ll, e.pos),
                };
                let c = self.guardar(Valor::Cmp("<", i.clone(), n, TN::Int(U64)), TN::Bool);
                self.f.bloques[self.cur].fin = Fin::Si(c, dentro, fuera);
                self.cur = dentro;
                self.con_elemento(&de, &ll, &i, fuera);
                let uno = Op::Const(Const::Int(1, U64));
                self.emit(Instr::Asigna(il.clone(), Valor::Arit("+", i, uno, U64)));
                self.f.bloques[self.cur].fin = Fin::Salta(cab);
                self.cur = fuera;
                Op::Const(Const::Unit)
            }
        }
    }

    /// Una vuelta de un `for` sobre una lista: `var` es su elemento `i`.
    fn con_elemento(&mut self, de: &De, lista: &Lugar, i: &Op, fuera: BloqueId) {
        if let Some(c) = de.cual {
            self.emit(Instr::Asigna(Lugar::de(c), Valor::Usa(i.clone())));
        }
        let elem = lista.con(Proy::Indice(i.clone()));
        let vt = self.f.locales[de.var].ty.clone();
        if de.copia {
            let v = if self.prog.es_copia(&vt) { Valor::Usa(Op::Lugar(elem)) } else { Valor::Copia(elem) };
            self.emit(Instr::Asigna(Lugar::de(de.var), v));
            if self.libera(&vt) {
                self.emit(Instr::Bandera(de.var, true));
            }
        } else {
            self.emit(Instr::Asigna(Lugar::de(de.var), Valor::Direccion(elem)));
        }
        let suya = (de.copia && self.libera(&vt)).then_some(de.var);
        self.cuerpo_bucle(de.cuerpo, fuera, suya);
    }

    /// Un `for` con `reversed`. `va` empieza uno por encima del mayor, y cada vuelta le quita uno antes de hacer `pasa`, hasta
    /// llegar a `menor`.
    fn hacia_atras(&mut self, va: &Lugar, menor: Op, t: IntT, pasa: impl FnOnce(&mut Self, BloqueId)) -> Op {
        let (cab, dentro, fuera) = (self.nuevo_bloque(), self.nuevo_bloque(), self.nuevo_bloque());
        self.f.bloques[self.cur].fin = Fin::Salta(cab);
        self.cur = cab;
        let c = self.guardar(Valor::Cmp("<", menor, Op::Lugar(va.clone()), TN::Int(t)), TN::Bool);
        self.f.bloques[self.cur].fin = Fin::Si(c, dentro, fuera);
        self.cur = dentro;
        let uno = Op::Const(Const::Int(1, t));
        self.emit(Instr::Asigna(va.clone(), Valor::Arit("-", Op::Lugar(va.clone()), uno, t)));
        pasa(self, fuera);
        self.f.bloques[self.cur].fin = Fin::Salta(cab);
        self.cur = fuera;
        Op::Const(Const::Unit)
    }

    /// Un `for` con `step p`. Del último no se pasa: antes de sumar el paso se mira si cabe en el tipo.
    fn con_paso(&mut self, v: LocalId, (a, b, p): (Op, Op, &TExpr), al_reves: bool, t: IntT, cuerpo: &TBloque) -> Op {
        let (ty, va) = (TN::Int(t), Lugar::de(v));
        let po = self.op(p);
        let po = if matches!(po, Op::Const(_)) { po } else { self.guardar(Valor::Usa(po), ty.clone()) };
        if !matches!(po, Op::Const(Const::Int(1.., _))) {
            self.check(Check::Paso { b: po.clone(), pos: p.pos });
        }
        if al_reves {
            return self.con_paso_atras(&va, (a, b, po), t, cuerpo);
        }
        let b = self.guardar(Valor::Usa(b), ty.clone());
        let mayor = t.rango().1;
        // Hasta dónde se puede sumar.
        let tope = match &po {
            Op::Const(Const::Int(p, _)) => Op::Const(Const::Int(mayor - p, t)),
            _ => self.guardar(Valor::Arit("-", Op::Const(Const::Int(mayor, t)), po.clone(), t), ty.clone()),
        };
        self.emit(Instr::Asigna(va.clone(), Valor::Usa(a)));
        let (cab, dentro, sigue, fuera) = (self.nuevo_bloque(), self.nuevo_bloque(), self.nuevo_bloque(), self.nuevo_bloque());
        self.f.bloques[self.cur].fin = Fin::Salta(cab);
        self.cur = cab;
        let c = self.guardar(Valor::Cmp("<", Op::Lugar(va.clone()), b, ty.clone()), TN::Bool);
        self.f.bloques[self.cur].fin = Fin::Si(c, dentro, fuera);
        self.cur = dentro;
        self.cuerpo_bucle(cuerpo, fuera, None);
        let c = self.guardar(Valor::Cmp("<=", Op::Lugar(va.clone()), tope, ty), TN::Bool);
        self.f.bloques[self.cur].fin = Fin::Si(c, sigue, fuera);
        self.cur = sigue;
        self.emit(Instr::Asigna(va.clone(), Valor::Arit("+", Op::Lugar(va), po, t)));
        self.f.bloques[self.cur].fin = Fin::Salta(cab);
        self.cur = fuera;
        Op::Const(Const::Unit)
    }

    /// Lo mismo con `reversed`: empieza en el último, que es `b - 1 - (b - a - 1) % p`.
    fn con_paso_atras(&mut self, va: &Lugar, (a, b, p): (Op, Op, Op), t: IntT, cuerpo: &TBloque) -> Op {
        let (ty, sin) = (TN::Int(t), IntT { con_signo: false, ..t });
        let a = self.guardar(Valor::Usa(a), ty.clone());
        let b = self.guardar(Valor::Usa(b), ty.clone());
        let uno = Op::Const(Const::Int(1, t));
        let (hay, dentro, sigue, fuera) = (self.nuevo_bloque(), self.nuevo_bloque(), self.nuevo_bloque(), self.nuevo_bloque());
        let c = self.guardar(Valor::Cmp("<", a.clone(), b.clone(), ty.clone()), TN::Bool);
        self.f.bloques[self.cur].fin = Fin::Si(c, hay, fuera);
        self.cur = hay;
        // Lo que va de uno a otro puede no caber con signo: la cuenta va sin él.
        let sin_signo = |s: &mut Self, o: Op| match o {
            Op::Const(Const::Int(x @ 0.., _)) => Op::Const(Const::Int(x, sin)),
            o if t.con_signo => s.guardar(Valor::Recorta(o, t, sin), TN::Int(sin)),
            o => o,
        };
        let (a2, b2, p2) = (sin_signo(self, a.clone()), sin_signo(self, b.clone()), sin_signo(self, p.clone()));
        let d = self.guardar(Valor::Arit("-%", b2, a2, sin), TN::Int(sin));
        let d = self.guardar(Valor::Arit("-%", d, Op::Const(Const::Int(1, sin)), sin), TN::Int(sin));
        let mut r = self.guardar(Valor::Arit("%", d, p2, sin), TN::Int(sin));
        if t.con_signo {
            r = self.guardar(Valor::Recorta(r, sin, t), ty.clone());
        }
        let ultimo = self.guardar(Valor::Arit("-", b, r, t), ty.clone());
        self.emit(Instr::Asigna(va.clone(), Valor::Arit("-", ultimo, uno, t)));
        self.f.bloques[self.cur].fin = Fin::Salta(dentro);
        self.cur = dentro;
        self.cuerpo_bucle(cuerpo, fuera, None);
        let c = self.guardar(Valor::Cmp("<", a, Op::Lugar(va.clone()), ty), TN::Bool);
        self.f.bloques[self.cur].fin = Fin::Si(c, sigue, fuera);
        self.cur = sigue;
        self.emit(Instr::Asigna(va.clone(), Valor::Arit("-", Op::Lugar(va.clone()), p, t)));
        self.f.bloques[self.cur].fin = Fin::Salta(dentro);
        self.cur = fuera;
        Op::Const(Const::Unit)
    }

    /// Como `propio`, para un valor ya calculado: un lugar que no es un temporal se copia.
    fn propio_op(&mut self, o: Op, ty: &TN) -> Op {
        if self.prog.es_copia(ty) {
            return o;
        }
        match &o {
            Op::Lugar(l) if !(l.proy.is_empty() && self.es_temp[l.local]) => {
                let t = self.guardar(Valor::Copia(l.clone()), ty.clone());
                self.tomar_temp(&t);
                t
            }
            _ => {
                self.tomar_temp(&o);
                o
            }
        }
    }

    /// Lleva un valor a otra anchura de entero o a un refinado, con sus comprobaciones.
    fn conv(&mut self, o: Op, de: &TN, a: &TN, pos: Pos, en: Option<&str>) -> Op {
        let mut o = o;
        if let (Some(bd), Some(ba)) = (self.base_int(de), self.base_int(a))
            && bd != ba
        {
            if !rango_contiene(ba, bd) {
                self.check(Check::Rango { v: o.clone(), de: bd, a: ba, pos, en: en.map(String::from) });
            }
            o = self.guardar(Valor::Conv(o, bd, ba), TN::Int(ba));
        }
        if let TN::Refin(n) = a
            && de != a
        {
            self.refinado(n, &o, pos, en);
        }
        o
    }

    /// Algo que está en `l` ha cambiado por dentro: se vuelve a mirar la condición de todo lo que lo lleva, desde dentro,
    /// y la suya si `propio`.
    fn tras_cambio(&mut self, e: &TExpr, l: &Lugar, propio: bool, pos: Pos) {
        if !e.es_de_variable() {
            return;
        }
        if propio && let TN::Refin(n) = &e.ty {
            self.refinado(n, &Op::Lugar(l.clone()), pos, None);
        }
        if let (TK::Campo(b, _) | TK::Indice(b, _) | TK::Carga(b, ..), Some((_, antes))) = (&e.k, l.proy.split_last()) {
            self.tras_cambio(b, &Lugar { local: l.local, proy: antes.to_vec() }, true, pos);
        }
    }

    fn refinado(&mut self, n: &str, o: &Op, pos: Pos, en: Option<&str>) {
        if let TN::Refin(m) = &self.prog.refinado(n).base.clone() {
            self.refinado(m, o, pos, en);
        }
        self.check(Check::Refinado { nombre: n.into(), v: o.clone(), pos, en: en.map(String::from) });
    }

    fn prueba(&mut self, x: &TExpr, ty: &TN) -> Op {
        let o = self.tomar(x);
        let xt = x.ty.clone();
        let tl = match o {
            Op::Lugar(l) if l.proy.is_empty() && self.es_temp[l.local] => {
                if self.libera(&xt) {
                    self.emit(Instr::Bandera(l.local, true));
                }
                l.local
            }
            o => {
                let Op::Lugar(l) = self.guardar(Valor::Usa(o), xt.clone()) else { unreachable!() };
                l.local
            }
        };
        let es_opt = matches!(self.prog.base(&xt), TN::Opt(_));
        let ok = if es_opt { 1 } else { 0 };
        let tag = self.guardar(Valor::Etiqueta(Lugar::de(tl)), TN::Int(I32));
        let (bien, mal) = (self.nuevo_bloque(), self.nuevo_bloque());
        self.f.bloques[self.cur].fin = Fin::Segun(tag, vec![(ok, bien)], mal);
        self.cur = mal;
        let ret_ty = self.f.ret.clone();
        let v = if es_opt {
            Valor::Variante(ret_ty, 0, vec![])
        } else {
            Valor::Variante(ret_ty, 1, vec![Op::Lugar(Lugar::de(tl).con(Proy::Carga(1, 0)))])
        };
        self.emit(Instr::Asigna(Lugar::de(self.ret), v));
        if self.libera(&xt) {
            self.emit(Instr::Bandera(tl, false));
        }
        self.salir();
        self.cur = bien;
        let p = self.guardar(Valor::Usa(Op::Lugar(Lugar::de(tl).con(Proy::Carga(ok as usize, 0)))), ty.clone());
        if self.libera(&xt) {
            self.emit(Instr::Bandera(tl, false));
        }
        p
    }

    /// El largo de una lista o un texto; el de un `Array` es su tamaño, una constante.
    fn largo(&mut self, l: &Lugar, pos: Pos) -> Op {
        if let TN::Array(_, n) = self.prog.base(&self.f.tipo(self.prog, l)) {
            return Op::Const(Const::Int(n as i128, U64));
        }
        self.guardar(Valor::Intr("m.len".into(), vec![Op::Lugar(l.clone())], pos), TN::Int(U64))
    }

    fn metodo(&mut self, nombre: &str, recv: &TExpr, args: &[TExpr], ty: &TN, pos: Pos) -> Op {
        if let TN::Array(_, n) = self.prog.base(&recv.ty) {
            match nombre {
                "len" => return Op::Const(Const::Int(n as i128, U64)),
                "is_empty" => return Op::Const(Const::Bool(false)),
                _ => {}
            }
        }
        match nombre {
            "to_f64" | "to_f32" => {
                let bits = if nombre == "to_f64" { 64 } else { 32 };
                let x = self.op(recv);
                if self.prog.base(&recv.ty) == TN::Float(bits) {
                    return x;
                }
                self.guardar(Valor::AFlot(x, bits), TN::Float(bits))
            }
            "to_i64" => {
                let x = self.op(recv);
                self.check(Check::AEntero { v: x.clone(), pos });
                self.guardar(Valor::AEntero(x), TN::Int(I64))
            }
            _ if envuelve(nombre).is_some() => {
                let x = self.op(recv);
                let (de, a) = (self.base_int(&recv.ty).expect("un entero"), self.base_int(ty).expect("un entero"));
                if de == a {
                    return x;
                }
                let v = if rango_contiene(a, de) { Valor::Conv(x, de, a) } else { Valor::Recorta(x, de, a) };
                self.guardar(v, ty.clone())
            }
            // El mayor de `x` y `-x`. El menor de su tipo no tiene contrario (R0003).
            "abs" if let Some(t) = self.base_int(ty) => {
                let x = self.op(recv);
                let x = self.guardar(Valor::Usa(x), ty.clone());
                let cero = Op::Const(Const::Int(0, t));
                self.check(Check::Desborde { op: "-", a: cero.clone(), b: x.clone(), t, pos });
                let menos = self.guardar(Valor::Arit("-", cero, x.clone(), t), ty.clone());
                self.guardar(Valor::Arit("max", x, menos, t), ty.clone())
            }
            "sqrt" | "abs" => {
                let x = self.op(recv);
                self.guardar(Valor::Intr(format!("f.{nombre}"), vec![x], pos), ty.clone())
            }
            "push" => {
                let l = self.lugar(recv);
                let x = self.tomar(&args[0]);
                let t = self.temp(TN::Unit);
                self.emit(Instr::Asigna(Lugar::de(t), Valor::Intr("m.push".into(), vec![Op::Lugar(l.clone()), x], pos)));
                self.tras_cambio(recv, &l, true, pos);
                Op::Const(Const::Unit)
            }
            "insert" => {
                let l = self.lugar(recv);
                let i = self.indice(&args[0]);
                let x = self.tomar(&args[1]);
                let cero = Op::Const(Const::Int(0, U64));
                self.check(Check::Trozo { lista: l.clone(), a: cero, b: i.clone(), mete: true, pos });
                let t = self.temp(TN::Unit);
                self.emit(Instr::Asigna(Lugar::de(t), Valor::Intr("m.insert".into(), vec![Op::Lugar(l.clone()), i, x], pos)));
                self.tras_cambio(recv, &l, true, pos);
                Op::Const(Const::Unit)
            }
            "remove" => {
                let l = self.lugar(recv);
                let i = self.indice(&args[0]);
                self.check(Check::Indice { lista: l.clone(), i: i.clone(), del_final: false, pos });
                let da = self.guardar(Valor::Intr("m.remove".into(), vec![Op::Lugar(l.clone()), i], pos), ty.clone());
                self.tras_cambio(recv, &l, true, pos);
                da
            }
            "swap" => {
                let l = self.lugar(recv);
                let (i, j) = (self.indice(&args[0]), self.indice(&args[1]));
                for x in [&i, &j] {
                    self.check(Check::Indice { lista: l.clone(), i: x.clone(), del_final: false, pos });
                }
                let t = self.temp(TN::Unit);
                let (a, b) = (Op::Lugar(l.con(Proy::Indice(i))), Op::Lugar(l.con(Proy::Indice(j))));
                self.emit(Instr::Asigna(Lugar::de(t), Valor::Intr("m.swap".into(), vec![a, b], pos)));
                self.tras_cambio(recv, &l, true, pos);
                Op::Const(Const::Unit)
            }
            // Saca del final los que sobran, uno a uno: cada uno se suelta.
            "truncate" => {
                let l = self.lugar(recv);
                let n = self.indice(&args[0]);
                let (cab, dentro, fuera) = (self.nuevo_bloque(), self.nuevo_bloque(), self.nuevo_bloque());
                self.f.bloques[self.cur].fin = Fin::Salta(cab);
                self.cur = cab;
                let hay = self.largo(&l, pos);
                let sobra = self.guardar(Valor::Cmp("<", n, hay, TN::Int(U64)), TN::Bool);
                self.f.bloques[self.cur].fin = Fin::Si(sobra, dentro, fuera);
                self.cur = dentro;
                self.abrir_temps();
                let TN::List(el) = self.prog.base(&recv.ty) else { unreachable!() };
                self.guardar(Valor::Intr("m.pop".into(), vec![Op::Lugar(l.clone())], pos), TN::Opt(el));
                self.cerrar_temps();
                self.f.bloques[self.cur].fin = Fin::Salta(cab);
                self.cur = fuera;
                self.tras_cambio(recv, &l, true, pos);
                Op::Const(Const::Unit)
            }
            TROZO => {
                let l = self.lugar(recv);
                // Lo que se cuenta desde el final, después de calcular los dos.
                let dados: Vec<_> = args.iter().map(|x| if let TK::DelFinal(k, _) = x.k { Err(k) } else { Ok(self.indice(x)) }).collect();
                let mut dados = dados.into_iter().map(|x| x.unwrap_or_else(|k| self.del_final(&l, k, pos)));
                let (a, b) = (dados.next().expect("el principio"), dados.next().expect("el final"));
                drop(dados);
                self.check(Check::Trozo { lista: l.clone(), a: a.clone(), b: b.clone(), mete: false, pos });
                self.guardar(Valor::Intr("m.trozo".into(), vec![Op::Lugar(l), a, b], pos), ty.clone())
            }
            // Se escribe entero, y luego se le pone lo que falte hasta el ancho.
            COMO => {
                let x = self.op(recv);
                let [que, ancho, decimales, lado] = &args.iter().map(|a| self.op(a)).collect::<Vec<_>>()[..] else { panic!("son cuatro") };
                let letra = |o: &Op| if let Op::Const(Const::Int(n, _)) = o { *n as u8 } else { 0 };
                let v = match (letra(que), &x) {
                    (b'.', _) => Valor::Intr("m.con_decimales".into(), vec![x, decimales.clone()], pos),
                    (0, Op::Lugar(l)) if self.prog.base(&recv.ty) == TN::Text => Valor::Copia(l.clone()),
                    (0, _) => Valor::Mostrar(x),
                    _ => Valor::Intr("m.en_base".into(), vec![x, que.clone()], pos),
                };
                let da = self.guardar(v, TN::Text);
                if letra(lado) != 0 {
                    let t = self.temp(TN::Unit);
                    self.emit(Instr::Asigna(Lugar::de(t), Valor::Intr("m.ajusta".into(), vec![da.clone(), ancho.clone(), lado.clone()], pos)));
                }
                da
            }
            LLENA => {
                let (x, n) = (self.op(recv), self.op(&args[0]));
                self.guardar(Valor::Intr("m.llena".into(), vec![x, n], pos), ty.clone())
            }
            "pop" | "take" => {
                let l = self.lugar(recv);
                let da = self.guardar(Valor::Intr(format!("m.{nombre}"), vec![Op::Lugar(l.clone())], pos), ty.clone());
                self.tras_cambio(recv, &l, true, pos);
                da
            }
            "is_some" | "is_none" | "is_ok" | "is_err" => {
                let l = self.lugar(recv);
                let tag = self.guardar(Valor::Etiqueta(l), TN::Int(I32));
                let quiero = matches!(nombre, "is_some" | "is_err") as i128;
                self.guardar(Valor::Cmp("==", tag, Op::Const(Const::Int(quiero, I32)), TN::Int(I32)), TN::Bool)
            }
            "unwrap_or" => {
                let l = self.lugar(recv);
                let x = self.tomar(&args[0]);
                let x = match x {
                    Op::Lugar(xl) if xl.proy.is_empty() && self.es_temp[xl.local] => {
                        if self.libera(ty) {
                            self.emit(Instr::Bandera(xl.local, true));
                        }
                        Op::Lugar(xl)
                    }
                    // Una variable que se entrega: pasa a un temporal, que se libera si no hace falta.
                    o if self.libera(ty) => self.guardar(Valor::Usa(o), ty.clone()),
                    o => o,
                };
                let r = self.temp(ty.clone());
                let tag = self.guardar(Valor::Etiqueta(l.clone()), TN::Int(I32));
                let (si, no, fin) = (self.nuevo_bloque(), self.nuevo_bloque(), self.nuevo_bloque());
                self.f.bloques[self.cur].fin = Fin::Segun(tag, vec![(1, si)], no);
                self.cur = si;
                let carga = l.con(Proy::Carga(1, 0));
                let v = if self.prog.es_copia(ty) { Valor::Usa(Op::Lugar(carga)) } else { Valor::Copia(carga) };
                self.emit(Instr::Asigna(Lugar::de(r), v));
                self.f.bloques[self.cur].fin = Fin::Salta(fin);
                self.cur = no;
                self.emit(Instr::Asigna(Lugar::de(r), Valor::Usa(x.clone())));
                self.tomar_temp(&x);
                self.f.bloques[self.cur].fin = Fin::Salta(fin);
                self.cur = fin;
                if self.libera(ty) {
                    self.emit(Instr::Bandera(r, true));
                }
                Op::Lugar(Lugar::de(r))
            }
            "get" => {
                let l = self.lugar(recv);
                let i = self.op(&args[0]);
                let it = args[0].ty.clone();
                let i = self.guardar(Valor::Usa(i), it);
                let c = self.guardar(Valor::Intr("m.en_rango".into(), vec![Op::Lugar(l.clone()), i.clone()], pos), TN::Bool);
                let r = self.temp(ty.clone());
                let (si, no, fin) = (self.nuevo_bloque(), self.nuevo_bloque(), self.nuevo_bloque());
                self.f.bloques[self.cur].fin = Fin::Si(c, si, no);
                self.cur = si;
                let el = l.con(Proy::Indice(i));
                let et = match ty {
                    TN::Opt(a) => (**a).clone(),
                    _ => TN::Unit,
                };
                let v = if self.prog.es_copia(&et) { Valor::Usa(Op::Lugar(el)) } else { Valor::Copia(el) };
                let x = self.guardar(v, et);
                self.tomar_temp(&x);
                self.emit(Instr::Asigna(Lugar::de(r), Valor::Variante(ty.clone(), 1, vec![x])));
                self.f.bloques[self.cur].fin = Fin::Salta(fin);
                self.cur = no;
                self.emit(Instr::Asigna(Lugar::de(r), Valor::Variante(ty.clone(), 0, vec![])));
                self.f.bloques[self.cur].fin = Fin::Salta(fin);
                self.cur = fin;
                if self.libera(ty) {
                    self.emit(Instr::Bandera(r, true));
                }
                Op::Lugar(Lugar::de(r))
            }
            "contains" if let TN::List(el) | TN::Array(el, _) = self.prog.base(&recv.ty)
                && let (Some(el), Some(de)) = (self.base_int(&el), self.base_int(&args[0].ty))
                && el != de =>
            {
                let l = self.lugar(recv);
                let x = self.op(&args[0]);
                self.busca_ancho(l, x, de, el, pos)
            }
            _ => {
                let l = self.lugar(recv);
                let mut a = vec![Op::Lugar(l)];
                for x in args {
                    a.push(self.op(x));
                }
                self.guardar(Valor::Intr(format!("m.{nombre}"), a, pos), ty.clone())
            }
        }
    }

    /// Comprueba un patrón contra un lugar; si no encaja, salta a `no`. Si encaja, deja ligadas sus variables, menos las
    /// que se copian: eso lo hace `copiar_ligado`, cuando ya ha casado todo.
    fn patron(&mut self, p: &TPatron, l: &Lugar, t: &TN, no: BloqueId, copia: bool, mueve: bool) {
        match p {
            TPatron::Comodin => {}
            TPatron::Liga(id) if mueve => {
                // La bandera se pone en `soltar_resto`, cuando ya casó todo el patrón.
                self.emit(Instr::Asigna(Lugar::de(*id), Valor::Usa(Op::Lugar(l.clone()))));
            }
            TPatron::Liga(_) if copia => {}
            TPatron::Liga(id) => {
                let es_valor = self.f.locales[*id].clase == ClaseMir::Valor;
                let v = if es_valor { Valor::Usa(Op::Lugar(l.clone())) } else { Valor::Direccion(l.clone()) };
                self.emit(Instr::Asigna(Lugar::de(*id), v));
            }
            TPatron::Lit(lit) => {
                let bt = self.prog.base(t);
                let c = match lit {
                    Lit::Int(v) => Op::Const(Const::Int(*v, self.base_int(&bt).unwrap_or(I128))),
                    Lit::Bool(b) => Op::Const(Const::Bool(*b)),
                    Lit::Str(s) => self.guardar(Valor::Texto(s.clone()), TN::Text),
                };
                let ig = self.guardar(Valor::Cmp("==", Op::Lugar(l.clone()), c, bt), TN::Bool);
                let si = self.nuevo_bloque();
                self.f.bloques[self.cur].fin = Fin::Si(ig, si, no);
                self.cur = si;
            }
            TPatron::Rango(de, a) => {
                let bt = self.prog.base(t);
                let it = self.base_int(&bt).unwrap_or(I128);
                for (op, v) in [(">=", *de), ("<=", *a)] {
                    let c = Op::Const(Const::Int(v, it));
                    let bien = self.guardar(Valor::Cmp(op, Op::Lugar(l.clone()), c, bt.clone()), TN::Bool);
                    let si = self.nuevo_bloque();
                    self.f.bloques[self.cur].fin = Fin::Si(bien, si, no);
                    self.cur = si;
                }
            }
            TPatron::Variante(idx, subs) => {
                let tag = self.guardar(Valor::Etiqueta(l.clone()), TN::Int(I32));
                let si = self.nuevo_bloque();
                self.f.bloques[self.cur].fin = Fin::Segun(tag, vec![(*idx as i64, si)], no);
                self.cur = si;
                for (k, sp) in subs.iter().enumerate() {
                    let sl = l.con(Proy::Carga(*idx, k));
                    let st = self.f.tipo(self.prog, &sl);
                    self.patron(sp, &sl, &st, no, copia, mueve);
                }
            }
            TPatron::Varios(v) => {
                let si = self.nuevo_bloque();
                for (k, sp) in v.iter().enumerate() {
                    let otro = if k + 1 < v.len() { self.nuevo_bloque() } else { no };
                    self.patron(sp, l, t, otro, copia, mueve);
                    self.f.bloques[self.cur].fin = Fin::Salta(si);
                    self.cur = if k + 1 < v.len() { otro } else { si };
                }
            }
        }
    }

    /// Tras casar un patrón que copia lo que liga. Antes no: si luego no casara otra parte, la copia se perdería.
    fn copiar_ligado(&mut self, p: &TPatron, l: &Lugar, t: &TN) {
        match p {
            TPatron::Liga(id) => {
                let v = if self.prog.es_copia(t) { Valor::Usa(Op::Lugar(l.clone())) } else { Valor::Copia(l.clone()) };
                self.emit(Instr::Asigna(Lugar::de(*id), v));
                if self.libera(t) {
                    self.emit(Instr::Bandera(*id, true));
                    self.ambitos.last_mut().unwrap().push(*id);
                }
            }
            TPatron::Variante(idx, subs) => {
                for (k, sp) in subs.iter().enumerate() {
                    let sl = l.con(Proy::Carga(*idx, k));
                    let st = self.f.tipo(self.prog, &sl);
                    self.copiar_ligado(sp, &sl, &st);
                }
            }
            _ => {}
        }
    }

    /// La condición de un caso, con sus variables ya ligadas. Si no se cumple, suelta lo que se copió al ligarlas y salta a `no`.
    fn condicion_de_caso(&mut self, c: &TExpr, no: BloqueId) {
        self.abrir_temps();
        let co = self.op(c);
        let co = self.guardar(Valor::Usa(co), TN::Bool);
        self.cerrar_temps();
        let si = self.nuevo_bloque();
        let suyas = self.ambitos.last().unwrap().clone();
        if suyas.is_empty() {
            self.f.bloques[self.cur].fin = Fin::Si(co, si, no);
        } else {
            let mal = self.nuevo_bloque();
            self.f.bloques[self.cur].fin = Fin::Si(co, si, mal);
            self.cur = mal;
            for l in suyas.into_iter().rev() {
                self.emit(Instr::LiberaSi(l));
            }
            self.f.bloques[self.cur].fin = Fin::Salta(no);
        }
        self.cur = si;
    }

    /// Un puntero en una variable `Puntero` nueva (no es un temporal: no tiene bandera ni se libera).
    fn puntero(&mut self, v: Valor, ty: TN) -> Op {
        let n = self.f.locales.len();
        let p = self.local(format!("_p{n}"), ty, ClaseMir::Puntero, false);
        self.emit(Instr::Asigna(Lugar::de(p), v));
        Op::Lugar(Lugar::de(p))
    }

    /// Tras casar un patrón que saca lo que liga: eso pasa a ser propio, y lo que no se liga se libera ahí.
    fn soltar_resto(&mut self, p: &TPatron, l: &Lugar, t: &TN) {
        match p {
            TPatron::Liga(id) => {
                if self.libera(t) {
                    self.emit(Instr::Bandera(*id, true));
                    self.ambitos.last_mut().unwrap().push(*id);
                }
            }
            // De lo de `a | b` no se liga nada: se suelta entero.
            TPatron::Comodin | TPatron::Lit(_) | TPatron::Rango(..) | TPatron::Varios(_) => {
                if self.libera(t) {
                    self.emit(Instr::Libera(l.clone()));
                }
            }
            TPatron::Variante(idx, subs) => {
                for (k, sp) in subs.iter().enumerate() {
                    let sl = l.con(Proy::Carga(*idx, k));
                    let st = self.f.tipo(self.prog, &sl);
                    self.soltar_resto(sp, &sl, &st);
                }
            }
        }
    }

    /// Tras sacar el campo `l` de su registro: los demás campos que se liberan se liberan ya, a cada nivel, y el
    /// registro (ya deshecho) no se libera más.
    fn deshacer(&mut self, l: &Lugar) {
        let raiz = l.local;
        let mut cur = Lugar::de(raiz);
        for p in &l.proy {
            let Proy::Campo(i) = p else { unreachable!("solo se saca un campo por campos") };
            let t = self.f.tipo(self.prog, &cur);
            if let TN::Rec(r) = self.prog.base(&t) {
                for (j, (_, ft)) in self.prog.registro(&r).to_vec().iter().enumerate() {
                    if j != *i && self.libera(ft) {
                        self.emit(Instr::Libera(cur.con(Proy::Campo(j))));
                    }
                }
            }
            cur = cur.con(Proy::Campo(*i));
        }
        if self.f.locales[raiz].clase == ClaseMir::Valor && self.libera(&self.f.locales[raiz].ty.clone()) {
            self.emit(Instr::Bandera(raiz, false));
        }
    }

    // --- sentencias y bloques ---

    /// El cuerpo de un bucle: los temporales de su cola (si la tiene) se liberan en cada vuelta, no al acabar el
    /// bucle. `suya` es la copia del elemento de esa vuelta, si hay que liberarla. Acaba donde empieza el paso a la
    /// vuelta siguiente.
    fn cuerpo_bucle(&mut self, b: &TBloque, fuera: BloqueId, suya: Option<LocalId>) {
        self.bucles.push(Bucle { fuera, sigue: None, ambitos: self.ambitos.len(), temps: self.temps.len() });
        self.ambitos.push(suya.into_iter().collect());
        self.abrir_temps();
        self.bloque(b);
        self.cerrar_temps();
        self.cerrar_ambito();
        if let Some(s) = self.bucles.pop().unwrap().sigue {
            self.f.bloques[self.cur].fin = Fin::Salta(s);
            self.cur = s;
        }
    }

    fn bloque(&mut self, b: &TBloque) -> Op {
        self.ambitos.push(vec![]);
        for s in &b.stmts {
            self.stmt(s);
        }
        let o = match &b.cola {
            Some(c) => self.cola(c),
            None => Op::Const(Const::Unit),
        };
        self.cerrar_ambito();
        o
    }

    fn stmt(&mut self, s: &TStmt) {
        self.abrir_temps();
        match s {
            TStmt::Let(id, TExpr { k: TK::Ref(x), .. }) => {
                let l = self.lugar(x);
                self.emit(Instr::Asigna(Lugar::de(*id), Valor::Direccion(l)));
            }
            TStmt::Let(id, v) => {
                let o = self.tomar(v);
                let ty = self.f.locales[*id].ty.clone();
                let o = self.propio_op_let(o, v, &ty);
                self.emit(Instr::Asigna(Lugar::de(*id), Valor::Usa(o)));
                if self.libera(&ty) && self.f.locales[*id].clase == ClaseMir::Valor {
                    self.emit(Instr::Bandera(*id, true));
                    self.ambitos.last_mut().unwrap().push(*id);
                }
            }
            TStmt::Abre(ids, v) => {
                let o = self.tomar(v);
                let o = self.propio_op_let(o, v, &v.ty);
                self.tomar_temp(&o);
                let Op::Lugar(l) = o else { unreachable!("un registro está en un lugar") };
                // Se van todos los campos: del registro no queda nada que liberar.
                for (i, id) in ids {
                    self.emit(Instr::Asigna(Lugar::de(*id), Valor::Usa(Op::Lugar(l.con(Proy::Campo(*i))))));
                    if self.libera(&self.f.locales[*id].ty.clone()) {
                        self.emit(Instr::Bandera(*id, true));
                        self.ambitos.last_mut().unwrap().push(*id);
                    }
                }
            }
            // `l += [a, b]` es `l.push(a); l.push(b);`, con los dos calculados antes.
            TStmt::Asigna(d, TExpr { k: TK::Concat(a, x), .. }, pos)
                if let TK::Lista(xs) = &x.k
                    && matches!(d.ty, TN::List(_))
                    && (a.pos == d.pos || mismo_sitio(d, a))
                    && xs.len() <= DE_UNO_EN_UNO =>
            {
                let l = self.lugar(d);
                let os = self.tomar_todos(xs.iter());
                let os = os.into_iter().zip(xs).map(|(o, x)| self.suelto(o, &x.ty)).collect();
                self.mete(d, &l, os, *pos);
            }
            // `l += [v; 3]`, con pocos, lo mismo.
            TStmt::Asigna(d, TExpr { k: TK::Concat(a, x), .. }, pos)
                if let TK::Metodo { nombre, recv, args } = &x.k
                    && nombre == LLENA
                    && let TK::Int(n) = args[0].k
                    && matches!(d.ty, TN::List(_))
                    && (a.pos == d.pos || mismo_sitio(d, a))
                    && n as usize <= DE_UNO_EN_UNO =>
            {
                let l = self.lugar(d);
                let o = self.op(recv);
                let o = self.suelto(o, &recv.ty);
                self.mete(d, &l, vec![o; n as usize], *pos);
            }
            // `l += [v for x in y]` es `for x in y { l.push(v); }`.
            TStmt::Asigna(d, TExpr { k: TK::Concat(a, x), .. }, pos)
                if let TK::Bloque(b) = &x.k
                    && matches!(d.ty, TN::List(_))
                    && (a.pos == d.pos || mismo_sitio(d, a))
                    && self.cabe_en(b, d) =>
            {
                let l = self.lugar(d);
                let [TStmt::Let(id, _), TStmt::Expr(para)] = &b.stmts[..] else { unreachable!("lo mira `cabe_en`") };
                self.en_otra.push((*id, l.clone()));
                self.op(para);
                self.en_otra.pop();
                self.tras_cambio(d, &l, true, *pos);
            }
            // `l += x` con algo que hay que soltar: los elementos de `x` pasan a `l`, y `x` queda vacía. Al soltarla solo se
            // suelta su memoria.
            TStmt::Asigna(d, v, pos)
                if a_medias(d, v) && matches!(self.prog.base(&d.ty), TN::List(el) if self.libera(&el)) =>
            {
                let TK::Concat(_, x) = &sin_convertir(v).k else { unreachable!("solo se suman listas") };
                let l = self.lugar(d);
                let o = match self.op(x) {
                    Op::Lugar(y) if !(y.proy.is_empty() && self.es_temp[y.local]) && !se_entrega(x) => self.guardar(Valor::Copia(y), x.ty.clone()),
                    o => o,
                };
                let t = self.temp(TN::Unit);
                self.emit(Instr::Asigna(Lugar::de(t), Valor::Intr("m.vierte".into(), vec![Op::Lugar(l.clone()), o], *pos)));
                self.tras_cambio(d, &l, true, *pos);
            }
            // `s = s + x`, que es también `s += x`: se añade al final del mismo texto o la misma lista, sin rehacerlos.
            // En `a[i] += x`, el sitio se calcula una sola vez, antes que `x`.
            TStmt::Asigna(d, TExpr { k: TK::Concat(a, x), .. }, pos)
                if matches!(d.ty, TN::Text | TN::List(_)) && (a.pos == d.pos || mismo_sitio(d, a)) =>
            {
                let l = self.lugar(d);
                let ps = partes(x);
                let xs = if self.de_otros(&ps, d) { self.partes_de(&ps) } else { vec![self.op(x)] };
                self.empuja(d, &l, xs, *pos);
            }
            // `s = s + a + b`, lo mismo.
            TStmt::Asigna(d, v @ TExpr { k: TK::Concat(..), ty: TN::Text, .. }, pos) if d.ty == TN::Text && sigue(d, v) => {
                let l = self.lugar(d);
                let ps = partes(v);
                let ps = &ps[1..];
                let xs = if self.de_otros(ps, d) { self.partes_de(ps) } else { vec![self.une(ps, v.pos)] };
                self.empuja(d, &l, xs, *pos);
            }
            TStmt::Asigna(d, v, pos) => {
                let junto = if con_indice(d) && a_medias(d, v) { Some(self.lugar(d)) } else { None };
                self.sitio = junto.clone().map(|l| (d.pos, l));
                let o = self.op(v);
                let ty = d.ty.clone();
                match &d.k {
                    TK::Local(id, _) if self.f.locales[*id].clase == ClaseMir::Valor => {
                        self.entregar(v, &o);
                        if self.libera(&ty) {
                            self.emit(Instr::LiberaSi(*id));
                        }
                        self.emit(Instr::Asigna(Lugar::de(*id), Valor::Usa(o)));
                        if self.libera(&ty) {
                            self.emit(Instr::Bandera(*id, true));
                        }
                    }
                    _ => {
                        let l = match junto {
                            Some(l) => self.mira_otra_vez(d, &l),
                            None => self.lugar(d),
                        };
                        // Al calcular el sitio aún se puede salir: `l[busca(x)?] = v;`.
                        self.entregar(v, &o);
                        if self.libera(&ty) {
                            self.emit(Instr::Libera(l.clone()));
                        }
                        self.emit(Instr::Asigna(l.clone(), Valor::Usa(o)));
                        self.tras_cambio(d, &l, false, *pos);
                    }
                }
            }
            TStmt::Devuelve(Some(v), _) if self.f.locales[self.ret].clase == ClaseMir::Puntero => {
                let Op::Lugar(l) = self.op(v) else { unreachable!("un préstamo es un lugar") };
                self.emit(Instr::Asigna(Lugar::de(self.ret), Valor::Direccion(l)));
                self.salir();
            }
            TStmt::Devuelve(v, _) => {
                let o = match v {
                    Some(v) => self.propio(v),
                    None => Op::Const(Const::Unit),
                };
                self.emit(Instr::Asigna(Lugar::de(self.ret), Valor::Usa(o)));
                self.salir();
            }
            TStmt::Sale(a) => self.sale(*a),
            TStmt::Expr(e) => {
                self.op(e);
            }
        }
        self.cerrar_temps();
    }

    /// Un texto nuevo con esas partes, que se escriben cuando ya están todas.
    fn une(&mut self, ps: &[&TExpr], pos: Pos) -> Op {
        let xs = self.partes_de(ps);
        self.guardar(Valor::Intr("m.une".into(), xs, pos), TN::Text)
    }

    /// Lo que vale cada parte, en orden. Se miran al final, todas juntas: si una cambia lo que mira otra de antes, de esa hace falta una
    /// copia.
    fn partes_de(&mut self, ps: &[&TExpr]) -> Vec<Op> {
        let una = |(i, p): (usize, &&TExpr)| {
            let x = pelada(p);
            if self.es_suya(x) || !pisan(&ps[i + 1..], x) {
                return self.op(x);
            }
            if self.prog.es_copia(&x.ty) {
                let o = self.op(x);
                return self.guardar(Valor::Usa(o), x.ty.clone());
            }
            match self.op(p) {
                Op::Lugar(l) if self.prog.base(&x.ty) == TN::Text => self.guardar(Valor::Copia(l), TN::Text),
                o => o,
            }
        };
        ps.iter().enumerate().map(una).collect()
    }

    /// Si lo que da no es parte de otra cosa: un texto escrito, o lo que da una función que no lo presta.
    fn es_suya(&self, e: &TExpr) -> bool {
        match &e.k {
            TK::Str(_) => true,
            TK::Llamada(n, _) => !self.prog.funciones.iter().any(|f| f.nombre == *n && f.ret_prestado),
            _ => false,
        }
    }

    /// Si esas partes se pueden añadir a `d` una a una: ninguna mira lo que hay en `d`, que puede cambiar de sitio.
    fn de_otros(&self, ps: &[&TExpr], d: &TExpr) -> bool {
        d.ty == TN::Text
            && !pisan(&ps[1..], d)
            && ps.iter().all(|p| {
                let p = pelada(p);
                // Otra variable no puede ser una vista de `d`: no la dejaría cambiar.
                self.es_suya(p) || self.prog.es_copia(&p.ty) || raiz(p).is_some_and(|v| raiz(d) != Some(v))
            })
    }

    /// Si `b` es el de un `[v for x in y]` que puede ir metiendo cada valor en `d`: no mira lo que hay en ella ni cambia cuál es, y
    /// no se sale de la función con unos metidos y otros no.
    fn cabe_en(&self, b: &TBloque, d: &TExpr) -> bool {
        let [TStmt::Let(id, _), TStmt::Expr(para)] = &b.stmts[..] else { return false };
        self.f.locales[*id].nombre == CADA && !puede_salir(para) && !lo_mira(para, d) && !(con_indice(d) && pisan(&[para], d))
    }

    /// Un valor que se copia solo, sacado del sitio en el que está si no es ya de un temporal o una variable: ese sitio puede cambiar.
    fn suelto(&mut self, o: Op, ty: &TN) -> Op {
        let suyo = matches!(&o, Op::Lugar(l) if !l.proy.is_empty() || self.f.locales[l.local].clase != ClaseMir::Valor);
        if suyo && self.prog.es_copia(ty) { self.guardar(Valor::Usa(o), ty.clone()) } else { o }
    }

    /// Mete cada uno de esos valores al final de la lista que hay en `l`, que es el sitio de `d`.
    fn mete(&mut self, d: &TExpr, l: &Lugar, xs: Vec<Op>, pos: Pos) {
        for x in xs {
            let t = self.temp(TN::Unit);
            self.emit(Instr::Asigna(Lugar::de(t), Valor::Intr("m.push".into(), vec![Op::Lugar(l.clone()), x], pos)));
        }
        self.tras_cambio(d, l, true, pos);
    }

    /// Añade `xs` al final de lo que hay en `l`, que es el sitio de `d`.
    fn empuja(&mut self, d: &TExpr, l: &Lugar, xs: Vec<Op>, pos: Pos) {
        for x in xs {
            let t = self.temp(TN::Unit);
            self.emit(Instr::Asigna(Lugar::de(t), Valor::Intr("m.empuja".into(), vec![Op::Lugar(l.clone()), x], pos)));
        }
        self.tras_cambio(d, l, false, pos);
    }

    /// En un `let`, el valor ya es propio salvo que sea un lugar que solo se mira (copia el de un tipo copiable).
    fn propio_op_let(&mut self, o: Op, v: &TExpr, ty: &TN) -> Op {
        if self.prog.es_copia(ty) || se_entrega(v) {
            return o;
        }
        self.propio_op(o, ty)
    }

    fn funcion(&mut self, tf: &TFuncion) {
        let nivel = self.prog.nivel;
        self.abrir_temps();
        let entrada = self.cur;
        // Cada parámetro propio que hay que liberar se libera en la salida, después de los ensures.
        let mut params = Vec::new();
        for i in 0..tf.params.len() {
            let l = &self.f.locales[i];
            if l.clase == ClaseMir::Valor && self.libera(&l.ty.clone()) {
                self.emit(Instr::Bandera(i, true));
                params.push(i);
            }
        }
        if nivel >= 1 {
            for c in &tf.requires {
                self.abrir_temps();
                let o = self.op(&c.expr);
                self.check(Check::Requires { f: crate::nombre_visible(&tf.nombre).to_string(), cond: o, frase: c.frase.clone(), pos: c.pos });
                self.cerrar_temps();
            }
            for (k, (id, e)) in tf.olds.iter().enumerate() {
                let l = self.local(format!("_old{k}"), e.ty.clone(), ClaseMir::Valor, false);
                let o = self.op(e);
                let o = self.propio_op(o, &e.ty);
                self.emit(Instr::Asigna(Lugar::de(l), Valor::Usa(o)));
                if self.libera(&e.ty) {
                    self.emit(Instr::Bandera(l, true));
                    params.push(l);
                }
                self.olds.insert(*id, l);
            }
        }
        let _ = entrada;
        let o = self.bloque(&tf.cuerpo);
        if tf.cuerpo.ty != TN::Never && self.f.locales[self.ret].clase == ClaseMir::Puntero {
            let Op::Lugar(l) = o else { unreachable!("un préstamo es un lugar") };
            self.emit(Instr::Asigna(Lugar::de(self.ret), Valor::Direccion(l)));
        } else if tf.cuerpo.ty != TN::Never {
            let o = self.propio_op(o, &tf.ret.clone());
            self.emit(Instr::Asigna(Lugar::de(self.ret), Valor::Usa(o)));
        }
        self.cerrar_temps();
        let s = self.salida;
        self.f.bloques[self.cur].fin = Fin::Salta(s);
        self.cur = s;
        self.abrir_temps();
        if nivel >= 1 && !tf.ensures.is_empty() {
            let r = tf.resultado.unwrap();
            self.emit(Instr::Asigna(Lugar::de(r), Valor::Direccion(Lugar::de(self.ret))));
            for c in &tf.ensures {
                self.abrir_temps();
                let o = self.op(&c.expr);
                let res = Op::Lugar(Lugar::de(self.ret));
                self.check(Check::Ensures { f: crate::nombre_visible(&tf.nombre).to_string(), cond: o, frase: c.frase.clone(), resultado: res, pos: c.pos });
                self.cerrar_temps();
            }
        }
        self.cerrar_temps();
        for p in params.into_iter().rev() {
            self.emit(Instr::LiberaSi(p));
        }
        let ret = if tf.ret == TN::Unit { Op::Const(Const::Unit) } else { Op::Lugar(Lugar::de(self.ret)) };
        self.f.bloques[self.cur].fin = Fin::Devuelve(ret);
    }
}

fn nuevo<'p>(prog: &'p TPrograma, nombre: String, locales: &[pacto_comprobar::tipado::Local], n_params: usize, ret: TN, pos: Pos, cuenta: bool) -> B<'p> {
    let mut b = B {
        prog,
        f: FuncionMir { nombre, n_params, ret: ret.clone(), locales: vec![], bloques: vec![], cuenta_llamadas: cuenta, pos },
        cur: 0,
        ambitos: vec![],
        temps: vec![],
        bucles: vec![],
        si_no: vec![],
        por_sacar: vec![],
        sitio: None,
        en_otra: vec![],
        es_temp: vec![],
        ret: 0,
        salida: 0,
        olds: HashMap::new(),
    };
    for l in locales {
        let clase = if l.clase == Clase::Propia { ClaseMir::Valor } else { ClaseMir::Puntero };
        let x = b.local(l.nombre.clone(), l.ty.clone(), clase, false);
        b.f.locales[x].escrita = true;
    }
    let clase_ret = if prog.devuelve_puntero(&b.f.nombre) { ClaseMir::Puntero } else { ClaseMir::Valor };
    b.ret = b.local("_ret".into(), if ret == TN::Never { TN::Unit } else { ret }, clase_ret, false);
    b.cur = b.nuevo_bloque();
    b.salida = b.nuevo_bloque();
    for (i, l) in locales.iter().enumerate() {
        if let Some(k) = l.fija {
            b.emit(Instr::Asigna(Lugar::de(i), Valor::Fija(k)));
        }
    }
    b
}

/// Baja un programa tipado a la MIR.
pub fn bajar(prog: &TPrograma) -> Mir {
    let prog = &crate::par::sacar(prog);
    let mut funciones = Vec::new();
    for r in &prog.refinados {
        let mut b = nuevo(prog, fn_refinado(&r.nombre), &r.locales, 1, TN::Bool, Pos::default(), false);
        b.abrir_temps();
        let o = b.op(&r.pred);
        b.emit(Instr::Asigna(Lugar::de(b.ret), Valor::Usa(o)));
        b.cerrar_temps();
        let s = b.salida;
        b.f.bloques[b.cur].fin = Fin::Salta(s);
        b.cur = s;
        b.f.bloques[s].fin = Fin::Devuelve(Op::Lugar(Lugar::de(b.ret)));
        funciones.push(b.f);
    }
    for tf in &prog.funciones {
        let cuenta = !crate::es_cuerpo_par(&tf.nombre) && prog.recursivas.contains(crate::nombre_visible(&tf.nombre));
        let mut b = nuevo(prog, tf.nombre.clone(), &tf.locales, tf.params.len(), tf.ret.clone(), tf.pos, cuenta);
        b.funcion(tf);
        funciones.push(b.f);
    }
    Mir { prog: prog.clone(), funciones }
}
