# Pacto y AliadaOS — contexto del proyecto

Responde en español. Francisco es el autor; antes hizo DashOS (micronúcleo en Rust para Raspberry Pi con llaves y canales) y el lenguaje Dash (código seguro para Amiga 68k).

## Qué es esto

- **Pacto**: lenguaje que escribe una IA y revisa una persona. La persona lee el *qué* (firma, efectos, contratos); la máquina demuestra el *cómo*.
- **AliadaOS** (nombre preferido; los documentos aún dicen "PactoOS"): sistema operativo escrito desde cero en Pacto, para personas y agentes de IA. Toma de DashOS el diseño, no el código Rust.
- Principio central: **el piloto es humano**. Toda cadena de delegación de llaves empieza en una persona.

## Documentos (en `docs/`)

- `pacto-arquitectura.md`: visión general del lenguaje (niveles de verificación, backends, compilador como profesor).
- `especificacion-pacto-0.2.md`: especificación de 0.2, la que implementa el compilador de Rust. Es la fuente de verdad del lenguaje.
- `especificacion-pacto-0.1.md`: especificación de 0.1, la que implementa el prototipo de Python.
- `aliadaos-arquitectura.md`: arquitectura del sistema operativo, modos de uso, constelación de dispositivos, modelo de negocio.

## Decisiones tomadas

Lenguaje:
- Palabras clave en inglés; `and`/`or`/`not` en lugar de `&&`/`||`/`!`.
- Todo efecto se declara en la firma (`effects { console.print, fs.read }`); sin `effects`, la función es pura.
- Las llaves (`Key[Console]`, `Key[FsRead]`…) no se fabrican: solo las recibe `main` del sistema; no se guardan en registros; se restringen con `restrict`.
- La llamada repite el modo de paso: `f(ref x)`, `f(mut x)`.
- Los préstamos no salen de la función: sin tiempos de vida.
- Contratos `requires`/`ensures` con frase opcional: `requires by > 0 "hay que sumar al menos 1"`.
- Genéricos con corchetes: `List[T]`, `Result[T, E]`.
- Destinos: ARM64, x86-64 y WASM; m68k más adelante. El primer compilador "de verdad" se escribirá en Rust; luego se autoaloja.
- Interfaz (PactoCode): tecnologías web dentro de Tauri, con el núcleo en Rust (decidido el 2026-12-15). Estilo Material como tokens de CSS, sin librería de componentes. 3D solo donde aporte.
- Licencia: MIT o Apache 2.0, a elegir, en pacto y pactocode (decidido el 2026-12-16; repos públicos FreeMEM/pacto y FreeMEM/pactocode, con `pactocode/` como repo aparte e ignorado en el de pacto, y `pactocode/UX.md` fuera de git). La del sistema (MPL/GPL) sigue por decidir.

Sistema:
- Agentes como actores con llaves delegadas, presupuesto y registro auditable; deshacer todo cambio de un agente.
- Los agentes instalan solo con `Llave<Instalar>` en el encargo (decidido el 2026-12-17): proveedores WASM para sí o su lienzo, con parte de sus llaves, en el registro y deshacibles; en una caja, tras una instantánea; lo nativo, para todo el sistema o compartido, con confirmación en `guardian`.
- Interfaz sin aplicaciones: intención, lienzos de tarea y objetos con acciones tipadas; catálogo de tipos base.
- Proveedores de terceros en WASM. Kernel, controladores y servicios nativos.
- Modos de uso: navegador, hospedado sobre Windows/Linux/macOS, máquina virtual y nativo.
- Cajas (máquinas virtuales) por arquitectura nativa, sin traducción entre arquitecturas: primero Linux (varias distribuciones a la vez), luego Windows; BSD y macOS con el sistema maduro; retro (Amiga, PowerPC) mucho después.
- Constelación de dispositivos (PC, móvil, tablet, navegador) con llaves que viajan por la red; app móvil con llamada y videollamada.

## El compilador en Rust (`compilador/`)

Decidido el 2026-12-18: el lenguaje se diseña para la IA y el procesador (nadie lee el código; la persona ve PactoCode), con la meta de ser más rápido que C, y el compilador es solo Rust, sin Python. Diseño en `docs/superpowers/specs/2026-12-18-compilador-rust-design.md` (fases F1–F4).

```
cd compilador && cargo build --release   # deja target/release/pacto (y libpacto_rt.a)
cd compilador && cargo test              # paridad con el prototipo (oros), compilados y pruebas propias
compilador/oro/generar.sh                # regenera los oros con el prototipo (tras cambiar el lenguaje 0.1)
pacto build programa.pacto [-o SALIDA] [--target x86_64|aarch64] [--emit-llvm]   # ejecutable nativo
bancos/medir.sh                          # Pacto contra C, C afinado y Rust; escribe bancos/RESULTADOS.md
```

- F1 (hecha): `pacto` en Rust con las mismas órdenes, mensajes, códigos de salida y JSON que el prototipo, byte a byte. Crates `sintaxis` (léxico, analizador, AST, formato), `comprobar` (comprobador y modelo) y `ejecutar` (intérprete sobre el AST, con llaves, contratos y traza); `pacto` es el binario.
- `oro/casos/` guarda lo que responde el prototipo a 63 programas (ejemplos, fallos y `oro/extra/`, uno por código de error); `pacto/tests/paridad.rs` los compara.
- F2 (hecha): `pacto build` compila a un ejecutable nativo. Crates `mir` (MIR con las comprobaciones como instrucciones; antes, `comprobar/src/tipado.rs` da los tipos de cada expresión), `llvm` (LLVM IR como texto, que compila `clang -O2`) y `rt` (`libpacto_rt.a`: texto, listas, llaves con `openat2` y `RESOLVE_BENEATH`, trampas con los mensajes del intérprete). Necesita `clang` (`PACTO_CLANG` añade opciones, como `-fsanitize=address`; `PACTO_RT` señala la biblioteca; `PACTO_RT_CONTAR=1` escribe al salir las reservas vivas y las hechas). Lo compilado da lo mismo que `pacto run` en los casos del oro, salvo dos a propósito: no hay R0010 (bucle sin fin) y el desbordamiento se comprueba en cada operación, no solo en las fronteras. Los avisos los escribe `pacto build`.
- F3.1 (hecha): `pacto build` quita las comprobaciones que demuestra (`mir/src/demostrar.rs`: intervalos y hechos `a < b` entre locales y largos de listas, de condiciones, `len()`, `requires` y refinados); `pacto modelo programa.pacto --comprobaciones` dice cuántas quitó y cuáles quedan. Los préstamos `ref` llevan `noalias readonly`. Plan de F3 en cuatro subfases en `docs/superpowers/plans/2026-12-19-compilador-f3-1-comprobaciones.md`.
- F3.2 (hecha): `F32` y `F64` (IEEE 754, sin `fast-math`) en el comprobador, el intérprete y `pacto build`; el prototipo de Python no los entiende. Sus programas de prueba están en `compilador/oro/flotante/` con su `.esperado`; `bancos/mandel/` mide un cálculo en `F64` (a la par de C). `Array[T, N]` pasa a F3.4, con `alloc`.
- F3.3 (hecha): nada se copia sin decirlo. `lines`/`split`/`trim` dan vistas (texto con `cap` 0 que apunta al original), leer un campo lo mueve o es E0506 (`ref` o `.copy()`), `let x = ref lugar`, `.copy()` y regiones (`fn f['a](x: ref['a] T) -> ref['a] T`; un `Text` prestado vuelve como vista, lo demás como puntero). Solo en Rust; el prototipo sigue copiando. Programas en `compilador/oro/vistas/`; `mir/tests/copias.rs` comprueba que la MIR solo copia lo que dice `.copy()`.
- F3.4 (hecha): Pacto 0.2 (`docs/especificacion-pacto-0.2.md`). Reservar memoria es el efecto `alloc`, sin llave: una función sin él no reserva (`comprobar/tests/alloc.rs`; `print` de números y `Bool` escribe desde la pila); el prototipo acepta el nombre pero no comprueba la regla. `Array[T, N]` en la pila, de tipos que se copian (`oro/arrays/`). La cabecera de una lista prestada con `ref` se lee una vez al entrar, y un `for` lee el largo una vez; nada de `!invariant.load`, que tras meter la función en otra sería comportamiento indefinido. Con `mut` no se hace: en `ordenar` dejaba a LLVM sin registros y salía un 3–6 % más lento.
- ARM64: `--target aarch64` necesita `gcc-aarch64-linux-gnu`, `libc6-dev-arm64-cross` (o `PACTO_SYSROOT`) y `lld`; `qemu-user` para probarlo (`aarch64_da_lo_mismo`; `probar.py` la salta si falta).
- `bancos/`: cuatro pruebas (csv, ordenar, palabras, mandel) en Pacto, C, C afinado y Rust. Tras F3.4, con las comprobaciones que no demuestra, Pacto queda en 0,69× (csv), 1,08× (ordenar), 1,04× (palabras) y 0,99× (mandel) de `clang -O2` con el mismo algoritmo: media 0,94× (cifras en `bancos/RESULTADOS.md`).
- Siguen en Python hasta F4: el patio, el estudio y `probar.py`. F3 trajo la semántica 0.2.

## El prototipo (Python 3, sin dependencias)

```
python3 -m pacto check   archivo.pacto [--json]
python3 -m pacto run     archivo.pacto [--json] [--root CARPETA] [--deny LLAVE]
python3 -m pacto resumen archivo.pacto
python3 -m pacto explica archivo.pacto
python3 -m pacto modelo  archivo.pacto
python3 -m pacto traza   archivo.pacto [--root CARPETA] [--stdin]
python3 probar.py                 # 27 casos (26 + cargo test del compilador); deben pasar todos
python3 estudio/construir.py      # regenera estudio/datos.json
python3 patio/construir.py        # regenera patio/index.html (el patio de juegos)
```

Después de cambiar `estudio/plantilla.html` o los datos, se genera `estudio/index.html` sustituyendo `/*DATOS*/` por el contenido de `datos.json` (escapando `</`).

Estructura:
- `pacto/sintaxis.py`: léxico y analizador (AST con `Node`).
- `pacto/comprobador.py`: efectos, llaves, modos de paso, mutabilidad, movimientos, préstamos, `match` exhaustivo, tipos cuando se conocen.
- `pacto/interprete.py`: intérprete con contratos, llaves limitadas a carpeta y traza de eventos.
- `pacto/modelo.py`: modelo del programa y explicaciones en español (sin IA).
- `pacto/formato.py`: imprime nodos como texto.
- `ejemplos/` (6 que funcionan; `saludo.pacto` lee por teclado), `fallos/` (19 que ponen a prueba las reglas), `datos/` (datos de ejemplo).
- `estudio/`: Pacto Estudio, interfaz visual (mapa de llaves, depurador por eventos, explicaciones, vista en español).
- `patio/`: patio de juegos en el navegador. El paquete `pacto/` corre sin cambios en Pyodide (v314.0.8) dentro de un worker de módulo. Pyodide se sirve junto a la página, en `patio/pyodide/` (fuera de git): `construir.py` lo baja una vez y compara cada fichero con su SHA-256 fijado; una CSP impide cargar código de otros sitios. Hay que abrirlo por HTTP (`python3 -m http.server` en `patio/`), no como fichero; `construir.py` mete en `index.html` el código Python, los ejemplos y un disco virtual (`datos/` y `secreto.txt`). Comprueba mientras se escribe, ejecuta con Ctrl+Enter, deja negar llaves, para un bucle sin fin a los 8 s con R0010 y su línea (si Python no contesta, un vigilante lo mata a los 12 s; `node patio/probar.mjs`, también desde `probar.py`, lo prueba en Chrome sin ventana) y comparte el código en el enlace (`#codigo=` comprimido). Hay que regenerarlo tras tocar `pacto/`, los ejemplos o `patio/plantilla.html`. El navegador lo usa a través de `trace_src` en `pacto/__main__.py`.

- `vision/`: maquetas de la interfaz para entender y diseñar sistemas sin leer código (1-mapa, 2-dato, 3-ciudad, 4-conversacion, 5-revision) e `index.html`, que las compara y propone juntarlas sobre un modelo del sistema común. Datos inventados; cada una está publicada como artefacto.

- `pactocode/`: PactoCode, la interfaz para entender un sistema sin leer código (mapa por capas con niveles, recorridos animados, datos, radio de daño, preguntas exactas y revisión de cambios). Lee modelos de sistema (`modelos/*.json`, formato en `FORMATO.md`); `extraer_django.py` saca parte de un proyecto Django y `nucleo.py` lo fusiona y valida. Trae OpenTimeTrack y Con3cta Ciudad, leídos de su código con fichero:línea. Entre los proyectos abiertos (en `~/.local/share/pactocode/modelos`) está Malla (`~/Projects/malla`, cliente de Meshtastic en Rust y GTK4), estudiado a fondo.
  - La aplicación es Rust + Tauri, en `pactocode/app/` (crates `nucleo` y `escritorio`). `cargo build` dentro de `app/` deja `app/target/debug/pactocode` (`cargo build --release`, la versión optimizada de 14 MB en `app/target/release/`): sin opciones abre la ventana; `--servidor` solo sirve http://127.0.0.1:8940/; `--mcp` es el servidor MCP registrado en `.mcp.json`. El servidor corre como servicio de usuario `pactocode.service` (`~/.config/systemd/user/`, puerto 8950, arranca al iniciar; tras compilar, `systemctl --user restart pactocode`). `cargo test -p pactocode-nucleo` comprueba que el núcleo da lo mismo que `nucleo.py`.
  - Más órdenes: `pactocode --detectar RUTA [--json]` (esqueleto y problemas de una carpeta, o el modelo entero; un `.pacto` abierto da su mapa exacto y se rehace al cambiar) y `pactocode --medir [RUTA]` (cronometra un PactoCode en marcha, mide cuánto aguanta su servidor y guarda las cifras en `modelos/pactocode.json`). Con `PACTOCODE_REMOTO=127.0.0.1:8941` se abre una segunda puerta para el móvil, solo para aparatos vinculados con el QR de Inicio → Móvil (`escritorio/src/aparatos.rs`); sin esa variable está cerrada. Los proyectos abiertos se guardan en `~/.local/share/pactocode/modelos` (`PACTOCODE_DATOS`), nunca dentro de sus repos; las capturas, en `capturas/` junto al modelo. En vivo, cada cita fichero:línea de la pantalla abre unas líneas del código (`/api/fragmento`, `nucleo::fragmento`): solo lo que el modelo cita, dentro de `sistema.fuente.ruta`/`junto` (y `prefijo`, si las citas llevan otro nombre de carpeta delante), con los secretos tapados.
  - Herramientas MCP (Rust): `ver_sistemas`, `ver_modelo`, `cambiar_modelo` (valida antes de guardar; tipos pieza, conexion, dato, recorrido, promesa, rol, hallazgo, cambio, pantalla, medicion), `crear_sistema`, `senalar`, `que_mira_el_usuario` (también las peticiones hechas desde la pantalla), `novedades` (qué no ha visto aún la persona), `te_espera` (lo que solo puede decidir la persona en todos los sistemas, como "Te espera" en Inicio, también el trabajo sin cerrar de sus repositorios, `nucleo::pendiente`: cambios sin commit, commits sin subir, ramas que no están en GitHub, git stash, con el botón "Ciérralo" en Inicio, que abre Claude Code en el repositorio para cerrarlo; úsalo al empezar), `resolver_peticion`, `abrir_proyecto`, `analizar`, `mapa` y `buscar` (el mapa compacto para la IA: úsalo antes de leer código; `buscar` sin sistema busca en todos), `impacto` (qué se rompe si cambias una pieza), `estado_vivo` (estado real de la infraestructura por ssh, solo lectura: contenedores, copias contra su calendario, alertas de Grafana; necesita `sistema.vivo` en el modelo), `github` (PR, issues y despliegues, solo lectura; con `pr` cuenta un PR en el mapa: piezas, dependencias, tablas, rutas, servicios de fuera, configuración y migraciones), `ejecutar_pacto` (ejecuta un .pacto abierto y enseña su ejecución real como recorrido), `rutas` (rutas de la API y quién las llama) y `guardar_captura`. `pactocode --rutas RUTA` da lo mismo en la terminal. `importar_registro` (y `pactocode --registro FICHERO [CARPETA]`) saca tiempos y tráfico reales de un registro de acceso, por ruta y por pieza. `importar_trazas` (y `pactocode --trazas FICHERO [CARPETA]`) mide los saltos entre piezas desde trazas de OpenTelemetry o Jaeger. Con `claude --dangerously-load-development-channels server:pactocode`, las peticiones hechas desde la pantalla llegan solas a Claude como mensajes de canal.
  - Consolas: el botón "Consolas" de la franja abre pestañas de Claude Code o de shell en la carpeta de cada proyecto (`escritorio/src/terminal.rs`, xterm.js en `escritorio/vendor/`). Solo desde el ordenador. Viven en un proceso aparte (`pactocode --consolas`, socket `consolas.sock` en la carpeta de datos), así que reiniciar el servidor no las cierra. Tras un apagón vuelven solas: `consolas.json` (carpeta de datos) guarda las vivas con su cuenta, carpeta, título y sesión (de `sessions/<pid>.json` de Claude Code), y al arrancar, si el proceso de las consolas no está, las reabre con `claude --resume` (`terminal::reabrir`). Las peticiones de la pantalla se escriben solas en una consola de Claude Code de la carpeta de su proyecto que esté esperando (los canales de Claude Code están cerrados por la organización). Cada proyecto abre sus consolas con una cuenta de Claude Code: la elegida a mano, la de su regla "dueño en GitHub -> correo" (editable en Agentes), la de su área o la de PactoCode (`cuentas.json` en la carpeta de datos).
  - Agentes intercambiables (`escritorio/src/agente/`, diseño en `UX.md`, "Agentes intercambiables"): el trait `Agente` con adaptadores de Claude Code, Codex CLI y Gemini CLI (comprobados en su documentación el 2026-12-18); consolas, tareas, Ciérralo, reabrir tras un apagón, reparto de peticiones y cuentas por proyecto hablan solo con él. Cada proyecto elige agente junto a la cuenta (`cuentas.json`, `agentes`); lo que un agente no da (cuota, nombre de sesión) sale "sin datos", y si no dice si espera se deduce de sus avisos. "Conectar…" añade, tras enseñarlo, los ganchos de Te necesita (y el MCP, en Gemini) a su configuración; el gancho común es `app/escritorio/avisos/pactocode-aviso.sh`, que PactoCode copia a su carpeta de datos. `node pactocode/probar-agentes.mjs` lo prueba en Chrome sin ventana con un Codex de mentira.
  - Uso de Claude: la barra de estado (`~/.claude/statusline-command.sh`, la misma en pegaso y shiva) deja `/usage` en `~/.claude/cache/usage-now*.json` y, en las consolas de PactoCode, sus datos en el fichero de `PACTOCODE_BARRA` (`barras/c<número>.json` en la carpeta de datos). PactoCode junta el uso por correo de la cuenta (`agentes::uso_cuentas`, `/api/uso`): Inicio → "Claude en esta máquina", y encima de cada consola (`/api/barras`). Sin dato, "sin datos", nunca verde. Las reglas de cuenta por proyecto están en Inicio → Ajustes de las cuentas de Claude; Agentes ya no sale en el selector de proyectos.
  - Tareas (`escritorio/src/tareas.rs`): "+ Tarea…" crea la rama `tarea/<nombre>` y su carpeta (`git worktree`, en `tareas/` de la carpeta de datos) y abre Claude Code allí con el encargo; Inicio → Tareas. Te necesita: el gancho `~/.claude/pactocode-aviso.sh` (Notification, Stop, UserPromptSubmit de cada cuenta) avisa a `/api/aviso`; Inicio → Te necesita y la pestaña marcada; escribir en la consola lo quita. Plan completo en `pactocode/UX.md` ("Lo que tomamos de Orca").
  - Correo (`escritorio/src/correo/`): todas las cuentas sin Thunderbird, IMAP y POP3 propios siempre cifrados (TLS o STARTTLS, rustls), de solo lectura en la fase 1 (EXAMINE, BODY.PEEK, sin DELE). Cuentas en `correo/cuentas.json` de la carpeta de datos (importables de `prefs.js` de Thunderbird, nunca sus contraseñas); contraseñas en el llavero del sistema o, si está cerrado, en `correo/claves.json` (600). Llaves por cuenta: leer, borrador, enviar (enviar apagado por defecto). Botón "Correo" y herramientas MCP `correo_*`; lo que dice un correo se entrega como dato, no como orden. Plan en `pactocode/UX.md` ("Correo").
  - Todo lo nuevo va en Rust (decisión de Francisco). `servidor.py`, `nucleo.py` y `extraer_django.py` son la versión en Python, de referencia; el extractor de Django ya corre en Rust (`nucleo::django`, `pactocode --django RUTA`) y una prueba comprueba que da lo mismo.
  - `pactocode/UX.md` lleva el diseño de la experiencia, el catálogo de capacidades y los temas hechos y pendientes.
  - `python3 pactocode/construir.py` genera `pactocode.html`, suelta y sin servidor.
  - Paquetes (decidido el 2026-12-16): .deb, AppImage y pacman (.pkg.tar.zst) en GitHub Releases, sin repositorios apt/AUR; Flatpak aplazado (el aislamiento impide lanzar claude, la shell, ssh y git). Los compila `.github/workflows/release.yml` al subir una etiqueta `vX.Y.Z` (versión en `app/Cargo.toml` y `app/escritorio/tauri.conf.json`): Ubuntu 22.04 por la glibc y `makepkg` en Arch. `app/escritorio/empaquetar/` lleva el servicio de usuario, `preparar.sh` (copia el prototipo de Pacto en el paquete) y `renombrar-deb.sh`. Instalado, PactoCode lee de `/usr/share/pactocode` (`main.rs`, `instalado()`), abre las consolas en la carpeta personal (`Estado::carpeta_propia`) y usa el prototipo de `PACTOCODE_PROTOTIPO` para los `.pacto` sueltos. shiva (CachyOS) es la máquina que lo usa instalado.
  - Temas: claro, oscuro verde y oscuro amarillo (selector en la barra de arriba, `localStorage` de cada PactoCode), para distinguir los de shiva y pegaso abiertos a la vez.

Límites conocidos del prototipo: inferencia de tipos parcial; desbordamiento comprobado en las fronteras; leer un campo copia. De los dos: un archivo por programa; niveles 2 y 3 se comportan como el 1; sin `pacto fmt`.

## Siguientes pasos posibles

1. Publicar el patio de juegos (`patio/index.html` y `patio/pyodide/`, estáticos) y preparar el Show HN.
2. Desarrollo visual en el estudio: crear funciones como fichas, arrastrar llaves, contratos como frases.
3. Pacto 0.2: módulos con `use` y hashes de contenido, rasgos y genéricos de usuario, o pruebas por propiedades (nivel 2).
4. Compilador en Rust: F3, semántica 0.2 (regiones, vistas sin copia) para acercarse a C afinado.
5. Comprobar las marcas "ALIADA" y "PACTO" en TMview (clases 9 y 42) antes de anunciar.
