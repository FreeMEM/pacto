# Pacto

**A programming language written by an AI and reviewed by a person.**

*[Léelo en español](LEEME.md) · [Try it in your browser](https://freemem.github.io/pacto/)*

The person reads the *what*: the signature of each function, its effects, the keys it asks for and its contracts. The
compiler takes care of the *how*, and rejects a program that does something its signature does not say.

> Pacto is experimental. The language still changes between versions, and compiler messages and most documents are in
> Spanish.

## What it looks like

```
module notes

/// Counts the lines of a file that mention a word.
fn count(text: ref Text, word: ref Text) -> U64
    effects { alloc }
    requires word.len() > 0 "the word cannot be empty"
{
    let mut n: U64 = 0;
    for line in text.lines() {
        if line.contains(word) { n += 1; }
    }
    n
}

fn main(console: Key[Console], disk: Key[FsRead]) -> Result[(), Text]
    effects { console.print, fs.read, alloc }
{
    match disk.read_text("notes.txt") {
        Ok(text) => {
            let word = "pacto";
            console.print(count(ref text, ref word));
            Ok(())
        },
        Err(e) => Err(e.to_text()),
    }
}
```

Without reading a single body you know that `count` touches neither the disk nor the screen, and that `main` only reads
files and prints. If `main` read the disk without declaring it, the compiler would say so, and say how to fix it:

```
error[E0201] 'read_text' sobre una llave FsRead usa el efecto 'fs.read', que 'main' no declara
  --> notes.pacto:18:15 (en main)
   |     match disk.read_text("notes.txt") {
   |               ^
  arreglo: añade 'fs.read' a effects {...} de 'main'
  arreglo: quita la llamada
```

## Ideas

- **Effects in the signature.** Printing, reading files, reserving memory or using threads is declared. A function with
  no `effects` is pure.
- **Keys, not ambient permissions.** A program can only reach the disk or the console with a key, only `main` receives
  them, and nobody can forge one. The system can deny a key: `pacto run notes.pacto --deny FsRead`.
- **Contracts** (`requires`, `ensures`) with a sentence a person can read. Checks that the compiler can prove
  disappear from the compiled program; the rest run.
- **Nothing implicit.** No nulls, no hidden exceptions, no silent copies, no unchecked overflow. The call repeats how
  each argument is passed: `f(ref x)`, `f(mut x)`.
- **Memory safety without a garbage collector or lifetimes.** Borrows do not outlive the function, except through
  regions written in the signature.
- **Parallel loops** (`par for`) that give the same result as the sequential loop, or do not compile.
- **C libraries** through `extern "C"`, compared with their real header, behind the `extern` effect and an `unsafe`
  block that must state its reason.
- **Errors for people and machines.** Every diagnostic has a code and, with `--json`, a form an agent can act on.

## Getting started

You need [Rust](https://rustup.rs) and, to compile Pacto programs, `clang`. It is developed on Linux.

```sh
git clone https://github.com/FreeMEM/pacto
cd pacto/compilador && cargo build --release && cd ..

compilador/target/release/pacto run ejemplos/gastos.pacto          # check and interpret
compilador/target/release/pacto build ejemplos/hola.pacto -o hola  # native executable
./hola
```

`pacto build` targets x86-64, ARM64 and WebAssembly (WASI). `pacto resumen` lists the keys and signatures of a program,
and `pacto explica` describes it in Spanish. All the commands are in [LEEME.md](LEEME.md).

`pacto prueba` calls every function that promises something with `ensures` with 10,000 made-up inputs, and when one fails it
looks for the simplest input that still does. If there are fewer possible inputs than that, it tries them all. With
`--rompe file.pacto` it breaks that file on purpose, one operator, number or `if` at a time, and lists the changes that no
contract notices. It is written in Pacto too: `cargo tareas propio` builds it.

`pacto mejora` rewrites loops written by hand as `any`, `all`, `count`, `sum`, `first`, `max`, `[… for …]` or `l += other`,
several `push` in a row as `l += [a, b]`, `for i in 0..l.len()` as `for x in l` when `i` is only used to read or change
`l[i]`, `while i > 0 { i -= 1; … }` as `for i in 0..n reversed`, `while i < n { …; i += 4; }` as `for i in 0..n step 4`,
`l[l.len() - 1]` as `l[-1]`, `l[a..l.len()]` as `l[a..]` and `l[0..b]` as `l[..b]`, `if a < b { a } else { b }` as
`a.min(b)`, `if x > 127 { x - 256 } else { x }` as `x.wrap_i8()`, `x = x + y` as `x += y`, `l.len() == 0` as
`l.is_empty()` and `"a" + n.to_text()` as `f"a{n}"`. A `match` with two cases becomes `v?`, `let … else`, `if let`,
`unwrap_or` or `is_some`, `x >= a and x <= b` becomes `x in a..=b`, and `x == 3 or x == 5`, `x in [3, 5]`.
`if c { x = a; } else { x = b; }` becomes `x = if c { a } else { b };`, and `Point { x: x }`, `Point { x }`.
`if a { if let Some(x) = v { … } }` becomes `if a and let Some(x) = v { … }`.
It keeps a change only if the program still compiles without new warnings. It is built together with `pacto prueba`.

`pacto arregla` fixes the errors that have only one possible fix: a missing `alloc` or `par` in `effects`, all the way up to
`main`, the `ref` or `mut` that a call leaves out, a variable that changes and is not `mut` where it is born (a `let`, a
pattern, a `for`), and `Red` for `Color.Red`. It never
adds an effect that reaches outside the program, such as `fs.write`, and it says how many errors are left.

`pacto fmt` writes programs in their only format. It is written in Pacto, so it is built apart, with `cargo tareas fmt`
in `compilador/`. `cargo tareas propio` also builds the compiler written in Pacto: with `PACTO_PROPIO=1`, the
commands use it instead of the one in Rust.

A program receives what is written after its name if `main` asks for it:

```
module greet

fn main(args: List[Text], console: Key[Console]) effects { console.print, alloc } {
    for name in args { console.print(f"hello, {name}"); }
}
```

```sh
compilador/target/release/pacto run greet.pacto Ada Grace
```

## Made with Pacto

- [Chipnotik](https://github.com/FreeMEM/chipnotik) plays music from 8 and 16-bit computers. The song formats, the sound
  chips and the processors are written in Pacto.
- [Retinotik](https://github.com/FreeMEM/retinotik) is a video player on top of FFmpeg and libass.
- The compiler itself: the one in `propio/` checks and builds programs, itself included, and tests compare every step
  with the Rust one. It still needs `clang` and the small run-time library in Rust.

## Speed

Four small programs, with every Pacto check on, against the same algorithm in C with `clang -O2`. Less than 1 means
faster than C:

| Program | Pacto / C |
|---|---|
| csv | 0.69× |
| sorting | 1.08× |
| word count | 1.04× |
| mandelbrot | 0.99× |

C tuned by hand is still faster in three of the four. The figures, the machine and how to read them are in
[bancos/RESULTADOS.md](bancos/RESULTADOS.md); `bancos/medir.sh` repeats them on yours.

## Repository

| Folder | What is there |
|---|---|
| `compilador/` | The compiler, in Rust: parser, checker, interpreter, LLVM backend and runtime, with their tests |
| `propio/` | The compiler written in Pacto. It checks and builds programs, itself included |
| `ejemplos/`, `fallos/` | Programs that work, and programs that break each rule on purpose |
| `bibliotecas/` | Libraries: HTTP and JSON, written in Pacto, and layers over C ones, such as SQLite |
| `patio/`, `estudio/` | The browser playground and a visual view of a program |
| `bancos/` | Benchmarks against C and Rust |
| `docs/` | The [0.2 specification](docs/especificacion-pacto-0.2.md), the source of truth, and the architecture |

Run every test from `compilador/` with `cargo tareas probar`.

Pacto is also the language planned for AliadaOS, an operating system for people and AI agents where every chain of
permissions starts with a person. That part is still [a design](docs/aliadaos-arquitectura.md).
[PactoCode](https://github.com/FreeMEM/pactocode), a separate project, shows software systems as maps, without code.

## Security

Please report vulnerabilities in private: see [SECURITY.md](SECURITY.md).

## License

Either [MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), at your choice.
