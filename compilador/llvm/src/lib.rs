//! `pacto-llvm`: de la MIR a LLVM IR en texto. No enlaza LLVM: `pacto build` da el `.ll` a `clang -O2`.
//!
//! Antiobjetivo: nada de comportamiento indefinido. No se usa `nsw`, `nuw`, `inbounds` ni `fast-math`; cada
//! desbordamiento se comprueba con `llvm.*.with.overflow` y cada índice con una comparación, antes de la operación.

mod checks;
mod cortos;
mod cuerpo;
mod externo;
mod funcion;
mod tipos;
pub mod trozos;

use cuerpo::Cuerpo;
use pacto_comprobar::tipos::{LLAMADAS, LLAMADAS_EN_WASM};
use pacto_mir::{Fijo, Mir, TN};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Destino {
    X86_64,
    Aarch64,
    /// WebAssembly con WASI (preview 1): un `.wasm` que corre en wasmtime, en node o en un navegador con WASI.
    Wasm32,
    /// PowerPC de 32 bits, big-endian. Rust no conoce AmigaOS 4 ni MorphOS: su apoyo es `rt/ppc/apoyo.c`. El de Linux es
    /// para probar lo mismo con `qemu-ppc`.
    AmigaOs4,
    MorphOs,
    PpcLinux,
}

impl Destino {
    pub fn es_ppc(self) -> bool {
        matches!(self, Destino::AmigaOs4 | Destino::MorphOs | Destino::PpcLinux)
    }

    pub fn triple(self) -> &'static str {
        match self {
            Destino::X86_64 => "x86_64-unknown-linux-gnu",
            Destino::Aarch64 => "aarch64-unknown-linux-gnu",
            Destino::Wasm32 => "wasm32-unknown-wasip1",
            // LLVM no tiene los dos Amigas, pero llaman a las funciones igual que Linux (la ABI de System V).
            Destino::AmigaOs4 | Destino::MorphOs | Destino::PpcLinux => "powerpc-unknown-linux-gnu",
        }
    }

    /// El nombre del destino para cargo y rustup (la carpeta de `target/`).
    pub fn de_cargo(self) -> &'static str {
        match self {
            Destino::Wasm32 => "wasm32-wasip1",
            d => d.triple(),
        }
    }

    /// Cómo se llama en la orden y en `pacto.toml`.
    pub fn nombre(self) -> &'static str {
        match self {
            Destino::X86_64 => "x86_64",
            Destino::Aarch64 => "aarch64",
            Destino::Wasm32 => "wasm32-wasip1",
            Destino::AmigaOs4 => "amigaos4",
            Destino::MorphOs => "morphos",
            Destino::PpcLinux => "powerpc",
        }
    }

    pub fn de_nombre(n: &str) -> Option<Destino> {
        match n {
            "x86_64" | "x86-64" => Some(Destino::X86_64),
            "aarch64" | "arm64" => Some(Destino::Aarch64),
            "wasm32-wasip1" | "wasm32" | "wasm" | "wasi" => Some(Destino::Wasm32),
            "amigaos4" | "os4" => Some(Destino::AmigaOs4),
            "morphos" => Some(Destino::MorphOs),
            "powerpc" | "ppc" => Some(Destino::PpcLinux),
            _ => None,
        }
    }

    /// La arquitectura en la que corre este compilador (para el destino por defecto).
    pub fn nativo() -> Destino {
        if cfg!(target_arch = "aarch64") { Destino::Aarch64 } else { Destino::X86_64 }
    }

    fn disposicion(self) -> &'static str {
        match self {
            Destino::X86_64 => "e-m:e-p270:32:32-p271:32:32-p272:64:64-i64:64-i128:128-f80:128-n8:16:32:64-S128",
            Destino::Aarch64 => "e-m:e-i8:8:32-i16:16:32-i64:64-i128:128-n32:64-S128-Fn32",
            Destino::Wasm32 => "e-m:e-p:32:32-p10:8:8-p20:8:8-i64:64-i128:128-n32:64-S128-ni:1:10:20",
            Destino::AmigaOs4 | Destino::MorphOs | Destino::PpcLinux => "E-m:e-p:32:32-Fn32-i64:64-n32",
        }
    }
}

/// El estado del módulo: tipos con nombre, cadenas fijas y funciones de ayuda ya escritas.
pub(crate) struct Gen<'m> {
    pub prog: &'m pacto_mir::TPrograma,
    pub tipos_def: BTreeMap<String, String>,
    pub ayudantes: String,
    pub hechos: HashSet<String>,
    cadenas: HashMap<Vec<u8>, usize>,
    /// Los `Array` de números escritos que no cambian: su tipo y sus valores.
    tablas: HashMap<String, usize>,
    /// Las constantes que son una lista, un registro o un caso y ya están puestas. De una lista, dónde están sus elementos y cuántos son.
    fijas: HashMap<usize, Option<(String, usize)>>,
    pub globales: String,
    pub intrinsecos: BTreeSet<String>,
    /// Las funciones de C que se llaman (F7): símbolo y declaración.
    pub externas: BTreeMap<String, String>,
    /// Cuántas llamadas anidadas caben (R0009).
    pub llamadas: usize,
}

impl<'m> Gen<'m> {
    /// El sitio de una tabla que no cambia (`[4 x i8] [i8 1, …]`). Dos iguales son la misma.
    pub fn tabla(&mut self, t: String) -> String {
        let n = self.tablas.len();
        let i = *self.tablas.entry(t.clone()).or_insert(n);
        if i == n {
            self.globales += &format!("@t.{i} = private unnamed_addr constant {t}\n");
        }
        format!("@t.{i}")
    }

    /// Lo que lleva una lista que no cambia, en el programa: dónde está.
    pub fn tabla_de(&mut self, el: &TN, son: &[Fijo]) -> String {
        if son.is_empty() {
            return "null".into();
        }
        let (t, x) = self.iguales(el, son);
        self.tabla(format!("{t} {x}"))
    }

    /// Unos valores seguidos, todos de tipo `el`, y de qué tipo son juntos: un Array, o una estructura si alguno cambia el suyo.
    fn iguales(&mut self, el: &TN, son: &[Fijo]) -> (String, String) {
        let (tipos, valores, cambia) = self.seguidos(son.iter().map(|x| (el, x)));
        if cambia { (format!("{{ {tipos} }}"), format!("{{ {valores} }}")) } else { (format!("[{} x {}]", son.len(), self.ty(el)), format!("[{valores}]")) }
    }

    /// Unos valores que no cambian: sus tipos, ellos con su tipo delante, y si alguno es de otro tipo que el suyo.
    fn seguidos<'a>(&mut self, son: impl Iterator<Item = (&'a TN, &'a Fijo)>) -> (String, String, bool) {
        let (mut tipos, mut valores, mut cambia) = (Vec::new(), Vec::new(), false);
        for (t, x) in son {
            let (lt, v) = self.fijo(t, x);
            cambia |= lt != self.ty(t);
            valores.push(format!("{lt} {v}"));
            tipos.push(lt);
        }
        (tipos.join(", "), valores.join(", "), cambia)
    }

    /// Un valor de tipo `t` que no cambia, y su tipo de LLVM. Un caso con datos lleva otro que ocupa lo mismo, con sus campos en
    /// lugar de la carga, y lo que lo tiene dentro también: la dirección es lo único que se usa de ellos.
    fn fijo(&mut self, t: &TN, x: &Fijo) -> (String, String) {
        match (x, self.norm(t)) {
            (Fijo::Lista(v), TN::Array(el, _)) => self.iguales(&el, v),
            (Fijo::Registro(v), TN::Rec(n)) => {
                let campos = &self.prog.registro(&n).to_vec();
                let (tipos, valores, cambia) = self.seguidos(campos.iter().map(|c| &c.1).zip(v));
                (if cambia { format!("{{ {tipos} }}") } else { self.ty(t) }, format!("{{ {valores} }}"))
            }
            (Fijo::Caso(k, v), e) if !v.is_empty() => {
                let campos = self.variantes(&e)[*k].1.clone();
                let sobra = self.palabras_carga(&e) * 8 - self.prog.tam_juntos(&campos).0;
                let (tipos, valores, _) = self.seguidos(campos.iter().zip(v));
                // `[0 x i64]` no ocupa, pero pone lo que le sigue donde empieza la carga.
                (format!("{{ i32, [0 x i64], {{ {tipos} }}, [{sobra} x i8] }}"),
                 format!("{{ i32 {k}, [0 x i64] zeroinitializer, {{ {tipos} }} {{ {valores} }}, [{sobra} x i8] zeroinitializer }}"))
            }
            _ => (self.ty(t), self.suelto(t, x)),
        }
    }

    /// Lo de `fijo` que no cambia de tipo. Un texto y una lista llevan `cap` 0: su memoria es del programa.
    fn suelto(&mut self, t: &TN, x: &Fijo) -> String {
        match (x, self.norm(t)) {
            (Fijo::Int(v), _) => Gen::constante(*v, self.entero(t).expect("un entero")),
            (Fijo::Float(x), _) => format!("0x{:016X}", x.to_bits()),
            (Fijo::Bool(b), _) => b.to_string(),
            (Fijo::Texto(s), _) if s.is_empty() => "zeroinitializer".into(),
            (Fijo::Texto(s), _) => {
                let (p, l) = self.cad(s.as_bytes());
                format!("{{ ptr {p}, i64 {l}, i64 0 }}")
            }
            (Fijo::Lista(v), TN::List(el)) => format!("{{ ptr {}, i64 {}, i64 0 }}", self.tabla_de(&el, v), v.len()),
            (Fijo::Caso(k, _), t) => match self.palabras_carga(&t) {
                0 => format!("{{ i32 {k} }}"),
                n => format!("{{ i32 {k}, [{n} x i64] zeroinitializer }}"),
            },
            (x, t) => unreachable!("{x:?} no es {t:?}"),
        }
    }

    /// Una constante que es una lista, un registro o un caso: `@l.N`. De una lista, da dónde están sus elementos y cuántos son.
    pub fn fija(&mut self, k: usize) -> Option<(String, usize)> {
        if let Some(t) = self.fijas.get(&k) {
            return t.clone();
        }
        let f = &self.prog.fijas[k];
        let ((t, vale), da) = match (&f.vale, &f.ty) {
            (Fijo::Lista(v), TN::List(el)) => {
                let t = self.tabla_de(el, v);
                (("%vec".into(), format!("{{ ptr {t}, i64 {}, i64 0 }}", v.len())), Some((t, v.len())))
            }
            (x, t) => (self.fijo(t, x), None),
        };
        self.globales += &format!("@l.{k} = private unnamed_addr constant {t} {vale}\n");
        self.fijas.insert(k, da.clone());
        da
    }

    /// Una cadena fija en el módulo: (nombre del global, longitud en bytes).
    pub fn cad(&mut self, b: &[u8]) -> (String, usize) {
        let n = self.cadenas.len();
        let i = *self.cadenas.entry(b.to_vec()).or_insert(n);
        if i == n {
            let mut s = String::new();
            for &c in b {
                if c.is_ascii_graphic() && c != b'"' && c != b'\\' || c == b' ' {
                    s.push(c as char);
                } else {
                    s += &format!("\\{c:02X}");
                }
            }
            self.globales += &format!("@s.{i} = private unnamed_addr constant [{} x i8] c\"{s}\"\n", b.len());
        }
        (format!("@s.{i}"), b.len())
    }

    /// `ptr @s.N, i64 LEN` para pasar una cadena fija a pacto-rt.
    pub fn cad_args(&mut self, s: &str) -> String {
        let (n, l) = self.cad(s.as_bytes());
        format!("ptr {n}, i64 {l}")
    }
}

pub(crate) const DECLARACIONES: &str = r#"
%vec = type { ptr, i64, i64 }

declare ptr @pacto_reserva(i64)
declare void @pacto_libera(ptr)
declare void @free(ptr)
@pacto_vivas = external global i64
declare void @pacto_lista_crece(ptr, i64)
declare void @pacto_lista_junta(ptr, ptr, ptr, i64)
declare void @pacto_lista_anade(ptr, ptr, i64)
declare void @pacto_lista_trozo(ptr, ptr, i64, i64)
declare void @pacto_texto_lit(ptr, ptr, i64)
declare void @pacto_texto_copia(ptr, ptr)
declare void @pacto_texto_concat(ptr, ptr, ptr)
declare void @pacto_texto_con_sitio(ptr, i64)
declare void @pacto_texto_empuja(ptr, ptr, i64)
declare void @pacto_texto_empuja_t(ptr, ptr)
declare void @pacto_texto_empuja_entero(ptr, i64, i32)
declare void @pacto_texto_empuja_flotante(ptr, double, i32)
declare void @pacto_texto_con_decimales(ptr, double, i64)
declare void @pacto_texto_en_base(ptr, i64, i32, i32)
declare void @pacto_texto_ajusta(ptr, i64, i32)
declare double @llvm.sqrt.f64(double)
declare float @llvm.sqrt.f32(float)
declare double @llvm.fabs.f64(double)
declare float @llvm.fabs.f32(float)
declare void @llvm.memcpy.p0.p0.i64(ptr, ptr, i64, i1)
declare void @llvm.memmove.p0.p0.i64(ptr, ptr, i64, i1)
declare void @llvm.memset.p0.i64(ptr, i8, i64, i1)
declare i64 @pacto_texto_len_chars(ptr)
declare i32 @pacto_texto_cmp(ptr, ptr)
declare i32 @memcmp(ptr, ptr, i64)
declare i32 @pacto_texto_contains(ptr, ptr)
declare i32 @pacto_texto_starts_with(ptr, ptr)
declare i32 @pacto_texto_ends_with(ptr, ptr)
declare void @pacto_texto_trim(ptr, ptr)
declare void @pacto_texto_upper(ptr, ptr)
declare void @pacto_texto_lower(ptr, ptr)
declare void @pacto_texto_join(ptr, ptr, ptr)
declare void @pacto_texto_split(ptr, ptr, ptr, i32, i32, ptr, i64)
declare void @pacto_texto_lines(ptr, ptr)
declare i32 @pacto_texto_entero(ptr, ptr, i32, i32)
declare i32 @pacto_texto_parse_float(ptr, ptr)
declare void @pacto_print(ptr)
declare void @pacto_print_entero(i64, i32)
declare void @pacto_print_flotante(double, i32)
declare void @pacto_print_bool(i32)
declare void @pacto_a_errores(i32)
declare i32 @pacto_read_line(ptr)
declare i32 @pacto_restrict_run(i32, ptr, i32, i32, ptr, i64)
declare i32 @pacto_run(i32, ptr, ptr, ptr, ptr, ptr, ptr)
declare i32 @pacto_restrict_listen(i32, i64, i32, i32, ptr, i64)
declare i32 @pacto_listen(i32, i64, ptr)
declare i32 @pacto_send(i64, ptr, ptr)
declare void @pacto_wait(i64, ptr)
declare void @pacto_close(i64)
declare i64 @pacto_now_ms()
declare i32 @pacto_restrict(i32, ptr, i32, i32, ptr, i64)
declare i32 @pacto_read_text(i32, ptr, ptr, ptr)
declare i32 @pacto_read_bytes(i32, ptr, ptr, ptr)
declare i32 @pacto_write_text(i32, ptr, ptr, ptr)
declare i32 @pacto_list(i32, ptr, ptr, ptr)
declare void @pacto_trampa(ptr, i64, ptr, i32, i32, ptr, i64) #0
declare void @pacto_trampa_fija(ptr, i64, ptr, i64, i32, i32, ptr, i64) #0
declare void @pacto_trampa_desborde(i64, i64, i32, i32, i32, i32, ptr, i64) #0
declare void @pacto_trampa_recursion(ptr, i64, i64, i32, i32, ptr, i64) #0
declare void @pacto_error_main(ptr) #1
declare void @pacto_salir(i32) #1
declare i32 @pacto_en_su_pila(ptr, i32, ptr)
declare i32 @pacto_arranque(i32, ptr, ptr, i64, ptr, i64)
declare void @pacto_opciones(ptr)
declare void @pacto_sin_opciones()
declare void @pacto_par(ptr, ptr, i64, i64)
declare void @pacto_fichero(i32, ptr, i64, ptr, i64)
declare i32 @pacto_negada(ptr, i64)
declare i32 @pacto_texto_con_cero(ptr, ptr)
declare i32 @pacto_texto_de_c(ptr, ptr)
declare void @pacto_texto_bytes(ptr, ptr)
declare void @pacto_texto_bytes_suyos(ptr, ptr)
declare i32 @pacto_bytes_utf8(ptr, ptr)
declare i32 @pacto_bytes_utf8_suyos(ptr, ptr)
declare i32 @pacto_texto_de_c_n(ptr, i64, ptr)
declare i32 @pacto_ruta_c(i32, ptr, ptr, ptr)
@pacto.cero = private constant i64 0


attributes #0 = { cold noreturn nounwind }
attributes #1 = { noreturn nounwind }
; Quien reserva más de una página de pila las toca todas: así no se salta la guarda que hay al final.
attributes #2 = { "probe-stack"="inline-asm" }
"#;

/// El `.ll` de un programa: sus funciones, sus ayudantes y `main`, que arranca pacto-rt y llama a la `main` de Pacto.
/// Libera en línea: descuenta la reserva de `pacto_vivas` y llama a `free`.
const SUELTA: &str = "@pacto.prof = internal global i64 0
define internal void @pacto.suelta(ptr %d) alwaysinline {
  %v = load i64, ptr @pacto_vivas
  %v1 = sub i64 %v, 1
  store i64 %v1, ptr @pacto_vivas
  call void @free(ptr %d)
  ret void
}
";

/// Si dos textos son iguales. Los largos se miran aquí: casi siempre basta con eso, y con un texto fijo LLVM quita la llamada.
/// Con cero bytes no se llama a `memcmp`: el puntero de un texto vacío puede ser nulo, y en los procesadores con AVX-512
/// tarda cien veces más.
const IGUALES: &str = "define internal i1 @pacto.iguales(ptr %a, ptr %b) #2 {
  %la = getelementptr %vec, ptr %a, i32 0, i32 1
  %na = load i64, ptr %la
  %lb = getelementptr %vec, ptr %b, i32 0, i32 1
  %nb = load i64, ptr %lb
  %mide = icmp eq i64 %na, %nb
  br i1 %mide, label %hay, label %no
hay:
  %cero = icmp eq i64 %na, 0
  br i1 %cero, label %si, label %mira
mira:
";
const IGUALES_MIRA: &str = "  %pa = load ptr, ptr %a
  %pb = load ptr, ptr %b
  %r = call i32 @memcmp(ptr %pa, ptr %pb, i64 %na)
";
/// En WASM y en PowerPC los largos de C son de 32 bits: lo mira pacto-rt.
const IGUALES_MIRA_EN_32: &str = "  %r = call i32 @pacto_texto_cmp(ptr %a, ptr %b)
";
const IGUALES_FIN: &str = "  %son = icmp eq i32 %r, 0
  ret i1 %son
si:
  ret i1 true
no:
  ret i1 false
}
";

/// Lo que da `hash()`. De un texto, el resumen FNV-1a de sus bytes; de un entero, sus 64 bits mezclados (SplitMix64); de un decimal,
/// los suyos como `F64`, con un solo cero y un solo `NaN`. Lo mismo hacen los intérpretes.
const RESUME: &str = "define internal i64 @pacto.resume(ptr %t) #2 {
entrada:
  %p = load ptr, ptr %t
  %ln = getelementptr %vec, ptr %t, i32 0, i32 1
  %n = load i64, ptr %ln
  br label %mira
mira:
  %i = phi i64 [ 0, %entrada ], [ %i1, %otro ]
  %h = phi i64 [ -3750763034362895579, %entrada ], [ %h2, %otro ]
  %mas = icmp ult i64 %i, %n
  br i1 %mas, label %otro, label %ya
otro:
  %pb = getelementptr i8, ptr %p, i64 %i
  %b = load i8, ptr %pb
  %b64 = zext i8 %b to i64
  %h1 = xor i64 %h, %b64
  %h2 = mul i64 %h1, 1099511628211
  %i1 = add i64 %i, 1
  br label %mira
ya:
  ret i64 %h
}
define internal i64 @pacto.mezcla(i64 %n) alwaysinline {
  %a = lshr i64 %n, 30
  %b = xor i64 %n, %a
  %c = mul i64 %b, -4658895280553007687
  %d = lshr i64 %c, 27
  %e = xor i64 %c, %d
  %f = mul i64 %e, -7723592293110705685
  %g = lshr i64 %f, 31
  %h = xor i64 %f, %g
  ret i64 %h
}
define internal i64 @pacto.mezcla_decimal(double %x) alwaysinline {
  %y = fadd double %x, 0.0
  %b = bitcast double %y to i64
  %no = fcmp uno double %y, 0.0
  %n = select i1 %no, i64 9221120237041090560, i64 %b
  %h = call i64 @pacto.mezcla(i64 %n)
  ret i64 %h
}
";

/// Con `par for`: cada hilo lleva su cuenta de llamadas anidadas, y la de reservas la lleva pacto-rt.
const SUELTA_HILOS: &str = "@pacto.prof = internal thread_local global i64 0
define internal void @pacto.suelta(ptr %d) alwaysinline {
  call void @pacto_libera(ptr %d)
  ret void
}
";

/// La línea de `pos` como la recibe el runtime: con el número de fichero en los bits altos (0 en el de entrada, así
/// que un programa de un fichero no cambia).
pub(crate) fn linea(pos: &pacto_sintaxis::Pos) -> u32 {
    pos.linea | (pos.fichero as u32) << 20
}

/// `otros`: (ruta, texto) de los demás ficheros del programa, por número desde 1.
pub fn generar(m: &Mir, fuente: &str, archivo: &str, otros: &[(String, String)], destino: Destino) -> String {
    let mut g = Gen {
        prog: &m.prog,
        tipos_def: BTreeMap::new(),
        ayudantes: String::new(),
        hechos: HashSet::new(),
        cadenas: HashMap::new(),
        tablas: HashMap::new(),
        fijas: HashMap::new(),
        globales: String::new(),
        intrinsecos: BTreeSet::new(),
        externas: BTreeMap::new(),
        llamadas: if destino == Destino::Wasm32 || destino.es_ppc() { LLAMADAS_EN_WASM } else { LLAMADAS },
    };
    let mut funciones = String::new();
    for f in &m.funciones {
        funciones += &funcion::generar(&mut g, f);
    }
    let mut ent = entrada(&mut g, m, fuente, archivo, otros);
    if destino == Destino::Wasm32 {
        // La libc de WASI arranca con `__main_argc_argv` (clang renombra así la `main` de C que recibe argumentos).
        ent = ent.replacen("define i32 @main(", "define i32 @__main_argc_argv(", 1);
    }
    funciones += &ent;
    let mut s = format!("; Programa de Pacto compilado: {archivo}\ntarget datalayout = \"{}\"\ntarget triple = \"{}\"\n", destino.disposicion(), destino.triple());
    s += DECLARACIONES;
    s += IGUALES;
    s += if destino == Destino::Wasm32 || destino.es_ppc() { IGUALES_MIRA_EN_32 } else { IGUALES_MIRA };
    s += IGUALES_FIN;
    s += RESUME;
    // En WASM y en PowerPC `par for` va en orden. Allí, además, no puede haber variables por hilo: van por r2, que en los dos
    // Amigas es del sistema.
    let hilos = destino != Destino::Wasm32 && !destino.es_ppc() && m.funciones.iter().any(|f| pacto_mir::es_cuerpo_par(&f.nombre));
    s += if hilos { SUELTA_HILOS } else { SUELTA };
    for d in g.tipos_def.values() {
        s += d;
        s += "\n";
    }
    for i in &g.intrinsecos {
        s += i;
        s += "\n";
    }
    for d in g.externas.values() {
        s += d;
        s += "\n";
    }
    s += &g.globales;
    s += "\n";
    s += &funciones;
    s += &g.ayudantes;
    if destino.es_ppc() {
        s += DIVISION_128;
    }
    s
}

/// La división de 128 bits sin signo: resta y desplaza, bit a bit. Pacto no la escribe, pero LLVM la pide al resumir algunos
/// bucles, y la biblioteca de gcc no la trae en máquinas de 32 bits. Sin `linkonce_odr`: LLVM la pide cuando ya ha tirado lo
/// que nadie usa.
const DIVISION_128: &str = r#"
define hidden i128 @__udivti3(i128 %n, i128 %d) nounwind {
e:
  br label %b
b:
  %i = phi i32 [ 0, %e ], [ %i1, %b ]
  %q = phi i128 [ %n, %e ], [ %q2, %b ]
  %r = phi i128 [ 0, %e ], [ %r3, %b ]
  %alto = lshr i128 %q, 127
  %r0 = shl i128 %r, 1
  %r1 = or i128 %r0, %alto
  %desborda = icmp slt i128 %r, 0
  %cabe0 = icmp uge i128 %r1, %d
  %cabe = or i1 %cabe0, %desborda
  %r2 = sub i128 %r1, %d
  %r3 = select i1 %cabe, i128 %r2, i128 %r1
  %q0 = shl i128 %q, 1
  %u = zext i1 %cabe to i128
  %q2 = or i128 %q0, %u
  %i1 = add i32 %i, 1
  %f = icmp eq i32 %i1, 128
  br i1 %f, label %s, label %b
s:
  ret i128 %q2
}
"#;

/// La `main` de C, que solo cambia de pila.
const MAIN: &str = "
define i32 @main(i32 %argc, ptr %argv) {
  %sale = call i32 @pacto_en_su_pila(ptr @pacto.principal, i32 %argc, ptr %argv)
  ret i32 %sale
}
";

/// Lo que hace la `main` de C, ya en su pila: arranca pacto-rt (argumentos, fuente para los diagnósticos, carpeta de las llaves), niega las llaves
/// de `--deny`, llama a la `main` de Pacto y sale con 0, o con 1 si devolvió `Err`.
fn entrada(g: &mut Gen, m: &Mir, fuente: &str, archivo: &str, otros: &[(String, String)]) -> String {
    let mut c = Cuerpo::default();
    let (fu, fl) = g.cad(fuente.as_bytes());
    let (ar, al) = g.cad(archivo.as_bytes());
    let fd = c.t();
    c.i(format!("{fd} = call i32 @pacto_arranque(i32 %argc, ptr %argv, ptr {fu}, i64 {fl}, ptr {ar}, i64 {al})"));
    for (i, (ruta, texto)) in otros.iter().enumerate() {
        let (rp, rl) = g.cad(ruta.as_bytes());
        let (tp, tl) = g.cad(texto.as_bytes());
        c.i(format!("call void @pacto_fichero(i32 {}, ptr {rp}, i64 {rl}, ptr {tp}, i64 {tl})", i + 1));
    }
    let Some(tf) = m.prog.funciones.iter().find(|f| f.nombre == "main") else {
        let a = g.cad_args("E0801");
        let b = g.cad_args("el programa no tiene fn main");
        c.i(format!("call void @pacto_trampa_fija({a}, {b}, i32 0, i32 0, ptr null, i64 0)"));
        c.i("unreachable");
        return format!("define internal i32 @pacto.principal(i32 %argc, ptr %argv) #2 {{\nentry:\n{}{}}}\n{MAIN}", c.entrada, c.s);
    };
    let mut args = Vec::new();
    if !tf.locales[..tf.params.len()].iter().any(|l| matches!(l.ty, TN::List(_))) {
        c.i("call void @pacto_sin_opciones()");
    }
    for (i, l) in tf.locales[..tf.params.len()].iter().enumerate() {
        let TN::Key(kind) = &l.ty else {
            // Lo que se escribe detrás del programa: `args: List[Text]`.
            let p = c.alloca("%vec");
            c.i(format!("call void @pacto_opciones(ptr {p})"));
            let v = c.t();
            c.i(format!("{v} = load %vec, ptr {p}"));
            args.push(format!("%vec {v}"));
            continue;
        };
        let k = g.cad_args(kind);
        let n = c.t();
        c.i(format!("{n} = call i32 @pacto_negada({k})"));
        let b = c.t();
        c.i(format!("{b} = icmp ne i32 {n}, 0"));
        let (no, si) = (c.l(), c.l());
        c.i(format!("br i1 {b}, label %{no}, label %{si}"));
        c.etiqueta(&no);
        let co = g.cad_args("R0007");
        let msg = g.cad_args(&pacto_comprobar::tipos::no_concedida(kind));
        let fm = g.cad_args("main");
        c.i(format!("call void @pacto_trampa_fija({co}, {msg}, i32 {}, i32 {}, {fm})", linea(&l.pos), l.pos.columna));
        c.i("unreachable");
        c.etiqueta(&si);
        let v = if kind == "FsRead" || kind == "FsWrite" { fd.clone() } else { "0".into() };
        // `main(consola: ref Key[Console])`: lo que va prestado llega por puntero.
        if tf.params[i] == pacto_sintaxis::ast::Modo::Own {
            args.push(format!("i32 {v}"));
        } else {
            let p = c.alloca("i32");
            c.i(format!("store i32 {v}, ptr {p}"));
            args.push(format!("ptr {p}"));
        }
    }
    let fm = m.funcion("main");
    let rt = g.ty(&fm.ret);
    let r = if g.grande(&fm.ret) {
        let r = c.alloca(&rt);
        args.insert(0, format!("ptr {r}"));
        c.i(format!("call void @\"p.main\"({})", args.join(", ")));
        r
    } else {
        let r = c.t();
        c.i(format!("{r} = call {rt} @\"p.main\"({})", args.join(", ")));
        r
    };
    let mut de_result = None;
    if let TN::Res(_, e) = g.norm(&fm.ret) {
        let p = c.alloca(&rt);
        de_result = Some(p.clone());
        g.guarda(&mut c, &fm.ret, &r, &p);
        let tag = c.t();
        c.i(format!("{tag} = load i32, ptr {p}"));
        let es = c.t();
        c.i(format!("{es} = icmp eq i32 {tag}, 1"));
        let (mal, bien) = (c.l(), c.l());
        c.i(format!("br i1 {es}, label %{mal}, label %{bien}"));
        c.etiqueta(&mal);
        let carga = g.carga(&mut c, &fm.ret, &p, 1, 0);
        let txt = c.alloca("%vec");
        c.i(format!("store %vec zeroinitializer, ptr {txt}"));
        g.mostrar(&mut c, &txt, &carga, &e);
        c.i(format!("call void @pacto_error_main(ptr {txt})"));
        c.i("unreachable");
        c.etiqueta(&bien);
    }
    // El código con el que acaba: el U8 que da, o 0.
    let codigo = match g.norm(&fm.ret) {
        TN::Int(_) => Some(r),
        TN::Res(o, _) if matches!(g.norm(&o), TN::Int(_)) => {
            let p = de_result.expect("se guardó");
            let o = g.carga(&mut c, &fm.ret, &p, 0, 0);
            let v = c.t();
            c.i(format!("{v} = load i8, ptr {o}"));
            Some(v)
        }
        _ => None,
    };
    let codigo = codigo.map_or("0".to_string(), |v| {
        let x = c.t();
        c.i(format!("{x} = zext i8 {v} to i32"));
        x
    });
    c.i(format!("call void @pacto_salir(i32 {codigo})"));
    c.i("unreachable");
    format!("define internal i32 @pacto.principal(i32 %argc, ptr %argv) #2 {{\nentry:\n{}{}}}\n{MAIN}", c.entrada, c.s)
}
