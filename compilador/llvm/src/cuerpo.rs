//! El cuerpo de una función de LLVM en construcción: instrucciones, nombres nuevos y las `alloca` del bloque de
//! entrada (todas allí, para que ninguna crezca la pila dentro de un bucle).

#[derive(Default)]
pub(crate) struct Cuerpo {
    pub s: String,
    pub entrada: String,
    n: usize,
}

impl Cuerpo {
    /// Un valor nuevo (`%vN`).
    pub fn t(&mut self) -> String {
        self.n += 1;
        format!("%v{}", self.n)
    }

    /// Una etiqueta nueva (`lN`).
    pub fn l(&mut self) -> String {
        self.n += 1;
        format!("l{}", self.n)
    }

    pub fn i(&mut self, linea: impl AsRef<str>) {
        self.s += "  ";
        self.s += linea.as_ref();
        self.s += "\n";
    }

    pub fn etiqueta(&mut self, l: &str) {
        self.s += l;
        self.s += ":\n";
    }

    pub fn alloca(&mut self, ty: &str) -> String {
        let n = self.t();
        self.entrada += &format!("  {n} = alloca {ty}\n");
        n
    }

    /// `r = op ty a, b` y devuelve `r`.
    pub fn op(&mut self, op: &str, ty: &str, a: &str, b: &str) -> String {
        let r = self.t();
        self.i(format!("{r} = {op} {ty} {a}, {b}"));
        r
    }

    /// `x` si se cumple `si`; si no, `y`.
    pub fn escoge(&mut self, ty: &str, si: &str, x: &str, y: &str) -> String {
        let r = self.t();
        self.i(format!("{r} = select i1 {si}, {ty} {x}, {ty} {y}"));
        r
    }

    pub fn load(&mut self, ty: &str, p: &str) -> String {
        let r = self.t();
        self.i(format!("{r} = load {ty}, ptr {p}"));
        r
    }

    pub fn gep(&mut self, ty: &str, p: &str, idx: &str) -> String {
        let r = self.t();
        self.i(format!("{r} = getelementptr {ty}, ptr {p}, {idx}"));
        r
    }

    /// Un `for i in 0..len` sobre los elementos de la lista en `lista`: llama a `cuerpo` con el puntero al elemento.
    pub fn bucle_lista(&mut self, lista: &str, elem: &str, mut cuerpo: impl FnMut(&mut Cuerpo, &str, &str)) {
        let lp = self.gep("%vec", lista, "i32 0, i32 1");
        let len = self.load("i64", &lp);
        let dp = self.gep("%vec", lista, "i32 0, i32 0");
        let data = self.load("ptr", &dp);
        let i = self.alloca("i64");
        self.i(format!("store i64 0, ptr {i}"));
        let (cab, dentro, fin) = (self.l(), self.l(), self.l());
        self.i(format!("br label %{cab}"));
        self.etiqueta(&cab);
        let iv = self.load("i64", &i);
        let c = self.op("icmp ult", "i64", &iv, &len);
        self.i(format!("br i1 {c}, label %{dentro}, label %{fin}"));
        self.etiqueta(&dentro);
        let ep = self.gep(elem, &data, &format!("i64 {iv}"));
        cuerpo(self, &ep, &iv);
        let sig = self.op("add", "i64", &iv, "1");
        self.i(format!("store i64 {sig}, ptr {i}"));
        self.i(format!("br label %{cab}"));
        self.etiqueta(&fin);
    }
}
