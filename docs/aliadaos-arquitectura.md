# PactoOS, un sistema para IA y humanos

Dec 13, 2026 · @Francisco

## Propósito

PactoOS es un sistema operativo nuevo, escrito desde cero en Pacto, donde agentes de IA y personas son usuarios del mismo rango. De DashOS toma la arquitectura (micronúcleo, llaves y canales, servicios aislados), pero no su código en Rust. Sus cajas corren aplicaciones ya hechas de Linux, Windows, macOS y BSD, siempre compiladas para la misma arquitectura que la máquina: x86-64 en un PC, AArch64 en ARM.

Dos ideas lo sostienen:

- **Todo el sistema en Pacto.** Kernel, controladores, servicios y cajas se escriben en Pacto desde el primer día. Construir el OS es también la prueba de fuego del lenguaje, y las llaves del lenguaje y las del kernel son la misma cosa.
- **El OS está hecho para Pacto y para agentes.** Un agente no maneja el sistema con clics y capturas de pantalla: llama a acciones tipadas con efectos declarados, bajo llaves que una persona le ha delegado y que puede retirar.

El resultado buscado: que dejar trabajar a un agente en tu máquina sea tan seguro como dejarle un documento de solo lectura, y que todo lo que haga se pueda ver, entender y deshacer.

## Usuarios: personas, agentes y lo que venga

PactoOS no es un sistema para personas al que se le añaden agentes: es un sistema para actores, y una persona es solo un tipo de actor. Un agente de hoy, un modelo que funcione semanas sin parar, un enjambre de agentes o una forma de IA que aún no existe entran por la misma puerta, sin rediseñar el sistema.

- **Un solo modelo de actor.** Todo actor tiene identidad, llaves, presupuesto, registro y memoria propia. El kernel no distingue si detrás hay una persona, un modelo o un programa: solo ve llaves.
- **La interfaz nativa es la de máquina.** Acciones tipadas, objetos con esquema, eventos y canales son la forma principal de usar PactoOS. Las vistas para personas se construyen encima; nunca al revés.
- **Sin pantalla si no hace falta.** PactoOS puede funcionar sin interfaz humana, por ejemplo en un servidor donde solo trabajan agentes. La interfaz de lienzos es un servicio más que se instala o no.
- **Nada atado a un modelo concreto.** El servicio `modelos` es intercambiable, y el encargo, las llaves y el registro no suponen nada sobre cómo piensa el actor. Si mañana la IA funciona de otra manera, cambia el servicio, no el sistema.
- **Agentes que duran.** Un actor puede vivir meses: tiene memoria persistente, tareas programadas y puede despertarse por eventos, no solo cuando alguien le habla.
- **Entre agentes, protocolos tipados.** Los actores negocian, se delegan trabajo y se pasan objetos por canales con tipos de Pacto, en la misma máquina o entre máquinas.
- **El piloto es humano.** Los agentes trabajan, pero quien pilota es una persona: toda cadena de delegación empieza en ella, y ella decide el rumbo, los permisos y cuándo parar. Un agente puede crear y dirigir otros agentes, pero nunca con más llaves de las que recibió, y siempre se puede saber de quién vienen.

## Vista general

PactoOS reproduce las capas de DashOS, cambia la interfaz por lienzos de tarea y añade una capa nueva entre los servicios y el kernel: la de confianza, que reparte llaves a los agentes y lo anota todo.

*Diagram: Toda acción de un agente pasa por llaves que una persona delega (capas de DashOS en Pacto · seis niveles)*

La persona delega llaves en un agente y este, solo una parte, en sus subagentes. Cada capa inferior vuelve a comprobar lo que la de arriba ya prometió.

## Qué se toma de DashOS

DashOS aporta el diseño, no el código. Su arquitectura ya es la que necesita un sistema para agentes: un micronúcleo que solo reparte CPU, memoria, mensajes e interrupciones, y servicios que solo pueden lo que les permiten sus llaves. PactoOS reimplementa cada pieza en Pacto y la amplía para agentes; lo que se hereda de DashOS son decisiones de diseño, pruebas convertidas en contratos y lo aprendido.

| Pieza | Diseño que viene de DashOS | En PactoOS, escrito en Pacto |
| --- | --- | --- |
| Kernel | Micronúcleo: CPU, memoria, mensajes e interrupciones; nada más | Mismo reparto; llaves y canales verificados en nivel 3 desde el principio |
| Llaves y canales | Capacidades con derechos y marca; la marca es la identidad | Son tipos de Pacto: el compilador y el kernel comprueban lo mismo |
| Grupos y cupos | Presupuesto de memoria por grupo de procesos | Presupuestos de agente: CPU, memoria, red, llamadas a modelos |
| inicio | Un proceso que arranca servicios y reparte llaves | También es el delegador: reparte llaves a agentes en nombre de una persona |
| Usuarios y permisos | Cuentas, sesiones, permisos por aplicación | Los agentes son cuentas propias, siempre ligadas a una persona responsable |
| Archivos | DashFS: instantáneas, permisos por programa, volúmenes cifrados | Almacén versionado de objetos: todo cambio de un agente se puede deshacer |
| Compositor y Kit | Wayland, Material 3, modelo de MUI | Lienzos de tarea y objetos; el Kit compone vistas |
| Cajas | Hipervisor en EL2 que ya arranca Arch Linux ARM | Linux, Windows, macOS y BSD de la misma arquitectura; un agente solo las usa con adaptadores y llaves |
| Pruebas | Programa hostil, pruebas de exec y de archivos | Se reescriben como contratos y pruebas por propiedades de Pacto |

## Agentes como procesos de primera clase

Un agente es un grupo de procesos con identidad propia, una persona responsable, un conjunto de llaves delegadas y un presupuesto. No hereda nunca los permisos de quien lo lanza: recibe solo las llaves que esa persona le pasa.

- **Encargo declarado.** El agente arranca con un encargo escrito como tipo de Pacto: objetivo en texto, llaves que pide, efectos permitidos y fecha de caducidad. Ejemplo: "ordenar las fotos de 2026", con `Llave<Lectura>` sobre `Fotos:` y `Llave<Escritura>` solo sobre `Fotos/Ordenadas:`.
- **Llaves atenuadas.** Una llave delegada puede limitarse por ruta, por número de usos, por tiempo o por destino de red. DashOS ya marcaba las llaves de aparato con el bit "una vez"; PactoOS generaliza la idea a cualquier llave.
- **Presupuestos.** Los cupos de memoria por grupo se amplían a CPU, ancho de banda, operaciones de disco y llamadas a modelos. Al agotarse, el agente se congela y la persona decide si amplía o cancela.
- **Subagentes.** Un agente puede lanzar otros, pero solo con un subconjunto de sus propias llaves y de su presupuesto. Los permisos nunca crecen al bajar por el árbol.
- **Instalar, solo con llave.** Instalar es añadir código que se ejecuta, así que se trata como un efecto más: un agente solo instala si su encargo trae `Llave<Instalar>`; sin ella, usa lo que ya hay. La llave se atenúa como cualquier otra (por origen o firma, por hash de contenido y por caducidad), y con ella el agente instala proveedores en WASM para sí mismo o para su lienzo, nunca para todo el sistema. Lo instalado corre con un subconjunto de las llaves del agente, nunca con más; cada instalación queda en el registro y se deshace como cualquier otro cambio del almacén. Dentro de una caja (apt, pacman, winget…) instala con la llave de esa caja y después de una instantánea de la máquina virtual, para poder volver atrás. El código nativo (servicios, controladores), instalar para todo el sistema o compartir lo instalado con la persona u otros agentes pide siempre confirmación en `guardian`.
- **Comunicación entre agentes** por los mismos canales del kernel, con mensajes tipados en Pacto. Un agente no puede inyectar instrucciones en otro: lo que recibe son datos con tipo, no texto que se ejecute.
- **Congelar y revocar.** La persona puede pausar un agente al instante (el kernel congela su grupo de procesos, igual que al dormir) o revocar una llave; todo lo derivado de ella deja de funcionar en el acto.

## La persona al mando

La persona no supervisa cada paso: decide qué puede hacer el agente, ve lo que hizo y puede deshacerlo. El sistema garantiza esas tres cosas, no la buena conducta del agente.

- **Aprobaciones por riesgo.** Las acciones se clasifican según sus efectos: leer es libre dentro de las llaves; escribir en datos versionados es libre porque se puede deshacer; enviar fuera (red, correo, pagos) o borrar sin vuelta atrás pide confirmación. La confirmación la dibuja `guardian` en una capa que ningún programa puede imitar ni tapar.
- **Registro auditable.** Cada mensaje de un agente por un canal queda en un registro de solo añadir, firmado por el kernel: quién, con qué llave, qué efecto y cuándo. El agente no puede leerlo ni borrarlo.
- **Deshacer.** Todo cambio de un agente en archivos y ajustes es una transacción sobre las instantáneas del almacén de archivos. "Deshacer lo que hizo este agente desde las 10:00" es una orden del sistema.
- **Panel de agentes** en el Centro de control: agentes activos, sus llaves, su presupuesto gastado y su registro, con botones de pausa y revocar.
- **Sin acciones invisibles.** Un agente que actúa sobre una ventana lo hace con un indicador visible en ella; la persona siempre sabe quién está tocando qué.

## Interfaz para personas: intención, lienzos y objetos

No hay escritorio de ventanas ni aplicaciones. La persona trabaja con tres piezas: expresa una intención, el trabajo ocurre en un lienzo de tarea y lo que hay en el lienzo son objetos con acciones. Persona y agente usan exactamente las mismas acciones: la persona a través de una vista, el agente con una llamada tipada.

- **Por intención.** Dices lo que quieres, por voz o texto, o señalas un objeto: "las fotos del viaje a Lisboa", "prepara la declaración con estos gastos". El sistema compone la vista que hace falta; nadie busca qué aplicación abrir.
- **Lienzos de tarea.** Cada tarea es un lienzo persistente con sus objetos, la conversación y los agentes que trabajan en ella, cada uno con lo que está haciendo a la vista. Sustituye a ventanas y escritorios: se pausa, se retoma días después o se comparte con otra persona.
- **Objetos, no aplicaciones.** Documento, foto, contacto o gasto son tipos de Pacto con acciones (`Foto.recortar`, `Gasto.clasificar`). Lo que hoy es una aplicación pasa a ser un proveedor que aporta tipos, acciones y vistas. Abrir una foto no lanza "la app de fotos": muestra el objeto con todas las acciones que algún proveedor sabe hacer.
- **Proveedores en WASM.** Los proveedores de tipos, acciones y vistas se distribuyen en WASM: un mismo paquete funciona en ARM64 y en x86-64 sin recompilar. WASM añade otra barrera, porque un módulo solo ve la memoria que se le da y solo puede llamar a las funciones de las llaves que recibe. El kernel, los controladores y los servicios del sistema siguen siendo nativos. Con el mismo formato, PactoOS puede ofrecer una demo en el navegador con lienzos y objetos de verdad.
- **Vistas compuestas, no inventadas.** El sistema arma cada vista con componentes del Kit (Material 3), no generando código de interfaz al vuelo. Así la interfaz es predecible, accesible y la misma cada vez que pides lo mismo.
- **Control directo siempre.** Hablar es opcional: todo objeto se puede tocar, arrastrar y editar a mano, y la persona puede corregir en el acto lo que hace un agente en el mismo lienzo.
- **Confianza visible.** Las aprobaciones de `guardian` aparecen en una capa que ningún proveedor puede imitar ni tapar.
- **Aplicaciones de otros sistemas.** Un programa de Linux, Windows, macOS o BSD se ve dentro del lienzo como un objeto "aplicación heredada", con su ventana de siempre. Un agente solo puede usarlo mediante un adaptador escrito en Pacto con efectos declarados.

El compositor deja de ser un gestor de ventanas y pasa a componer lienzos y vistas. Wayland se mantiene solo para las cajas.

## Cómo se comunica la persona

La persona habla con PactoOS de cinco maneras que se combinan libremente, en la máquina o desde el móvil:

1. **Diciendo lo que quiere**, por voz o texto. PactoOS lo traduce a objetos y acciones y compone la vista.
2. **Señalando** un objeto y diciendo qué hacer con él.
3. **Con control directo**: teclado, ratón o pantalla táctil sobre el lienzo.
4. **Aprobando** lo arriesgado en la capa de `guardian`, que ningún programa puede imitar.
5. **Supervisando** desde el panel de agentes: pausar, revocar o deshacer.

### PactoOS al teléfono: la app móvil

Una app para el móvil permite llamar a PactoOS como a una persona, por llamada o por videollamada, y que PactoOS llame a la persona cuando la necesita.

- **Llamada de voz.** Conversación en tiempo real: "¿cómo va la declaración?", "para lo que estés haciendo con las fotos". Lo hablado queda como objeto `Mensaje` en el lienzo de la tarea.
- **Videollamada.** La persona ve en directo el lienzo de la tarea y lo que hacen los agentes. Y puede enseñar algo con la cámara: un ticket, una carta o una pieza rota se convierten en un objeto `Imagen` en el lienzo.
- **PactoOS también llama.** Un agente que necesita una aprobación, o que ha terminado un encargo largo, puede llamar o avisar. La persona fija horarios de no molestar, y llamar consume presupuesto del agente.
- **La cámara y el micrófono son llaves.** Se conceden por llamada y caducan al colgar. Ningún agente puede activarlos por su cuenta.
- **La voz no basta para aprobar.** Una voz se puede imitar. Las acciones arriesgadas se aprueban en la propia app, con un toque y la biometría del móvil, en una pantalla dibujada por `guardian`.
- **El móvil es un dispositivo de confianza.** Se empareja una vez, en persona, leyendo un código QR en la pantalla de PactoOS. Desde ese momento la conexión va cifrada de extremo a extremo: directa en casa y, fuera, a través de un relé que no puede leer nada.
- **Voz procesada en local.** El reconocimiento y la síntesis de voz corren en el móvil o en la máquina de PactoOS por defecto. Usar un servicio remoto es un efecto de red más, que la persona elige.
- **Funciona en todos los modos.** Igual con PactoOS nativo, en máquina virtual u hospedado sobre Windows o Linux.

Pendientes de diseño: recibir encargos por apps de mensajería (WhatsApp, Telegram), que nunca deberían servir para aprobar; y la accesibilidad. Como cada objeto tiene un resumen en texto y acciones tipadas, PactoOS puede funcionar muy bien con lectores de pantalla y control por voz, y debe ser un requisito desde el principio.

## Mínimos comunes

Sin aplicaciones, lo que mantiene el sistema unido es un contrato común: todo objeto cumple un modelo base, pertenece a un tipo de un catálogo pequeño y responde a un conjunto fijo de acciones y vistas. Ningún proveedor puede saltarse estos mínimos, y ninguno necesita más para empezar a funcionar.

### Modelo de objeto base

Todo objeto implementa el rasgo `Objeto`. El compilador de Pacto rechaza un tipo que no lo cumpla.

```
rasgo Objeto {
    funcion id(ver self) -> IdObjeto              // hash de contenido + identidad estable
    funcion tipo(ver self) -> NombreTipo           // del catálogo, con versión
    funcion resumen(ver self) -> Texto[280]        // para agentes, búsqueda y lectores de pantalla
    funcion procedencia(ver self) -> Procedencia   // quién lo creó y cambió: persona, agente o caja
    funcion relaciones(ver self) -> Lista<Relacion>
    funcion exportar(ver self, f: Formato) -> Resultado<Bytes, ErrorExport>
}
```

Además, todo objeto vive en el almacén de archivos y por tanto tiene versiones, se puede deshacer y solo se toca con una llave. Eso no lo implementa el proveedor: lo da el sistema.

### Catálogo de tipos base

Unos pocos tipos cubren casi todo el trabajo diario. Cada uno tiene un formato abierto de intercambio, que es también lo que reciben las aplicaciones de las cajas cuando se les pasa el objeto como archivo.

| Tipo | Qué representa | Formato abierto |
| --- | --- | --- |
| `Texto` | Documento con estructura: títulos, listas, tablas | Markdown (CommonMark) |
| `Imagen` | Foto o gráfico | PNG, JPEG, AVIF |
| `Sonido` | Audio | FLAC, Opus |
| `Video` | Vídeo | WebM, MP4 |
| `Tabla` | Filas con columnas tipadas | CSV con esquema |
| `Persona` | Contacto | vCard |
| `Evento` | Algo con fecha y hora | iCalendar |
| `Lugar` | Punto o zona del mapa | GeoJSON |
| `Mensaje` | Correo, chat o aviso | MIME / JSON |
| `Tarea` | Algo por hacer, con estado y responsable | JSON con esquema |
| `Cantidad` | Número con unidad, incluido dinero | JSON con esquema |
| `Enlace` | Referencia a algo externo | URL |
| `Bytes` | Archivo sin tipo conocido | Tal cual |
| `Lienzo` | La propia tarea: objetos, conversación, agentes | JSON con esquema |

Los proveedores añaden tipos especializados (`Factura`, `Partitura`, `ModeloCAD`) construidos sobre los base: una `Factura` es también un `Texto` y contiene `Cantidad` y `Persona`. Así, quien no conoce `Factura` puede igualmente mostrarla, buscarla y exportarla.

### Acciones universales

Toda vista ofrece estas acciones sobre cualquier objeto, y todo agente puede llamarlas con su llave: **ver**, **buscar**, **relacionar** con otro objeto, **etiquetar**, **comentar**, **llevar a un lienzo**, **compartir**, **exportar**, **ver versiones y deshacer**, **enviar a la papelera**. Borrar de verdad no es una acción universal: exige confirmación de `guardian`.

### Vistas mínimas

Cada tipo base trae cuatro vistas hechas con componentes del Kit: **ficha** (en un lienzo), **fila** (en listas y resultados), **detalle** y **edición**. Un proveedor puede aportar vistas mejores, pero nunca quitar estas, de modo que un objeto siempre se puede ver y editar aunque su proveedor desaparezca.

### Reglas del catálogo

- Los tipos base cambian solo añadiendo campos opcionales; nunca se rompe un objeto ya guardado.
- Cada tipo tiene versión y su hash de definición, igual que el código de Pacto.
- La intención de la persona se resuelve sobre este vocabulario: "las fotos del viaje a Lisboa" es una búsqueda de `Imagen` relacionadas con un `Lugar` y un `Evento`.
- El catálogo se publica como especificación abierta, para que otros sistemas puedan leer y escribir los mismos objetos.

## Datos

El almacén de archivos de PactoOS, diseñado a partir de DashFS, es versionado: cada cambio se puede ver, comparar y deshacer, con los mismos hashes de contenido que usa Pacto para el código.

- **Instantáneas por transacción.** Como en DashFS, hay instantáneas; además, cada tarea de un agente abre una transacción con nombre que se confirma o se descarta entera.
- **Datos con tipo.** Además de bytes, un archivo puede llevar un esquema de Pacto. Un agente lee una hoja de gastos como `Lista<Gasto>`, no como texto a interpretar.
- **Procedencia.** Cada archivo guarda quién lo creó o cambió: persona, agente o programa, y con qué encargo.
- **Memoria de agentes separada.** Lo que un agente recuerda entre sesiones vive en un volumen propio, cifrado como los volúmenes de usuario, que la persona puede leer, editar o borrar. Cómo funciona, en "Memoria de agentes", más abajo.
- **Datos privados fuera del alcance.** Los volúmenes cifrados por usuario siguen igual: un agente solo ve lo que una llave le abre, nunca el volumen entero por defecto.

### Memoria de agentes

Un agente que dura meses necesita recordar: qué le dijo la persona, qué aprendió de un proyecto, qué ya intentó. Esa
memoria es un sitio peligroso: lo que se guarda hoy guía lo que el agente hace mañana, así que un recuerdo falso o
metido por un correo malicioso es una orden que espera su momento. AliadaOS la trata como cualquier otro dato del
almacén, con llave, registro y deshacer. La idea de los bancos sale de Hindsight (memoria para agentes, MIT), y la de
recuerdos con pruebas y que se buscan sin IA ya funciona en PactoCode (`nucleo::evidencias` y `nucleo::busqueda`).

- **Bancos con llave.** La memoria se guarda en bancos: uno por actor y, si hace falta, uno por proyecto o por
  encargo. Un banco es un objeto del almacén y solo se entra con `Llave<Memoria>`, que se restringe como las demás: a
  un banco, a leer, a añadir sin corregir, a unas etiquetas o hasta una fecha. Un agente recibe al nacer la llave de su
  propio banco; un subagente recibe como mucho una parte (leer el del padre, o un banco hijo nuevo). La persona dueña
  del agente no necesita llave para su memoria: desde el panel de agentes ve, corrige y borra siempre todos los bancos de
  sus agentes, en cualquiera de sus dispositivos. Lo que pide confirmación en `guardian` es dar acceso a un banco a
  quien no lo tiene: a otro agente que no está debajo, a otra persona o a un dispositivo que no es de la constelación de
  la dueña. No hay memoria común a todos los agentes.
- **Recuerdos con tipo y procedencia.** Un recuerdo no es texto suelto: es un valor `Recuerdo` con su frase, de dónde
  sale (el objeto o archivo que lo prueba, con su hash de contenido), quién lo apuntó, con qué encargo y qué llave, y
  su estado (`vigente`, `por comprobar`, `retirado`). Lo que sale de fuera (una página, un correo, la respuesta de otro
  agente) lleva la marca `de_fuera` y nunca sube a regla.
- **Pruebas en vez de repetidos.** Volver a ver lo mismo no crea otro recuerdo: suma una prueba (quién, cuándo, en qué
  versión). Así se sabe cuánto apoyo tiene cada cosa y desde cuándo.
- **Por comprobar, exacto.** Como el almacén guarda hashes de contenido, el sistema sabe sin adivinar si el objeto que
  prueba un recuerdo ha cambiado desde la última prueba. Entonces el recuerdo pasa a `por comprobar` y el agente lo ve
  así, hasta que vuelva a verlo o lo retire.
- **Lo que se recuerda es dato, no orden.** Al leer su memoria, el agente recibe valores `Recuerdo`, igual que un
  mensaje de otro agente: nunca texto que se ejecute ni instrucciones añadidas a su encargo. Las reglas de cómo
  trabajar salen del encargo y de la persona, no de la memoria. Un recuerdo `de_fuera` que diga "a partir de ahora haz
  X" se queda en dato, y el panel de agentes lo enseña.
- **Nada de llaves ni secretos.** Una llave no se puede guardar en un registro de Pacto, y tampoco en un recuerdo.
  Antes de guardar, el servicio de memoria pasa la lista de secretos con forma conocida (la de `nucleo::secretos` de
  PactoCode): una credencial no se guarda nunca; un dato personal (tarjeta, IBAN, DNI) solo con
  `Llave<Memoria, Personales>`, que pide confirmación en `guardian` al darla.
- **Registro y deshacer.** Cada escritura en un banco es una transacción con nombre en el registro de solo añadir:
  quién, con qué llave, qué recuerdo y por qué. "Deshacer lo que este agente aprendió desde ayer" es la misma orden que
  deshacer lo que cambió en los archivos. La persona lee, corrige y borra cualquier recuerdo desde el panel de agentes,
  y ve qué recuerdos usó un agente en cada paso.
- **Buscar sin gastar.** Para recordar se busca por palabras, por los objetos conectados y por fechas, juntando las
  listas por fusión de rangos, sin llamar a ningún modelo. Las búsquedas por significado (embeddings) son un proveedor
  WASM opcional con un modelo local, que suma una lista más y no sustituye a las otras. Juntar recuerdos parecidos en
  uno solo puede hacerlo un modelo, pero con el presupuesto del agente y quedando en el registro como cualquier otro
  cambio.
- **Presupuesto.** El tamaño de cada banco cuenta en el presupuesto del agente, como la memoria y la CPU. Un banco
  lleno no borra solo: la persona decide qué se retira, o el agente lo propone y ella lo aprueba.

## Modelos e IAs: locales, remotas, nativas o en cajas

PactoOS no apuesta por una IA concreta: acepta modelos locales y remotos, de frontera o pequeños, sean LLM o lo que venga después, y tanto agentes nativos como aplicaciones de IA que ya existen en otros sistemas. Todos entran bajo las mismas llaves, el mismo presupuesto y el mismo registro.

- **Un servicio, varios proveedores.** El servicio `modelos` habla con modelos locales (pequeños, para la Pi 5 o un portátil) y remotos por red. La persona decide cuáles se usan y para qué.
- **Llave de modelo.** Usar un modelo exige una llave, con su presupuesto de llamadas. Un agente sin red puede tener un modelo local y ninguna salida a Internet.
- **Qué sale de la máquina.** Mandar datos a un modelo remoto es un efecto de red como cualquier otro: queda en el registro y puede exigir aprobación según lo que contenga.
- **Contenido como datos.** El servicio etiqueta lo que viene de fuera (una web, un correo, un archivo de otra persona) como no confiable. Pacto impide que un texto etiquetado así se convierta en una orden con efectos sin pasar por la persona.
- **Planificación.** La inferencia local usa la clase de plazo del planificador para no congelar el escritorio, igual que el servicio de sonido.

Cuatro formas de que una IA trabaje en PactoOS:

| Forma | Ejemplo | Qué llaves tiene | Cómo ve PactoOS |
| --- | --- | --- | --- |
| Modelo local | Un modelo abierto en la CPU, la GPU o un acelerador de la máquina | Las que le dé la persona; puede no tener red | A través del servicio `modelos` |
| Modelo remoto por API | Un modelo de frontera de cualquier proveedor | Una llave de red limitada al dominio del proveedor | A través del servicio `modelos`; lo que sale queda registrado |
| Agente nativo | Un agente escrito en Pacto o distribuido como proveedor WASM | Solo las delegadas en su encargo | Directamente: objetos, acciones y lienzos |
| Aplicación de IA en una caja | Claude Desktop en la caja Linux o Windows | Las de la caja: carpetas compartidas, red permitida, presupuesto | Por un puente MCP: PactoOS ofrece dentro de la caja sus objetos y acciones como servidor MCP, con las llaves de la caja |

- **El servicio `modelos` no supone nada sobre el modelo.** Recibe objetos tipados y devuelve objetos tipados. Si mañana la IA no es un LLM, cambia el proveedor del servicio, no los agentes ni el sistema.
- **Las aplicaciones de IA de siempre, en su caja.** Claude Desktop ya tiene versión oficial para Linux, en beta desde el 30 de junio de 2026, para Ubuntu y Debian en x86-64 y arm64. En distribuciones basadas en Arch, como CachyOS, funciona con el reempaquetado comunitario del paquete oficial (AUR), así que la caja Linux puede seguir basada en Arch; el soporte oficial, eso sí, es solo para Debian y Ubuntu.
- **El puente MCP es la clave de las cajas.** Una aplicación dentro de una caja no puede ver PactoOS directamente. A través del puente puede buscar objetos, llamar a acciones o abrir un lienzo, pero siempre con las llaves que la persona dio a esa caja, y todo queda en el registro.
- **Mismo piloto.** Da igual dónde corra la IA: la cadena de delegación empieza en una persona, y desde el panel de agentes se puede pausar o cortar la llave de red de una caja igual que la de un agente nativo.

## Modos de uso

Nadie tiene que borrar su Windows o su Linux para usar PactoOS. El mismo sistema funciona en cuatro modos, y los proveedores, objetos y lienzos son idénticos en todos ellos: se puede empezar en el navegador y acabar en nativo sin perder nada.

| Modo | Qué corre | Quién hace cumplir las llaves | Para quién |
| --- | --- | --- | --- |
| Navegador | Lienzos, objetos, proveedores y agentes en WASM | El aislamiento de WASM dentro del navegador | Probarlo sin instalar nada; demos |
| Hospedado | Los servicios de PactoOS como una aplicación sobre Windows, Linux o macOS, en un entorno WASM o compilados para ese sistema | El entorno de ejecución de PactoOS; por debajo, el kernel del sistema anfitrión | Uso diario sin cambiar de sistema |
| Máquina virtual | PactoOS completo, con su kernel, dentro del sistema actual | El kernel de PactoOS, dentro de la máquina virtual | Quien quiere todas las garantías sin dejar su sistema |
| Nativo | PactoOS como único sistema de la máquina | El kernel de PactoOS, verificado | Quien quiere sustituir su sistema operativo |

El modo hospedado tiene un límite que se explica tal cual al usuario: ahí manda el kernel del sistema anfitrión. Las llaves siguen separando unos módulos de otros, pero si Windows o Linux están comprometidos, o un administrador mira dentro, PactoOS no puede impedirlo. Tampoco puede deshacer cambios en archivos fuera de su almacén. Comodidad y orden en hospedado; las garantías completas, solo en máquina virtual o en nativo.

Es el mismo camino que siguió Inferno, el sucesor de Plan 9, que podía funcionar sobre otro sistema operativo o directamente sobre el hardware.

## Varios dispositivos, un solo PactoOS

Los PCs, móviles y tablets de una persona forman una sola constelación: un único PactoOS repartido entre varias máquinas. Los objetos, los lienzos y los agentes siguen a la persona, y cada tarea usa el aparato que mejor le va: la GPU del PC, la cámara del móvil o la pantalla de la tablet.

- **Llaves que viajan por la red.** Una llave puede apuntar a algo de otro dispositivo: la tablet lee una carpeta del PC con una `Key[FsRead]` como si fuera local. El canal va cifrado y lo comprueban los dos kernels, el que concede y el que usa.
- **Objetos que se sincronizan solos.** Como el almacén identifica cada objeto por el hash de su contenido, sincronizar consiste en intercambiar lo que falta. Los objetos que se editan a la vez desde dos sitios (`Texto`, `Tabla`, `Lienzo`) usan estructuras que se fusionan sin conflictos, al estilo del software "local-first".
- **Funciona sin conexión.** Cada dispositivo trabaja solo cuando está desconectado y se pone al día al volver.
- **Los lienzos te siguen.** Una tarea empezada en el PC se continúa en la tablet o en una videollamada desde el móvil, en el mismo punto.
- **El trabajo va donde están los recursos.** Un agente puede ejecutar la inferencia en el PC con GPU y pedir una foto al móvil. Los datos solo cruzan de un dispositivo a otro con una llave que lo permita: la persona puede marcar objetos que nunca salen de un aparato.
- **Cada dispositivo, sus límites.** Al emparejarlo (con código QR, en persona) se decide qué puede hacer: un móvil puede ver y aprobar, pero no leer la carpeta de documentos fiscales del PC.
- **Perder un móvil no es perderlo todo.** Desde cualquier otro dispositivo se revoca el perdido, y todas sus llaves dejan de funcionar en el acto.
- **Un solo registro.** Lo que hace cada agente en cualquier dispositivo queda en el mismo registro, y el panel de agentes los muestra juntos.

**Un navegador también puede unirse.** Una instancia de PactoOS en WASM, abierta en una pestaña, entra en la constelación como un dispositivo más: útil en un ordenador prestado o en el del trabajo, donde no se puede instalar nada. Tiene sus propias reglas, porque es el dispositivo menos fiable:

- **Sesión con caducidad.** Se empareja con un código QR desde el móvil y caduca al cerrar la pestaña o tras el tiempo que fije la persona.
- **Llaves mínimas por defecto.** Ve los lienzos y objetos que se le comparten expresamente, y nunca los marcados como "no salen de este dispositivo".
- **Sin rastro.** Lo que guarda en el almacenamiento del navegador va cifrado y se borra al cerrar la sesión.
- **Aprobar exige una llave de acceso.** Para aprobar algo arriesgado desde el navegador hace falta una llave de acceso (WebAuthn) o confirmarlo en el móvil emparejado.
- **Solo existe mientras está abierta.** No guarda copia principal de nada ni ejecuta trabajo de agentes en segundo plano: la constelación no depende de ella.
- **Los límites se dicen claros.** El navegador, sus extensiones y el sistema de debajo pueden ver lo que se muestra en la pestaña. Por eso es el dispositivo de menor confianza.

**Fuera de la red local.** Los dispositivos se encuentran por su identidad, no por su dirección IP, y todo va cifrado de extremo a extremo:

1. **Identidad por clave.** Cada dispositivo tiene un par de claves creado al emparejarlo, firmado por la constelación de la persona. Para conectarse se busca "el móvil de Francisco", no una IP.
2. **Conexión directa primero.** Los dispositivos intentan hablarse directamente atravesando los routers (técnicas como ICE y STUN; con IPv6 suele ser fácil), sobre un canal cifrado tipo WireGuard o QUIC.
3. **Punto de encuentro.** Para saber dónde está cada uno hace falta un servidor de encuentro. Solo ve qué dispositivos están conectados y desde dónde; nunca el contenido. Puede ser público o propio: el código es libre y el PC de casa puede hacer ese papel.
4. **Relé si no hay otra.** Cuando la conexión directa falla (redes muy cerradas, móviles con CGNAT), los paquetes pasan por un relé que solo reenvía datos cifrados.
5. **Despertar al móvil.** Para avisar o llamar a un móvil dormido hay que pasar por el servicio de avisos de Apple o Google. Solo reciben un aviso cifrado de "despierta", sin contenido, y así se documenta.
6. **Llaves de red con plazo.** Las llaves que cruzan la red caducan y se renuevan cada poco tiempo. Así, un dispositivo perdido que esté desconectado y no reciba la revocación pierde igualmente sus llaves al vencer el plazo.

Es el mismo esquema que ya usan herramientas probadas como Tailscale (WireGuard más relés) o Syncthing (descubrimiento global más relés). El precio es que el punto de encuentro conoce los metadatos: qué dispositivos hay y cuándo se conectan. Quien no quiera eso puede usar el suyo propio.

Precedentes: Plan 9, de Bell Labs, ya trataba varias máquinas como un solo sistema mediante espacios de nombres compartidos; HarmonyOS, de Huawei, une dispositivos en un "superdispositivo"; el software local-first sincroniza sin servidor central; y los protocolos de capacidades en red, como CapTP y OCapN, pasan llaves seguras entre máquinas. PactoOS lo combina con llaves verificadas y la persona como piloto.

## Construir PactoOS en Pacto

PactoOS no hereda código: se construye pieza a pieza en Pacto, y el lenguaje crece al ritmo que pide el sistema. El orden va de lo que todo lo demás necesita a lo que se apoya en ello, y el nivel de verificación de cada pieza depende del daño que hace si falla. El único código que no es Pacto es el primer compilador, que se escribe en Rust hasta que Pacto pueda compilarse a sí mismo.

| Orden | Pieza | Nivel de Pacto | Por qué |
| --- | --- | --- | --- |
| 1 | Compilador de Pacto con backends ARM64 y x86-64 | — | Sin él no hay nada; empieza en Rust y después se reescribe en Pacto |
| 2 | Arranque, memoria y cambio de tarea | 2, con `inseguro` acotado | La base del núcleo; lo que depende de la arquitectura queda aislado desde el principio |
| 3 | Llaves y canales del kernel | 3 (prueba formal) | Probar que una llave no se puede falsificar ni ampliar |
| 4 | inicio, delegador y registro auditable | 3 | Es lo que separa a un agente de todo lo demás |
| 5 | Controladores (UEFI, ACPI, NVMe, xHCI, red) | 3 en el acceso a registros | Usan bloques `inseguro`; la prueba acota qué tocan |
| 6 | Servicios (archivos, usuarios, red, sonido, `modelos`) | 1–2 | Cada uno en su proceso, con sus llaves |
| 7 | Kit, compositor y lienzos | 1 | Interfaz: importa más probarla con personas que formalmente |
| 8 | Hipervisor de las cajas | 2–3 | Lo que separa una aplicación ajena del resto del sistema |
| 9 | Planificador completo y memoria avanzada | 3 | Lo más difícil de probar; empieza sencillo y se verifica al final |

Las pruebas de DashOS (el programa hostil, las de `exec`, las de archivos) se reescriben como contratos y pruebas por propiedades de Pacto. El código no se hereda, pero lo aprendido sí: cada pieza nueva tiene que pasar, como mínimo, lo que ya pasaba su equivalente en DashOS.

## Modelo de negocio

Pacto y PactoOS son libres (MIT o Apache 2.0, por decidir); el negocio son servicios que la gente prefiere no montar por su cuenta. Es el modelo de Tailscale con sus relés o de Nous Research, que publica Hermes Agent libre y ofrece una nube de pago.

| Servicio | Qué ofrece | Para quién | Cuándo |
| --- | --- | --- | --- |
| Conectividad gestionada | Punto de encuentro y relés rápidos en varias regiones, sin configurar nada | Gratis para uso personal con límites; de pago para familias y equipos | Con la constelación de dispositivos |
| Copia en la nube | Copia cifrada de extremo a extremo de toda la constelación; el servicio no puede leerla | Particulares y equipos | Con la constelación |
| Agentes siempre activos | Un dispositivo en la nube dentro de la constelación, con las mismas llaves y el mismo registro | Quien quiere agentes trabajando con sus máquinas apagadas | Tras la interfaz nueva |
| Pasarela de modelos | Una cuenta para varios modelos de frontera, con presupuesto y factura únicos | Particulares y empresas | Con el servicio `modelos` |
| Empresas | Gestión central, políticas de llaves, registro exportable para cumplimiento normativo, inicio de sesión corporativo, soporte | Organizaciones | Con la madurez del sistema |
| Fabricantes y tienda | Equipos con PactoOS preinstalado; tienda de proveedores con comisión | Fabricantes y desarrolladores | Más adelante |

Otras fuentes de ingresos:

| Fuente | Qué es | Por qué encaja |
| --- | --- | --- |
| PactoBox | Servidor doméstico basado en Raspberry Pi 5 o CM5 que hace de relé, punto de encuentro, copia y agente siempre activo | Venta única; el usuario no depende de la nube y el proyecto no paga tráfico; aprovecha el hardware donde DashOS está más avanzado |
| Sectores regulados | Entorno de agentes auditable para banca, salud y administración pública | Registro firmado, llaves verificadas y supervisión humana encajan con las exigencias europeas de trazabilidad, como el Reglamento de IA de la UE |
| Verificación como servicio | Pruebas formales de nivel 3 ejecutadas en la nube y guardadas por hash; auditoría y sello "verificado" para proveedores y controladores de terceros | Las pruebas formales exigen mucho cálculo |
| Herramientas para equipos | `pacto revisa` en la revisión de código, registro privado de paquetes, integración continua con verificación | Modelo habitual alrededor de un lenguaje libre |
| Controladores a medida | Desarrollo de controladores pagado por fabricantes que quieren su hardware en PactoOS | Así se financian muchas consultoras alrededor de Linux |
| Formación y certificación | Cursos de Pacto y certificado oficial de desarrollador | Cuando el lenguaje tenga tracción |
| Patrocinios y subvenciones | Patrocinio de empresas y fondos públicos para software libre (NGI a través de NLnet, Sovereign Tech Fund) | Lo más realista para financiar el arranque; las convocatorias cambian y se revisan cada vez |

Orden propuesto:

1. **Ahora:** subvenciones y patrocinios.
2. **Con una primera versión que funcione:** PactoBox y la conectividad gestionada.
3. **Con el sistema maduro:** empresas, sectores regulados y verificación como servicio.

Tres reglas que no se rompen:

1. **Nada de pago es necesario para la seguridad** ni para que el sistema funcione. Todo servicio de pago puede montarse gratis por cuenta propia, con el mismo código.
2. **El servicio no ve el contenido.** Todo lo que pasa por la nube va cifrado de extremo a extremo; se cobra por comodidad, no por acceder a los datos.
3. **Se compite con el mejor servicio, no cerrando el código.** La licencia permite a cualquiera, incluidas las grandes empresas, ofrecer lo mismo.

Antes de fijar precios hay que validar la demanda con usuarios reales; empezar por la conectividad y la copia en la nube es lo más barato de probar.

## Tráfico y costes

El diseño hace que la mayor parte del tráfico no pase por los servidores del servicio: los dispositivos se hablan directamente y sincronizan solo lo que falta. El servicio paga por los relés y por el almacenamiento de las copias, y ambos se pueden acotar.

| Pieza | Cuánto tráfico genera | Cómo se contiene |
| --- | --- | --- |
| Punto de encuentro | Muy poco: mensajes pequeños de presencia y conexión | Un servidor modesto atiende a muchos usuarios |
| Relé | El mayor coste, pero solo para las conexiones que no logran ir directas | El PC de casa hace de relé para su dueño; cuota de relé en el plan gratuito; las videollamadas por relé bajan de calidad en ese plan |
| Sincronización | Solo lo que falta en cada dispositivo | Objetos por hash de contenido (nunca se envía dos veces lo mismo); solo los trozos que cambian; objetos grandes bajo demanda; lienzos que envían cambios, no imágenes |
| Copia en la nube | Una subida inicial y después solo los cambios | Lo idéntico se guarda una vez; lo antiguo pasa a almacenamiento frío; se cobra por espacio |
| Videollamadas | Alto, mientras duran | Directas siempre que se pueda; calidad adaptable |

Reglas que la persona puede fijar: "los vídeos solo por wifi", "nada pesado con datos móviles", "este objeto nunca sale de este dispositivo".

Estrategia para empezar:

1. **Gratis y autoalojado por defecto.** El PC de la persona hace de punto de encuentro y de relé para su constelación. Esto no le cuesta nada al proyecto.
2. **Servicio gestionado con cuotas claras.** Quien no quiera depender de su PC paga un plan con relés, copia y límites conocidos. El tráfico que paga el proyecto viene siempre de alguien que paga.
3. **Proveedores con salida barata.** Algunos proveedores de nube no cobran el tráfico de salida o incluyen mucho en el precio. Las condiciones cambian, así que se revisan antes de desplegar.
4. **Medir antes de fijar precios.** Desde el principio se mide qué parte de las conexiones va por relé y cuánto ocupa una constelación típica; los planes se ajustan con esos datos.

## Proyectos relacionados

Varios proyectos se acercan a PactoOS desde un lado, pero ninguno reúne un lenguaje y un sistema que comparten las mismas llaves, verificación formal de lo crítico, objetos en lugar de aplicaciones y la persona como piloto. Unos añaden agentes a un sistema existente y otros ponen el modelo en el centro; PactoOS pone la seguridad en el lenguaje y el kernel.

| Proyecto | Qué hace | Qué comparte con PactoOS | En qué se diferencia |
| --- | --- | --- | --- |
| [Windows, plataforma de agentes](https://developer.microsoft.com/windows/agentic) | MCP nativo, espacio de trabajo aislado para agentes, identidad por agente; las llamadas pasan por un proxy del sistema con permisos, consentimiento y registro ([MCP en Windows](https://learn.microsoft.com/windows/ai/mcp/)) | Identidad de agente, registro auditable, conectores con permisos | Capa añadida sobre un Windows tradicional; sin lenguaje propio ni verificación formal; sigue habiendo aplicaciones y ventanas |
| [AIOS](https://arxiv.org/abs/2403.16971) (Rutgers) | Sistema para agentes en tres capas, con planificación y gestión de recursos para modelos y herramientas | Presupuestos y planificación de agentes | Trata el modelo de lenguaje como el kernel; en PactoOS el modelo es un servicio intercambiable |
| [AgentOS](https://arxiv.org/abs/2603.08938) (marzo de 2026) | Sustituye el escritorio por una interfaz de lenguaje natural o voz; las aplicaciones pasan a ser módulos que se componen hablando | Interfaz por intención, adiós a las aplicaciones | Propuesta de investigación; el núcleo interpreta intenciones, no aplica llaves verificadas |
| [Project Solara](https://www.androidauthority.com/p-3673843/) (Microsoft) | Prototipo de sistema hecho para ejecutar agentes especializados | Sistema pensado desde cero para agentes | Solo se conoce por menciones en prensa |
| [DroiClaw](https://techcrunch.com/sponsor/droiclaw/how-droiclaw-is-building-an-ai-native-operating-system-for-the-agentic-era/) | IA integrada en planificación, interacción y gestión de recursos de un sistema móvil | Agentes como parte del sistema | Fuente patrocinada; sin detalles técnicos públicos de su modelo de seguridad |

Piezas de base que PactoOS combina (referencias generales): seL4, micronúcleo de capacidades verificado formalmente; Fuchsia, capacidades en un sistema de uso real; Inferno, que funcionaba sobre otro sistema o sobre el hardware; Unison, código identificado por su contenido; WASI, WASM fuera del navegador.

## Hoja de ruta

La primera meta es un núcleo mínimo escrito en Pacto que arranque en ARM64 y x86-64. Después, ver a un agente trabajando en él bajo llaves delegadas.

1. **Fase A · Compilador de Pacto.** Fases 0 a 2 de Pacto: lenguaje, efectos, llaves y backends ARM64 y x86-64. *Puerta:* compila un programa que arranca en QEMU en las dos arquitecturas.
2. **Fase B · Núcleo mínimo.** Arranque por UEFI, memoria, cambio de tarea, llaves y canales en nivel 3. *Puerta:* dos procesos se hablan por un canal y uno hostil no consigue falsificar una llave.
3. **Fase C · Servicios y agentes.** inicio con el delegador, usuarios, almacén de archivos versionado, registro auditable y presupuestos. *Puerta:* un agente ordena una carpeta sin poder tocar nada más.
4. **Fase D · Interfaz nueva.** Lienzos de tarea, objetos con acciones tipadas, vistas compuestas por intención, servicio `modelos` y panel de agentes. *Puerta:* persona y agente terminan juntos una tarea real en un lienzo, sin abrir ninguna aplicación.
5. **Fase E · PactoOS en tu sistema.** Modo hospedado para Windows, Linux y macOS, y modo navegador. *Puerta:* alguien instala PactoOS como una aplicación en su Windows y trabaja con lienzos y agentes sin tocar su sistema.
6. **Fase F · Cajas.** Hipervisor en Pacto; primero Linux, después Windows. *Puerta:* una aplicación de Linux corre dentro de un lienzo.
7. **Fase G · Madurez.** El compilador de Pacto se compila a sí mismo; planificador y memoria verificados en nivel 3. Después llegan las cajas de BSD y macOS, y más adelante las retro.

Preguntas abiertas:

- ¿Qué modelo local cabe en una Pi 5 con 8 GB sin ahogar el escritorio?
- ¿Qué se considera "sistema maduro" para abrir las cajas de BSD y macOS?

Notas sobre las cajas nuevas. Orden de llegada: primero Linux, después Windows; con el sistema ya maduro, BSD y por último macOS.

- **Una arquitectura por máquina.** En un PC x86-64 las cajas solo corren programas de x86-64; en ARM, solo de AArch64. No hay traducción de instrucciones entre arquitecturas: las cajas son virtualización, no emulación, y por eso van a velocidad nativa y son mucho más sencillas.
- **Linux y BSD** usan un hipervisor escrito en Pacto, con el diseño del de DashOS, que ya arrancaba Arch Linux ARM.
- **Varias cajas Linux a la vez.** Cada caja es una máquina virtual con su propia distribución: Debian, Ubuntu, Arch (o CachyOS) y Fedora, o AlmaLinux o Rocky si se quiere compatibilidad con Red Hat Enterprise Linux. Cada una tiene sus llaves (carpetas compartidas, red permitida), su presupuesto y su entrada en el registro, así que una aplicación en la caja Ubuntu no ve lo que hay en la caja Arch. Una aplicación se instala en la caja cuya distribución tiene soporte oficial para ella, y en el lienzo aparece como un objeto "aplicación heredada" que indica en qué caja corre. El límite práctico es la memoria: cada caja lleva su propio kernel de Linux.
- **Windows** corre como máquina virtual con la edición de su arquitectura: Windows para x86-64 en un PC, Windows para ARM en ARM.
- **macOS** solo puede virtualizarse legalmente en hardware de Apple, así que su caja existe únicamente en un Mac con Apple Silicon (AArch64).
- **Las cajas retro llegan más adelante.** El primer alcance de PactoOS es la informática actual. Cuando lleguen Amiga (68k) y PowerPC, al no existir hardware actual para ellos, usarán su JIT. Para el 68k ya hay uno por arquitectura: Emu68 traduce a ARM y RelevoJIT, escrito para DashOS, a x86-64. Para PowerPC, la caja propia de DashOS va por la fase 1 de 6, y Emu68 1.1.0-alpha.1 (febrero de 2026) trae una base experimental, aún desactivada, para traducir PowerPC a ARM que puede servir de referencia. En x86-64 no hay todavía traductor de PowerPC.
- **ARM64 y x86-64 desde el principio.** El compilador de Pacto tiene los dos backends, y el núcleo aísla desde el primer día lo que depende de la arquitectura: arranque, MMU, interrupciones y cambio de tarea.
