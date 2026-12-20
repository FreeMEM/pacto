# Rattle (Anthropic) frente a Pacto

Informe del 19 de diciembre de 2026.

## 1. Veredicto rápido

- Rattle existe y es de Anthropic. Está confirmado por una fuente primaria: el repositorio oficial `anthropics/rattle` en GitHub.
- No he encontrado un anuncio en anthropic.com. Ni en el blog ni en research. La única fuente oficial es el repositorio.
- El artículo de DiarioBitcoin es correcto en lo esencial. Tiene algunas imprecisiones (ver apartado 3).
- Rattle es un prototipo de investigación. Anthropic dice que no lo mantiene, que no acepta contribuciones y que no se use en producción.
- Para Pacto, Rattle es más un complemento y una fuente de ideas que un competidor directo. El riesgo real es de imagen: pone muy alto el listón de lo que significa "código de IA verificado".

Cómo leer las marcas:

- **[Primaria]**: lo dice el repositorio oficial de Anthropic o su API.
- **[Artículo]**: solo lo dice DiarioBitcoin u otro medio.
- **[Inferencia]**: es opinión mía, a partir de lo anterior.

## 2. Fuentes

Primarias:

- Repositorio oficial: https://github.com/anthropics/rattle
- README del lenguaje: https://github.com/anthropics/rattle/blob/main/rattle/README.md
- Guía del lenguaje: https://github.com/anthropics/rattle/blob/main/rattle/docs/GUIDE.md
- Modelo de amenazas: https://github.com/anthropics/rattle/blob/main/rattle/docs/THREAT_MODEL.md
- Skill para agentes de IA: https://github.com/anthropics/rattle/blob/main/skills/rattle/SKILL.md
- Datos del repositorio (API de GitHub): https://api.github.com/repos/anthropics/rattle
- Contexto, no habla de Rattle: "LLMs are making formal software verification feasible at a much larger scale", Anthropic, 22 de octubre de 2026: https://www.anthropic.com/research/formal-verification

Secundarias:

- El artículo: https://www.diariobitcoin.com/tecnologia/anthropic-presenta-rattle-un-lenguaje-que-busca-verificar-el-codigo-hasta-el-procesador/ (el enlace corto `share.google/w193PtOPcKgcN362c` redirige aquí).
- Analytics India Magazine: https://analyticsindiamag.com/ai-news/anthropic-launches-rattle-a-new-programming-language-to-verify-ai-generated-code
- Crypto Briefing: https://cryptobriefing.com/anthropic-rattle-rust-like-language-ai-verification/
- Crítica técnica, "Three bugs in Anthropic's verified Rattle parser": https://modulovalue.com/blog/bugs-in-a-verified-parser/

## 3. El artículo frente a la fuente primaria

| Lo que dice el artículo | Qué dice el repositorio | Juicio |
| --- | --- | --- |
| Es una "vista previa de investigación", parecida a Rust, con verificación formal | Igual: "Rust-like, dependently-typed language", "research preview" | Correcto |
| Verifica desde la MIR hasta los bytes de un ejecutable x86 para Linux | Igual. La parte de fuente a MIR es "trusted", no demostrada | Correcto |
| Contratos `requires` y `ensures`. Si el llamador demuestra el índice, se quita la comprobación de límites | Igual, con el ejemplo de `at` | Correcto |
| Usa AnTT, un asistente de pruebas incluido en el repositorio | Igual. AnTT es teoría de tipos cúbica cartesiana | Correcto |
| Backend O3 autoalojado "completamente verificado y que compite con LLVM O3" | En el README es un **objetivo** ("goals"), no un resultado medido | Impreciso: presenta como hecho lo que es una meta |
| Compilaciones 10 veces más rápidas que Rust y menos de 100 ms por edición | También son **objetivos** | El artículo los marca como "declarados, no garantizados". Bien |
| zlib verificado 1,5 veces más rápido que libdeflate | Igual, "preliminary benchmark" | Correcto |
| AnTT trae más de 230.000 teoremas de Mathlib | Igual | Correcto |
| Una demostración "vinculada a la Hipótesis de Riemann", de Levent Alpöge, "desarrollada con Claude" | El README habla de una prueba en Lean de la Hipótesis de Riemann **Generalizada**, traducida a 1,4 GB de AnTT y sin revisión por pares. No he comprobado en la fuente primaria la autoría ni el papel de Claude | Parcialmente verificado |
| Modelo formal de x86 y Linux. Arranca Linux con 4 procesadores y ejecuta GCC, Python, Java, nginx y Doom | Igual | Correcto |
| La correspondencia con el hardware real está "probada, no demostrada" | "Tested, not proved": se ha ensayado, no demostrado | Correcto |
| Solo x86-64 Linux sin glibc. Bazel. Sin registro de paquetes | Igual | Correcto |
| No menciona la licencia | Apache 2.0, Copyright 2026 Anthropic PBC | Falta en el artículo |
| No dice que el proyecto no se mantiene | "Not maintained and not accepting contributions" | Falta en el artículo, y es importante |

Fecha **[Primaria]**: el repositorio se creó el 17 de diciembre de 2026, según la API de GitHub. Tiene un solo commit en `main` y más de 13.000 estrellas.

El titular "verificar el código hasta el procesador" es aceptable con un matiz. La prueba llega hasta un **modelo** de x86 y de Linux, no hasta el chip real. Y hay piezas de confianza que no están demostradas (ver 4.4).

## 4. Qué es Rattle de verdad [Primaria]

### 4.1 Objetivo

Tres metas declaradas en el README:

1. **Corrección**: verificar programas de uso general de punta a punta, hasta los bytes del ejecutable. Seguridad de memoria por defecto, y pruebas de corrección completa si se quiere.
2. **Compilar rápido**: 10 veces más rápido que Rust en modo depuración, y menos de 100 ms de la edición al binario.
3. **Binarios rápidos**: un backend O3 verificado y autoalojado, a la altura de LLVM O3.

Medios secundarios citan esta frase de Anthropic: "We believe formal verification of programs is a critical technology for enabling the correct and secure development of software when LLMs write most code". No la he localizado en el texto primario que leí.

### 4.2 Qué verifica y cómo

- **Tipos dependientes**: los tipos pueden hablar de valores. Contratos y pruebas se escriben en AnTT.
- **Contratos**: `requires` (lo que debe probar quien llama; no se comprueba al ejecutar) y `ensures` (lo que se cumple si la función vuelve).
- **Obligaciones de prueba**: cada `a + b` exige probar que no desborda. Cada `a[i]` exige probar que el índice cabe. No hay comprobación al ejecutar. Si no se prueba, no compila.
- **Quién cierra las pruebas**: el comprobador de préstamos cierra las rutinarias. Una táctica automática (`grind_qf` y otras) busca el resto. Lo que queda, a mano. Los punteros crudos piden pruebas a mano en lógica de separación, "mucho más trabajo".
- **Semántica formal de la MIR** (la representación intermedia del compilador). Cada backend debe demostrar que conserva esa semántica hasta el ejecutable x86.
- **Propiedad y préstamos** como Rust. Los tipos son **lineales** por defecto: un valor se debe consumir exactamente una vez.
- **Campos fantasma, invariantes y modelos**: un tipo puede llevar hechos que solo existen en las pruebas, y un "modelo" matemático que lo representa en los contratos.
- **Efectos, solo por niveles**: sin atributo, la función no hace E/S salvo por sus argumentos. `#[total]` no entra en pánico, termina y no hace E/S. `#[never_panics]` no entra en pánico. `#[unconfined]` puede hacer cualquier E/S. Un `main` con `println!` debe ser `#[unconfined]` y entonces no puede prometer nada.
- **Terminación**: se demuestra con una medida que siempre decrece.
- **Dialecto Rust**: se puede partir de Rust normal, sin contratos, y obtener pruebas de seguridad de memoria, a menudo sin esfuerzo manual.

Garantías de un ejecutable verificado, si la base de confianza es correcta: sin comportamiento indefinido para toda entrada y todo orden de hilos; cumple el contrato de `main`; termina si `main` es total.

### 4.3 Lo que no garantiza

- Se puede quedar sin pila o sin memoria. El teorema del backend permite un desbordamiento de pila en cualquier llamada.
- Nada sobre tiempo, memoria usada ni canales laterales.
- Un contrato de E/S describe llamadas al sistema, no lo que acaba en el disco.
- Ninguna garantía si se compila sin pruebas.
- Cada función de código externo (C) es un **axioma**. Un axioma falso anula todo, incluida la seguridad de memoria.

### 4.4 Base de confianza (lo que hay que creerse)

- AnTT, el comprobador de pruebas. Es nuevo y "nadie ha leído el núcleo línea a línea".
- El front end, de fuente a MIR. Su corrección es "best effort" y "compila mal en silencio algunos programas".
- Las definiciones: semántica de la MIR, lógica, enunciados de los teoremas y contratos de la biblioteca estándar.
- El modelo de x86 y Linux: ensayado, no demostrado igual que el real.
- El ejecutable `rattle`: su backend está verificado en el fuente, pero el binario no, porque enlaza AnTT y musl.
- Bazel, las cachés y SHA-256.

Huecos conocidos que el propio repositorio admite: AnTT ha aceptado afirmaciones falsas por ficheros viejos en caché. Un contrato puede decir menos de lo que parece sin avisar. Unos agentes de IA auditaron casi todo y encontraron "decenas de errores" en el front end, en el código externo y en los contratos, ninguno en el backend verificado. La conclusión del propio documento: "since every search has found something, you should expect more".

Un desarrollador externo encontró tres programas válidos que el analizador "verificado" rechaza. Su tesis: la prueba muestra que el analizador cumple su especificación, pero no que la especificación diga lo que querían sus autores **[Artículo, blog modulovalue]**.

### 4.5 Estado, licencia y si se puede usar

- **Estado**: vista previa de investigación. Sin mantenimiento. No acepta contribuciones. Sin auditoría de seguridad.
- **Licencia**: Apache 2.0.
- **Se puede usar ya**, pero solo para experimentar. Requisitos: x86-64 Linux con AVX2, 16 GiB de RAM (32 para compilar el compilador), unos 10 GB de disco, Bazel y Rust. El arranque completo tarda de 4 a 6 horas en 12 núcleos.
- **Para agentes de IA**: trae dos Agent Skills (`skills/rattle` y `skills/antt`). Explican al agente el bucle de trabajo y prohíben hacer trampas.

## 5. Qué es Pacto (lectura local, sin ejecutar nada)

Fuentes: `LEEME.md`, `CLAUDE.md`, `docs/pacto-arquitectura.md`, `docs/especificacion-pacto-0.1.md`, `docs/aliadaos-arquitectura.md` y, en el compilador, `docs/superpowers/specs/2026-12-18-compilador-rust-design.md`, `bancos/RESULTADOS.md` y la estructura de `compilador/`.

### 5.1 Idea

Pacto es un lenguaje que escribe una IA y dirige una persona. La persona ve el "qué" (llaves, efectos, contratos). La máquina se encarga del "cómo". Es la base de un sistema operativo propio (AliadaOS, antes PactoOS) con llaves y canales.

### 5.2 Qué garantiza hoy

Al compilar:

- **Efectos en la firma**. Sin `effects`, la función es pura. Los efectos se propagan hacia arriba.
- **Llaves (capacidades)**. No se fabrican; solo las recibe `main`. No se guardan en registros ni listas. Solo bajan, nunca se devuelven. Se pueden restringir (`restrict`), nunca ampliar. La firma de `main` es el manifiesto de permisos del programa.
- **Propiedad y préstamos** sin tiempos de vida. La llamada repite el modo de paso (`ref`, `mut`).
- **`match` exhaustivo**, contratos puros y tipos cuando se conocen.

Al ejecutar (nivel 1):

- `requires` y `ensures` como aserciones, con frase en español.
- Desbordamiento, índices, división por cero, tipos refinados: se comprueban y paran el programa.
- Llaves de disco limitadas a una carpeta. En el binario nativo, con `openat2` y `RESOLVE_BENEATH`.

Herramientas para personas: `explica` (explicación en español sin IA), `modelo`, `traza`, Pacto Estudio, el patio y PactoCode. Diagnósticos en JSON con arreglos y un campo `riesgo` para el agente.

### 5.3 Hasta dónde llega su verificación

- Los niveles 2 (pruebas por propiedades) y 3 (prueba formal con Z3 y, si no basta, Lean) están **diseñados pero no hechos**. Hoy se comportan como el nivel 1.
- El compilador en Rust (F1 y F2 hechas) genera LLVM IR en texto y lo compila con `clang -O2`, para x86-64 y ARM64. La MIR lleva cada comprobación como instrucción (`Check`), para quitarla cuando se demuestre.
- La fase F3 prevé un análisis de intervalos que quite comprobaciones demostradas. No es una prueba formal verificada.
- Nada del compilador está demostrado. LLVM, `clang`, el runtime en Rust y el sistema operativo son base de confianza.
- Rendimiento medido **[local, `bancos/RESULTADOS.md`]**: con todas las comprobaciones, Pacto queda entre 1,12 y 1,21 veces el tiempo de C con `clang -O2`.

Ojo, hay una tensión en los documentos de Pacto. La arquitectura dice que la persona lee la firma y los contratos. El diseño del compilador del 18 de diciembre dice que la persona "nunca mira el código fuente, ni siquiera las firmas", y lo ve todo en PactoCode.

## 6. Comparación

### 6.1 Tabla

| Aspecto | Rattle | Pacto |
| --- | --- | --- |
| Para quién | Código escrito por IA, verificado por máquina | Código escrito por IA, dirigido por una persona |
| Base | Dialecto de Rust con tipos dependientes | Lenguaje propio parecido a Rust y ML, más simple |
| Contratos | `requires`/`ensures` en AnTT, demostrados al compilar | `requires`/`ensures` en Pacto, con frase; comprobados al ejecutar |
| Desbordamiento e índices | Obligación de prueba; sin comprobación al ejecutar | Comprobación al ejecutar; plan de quitar las demostradas |
| Efectos y permisos | Tres niveles gruesos (`total`, `never_panics`, `unconfined`). Los efectos son "pregunta abierta" | Efectos uno a uno y llaves de capacidad. Es el centro del diseño |
| Memoria | Propiedad, préstamos con tiempos de vida, tipos lineales | Propiedad, préstamos sin tiempos de vida (regiones en 0.2) |
| Terminación | Demostrada con medidas | Se para al ejecutar (R0009, R0010) |
| Compilador | Propio, autoalojado, backend demostrado hasta x86 | Rust + LLVM vía `clang`; nada demostrado |
| Hasta dónde llega la prueba | Un modelo formal de x86 y Linux | No hay prueba; hay comprobaciones |
| Base de confianza | AnTT, front end, modelo de máquina, Bazel | Comprobador, LLVM, `clang`, runtime, sistema |
| Plataformas | Solo x86-64 Linux sin glibc | x86-64 y ARM64 hoy; WASM y m68k previstos |
| Para la persona | Contratos en notación matemática (AnTT, Unicode). Legibilidad, "pregunta abierta" | `explica`, PactoCode, vista en español |
| Para el agente | `.dev` lista las metas abiertas y el texto a pegar; Skills | JSON con arreglos y riesgo |
| Estado | Investigación, sin mantenimiento | Prototipo activo, compilador en marcha |
| Licencia | Apache 2.0 | MIT o Apache 2.0, a elegir |
| Coste de uso | 16 a 32 GiB, horas de arranque, Bazel | Ligero; prototipo sin dependencias |

### 6.2 Dónde se solapan

- La tesis: cuando la IA escribe casi todo el código, hace falta que una máquina compruebe lo que hace. Los dos lo dicen.
- Contratos en la firma con las mismas palabras: `requires` y `ensures`.
- Propiedad y préstamos al estilo Rust.
- Quitar comprobaciones de límites y desbordamiento cuando se demuestra que sobran.
- Una MIR donde viven las comprobaciones o las obligaciones.
- Bucle de agente contra el compilador, con salida pensada para la IA.
- x86-64 nativo y la idea de autoalojarse.

### 6.3 Dónde se diferencian

- **Profundidad de la prueba**. Rattle demuestra. Pacto, hoy, comprueba al ejecutar. Es la diferencia mayor.
- **Permisos**. Pacto es mucho más fino: llaves que solo bajan, `restrict`, manifiesto en `main`, correspondencia con el kernel. Rattle no tiene capacidades; solo distingue "hace E/S o no".
- **La persona**. Pacto pone a la persona en el centro, con explicaciones en español. En Rattle, la persona debe leer contratos en AnTT, y el propio proyecto admite que su legibilidad está por resolver.
- **Sencillez**. Pacto evita tiempos de vida y tipos dependientes. Rattle los usa a fondo.
- **Alcance**. Rattle es un lenguaje. Pacto es lenguaje, interfaz y sistema operativo con la misma regla de llaves.

### 6.4 ¿Competencia o complemento? [Inferencia]

Sobre todo complemento.

- Rattle resuelve "¿hace el código lo que dice el contrato?". Pacto resuelve, sobre todo, "¿qué puede tocar este código y entiende la persona lo que promete?". Son preguntas distintas y las dos hacen falta.
- Rattle no es un producto. No se mantiene, no acepta cambios y pide máquinas grandes. No compite por usuarios hoy.
- Sí compite en el relato. Cuando Pacto diga "la máquina demuestra el cómo", la gente lo medirá contra Rattle. Hoy Pacto no demuestra; comprueba.

## 7. Ideas que Pacto podría tomar [Inferencia]

1. **Un modelo de amenazas escrito.** Copiar la forma de `THREAT_MODEL.md`: qué se garantiza, en qué condiciones, qué es base de confianza y qué huecos se conocen. Para Pacto: comprobador, LLVM, `clang`, runtime, `openat2`, sistema. Da credibilidad antes de anunciar.
2. **Prohibir las trampas del agente.** La Skill de Rattle dice: nunca pases debilitando un contrato, endureciendo un `requires` o marcando algo como no probado, salvo que te lo pidan. Pacto puede hacerlo regla y además señalarlo en PactoCode como cambio que pide revisión ("el contrato de pay se ha relajado" ya está en el diseño).
3. **Probar que el contrato no es débil.** Consejo de Rattle: rompe el cuerpo a propósito y comprueba que la compilación lo rechaza. Es una prueba por mutación. Encaja muy bien en el nivel 2 de Pacto.
4. **Listar lo que se asume.** Rattle escribe los axiomas del código externo en un fichero aparte. Pacto puede sacar en `modelo` todo lo que no está comprobado: llamadas al runtime, futuros bloques `unsafe`, comprobaciones que quedan. PactoCode lo enseñaría como "lo que hay que creerse".
5. **Cada comprobación, una obligación con nombre.** La MIR de Pacto ya tiene `Check`. Se puede dar a cada uno un nombre estable y pedirle al agente que lo cierre, igual que Rattle lista las metas abiertas.
6. **Propiedades en la firma.** Algo como `never_panics` o `total` (termina y no hace E/S) añadiría promesas fáciles de entender para la persona. Encaja con los efectos de Pacto.
7. **Tipos lineales para recursos.** "Hay que consumirlo una vez" sirve para cosas que se deben cerrar o confirmar, como transacciones o canales de AliadaOS.
8. **Invariantes de tipo.** Los tipos refinados de Pacto podrían crecer a registros con invariantes, como los campos fantasma de Rattle.
9. **Una Skill de Pacto** en el repositorio, para que cualquier agente sepa escribir Pacto. Rattle demuestra que es una forma barata de bajar la barrera de un lenguaje nuevo.
10. **Mirar el modelo x86 de Rattle** (Apache 2.0, en Lean). A largo plazo podría servir para ensayar binarios de Pacto contra un modelo formal. Es caro; solo para cuando llegue el nivel 3.

## 8. Riesgos y oportunidades para Pacto [Inferencia]

### Riesgos

- **Listón alto.** Anthropic ya enseña código verificado hasta x86, con zlib y un trazador de rayos. Cualquier frase de Pacto que suene a "demostrado" se comparará con eso. Conviene revisar los textos públicos (LEEME, arquitectura, Show HN) y decir "comprobado al ejecutar" donde toque.
- **Quitar comprobaciones sin prueba.** La F3 quiere ser "más rápida que C" quitando comprobaciones con un análisis de intervalos. Si ese análisis falla, aparece comportamiento indefinido. Ese análisis pasa a ser base de confianza y no está demostrado. Rattle lo evita con pruebas que comprueba AnTT.
- **La especificación no dice lo que se quería.** Es el fallo que encontraron en el analizador de Rattle. En Pacto pesa más si la persona ya no lee ni las firmas: PactoCode debe contar los contratos con fidelidad total.
- **Nombre y foco.** En redes ya se habla de "el lenguaje de Anthropic para el código de IA". Pacto debe distinguirse claro: permisos, persona al mando, sencillez, varias plataformas.

### Oportunidades

- **La tesis queda validada.** Anthropic apuesta por lenguajes verificables para código de IA. Eso ayuda a explicar Pacto.
- **El hueco de los efectos.** Rattle deja los efectos como pregunta abierta. Las llaves y efectos de Pacto son justo eso, y más finos.
- **El hueco de la legibilidad.** Rattle admite que sus contratos son difíciles de leer. `explica` y PactoCode son una respuesta concreta.
- **El hueco práctico.** Rattle no se mantiene, solo corre en x86-64 Linux y pide horas y mucha memoria. Un lenguaje ligero, con ARM64 y WASM, tiene espacio.
- **Camino al nivel 3.** Rattle muestra que con tácticas automáticas y ayuda de IA se cierran muchas pruebas. Refuerza el plan de nivel 3 de Pacto, y sugiere guardar pruebas comprobables por una máquina, no solo respuestas de Z3.

## 9. Qué no se verificó

- No compilé ni ejecuté Rattle ni Pacto. Todo sale de leer documentos y código.
- No leí `antt/README.md` ni los `CLAIM.md` del modelo x86; uso lo que resume el README principal.
- No confirmé en la fuente primaria la autoría de Levent Alpöge ni el papel de Claude en la prueba de la Hipótesis de Riemann Generalizada.
- No confirmé en la fuente primaria la cita "We believe formal verification...".
- No encontré un anuncio en anthropic.com. Puede existir y no estar indexado.
- No medí el rendimiento de Rattle; sus cifras son de Anthropic y preliminares.
