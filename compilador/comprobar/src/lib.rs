//! Comprobador estático de Pacto 0.1 (`pacto/comprobador.py`): nombres, efectos, llaves, modos de paso,
//! mutabilidad, uso tras mover, préstamos que escapan, `match` exhaustivo, aridad y tipos cuando se conocen.

mod consejos;
mod copias;
mod expr;
mod externo;
mod generico;
pub mod modelo;
mod nombres;
mod par;
mod patrones;
mod propiedad;
mod recursivas;
mod sin_fin;
mod sobra;
pub mod tipado;
pub mod tipos;

use pacto_sintaxis::ast::*;
use pacto_sintaxis::costumbres::en_pacto;
use pacto_sintaxis::{constantes, Arreglo, Diag, Pos};
use std::collections::{HashMap, HashSet};
use tipos::*;

/// Errores y avisos de un programa, en el orden en que los encuentra el prototipo.
pub fn comprobar(p: &Programa, _archivo: &str) -> (Vec<Diag>, Vec<Diag>) {
    let mut c = Comprobador::new(p);
    c.run();
    quita_consecuencias(&mut c.errores);
    (c.errores, c.avisos)
}

/// De un tipo que no existe salen errores en todo lo que lo usa. Se dice que no existe; los demás que lo nombran, no.
fn quita_consecuencias(errores: &mut Vec<Diag>) {
    const DICE: &str = "tipo desconocido '";
    let faltan: HashSet<String> =
        errores.iter().filter(|e| e.codigo == "E0702").filter_map(|e| Some(e.mensaje.strip_prefix(DICE)?.strip_suffix('\'')?.to_string())).collect();
    if !faltan.is_empty() {
        errores.retain(|e| !e.codigo.starts_with("E07") || e.mensaje.starts_with(DICE) || !faltan.iter().any(|n| nombra(&e.mensaje, n)));
    }
}

/// Si `mensaje` lleva el nombre `n`, entero.
fn nombra(mensaje: &str, n: &str) -> bool {
    let sigue = |c: Option<&u8>| c.is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_' || *c >= 128);
    let partes: Vec<&[u8]> = mensaje.split(n).map(str::as_bytes).collect();
    partes.windows(2).any(|p| !sigue(p[0].last()) && !sigue(p[1].first()))
}

/// Dónde nace una variable: de eso depende cómo se hace para poder cambiarla.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Viene {
    Let,
    /// Del patrón de un `match` o de un `let Some(x)`.
    Patron,
    /// De abrir un registro.
    Campo,
    /// De una lista, en un `for`.
    Vuelta,
    /// La cuenta de un `for`.
    Cuenta,
    /// También un tamaño.
    Parametro,
    /// El `value` de un tipo con condición y el `result` de un `ensures`: no se cambian.
    Fija,
}

#[derive(Clone, Debug)]
pub(crate) struct Var {
    pub name: String,
    pub viene: Viene,
    pub mutable: bool,
    pub mode: Modo,
    pub ty: T,
    pub uid: u64,
    /// Una vista (o un préstamo guardado): no se guarda sin `.copy()`, y mientras falte algo que la nombre sus orígenes no
    /// cambian (E0505).
    pub vista: bool,
    /// Una vista que es la dirección de algo prestado: por ella solo se lee. Una de texto, o la lista que da `split`, es
    /// un valor propio, y cambiarla no toca lo que mira.
    pub puntero: bool,
    /// Las variables de las que cuelga, también a través de otras vistas.
    pub origenes: Vec<u64>,
    /// De esas, las que mira en parte, y qué parte: lo demás sí puede cambiar. De la que no está aquí, toda.
    pub sitios: Vec<Mirada>,
    /// La liga un patrón, de algo que está en un lugar: con `mut` delante de ese lugar se podría cambiar.
    pub dentro: bool,
    /// La liga un patrón, de algo propio: si se entrega, ese brazo se queda lo que se mira. Cuál es, en `abiertos`.
    pub saca: Option<usize>,
    /// Su `let`, si no dice todo su tipo: `let mut l = [];`. Lo dice lo que se hace con ella (`aprende`).
    pub por_saber: Option<Pos>,
    /// El que dice su `let`.
    pub nace: T,
    /// Su tipo se ha sabido así.
    pub sabido: bool,
}

/// Un brazo de un `match` sobre algo propio, mientras se comprueba.
pub(crate) struct Abierto {
    /// Dónde se entrega lo que liga, la primera vez.
    pub tomado: Option<Pos>,
    /// Cuántos `break` y `continue` del bucle de fuera había antes de él.
    pub salen: usize,
    pub siguen: usize,
}

/// Un bucle mientras se comprueba su cuerpo.
pub(crate) struct Bucle {
    /// Las variables declaradas antes de él.
    pub fuera: HashSet<u64>,
    /// De esas, las que se entregan dentro: es un error si después puede venir otra vuelta (E0504).
    pub entregadas: Vec<(Var, Pos)>,
    /// Lo que estaba entregado en cada `break` y en cada `continue`.
    pub salen: Vec<HashSet<u64>>,
    pub siguen: Vec<HashSet<u64>>,
}

/// Una variable que mira una parte de una expresión, una vista o un `for`.
#[derive(Clone, Debug)]
pub(crate) struct Mirada {
    pub uid: u64,
    /// Los pasos hasta el trozo que mira (`None`, un índice): otro campo sí puede cambiar. Vacío, toda.
    pub pasos: Vec<Option<String>>,
}

impl Mirada {
    /// Si lo que mira puede ser parte de ese lugar de su variable, o al revés.
    pub fn toca(&self, lugar: &[Option<&str>]) -> bool {
        !Comprobador::van_aparte(self.pasos.iter().map(|p| p.as_deref()), lugar)
    }
}

/// Lo que recorre un `for mut`, hasta que acaba, o el lugar de un `let v = mut lugar`, mientras haga falta `v`: solo se toca
/// por esa variable.
pub(crate) struct Prestada {
    pub uid: u64,
    pub pasos: Vec<Option<String>>,
    /// Esa variable, y cuál es si es la de un `let`; con 0, la de un bucle.
    pub por: String,
    pub suya: u64,
    /// Cuántos bloques había abiertos: al cerrar el suyo, deja de estar prestado.
    pub hondo: usize,
}

/// Las vistas que se ven en un bloque y que puede que no nombre nada más.
pub(crate) struct Usos {
    /// Cuál, cómo se llama y en qué parte del bloque se nombra por última vez; lo que vale el bloque va detrás de sus sentencias.
    pub son: Vec<(u64, String, usize)>,
    /// Las de fuera.
    pub de_fuera: Vec<u64>,
}

pub(crate) struct FnCtx {
    pub nombre: String,
    pub declared: HashSet<String>,
    pub used: HashSet<String>,
    pub scopes: Vec<HashMap<String, Var>>,
    pub moved: HashSet<u64>,
    /// Los bucles abiertos, del de fuera al de dentro.
    pub bucles: Vec<Bucle>,
    pub abiertos: Vec<Abierto>,
    /// Lo que un `for` está recorriendo: no cambia dentro del bucle (E0505).
    pub recorridas: Vec<Mirada>,
    /// En la condición de detrás de un patrón, o en lo que mira un `let` de detrás de otra condición: la última variable de fuera, y
    /// cuál de las dos es. Ni esa variable ni las de antes se entregan, porque puede que no se cumpla.
    pub en_condicion: Option<(u64, &'static str)>,
    /// Lo mismo, si detrás hay más casos que miran: tampoco cambian.
    pub solo_mira: Option<u64>,
    /// Los casos a los que no se llega nunca.
    pub sobran: Vec<(Pos, patrones::Sobra)>,
    pub prestadas: Vec<Prestada>,
    /// Las vistas que solo puede nombrar ya una parte del programa, y cuál es: un `if`, un `match` o un bloque.
    pub acaban: (usize, Vec<(u64, String)>),
    /// Las que ya no nombra nada de lo que falta, y dónde se nombran las demás por última vez.
    pub acabadas: HashSet<u64>,
    pub usadas: HashMap<u64, Pos>,
    /// Lo que se comprueba ahora es el principio de un lugar más largo, que ya se ha mirado entero.
    pub en_lugar: bool,
    /// Lo que miran las partes ya calculadas de una expresión mientras se calculan las demás (E0505).
    pub miradas: Vec<Mirada>,
    /// Las que se han cambiado o entregado, en orden.
    pub cambiadas: Vec<u64>,
    /// Lo que mira el valor de un bloque o de un brazo, por la posición de lo que lo da: fuera de él ya no se ven sus
    /// variables.
    pub miran: HashMap<Pos, Vec<u64>>,
    /// Las listas escritas que son un `Array` (`se_espera`), por dónde están en el árbol.
    pub arrays: HashMap<usize, Ty>,
    /// Lo mismo, de las variables que aún no están o de las que no se sabe todo el tipo: el del sitio al que van.
    pub esperan: HashMap<usize, T>,
    pub in_contract: bool,
    /// En un `ensures`, fuera de `old(...)`: lo que se lee ahí se mira al salir.
    pub al_salir: bool,
    /// Lo que leen así los `ensures`, y todo lo que entrega el cuerpo por algún camino.
    pub lee_al_salir: Vec<(Var, Pos)>,
    pub entrega: HashSet<u64>,
    /// De las entregadas, las que se quedó un brazo de un `match`.
    pub sacadas: HashSet<u64>,
    pub ret: Ty,
    /// `-> ref['a] T` (F3.3): los parámetros de esa región, de los que tiene que colgar lo devuelto.
    pub ret_region: Option<String>,
    pub region_params: Vec<u64>,
    /// Una región sin declarar (E0508): no se mira de dónde cuelga lo devuelto.
    pub region_mal: bool,
    /// Dónde vale `ref lugar`: en un `let` y al devolver con región.
    pub ref_ok: bool,
    /// Dentro del cuerpo de un `par for` (F6): solo valen los efectos `alloc` y `par` (E1203).
    pub par: bool,
    /// Dentro de `unsafe "motivo" { }` (F7).
    pub en_unsafe: bool,
    /// Lo que vale una constante: otra constante puede ir dentro.
    pub constante: bool,
}

/// Apunta los `if` y `match` que dan el valor de `e`, que nadie usa.
pub(crate) fn descarta(e: &Expr, son: &mut HashSet<Pos>) {
    let colas: Vec<&Expr> = match &e.k {
        ExprK::If { then, els, .. } => then.cola.as_deref().into_iter().chain(els.as_ref().and_then(|b| b.cola.as_deref())).collect(),
        ExprK::Match { brazos, .. } => brazos.iter().map(|b| &b.cuerpo).collect(),
        ExprK::Block(b) | ExprK::Unsafe { cuerpo: b, .. } => b.cola.as_deref().into_iter().collect(),
        ExprK::While { cuerpo, .. } | ExprK::For { cuerpo, .. } => cuerpo.cola.as_deref().into_iter().collect(),
        _ => return,
    };
    son.insert(e.pos);
    for c in colas {
        descarta(c, son);
    }
}

impl FnCtx {
    /// Si un lugar prestado con `mut` aún es de su variable: falta algo que la nombre, o que nombre lo que cuelga de ella.
    pub fn sigue(&self, p: &Prestada) -> bool {
        p.suya == 0
            || !self.acabadas.contains(&p.suya)
            || self.prestadas.iter().any(|q| q.uid == p.suya && self.sigue(q))
            || self.scopes.iter().flat_map(|s| s.values()).any(|w| w.vista && w.origenes.contains(&p.suya) && !self.acabadas.contains(&w.uid))
    }

    fn new(nombre: &str, efectos: &[(String, Pos)], ret: Ty) -> FnCtx {
        FnCtx {
            nombre: nombre.into(),
            declared: efectos.iter().map(|e| e.0.clone()).collect(),
            used: HashSet::new(),
            scopes: vec![HashMap::new()],
            moved: HashSet::new(),
            bucles: vec![],
            abiertos: vec![],
            recorridas: vec![],
            en_condicion: None,
            solo_mira: None,
            sobran: vec![],
            prestadas: vec![],
            acaban: (0, vec![]),
            acabadas: HashSet::new(),
            usadas: HashMap::new(),
            en_lugar: false,
            miradas: vec![],
            cambiadas: vec![],
            miran: HashMap::new(),
            arrays: HashMap::new(),
            esperan: HashMap::new(),
            in_contract: false,
            al_salir: false,
            lee_al_salir: vec![],
            entrega: HashSet::new(),
            sacadas: HashSet::new(),
            ret,
            ret_region: None,
            region_params: vec![],
            region_mal: false,
            ref_ok: false,
            par: false,
            en_unsafe: false,
            constante: false,
        }
    }
}

pub(crate) use tipos::Variantes;

pub(crate) struct Comprobador<'a> {
    pub prog: &'a Programa,
    pub errores: Vec<Diag>,
    pub avisos: Vec<Diag>,
    pub records: HashMap<String, &'a Registro>,
    pub enums: HashMap<String, Variantes>,
    pub refined: HashMap<String, &'a Refinado>,
    /// De esos, los que se definen con ellos mismos (E0711).
    pub circulares: HashSet<String>,
    pub fns: HashMap<String, &'a Funcion>,
    /// Los recursos y las funciones de los bloques `extern`, y los ficheros que tienen alguno (F7).
    pub recursos: HashSet<String>,
    pub externas: HashSet<String>,
    pub con_extern: HashSet<u16>,
    /// Los parámetros de los registros y enumeraciones genéricos (F8), y los de lo que se está comprobando.
    pub genericos: HashMap<String, &'a [(String, Pos)]>,
    pub tipos: &'a [(String, Pos)],
    /// Los `if` y `match` cuyo valor se tira: sus ramas pueden dar tipos distintos.
    pub descartados: HashSet<Pos>,
    /// De esos, los que se copian (`T: Copy`).
    pub se_copian: &'a [String],
    /// Los que se ordenan (`T: Ord`).
    pub se_ordenan: &'a [String],
    /// Los que son un número (`T: Num`).
    pub numeros: &'a [String],
    /// Los que son un tamaño (`N: Size`).
    pub tamanos: &'a [String],
    pub ctx: Option<FnCtx>,
    /// Al probar una función sin una de sus copias, los errores que había: con uno más, ya no hace falta seguir.
    pub tope: Option<usize>,
    /// Los tipos que se han sabido por lo que se hace con cada variable, por el sitio de su `let`.
    pub sabidos: HashMap<Pos, Ty>,
    /// Si en esta pasada se ha sabido alguno: la función se mira otra vez, con él puesto.
    aprendido: bool,
    /// Los que solo dice lo que se mete en ella, que valen si en la pasada no se sabe otro: puede decir también el de estos. Y
    /// los que solo dice un número escrito, que valen si tampoco hay de esos.
    metidos: HashMap<Pos, Ty>,
    de_numeros: HashMap<Pos, Ty>,
    uids: u64,
}

impl<'a> Comprobador<'a> {
    fn new(prog: &'a Programa) -> Self {
        let mut enums = HashMap::new();
        for (n, vs) in preludio() {
            enums.insert(n, vs);
        }
        Comprobador {
            prog,
            errores: vec![],
            avisos: vec![],
            records: HashMap::new(),
            enums,
            refined: HashMap::new(),
            circulares: HashSet::new(),
            fns: HashMap::new(),
            recursos: HashSet::new(),
            externas: HashSet::new(),
            con_extern: HashSet::new(),
            genericos: HashMap::new(),
            tipos: &[],
            descartados: HashSet::new(),
            sabidos: HashMap::new(),
            aprendido: false,
            metidos: HashMap::new(),
            de_numeros: HashMap::new(),
            se_copian: &[],
            se_ordenan: &[],
            numeros: &[],
            tamanos: &[],
            ctx: None,
            tope: None,
            uids: 0,
        }
    }

    // --- diagnósticos ---
    fn diag(&self, codigo: &'static str, tipo: &'static str, msg: String, pos: Pos, arreglos: Vec<Arreglo>) -> Diag {
        let mut d = Diag::nuevo(codigo, tipo, msg, pos).con(arreglos);
        d.funcion = self.ctx.as_ref().map(|c| c.nombre.clone());
        d
    }

    pub(crate) fn err(&mut self, codigo: &'static str, tipo: &'static str, msg: impl Into<String>, pos: Pos) {
        self.err_con(codigo, tipo, msg, pos, vec![]);
    }

    pub(crate) fn err_con(&mut self, codigo: &'static str, tipo: &'static str, msg: impl Into<String>, pos: Pos, a: Vec<Arreglo>) {
        let d = self.diag(codigo, tipo, msg.into(), pos, a);
        // En `x in [a, b]` y en `x += 1`, lo que se mira es una `x` escrita una vez que se lee varias.
        if !self.errores.contains(&d) {
            self.errores.push(d);
        }
    }

    pub(crate) fn ctx(&mut self) -> &mut FnCtx {
        self.ctx.as_mut().expect("dentro de una función")
    }

    pub(crate) fn nueva_var(&mut self, name: &str, mutable: bool, mode: Modo, ty: T) -> Var {
        self.uids += 1;
        Var { name: name.into(), viene: Viene::Let, mutable, mode, ty, uid: self.uids, vista: false, puntero: false, origenes: vec![], sitios: vec![], dentro: false, saca: None, por_saber: None, nace: None, sabido: false }
    }

    /// Qué hacer para poder cambiar una variable. Si hay dos maneras, no son lo mismo.
    pub(crate) fn para_cambiar(&self, v: &Var) -> Vec<Arreglo> {
        // La condición de un caso mira lo que saca su patrón antes de que se pueda cambiar.
        let en_su_condicion = self.ctx.as_ref().filter(|c| c.en_condicion.is_some()).and_then(|c| c.scopes.last())
            .is_some_and(|s| s.values().any(|w| w.uid == v.uid));
        if v.viene == Viene::Patron && en_su_condicion {
            return vec![Arreglo::nuevo("cambiar_dentro", "una condición no cambia lo que saca el patrón: hazlo dentro del caso")];
        }
        let x = &v.name;
        let otra = |donde: &str| Arreglo::nuevo("otra_variable", format!("para cambiar '{x}' solo {donde}: let mut {x} = {x};"));
        let en_el_patron = |dice: &str| Arreglo::nuevo("declarar_mut", format!("{dice}: mut {x}"));
        let copia = self.is_copy(&v.ty);
        // Lo prestado de una constante no cuelga de nada.
        let una_copia = || vec![Arreglo::nuevo("copiar", "guarda una copia con .copy() y cámbiala")];
        match v.viene {
            Viene::Fija => vec![],
            Viene::Let if v.puntero && v.origenes.is_empty() => una_copia(),
            Viene::Let if v.puntero => vec![Arreglo::nuevo("prestar_con_mut", format!("para cambiar lo que mira: let {x} = mut …"))],
            Viene::Let => vec![Arreglo::nuevo("declarar_mut", format!("declara 'let mut {x}'"))],
            Viene::Campo => vec![en_el_patron("pon 'mut' al abrirlo")],
            Viene::Patron if v.dentro => {
                let mira = format!("para cambiar '{x}' en su sitio, pon 'mut' delante de lo que mira el patrón: 'match mut …', 'if let … = mut …'");
                let mut da = vec![Arreglo::nuevo("mirar_con_mut", mira)];
                // De algo propio también se saca, si se entrega.
                if copia || v.saca.is_some() {
                    da.push(en_el_patron("para cambiarlo solo aquí, pon 'mut' en el patrón"));
                }
                da
            }
            Viene::Patron if v.puntero && !copia => una_copia(),
            Viene::Patron => vec![en_el_patron("pon 'mut' en el patrón")],
            Viene::Vuelta => {
                let mut da = vec![Arreglo::nuevo("recorrer_con_mut", format!("para cambiar los de la lista: for mut {x} in …"))];
                if copia {
                    da.push(otra("en esta vuelta"));
                }
                da
            }
            Viene::Cuenta => vec![otra("en esta vuelta"), Arreglo::nuevo("usar_while", "para cambiar por dónde va, usa un while")],
            Viene::Parametro if v.mode != Modo::Own => vec![Arreglo::nuevo("pedir_mut", format!("recibe '{x}' como 'mut' en lugar de 'ref'"))],
            Viene::Parametro if copia => vec![otra("aquí")],
            Viene::Parametro => vec![otra("aquí"), Arreglo::nuevo("pedir_mut", format!("para que lo vea quien llama, recibe '{x}' como 'mut'"))],
        }
    }

    // --- declaración ---
    fn run(&mut self) {
        let prog = self.prog;
        let mut registrados: HashSet<String> = HashSet::new();
        for it in &prog.items {
            let nombre = it.nombre().to_string();
            if es_nombre_reservado(&nombre) || nombre == "CPtr" {
                self.err("E0301", "nombre_reservado",
                         format!("'{nombre}' es un nombre del sistema: no se puede redefinir (las llaves no se fabrican)"), it.pos());
                continue;
            }
            if registrados.contains(&nombre) || self.enums.contains_key(&nombre) {
                self.err("E0102", "nombre_duplicado", format!("'{nombre}' ya está definido"), it.pos());
                continue;
            }
            registrados.insert(nombre.clone());
            if !it.tipos().is_empty() && it.clase() != "fn" {
                self.genericos.insert(nombre.clone(), it.tipos());
            }
            match it {
                Item::Fn(f) => {
                    self.fns.insert(nombre, f);
                }
                Item::Externa(x) => {
                    self.con_extern.insert(x.f.pos.fichero);
                    self.externas.insert(nombre.clone());
                    self.fns.insert(nombre, &x.f);
                }
                Item::Const(_) => {}
                Item::Recurso(r) => {
                    self.con_extern.insert(r.pos.fichero);
                    self.recursos.insert(nombre);
                }
                Item::Registro(r) => {
                    self.records.insert(nombre, r);
                }
                Item::Refinado(r) => {
                    self.refined.insert(nombre, r);
                }
                Item::Enum(e) => {
                    let vs = e.variantes.iter()
                        .map(|v| (v.nombre.clone(), v.campos.iter().map(|c| (c.nombre.clone(), Some(from_node(&c.tipo)))).collect()))
                        .collect();
                    self.enums.insert(nombre, vs);
                }
            }
        }
        self.busca_circulares();
        for it in &prog.items {
            self.check_params_tipo(it);
            self.tipos = it.tipos();
            match it {
                Item::Registro(r) => {
                    for c in &r.campos {
                        self.check_type_node(&c.tipo, c.pos, true, false);
                    }
                }
                Item::Enum(e) => {
                    for v in &e.variantes {
                        for c in &v.campos {
                            self.check_type_node(&c.tipo, c.pos, true, false);
                        }
                    }
                }
                Item::Refinado(r) => {
                    self.check_type_node(&r.base, r.pos, false, false);
                    if !self.circulares.contains(&r.nombre) {
                        self.check_pure_expr(r);
                    }
                }
                Item::Fn(_) | Item::Externa(_) | Item::Recurso(_) | Item::Const(_) => {}
            }
        }
        self.check_sin_fin();
        for it in &prog.items {
            self.tipos = it.tipos();
            match it {
                Item::Fn(f) => {
                    self.se_copian = &f.se_copian;
                    self.se_ordenan = &f.se_ordenan;
                    self.numeros = &f.numeros;
                    self.tamanos = &f.tamanos;
                    self.check_fn(f);
                    self.se_copian = &[];
                    self.se_ordenan = &[];
                    self.numeros = &[];
                    self.tamanos = &[];
                }
                Item::Externa(x) => self.check_externa(x),
                Item::Const(c) => self.check_const(c),
                _ => {}
            }
        }
        self.tipos = &[];
        self.check_main();
    }

    pub(crate) fn check_type_node(&mut self, tn: &Tipo, donde: Pos, in_storage: bool, nested: bool) {
        if tn.nombre == "Key" {
            if nested && !in_storage {
                self.key_hidden(donde);
            }
            if in_storage {
                self.err_con("E0302", "llave_guardada",
                             "una llave no puede guardarse en un registro ni en una enumeración: pásala como parámetro", donde,
                             vec![Arreglo::nuevo("pasar_como_parametro", "recibe la llave como parámetro de la función que la usa")]);
            }
            if tn.args.len() != 1 || !es_llave_kind(&tn.args[0].nombre) {
                let mut k = KEY_KINDS.to_vec();
                k.sort();
                let como = tn.args.first().map_or(vec![], |a| en_pacto("llave", &a.nombre));
                self.err_con("E0702", "tipo_desconocido", format!("Key necesita un tipo de llave: {}", k.join(", ")), donde, como);
            }
            return;
        }
        if es_llave_kind(&tn.nombre) {
            self.err("E0702", "tipo_desconocido", format!("'{}' solo se usa dentro de Key[...]", tn.nombre), donde);
            return;
        }
        let n = &tn.nombre;
        if n == "CPtr" {
            self.check_cptr(tn, donde, in_storage || nested);
            return;
        }
        // `Array[T, N]` (0.2): N es un número escrito mayor que 0 y T, un tipo que se copia solo.
        if n == "Array" {
            let tam_bien = tn.args.get(1).is_some_and(|a| a.args.is_empty() && (self.tamanos.contains(&a.nombre) || a.nombre.parse::<u64>().is_ok_and(|v| v > 0)));
            if tn.args.len() != 2 || !tam_bien {
                self.err("E0702", "tipo_desconocido", "Array lleva un tipo y un tamaño, un número mayor que 0: Array[U64, 16]", donde);
                return;
            }
            // Vive en la pila, que es de 256 MB (8 en WASM): con el tope, el mayor ocupa 1 MB.
            if tn.args[1].nombre.parse::<u64>().is_ok_and(|v| v > TOPE_DE_ARRAY) {
                self.err_con("E0702", "tipo_desconocido",
                             format!("un Array vive en la pila y lleva como mucho {TOPE_DE_ARRAY} elementos, no {}", tn.args[1].nombre), donde,
                             vec![Arreglo::nuevo("usar_lista", "usa List[...], que vive en el montón (pide alloc)")]);
                return;
            }
            self.check_type_node(&tn.args[0], donde, in_storage, true);
            if !self.is_copy(&Some(from_node(&tn.args[0]))) {
                self.err_con("E0702", "tipo_desconocido",
                             format!("un Array solo lleva tipos que se copian solos (números, Bool), y {} no se copia", tn.args[0].nombre), donde,
                             vec![Arreglo::nuevo("usar_lista", "usa List[...], que vive en el montón (pide alloc)")]);
            }
            return;
        }
        if self.tipos.iter().any(|p| &p.0 == n) {
            if !tn.args.is_empty() {
                self.err("E0702", "tipo_desconocido", format!("'{n}' es un parámetro de tipo: no lleva corchetes"), donde);
            } else if self.tamanos.contains(n) {
                self.err("E0702", "tipo_desconocido", format!("'{n}' es un tamaño, no un tipo: va en Array[..., {n}]"), donde);
            }
            return;
        }
        if !es_builtin(n) && !self.es_recurso(n) && !self.records.contains_key(n) && !self.enums.contains_key(n) && !self.refined.contains_key(n) {
            self.err_con("E0702", "tipo_desconocido", format!("tipo desconocido '{n}'"), donde, self.otro_tipo(n, donde));
        }
        let expected = match n.as_str() {
            "List" | "Option" => 1,
            "Result" => 2,
            _ => self.params_de(n).len(),
        };
        if tn.args.len() != expected {
            self.err("E0702", "tipo_desconocido", format!("'{n}' lleva {expected} argumento(s) de tipo"), donde);
        }
        for a in &tn.args {
            self.check_type_node(a, donde, in_storage, true);
        }
    }

    /// Las llaves solo bajan por la pila: ni se devuelven (E0304) ni van dentro de una lista, Option o Result (E0302).
    pub(crate) fn key_hidden(&mut self, donde: Pos) {
        self.err_con("E0302", "llave_guardada",
                     "una llave no puede ir dentro de una lista, un Option ni un Result: pásala sola, como parámetro", donde,
                     vec![Arreglo::nuevo("pasar_como_parametro", "pasa cada llave como un parámetro propio")]);
    }

    pub(crate) fn has_key(t: &T) -> bool {
        match t {
            Some(x) if x.name != "IntLit" || !x.args.is_empty() => x.name == "Key" || x.args.iter().any(Self::has_key),
            _ => false,
        }
    }

    fn check_main(&mut self) {
        let Some(main) = self.fns.get("main").copied() else { return };
        if let Some((_, pos)) = main.tipos.first() {
            self.err("E0801", "main", "main no lleva parámetros de tipo", *pos);
        }
        let mut opciones = false;
        for p in &main.params {
            if p.es_opciones() {
                if opciones {
                    self.err("E0801", "main", "main recibe una sola lista de opciones", p.pos);
                }
                opciones = true;
            } else if p.tipo.nombre == "List" {
                self.err("E0801", "main", "lo que se escribe detrás del programa llega a main como args: List[Text]", p.pos);
            } else if p.tipo.nombre != "Key" {
                self.err("E0801", "main", "main solo recibe llaves: cada parámetro debe ser Key[...]", p.pos);
            }
        }
        // Un U8 es el código con el que acaba el programa.
        let da = if main.ret.nombre == "Result" { main.ret.args.first().unwrap_or(&main.ret) } else { &main.ret };
        if da.nombre != "()" && da.nombre != "U8" {
            self.err("E0801", "main", "main devuelve (), U8, Result[(), E] o Result[U8, E]", main.pos);
        }
    }

    // --- utilidades de tipos ---
    pub(crate) fn is_copy(&self, t: &T) -> bool {
        let Some(x) = t else { return true };
        if x.args.is_empty() && self.se_copian.contains(&x.name) {
            return true;
        }
        if es_intlit(t) || es_floatlit(t) || es_entero(&x.name) || es_flotante(&x.name) || x.name == "Bool" || x.name == "()" || x.name == "CPtr" {
            return true;
        }
        if let Some(r) = self.debajo(&x.name) {
            return self.is_copy(&Some(from_node(&r.base)));
        }
        if let Some(vs) = self.enums.get(&x.name) {
            return vs.iter().all(|(_, f)| f.is_empty());
        }
        if x.name == "Option" || x.name == "Result" {
            return x.args.iter().all(|a| self.is_copy(a));
        }
        false
    }

    /// ¿Es una lista de algo que no se copia sin reservar memoria?
    fn lleva_memoria(&self, t: &T) -> bool {
        self.base_of(t).is_some_and(|x| x.name == "List" && !self.cabe_en_la_pila(&x.args.first().cloned().flatten(), &mut Vec::new()))
    }

    /// ¿Se copia sin reservar memoria? Lo que se copia solo, un Array y un registro hecho de cosas así.
    pub(crate) fn cabe_en_la_pila(&self, t: &T, dentro: &mut Vec<String>) -> bool {
        if self.is_copy(t) {
            return true;
        }
        let Some(x) = self.base_of(t) else { return true };
        if x.name == "Array" {
            return true;
        }
        if x.name == "Option" || x.name == "Result" {
            return x.args.iter().all(|a| self.cabe_en_la_pila(a, dentro));
        }
        let Some(r) = self.records.get(&x.name) else { return false };
        // Un registro que se contiene a sí mismo no puede estar entero en la pila.
        if dentro.contains(&x.name) {
            return false;
        }
        dentro.push(x.name.clone());
        // Los campos, con los tipos de este registro: el `T` de `type Caja[T]` no es el de la función que copia.
        let (params, sol) = (self.params_de(&x.name), self.solucion_de(&Some(x.clone())));
        let cabe = r.campos.iter().all(|f| self.cabe_en_la_pila(&generico::sustituir(&Some(from_node(&f.tipo)), params, &sol), dentro));
        dentro.pop();
        cabe
    }

    /// La definición de un tipo con condición, si no se define con él mismo.
    pub(crate) fn debajo(&self, n: &str) -> Option<&'a Refinado> {
        self.refined.get(n).copied().filter(|_| !self.circulares.contains(n))
    }

    pub(crate) fn base_of(&self, t: &T) -> T {
        let mut t = t.clone();
        while let Some(x) = &t {
            match self.debajo(&x.name) {
                Some(r) => t = Some(from_node(&r.base)),
                None => break,
            }
        }
        t
    }

    pub(crate) fn compatible(&self, exp: &T, act: &T) -> bool {
        if exp.is_none() || act.is_none() {
            return true;
        }
        let (be, ba) = (self.base_of(exp).unwrap(), self.base_of(act).unwrap());
        if es_intlit(act) {
            // Un literal entero vale para un `T: Num` si es pequeño: lo mira `literales`.
            return es_entero(&be.name) || be.name == "IntLit" || self.es_num(exp);
        }
        if es_floatlit(act) {
            return es_flotante(&be.name) || be.name == "FloatLit";
        }
        if es_entero(&be.name) && es_entero(&ba.name) {
            return true;
        }
        if be.name != ba.name {
            return false;
        }
        if !self.params_de(&be.name).is_empty() {
            return self.mismo(&Some(be), &Some(ba));
        }
        be.args.iter().zip(ba.args.iter()).all(|(x, y)| self.compatible(x, y))
    }

    pub(crate) fn expect_type(&mut self, exp: &T, act: &T, pos: Pos, what: &str) {
        if !self.compatible(exp, act) {
            self.otro_tipo_llega(exp, act, pos, what, self.otra_forma(exp, act));
        }
    }

    /// E0707: se esperaba `exp` y llega `act`.
    pub(crate) fn otro_tipo_llega(&mut self, exp: &T, act: &T, pos: Pos, what: &str, como: Vec<Arreglo>) {
        self.olvida_la_entrega(pos);
        self.err_con("E0707", "tipos_incompatibles", format!("{what}: se esperaba {} y llega {}", rep(exp), rep(act)), pos, como);
    }

    /// Lo mismo, de lo que da la función. `vuelve`: con un `return`.
    fn espera_que_de(&mut self, exp: &T, act: &T, pos: Pos, vuelve: bool) {
        if !self.compatible(exp, act) {
            self.otro_tipo_llega(exp, act, pos, "valor devuelto", self.lo_que_da(exp, act, vuelve));
        }
    }

    // --- ámbitos ---
    pub(crate) fn push(&mut self) {
        self.ctx().scopes.push(HashMap::new());
    }

    pub(crate) fn pop(&mut self) {
        let c = self.ctx();
        c.scopes.pop();
        let quedan = c.scopes.len();
        c.prestadas.retain(|p| p.hondo <= quedan);
    }

    pub(crate) fn declare(&mut self, v: Var) {
        let c = self.ctx();
        c.moved.remove(&v.uid);
        c.scopes.last_mut().unwrap().insert(v.name.clone(), v);
    }

    /// `e` tiene que ser un `t`, o pasa a serlo. Si es una variable que no dice todo su tipo, es lo que le falta. `manda`: es lo que
    /// pide el sitio al que va entera, y vale más que lo que se mete en ella. De lo mismo, manda lo primero; un número escrito,
    /// solo si no hay otra cosa, y entonces es un I64 o un F64.
    pub(crate) fn aprende(&mut self, e: &Expr, t: &T, manda: bool) {
        let n = match &e.k {
            ExprK::Var(n) => n,
            ExprK::Index { base, .. } => return self.aprende(base, &Some(ty_args("List", vec![t.clone()])), manda),
            ExprK::Field { base, nombre } => {
                let suyo = self.por_su_campo(base, nombre, t);
                return self.aprende(base, &suyo, manda);
            }
            _ => return,
        };
        let Some(v) = self.lookup(n).filter(|_| self.tope.is_none()) else { return };
        let Some(pos) = v.por_saber.filter(|p| !self.sabidos.contains_key(p)) else { return };
        let t = self.base_of(t);
        let manda = manda && !le_falta(&t) && !generico::sin_fijar(&t);
        let ahora = self.completa(if manda { &v.nace } else { &v.ty }, &t);
        if ahora == v.ty && !manda {
            return;
        }
        if let Some(v) = self.ctx().scopes.iter_mut().rev().find_map(|s| s.get_mut(n)) {
            v.ty = ahora.clone();
        }
        if le_falta(&ahora) {
            return;
        }
        let de_numero = generico::sin_fijar(&ahora);
        let Some(t) = generico::fijar(ahora) else { return };
        if manda { &mut self.sabidos } else if de_numero { &mut self.de_numeros } else { &mut self.metidos }.insert(pos, t);
        self.aprendido |= manda;
    }

    /// Lo que dice un campo del tipo de una variable que lo lleva: con un `Text` en `p.a`, `p` es un `Par[Text, ?]`.
    fn por_su_campo(&self, base: &Expr, nombre: &str, t: &T) -> T {
        let ExprK::Var(n) = &base.k else { return None };
        let suyo = self.lookup(n).filter(|v| v.por_saber.is_some())?.ty?;
        let campo = self.records.get(&suyo.name)?.campos.iter().find(|c| c.nombre == nombre)?;
        let params = self.params_de(&suyo.name);
        let mut sol = generico::Solucion::new();
        self.casar(&Some(from_node(&campo.tipo)), t, params, &mut sol);
        Some(ty_args(&suyo.name, params.iter().map(|p| sol.get(&p.0).cloned().flatten()).collect()))
    }

    /// Si lo que dice `e` de su tipo no depende de una variable que aún no lo dice entero, ni es una lista escrita ahí.
    pub(crate) fn es_de_otro(&self, e: &Expr) -> bool {
        let lugar = matches!(e.k, ExprK::Var(_) | ExprK::Field { .. } | ExprK::Index { .. });
        lugar && Self::root_var(e).and_then(|n| self.lookup(n)).is_none_or(|v| v.por_saber.is_none()) || matches!(e.k, ExprK::Call { .. })
    }

    /// Pone en lo que falta de `a` lo que dice `b`. Lo que ya se sabe no cambia; lo que solo es un número escrito, sí.
    fn completa(&self, a: &T, b: &T) -> T {
        let (Some(x), Some(y)) = (a, b) else { return a.clone().or_else(|| b.clone()) };
        if generico::es_lit(x) && self.compatible(b, a) {
            return b.clone();
        }
        if x.name != y.name || x.args.len() != y.args.len() {
            return a.clone();
        }
        Some(ty_args(&x.name, x.args.iter().zip(&y.args).map(|(a, b)| self.completa(a, b)).collect()))
    }

    /// Si al mirar la función, o la condición de un tipo, se ha sabido el tipo de alguna variable que no lo decía: hay que mirarla otra vez.
    fn sabe_mas(&mut self) -> bool {
        let (metidos, de_numeros) = (std::mem::take(&mut self.metidos), std::mem::take(&mut self.de_numeros));
        if !std::mem::take(&mut self.aprendido) {
            let suyos = if metidos.is_empty() { de_numeros } else { metidos };
            if suyos.is_empty() {
                return false;
            }
            self.sabidos.extend(suyos);
        }
        true
    }

    /// Si al último error, de lo que se guarda en `e`, le hace falta decir de dónde sale su tipo.
    pub(crate) fn de_donde_sale(&mut self, e: &Expr, habia: usize, pide: &T) {
        if let ExprK::Var(n) = &e.k
            && self.errores.len() > habia && self.lookup(n).is_some_and(|v| v.sabido)
            && let Some(d) = self.errores.last_mut()
        {
            d.arreglos.push(Arreglo::nuevo("escribir_tipo", format!("'{n}' es {} por cómo se usa: si es otra cosa, escribe su tipo en el let", rep(pide))));
        }
    }

    pub(crate) fn lookup(&self, name: &str) -> Option<Var> {
        self.ctx.as_ref()?.scopes.iter().rev().find_map(|s| s.get(name).cloned())
    }

    // --- funciones ---
    /// Un registro, un caso de una enumeración o una lista de ellos: se miran como si los hiciera una función. De las demás
    /// constantes ya está mirado todo (`constantes.rs`).
    fn check_const(&mut self, c: &'a Constante) {
        let hay = self.errores.len();
        if !constantes::es_compuesta(&c.tipo) {
            return;
        }
        self.check_type_node(&c.tipo, c.tipo.pos, false, false);
        if self.errores.len() > hay {
            return;
        }
        if let Some(x) = self.no_va_en_constante(&c.tipo, &mut vec![]) {
            self.err("E0713", "valor_de_constante", constantes::no_es_constante(&x), c.tipo.pos);
            return;
        }
        let pide = Some(from_node(&c.tipo));
        let mut ctx = FnCtx::new(&c.nombre, &[("alloc".into(), c.pos)], from_node(&c.tipo));
        ctx.constante = true;
        self.ctx = Some(ctx);
        self.se_espera(&c.valor, &pide);
        let t = self.expr(&c.valor, true, false);
        self.expect_type(&pide, &t, c.valor.pos, &format!("'{}'", c.nombre));
        self.literales(&c.valor, &pide, false);
        if self.errores.len() == hay {
            self.datos_de_constante(&c.valor, &mut HashSet::new());
        }
        self.ctx = None;
    }

    /// E0713 si un caso de una enumeración lleva algo de un tipo que no puede ir en una constante, o si eso no es un caso.
    /// `vistos`: los ya mirados, que se dicen una vez.
    fn datos_de_constante<'e>(&mut self, e: &'e Expr, vistos: &mut HashSet<(&'e str, &'e str)>) {
        match &e.k {
            ExprK::List(v) => v.iter().for_each(|x| self.datos_de_constante(x, vistos)),
            ExprK::RecordLit { campos, .. } => campos.iter().for_each(|c| self.datos_de_constante(&c.1, vistos)),
            _ => {
                let Some((en, nombre, args)) = e.con_datos() else { return };
                if !en.is_empty() && !self.enums.contains_key(en) {
                    let d = constantes::no_se_calcula(e.pos);
                    self.err_con(d.codigo, d.tipo, d.mensaje, d.pos, d.arreglos);
                    return;
                }
                if vistos.insert((en, nombre)) && let Some(x) = self.no_va_en_caso(en, nombre) {
                    self.err("E0713", "valor_de_constante", constantes::no_es_constante(&x), e.pos);
                    return;
                }
                args.iter().for_each(|a| self.datos_de_constante(&a.expr, vistos));
            }
        }
    }

    /// Lo primero que lleva un caso y no puede ir en una constante.
    fn no_va_en_caso(&self, en: &str, nombre: &str) -> Option<Tipo> {
        let suya = self.prog.items.iter().find_map(|i| if let Item::Enum(e) = i && e.nombre == en { Some(e) } else { None })?;
        let caso = suya.variantes.iter().find(|v| v.nombre == nombre)?;
        caso.campos.iter().find_map(|c| self.no_va_en_constante(&c.tipo, &mut vec![]))
    }

    /// Lo primero de un tipo que no puede ir en una constante.
    fn no_va_en_constante(&self, t: &Tipo, dentro: &mut Vec<String>) -> Option<Tipo> {
        if es_entero(&t.nombre) || ["F32", "F64", "Bool", "Text"].contains(&t.nombre.as_str()) || dentro.contains(&t.nombre) {
            return None;
        }
        if ["List", "Array", "Option", "Result"].contains(&t.nombre.as_str()) {
            let suyos = if t.nombre == "Array" { 1 } else { t.args.len() };
            return t.args[..suyos].iter().find_map(|x| self.no_va_en_constante(x, dentro));
        }
        if t.args.is_empty() && self.enums.contains_key(&t.nombre) {
            return None;
        }
        let Some(r) = self.records.get(&t.nombre).filter(|_| t.args.is_empty()) else { return Some(t.clone()) };
        dentro.push(t.nombre.clone());
        r.campos.iter().find_map(|c| self.no_va_en_constante(&c.tipo, dentro))
    }

    fn check_fn(&mut self, f: &'a Funcion) {
        let errores = self.errores.len();
        self.ctx = Some(FnCtx::new(&f.nombre, &f.efectos, from_node(&f.ret)));
        self.check_efectos(f);
        self.check_firma_publica(f);
        self.check_cuerpo(f, errores);
    }

    pub(crate) fn check_efectos(&mut self, f: &Funcion) {
        for (e, pos) in &f.efectos {
            if !KNOWN_EFFECTS.contains(&e.as_str()) {
                let mut k = KNOWN_EFFECTS.to_vec();
                k.sort();
                self.err("E0203", "efecto_desconocido", format!("efecto desconocido '{e}'; los efectos son: {}", k.join(", ")), *pos);
            }
        }
    }

    /// `errores`: cuántos había antes de mirar esta función.
    pub(crate) fn check_cuerpo(&mut self, f: &Funcion, errores: usize) {
        let antes = (self.errores.len(), self.avisos.len());
        self.check_type_node(&f.ret, f.pos, false, false);
        if Self::has_key(&Some(from_node(&f.ret))) {
            self.err_con("E0304", "llave_devuelta",
                         format!("'{}' no puede devolver una llave: las llaves solo bajan, de main a quien las usa", f.nombre), f.pos,
                         vec![Arreglo::nuevo("pasar_como_parametro",
                                             "pasa la llave como parámetro a la función que la usa; si hay que limitarla, usa restrict allí")]);
        }
        // Regiones (F3.3): cada una que se usa está declarada tras el nombre.
        let declaradas: Vec<&str> = f.regiones.iter().map(|(r, _)| r.as_str()).collect();
        let mut regiones_bien = true;
        for r in f.params.iter().filter_map(|p| p.region.as_ref().map(|r| (r, p.pos))).chain(f.ret_region.as_ref().map(|r| (r, f.pos))) {
            if !declaradas.contains(&r.0.as_str()) {
                regiones_bien = false;
                self.err_con("E0508", "region_desconocida", format!("la región '{} no está declarada en '{}'", r.0, f.nombre), r.1,
                             vec![Arreglo::nuevo("declarar_region", format!("escribe fn {}['{}](...)", f.nombre, r.0))]);
            }
        }
        self.ctx().ret_region = f.ret_region.clone();
        self.ctx().region_mal = !regiones_bien;
        // Un tamaño se lee como un U64 que no cambia.
        for n in &f.tamanos {
            let mut v = self.nueva_var(n, false, Modo::Own, Some(ty("U64")));
            v.viene = Viene::Parametro;
            self.declare(v);
        }
        let mut seen = HashSet::new();
        for p in &f.params {
            self.check_type_node(&p.tipo, p.pos, false, false);
            if !seen.insert(p.nombre.clone()) {
                self.err("E0102", "nombre_duplicado", format!("parámetro '{}' repetido", p.nombre), p.pos);
            }
            let mut v = self.nueva_var(&p.nombre, p.modo == Modo::Mut, p.modo, Some(from_node(&p.tipo)));
            v.viene = Viene::Parametro;
            // Un recurso que se recibe entero se cierra aquí, o se entrega a quien lo cierre.
            if p.modo == Modo::Own {
                self.puede_cerrar(&v.ty.clone(), p.pos);
            }
            if p.region.is_some() && p.region == f.ret_region {
                self.ctx().region_params.push(v.uid);
            }
            self.declare(v);
        }
        for r in &f.requires {
            self.contract(&r.expr, false);
        }
        for e in &f.ensures {
            self.contract(&e.expr, true);
        }
        if f.publica && f.doc.is_empty() {
            let d = self.diag("W0301", "falta_documentacion",
                              format!("'{}' es pública y no dice para qué sirve: añade un comentario /// encima", f.nombre), f.pos,
                              vec![Arreglo::nuevo("documentar", "añade /// con una frase sobre qué hace")]);
            self.avisos.push(d);
        }
        let ret = Some(self.ctx().ret.clone());
        if let Some(cola) = &f.cuerpo.cola {
            self.se_espera(cola, &ret);
        }
        self.ctx().entrega.clear();
        let (t, div) = if self.ctx().ret_region.is_some() { self.bloque_prestado(&f.cuerpo) } else { self.block(&f.cuerpo, true, true) };
        if self.sabe_mas() {
            // Como si estuviera escrito en su `let`.
            self.errores.truncate(antes.0);
            self.avisos.truncate(antes.1);
            self.ctx = Some(FnCtx::new(&f.nombre, &f.efectos, from_node(&f.ret)));
            return self.check_cuerpo(f, errores);
        }
        self.ensures_entregado();
        if ret.as_ref().unwrap().name != "()" && !div && f.cuerpo.cola.is_none() {
            let sobra = matches!(f.cuerpo.stmts.last(), Some(Stmt::Expr { expr, .. }) if self.da_algo(expr));
            self.err_con("E0706", "falta_retorno",
                         format!("'{}' debe devolver {} y su cuerpo no termina en un valor", f.nombre, rep(&ret)), f.pos, self.sin_final(&ret, sobra));
        } else if let Some(cola) = &f.cuerpo.cola {
            self.espera_que_de(&ret, &t, cola.pos, false);
            self.literales(cola, &ret, false);
        }
        // Con errores, lo que falta por arreglar puede usarlo.
        let bien = self.errores.len() == errores;
        for (e, pos) in f.efectos.iter().filter(|_| bien) {
            // Una genérica declara `extern` por los recursos que le pueden dar, aunque ella no llame a C.
            if e == "extern" && !f.tipos.is_empty() {
                continue;
            }
            if KNOWN_EFFECTS.contains(&e.as_str()) && !self.ctx().used.contains(e) {
                let d = self.diag("W0201", "efecto_sin_usar",
                                  format!("'{}' declara '{e}' pero no lo usa: quítalo para pedir menos permisos", f.nombre), *pos,
                                  vec![Arreglo::nuevo("quitar_efecto", format!("borra '{e}' de effects"))]);
                self.avisos.push(d);
            }
        }
        if bien && self.tope.is_none() {
            for (pos, que) in std::mem::take(&mut self.ctx().sobran) {
                let (mensaje, arreglo) = que.dice();
                let d = self.diag("W0204", "caso_de_sobra", mensaje.into(), pos, vec![Arreglo::nuevo("quitar_caso", arreglo)]);
                self.avisos.push(d);
            }
            for x in sobra::sobra(f) {
                let (codigo, tipo, arreglo) = if x.entera { ("W0202", "variable_sin_usar", "quitar_variable") } else { ("W0203", "mut_de_mas", "quitar_mut") };
                let d = self.diag(codigo, tipo, x.mensaje, x.pos, vec![Arreglo::nuevo(arreglo, x.arreglo)]);
                self.avisos.push(d);
            }
            self.copias_de_mas(f);
        }
        self.ctx = None;
    }

    fn contract(&mut self, e: &Expr, allow_result: bool) {
        let saved = self.ctx().in_contract;
        self.ctx().in_contract = true;
        self.push();
        if allow_result {
            let ret = Some(self.ctx().ret.clone());
            let mut v = self.nueva_var("result", false, Modo::Ref, ret);
            v.viene = Viene::Fija;
            self.declare(v);
        }
        self.ctx().al_salir = allow_result;
        let t = self.expr(e, false, false);
        self.ctx().al_salir = false;
        self.pop();
        self.ctx().in_contract = saved;
        self.expect_type(&Some(ty("Bool")), &t, e.pos, "un contrato");
    }

    /// E0501: un `ensures` se mira al salir, y para entonces un parámetro que entrega el cuerpo ya no existe.
    fn ensures_entregado(&mut self) {
        let mut dichas = HashSet::new();
        for (v, pos) in std::mem::take(&mut self.ctx().lee_al_salir) {
            if self.ctx().entrega.contains(&v.uid) && dichas.insert(v.uid) {
                self.err_con("E0501", "uso_tras_mover", format!("el cuerpo entrega '{}', y un ensures se mira al salir, cuando ya no existe", v.name), pos,
                             vec![Arreglo::nuevo("guardar_al_entrar", format!("lee lo de antes, con old(…): vale lo que se copia solo, como un número o el largo de '{}'", v.name)),
                                  Arreglo::nuevo("copiar", format!("o entrega una copia en el cuerpo: {}.copy()", v.name))]);
            }
        }
    }

    fn check_pure_expr(&mut self, r: &Refinado) {
        let antes = (self.errores.len(), self.avisos.len());
        self.ctx = Some(FnCtx::new(&format!("<predicado de {}>", r.nombre), &[], ty("()")));
        self.ctx().in_contract = true;
        let mut v = self.nueva_var("value", false, Modo::Own, Some(from_node(&r.base)));
        v.viene = Viene::Fija;
        self.declare(v);
        let t = self.expr(&r.pred, false, false);
        self.expect_type(&Some(ty("Bool")), &t, r.pred.pos, "la condición del tipo");
        self.ctx = None;
        if self.sabe_mas() {
            self.errores.truncate(antes.0);
            self.avisos.truncate(antes.1);
            self.check_pure_expr(r);
        }
    }

    // --- bloques ---
    /// Devuelve (tipo, diverge).
    pub(crate) fn block(&mut self, b: &Bloque, consume: bool, ret_ctx: bool) -> (T, bool) {
        let (t, div) = self.por_partes(b, |c, x| {
            let t = c.expr(x, consume, ret_ctx);
            c.apunta_lo_que_mira(x);
            t
        });
        (if b.cola.is_none() && !div { Some(ty("()")) } else { t }, div)
    }

    /// Las sentencias de un bloque y lo que vale, que lo mira `cola`.
    pub(crate) fn por_partes(&mut self, b: &Bloque, cola: impl FnOnce(&mut Self, &Expr) -> T) -> (T, bool) {
        self.push();
        let mut usos = self.abre_usos(b);
        let mut div = false;
        for (k, s) in b.stmts.iter().enumerate() {
            self.llega_a(&mut usos, b, k);
            div |= self.stmt(s);
            self.estrena(&mut usos, b, k);
        }
        self.llega_a(&mut usos, b, b.stmts.len());
        let t = b.cola.as_ref().and_then(|c| cola(self, c));
        self.vuelven(&usos.de_fuera);
        self.pop();
        (t, div || b.cola.as_ref().is_some_and(|c| c.sale()))
    }

    fn stmt(&mut self, s: &Stmt) -> bool {
        if self.tope.is_some_and(|t| self.errores.len() > t) {
            return false;
        }
        match s {
            Stmt::Let { nombre, mutable, ann, valor, pos } => {
                // Una vista se puede guardar en una variable: la variable pasa a ser vista de lo mismo.
                // Para cambiarla hace falta que sea propia: se saca de donde esté, si se puede. Un texto lleva su cabecera.
                let sale = *mutable && matches!(&valor.k, ExprK::Var(n) if self.lookup(n).is_some_and(|v| v.saca.is_some() && self.base_of(&v.ty).is_some_and(|b| b.name != "Text")));
                let vista = if sale || valor.es_fija() { None } else { self.vista_de(valor) };
                let antes = std::mem::replace(&mut self.ctx().ref_ok, matches!(valor.k, ExprK::Ref(_)));
                if let Some(t) = self.sabidos.get(pos) {
                    ann.get_or_init(|| a_nodo(t, *pos));
                }
                let ann = ann.get();
                let pide = ann.map(from_node);
                let array = self.es_array(&pide);
                self.se_espera(valor, &pide);
                let t = match &valor.k {
                    ExprK::Method { recv, nombre: m, .. } if array.is_none() && m == "fill" && matches!(&recv.k, ExprK::Var(b) if b == "Array") => {
                        self.err("E0901", "tipo_sin_resolver", format!("Array.fill necesita el tipo escrito: let {nombre}: Array[U64, 8] = Array.fill(0);"), valor.pos);
                        self.expr(valor, false, false)
                    }
                    _ => self.expr(valor, vista.is_none(), false),
                };
                self.ctx().ref_ok = antes;
                let mut annt = None;
                if let Some(a) = ann {
                    if !self.sabidos.contains_key(pos) {
                        self.check_type_node(a, *pos, false, false);
                    }
                    annt = Some(from_node(a));
                    self.expect_type(&annt, &t, valor.pos, &format!("'{nombre}'"));
                    self.literales(valor, &annt, false);
                }
                let efectivo = if annt.is_some() { &annt } else { &t };
                if matches!(efectivo, Some(x) if x.name == "Key") && *mutable {
                    self.err("E0303", "llave_mutable", "una llave no puede ser mutable", *pos);
                }
                let ty_var = if annt.is_some() { annt } else if es_intlit(&t) { Some(ty("I64")) } else if es_floatlit(&t) { Some(ty("F64")) } else { generico::fijar(t) };
                let mut v = self.nueva_var(nombre, *mutable, Modo::Own, ty_var);
                v.sabido = self.sabidos.contains_key(pos);
                v.por_saber = Some(*pos).filter(|_| v.ty.is_some() && le_falta(&v.ty) && nombre != HAY);
                v.nace = v.ty.clone();
                if let Some(o) = vista {
                    v.vista = true;
                    v.puntero = self.es_puntero(valor, &v.ty);
                    if v.puntero && *mutable {
                        // El analizador escribe así el `mut x` de un `let Some(mut x) = …`.
                        let de_patron = if let ExprK::Var(n) = &valor.k { self.lookup(n).filter(|w| w.dentro && n == nombre) } else { None };
                        let mut arreglos = vec![Arreglo::nuevo("copiar", "guarda una copia con .copy() y cámbiala")];
                        if let Some(v) = de_patron {
                            arreglos.extend(self.para_cambiar(&v));
                        }
                        self.err_con("E0401", "asignacion_inmutable", format!("'{nombre}' mira algo prestado, y por ahí solo se lee: no puede ser mut"), *pos, arreglos);
                    }
                    v.origenes = o;
                    v.sitios = self.sitios_de(valor);
                }
                self.declare(v);
                false
            }
            Stmt::Alias { nombre, lugar, .. } => {
                let t = self.expr(lugar, false, false);
                if t.is_some() {
                    self.se_presta_con_mut(lugar, "let … = mut");
                }
                let v = self.nueva_var(nombre, true, Modo::Mut, t);
                self.presta_a(lugar, nombre, v.uid);
                self.declare(v);
                false
            }
            Stmt::Abre { tipo, campos, valor, pos } => {
                self.x_abre(tipo, campos, valor, *pos);
                false
            }
            Stmt::Assign { destino: d @ Expr { k: ExprK::Var(n), .. }, valor: Expr { k: ExprK::Bin { der, .. }, .. }, .. } if n == HAY => {
                self.suma_en(d, der);
                false
            }
            Stmt::Assign { destino: Expr { k: ExprK::Var(n), .. }, valor: valor @ Expr { k: ExprK::Call { .. }, .. }, .. } if n == HAY => {
                let ExprK::Call { args, .. } = &valor.k else { unreachable!("lo mira el patrón") };
                let t = match args[0].expr.mayor() {
                    Some((cual, v)) => self.mayor_de(cual, v),
                    None => self.expr(valor, true, false),
                };
                self.es_lo_que_hay(t);
                false
            }
            Stmt::Assign { destino, valor, pos } => {
                let suya = if matches!(destino.k, ExprK::Var(_)) { None } else { Self::root_var(destino).and_then(|n| self.lookup(n)) };
                let suya = suya.filter(|v| !self.ctx().moved.contains(&v.uid));
                let (cambian, sitio) = self.assign_target(destino, es_a_medias(destino, valor), *pos);
                self.se_espera(valor, &sitio);
                let t = match &valor.k {
                    // Los elementos que no se copian sin más pasan de una lista a la otra, que se entrega.
                    ExprK::Bin { op, izq, der } if op == "+" && es_a_medias(destino, valor) && self.lleva_memoria(&sitio) => self.x_bin(op, izq, der, valor.pos, true),
                    _ => self.expr(valor, true, false),
                };
                // El valor se calcula antes que los índices del destino.
                if !self.is_copy(&t) {
                    let mira = self.lo_que_mira(valor);
                    if let Some(u) = cambian.into_iter().find(|u| mira.contains(u)) {
                        self.cambia_a_medias(u, *pos);
                    }
                }
                // El valor puede haberse llevado aquello en lo que se escribe.
                if let Some(v) = suya {
                    self.check_not_moved(&v, Self::root_pos(destino));
                }
                // Lo que había en el destino se tira.
                self.puede_cerrar(&t, *pos);
                self.aprende(destino, &t, false);
                if let ExprK::Var(n) = &destino.k
                    && let Some(v) = self.lookup(n) {
                        let habia = self.errores.len();
                        self.expect_type(&v.ty, &t, valor.pos, &format!("'{}'", v.name));
                        self.de_donde_sale(destino, habia, &v.ty);
                        self.literales(valor, &v.ty, false);
                        self.ctx().moved.remove(&v.uid);
                    }
                if !matches!(destino.k, ExprK::Var(_)) && !self.check_destino_generico(destino, valor, &t) {
                    self.expect_type(&sitio, &t, valor.pos, &format!("'{}'", pacto_sintaxis::fmt_expr(destino)));
                    self.literales(valor, &sitio, false);
                }
                false
            }
            Stmt::Return { valor, pos } => {
                if self.ctx().in_contract {
                    self.err("E0202", "efecto_en_contrato", "return no se permite aquí", *pos);
                }
                let ret = Some(self.ctx().ret.clone());
                if let Some(v) = valor {
                    self.se_espera(v, &ret);
                    let t = if self.ctx().ret_region.is_some() { self.devolver_prestado(v) } else { self.expr(v, true, true) };
                    self.espera_que_de(&ret, &t, v.pos, true);
                    self.literales(v, &ret, false);
                } else if ret.as_ref().unwrap().name != "()" {
                    let arreglos = self.vuelve_sin_nada(&ret);
                    self.err_con("E0706", "falta_retorno", format!("return sin valor en una función que devuelve {}", rep(&ret)), *pos, arreglos);
                }
                true
            }
            // Lo que mira un `let` que va detrás de otra condición no entrega nada (`en_condicion`).
            Stmt::Sale { a: Salto::SiNo, .. } => true,
            Stmt::Sale { a, pos } => {
                let sigue = *a == Salto::Sigue;
                let c = self.ctx();
                let entregado = c.moved.clone();
                match c.bucles.last_mut() {
                    Some(b) if sigue => b.siguen.push(entregado),
                    Some(b) => b.salen.push(entregado),
                    None => {
                        let que = if sigue { "continue" } else { "break" };
                        self.err("E0710", "fuera_de_bucle", format!("{que} solo vale dentro de un while o un for"), *pos);
                    }
                }
                true
            }
            Stmt::Expr { expr, .. } => {
                descarta(expr, &mut self.descartados);
                self.expr(expr, true, false);
                expr.sale()
            }
        }
    }
}
