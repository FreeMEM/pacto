# Arquitectura de Pacto, un lenguaje para IA y humanos

Dec 13, 2026 · @Francisco

## Propósito y principios

Pacto es un lenguaje que una IA escribe y un humano revisa: el humano lee el *qué* (la especificación) y la máquina demuestra el *cómo* (el código cumple la especificación). El nombre es provisional. Hereda de DashOS la idea de llaves y canales y es el lenguaje con el que se construye PactoOS. Compila a ARM64, x86-64 y WASM.

Siete principios guían cada decisión:

1. **Nada implícito.** Sin conversiones automáticas, sin nulos, sin excepciones ocultas, sin variables globales.
2. **Una sola forma.** Un formato canónico que el compilador impone; dos programas iguales se escriben igual.
3. **La firma lo dice todo.** Tipos, efectos, llaves que usa y contrato van en la firma. Para revisar una función basta con leer su cabecera.
4. **Razonamiento local.** Entender una función nunca exige abrir otro archivo salvo las firmas que llama.
5. **Verificable por niveles.** De comprobación de tipos a prueba formal, según lo crítico que sea el código.
6. **Errores para máquinas y personas.** Cada diagnóstico sale en JSON para el agente y en texto claro para el humano.
7. **Acotado por diseño.** Memoria y tiempo previsibles, para que el kernel y los controladores sepan siempre cuánto gastan.

## Vista general

El código recorre cuatro etapas antes de ejecutarse: fuente, compilador, verificador e IR común. Cada etapa puede rechazarlo y devolver al agente un error que sabe aplicar.

*Diagram: La persona aprueba la firma; el verificador demuestra el resto (arquitectura de Pacto · de la fuente a tres destinos)*

El agente itera solo contra el compilador y el verificador; la persona interviene en dos puntos, al aprobar la firma y al leer el informe final.

## El núcleo del lenguaje

La sintaxis es pequeña y regular: unas 25 palabras clave, sin precedencias ambiguas y con un único formato que `pacto fmt` impone al compilar. Se parece a Rust y a ML a propósito, para que los modelos aprovechen lo que ya saben.

```
modulo disco.copia

tipo Bloque = Bytes[512]

funcion copiar(origen: Llave<Lectura>, destino: Llave<Escritura>, n: Nat32)
    -> Resultado<Nat32, ErrorDisco>
    efectos { disco.leer(origen), disco.escribir(destino) }
    requiere n <= origen.bloques
    garantiza ok(k) => k == n
    coste    tiempo O(n), memoria 512
{
    para i en 0..n {
        sea b = disco.leer(origen, i)?
        disco.escribir(destino, i, b)?
    }
    ok(n)
}
```

Piezas del núcleo:

- **Tipos algebraicos** (`tipo`, `variante`) y coincidencia de patrones exhaustiva: el compilador rechaza un `segun` al que le falte un caso.
- **Enteros con tamaño explícito** (`Nat8`, `Ent32`…) y desbordamiento comprobado. No existe `int` a secas, porque cada plataforma lo entiende a su manera.
- **Tipos refinados**: `Nat32 donde x < 4096` lleva la restricción en el propio tipo.
- **`Resultado` y `Opcion`** en lugar de nulos y excepciones; `?` propaga el error de forma visible.
- **Sin herencia ni macros.** Los rasgos (`rasgo`) cubren el polimorfismo; la generación de código la hace la IA, no el preprocesador.

## Contratos y verificación

Cada función pública declara `requiere` (lo que espera) y `garantiza` (lo que promete), y el compilador comprueba el contrato con la fuerza que pida su nivel. El nivel va en la cabecera del módulo y nunca baja sin que un humano lo apruebe.

| Nivel | Qué se comprueba | Cómo | Para qué código |
| --- | --- | --- | --- |
| 0 · Tipos | Tipos, efectos, llaves, exhaustividad | Compilador | Prototipos y herramientas |
| 1 · Contratos en ejecución | `requiere` y `garantiza` como aserciones | Comprobaciones insertadas | Aplicaciones normales |
| 2 · Pruebas por propiedades | Contratos frente a miles de entradas generadas | Generador integrado en `pacto prueba` | Bibliotecas compartidas |
| 3 · Prueba formal | El contrato se cumple para toda entrada | Solucionador SMT (Z3) y, si no basta, pruebas en Lean | Controladores, kernel, criptografía |

Al nivel 3 la IA escribe además invariantes de bucle y lemas. Si el solucionador no cierra una prueba, el compilador devuelve el contraejemplo concreto para que el agente corrija el código o el contrato.

Los contratos también fijan el **coste**: `coste tiempo O(n), memoria 512` se comprueba en los niveles 2 y 3. En el kernel de PactoOS, saber cuánta memoria usa una función antes de ejecutarla importa tanto como que sea correcta.

## Efectos y llaves

En Pacto una función solo puede tocar el mundo exterior con una llave que alguien le haya pasado, igual que un proceso de PactoOS solo puede lo que le permiten sus llaves. El lenguaje y el sistema aplican la misma regla.

- **Llaves como valores.** `Llave<Escritura>` es un tipo; no se pueden crear de la nada, solo recibir o derivar de otra llave con menos permisos (`llave.solo_lectura()`).
- **Efectos en la firma.** `efectos { red.enviar, disco.leer }` enumera todo lo que hace la función. Una función sin bloque `efectos` es pura, y el compilador lo garantiza.
- **Los efectos se propagan.** Si `a` llama a `b`, los efectos de `b` deben figurar en `a`. Al revisar, la firma de `principal` muestra todo lo que el programa puede llegar a hacer.
- **Correspondencia directa con PactoOS.** Cada llave del lenguaje se compila a una llave del kernel, y cada `canal.enviar` a un mensaje por canal. El kernel vuelve a comprobarlo en ejecución: el lenguaje evita el error y el kernel lo frena si aun así llega.
- **En WASM**, las llaves que recibe un módulo se convierten en las únicas funciones importadas que puede llamar. Sin una llave, la función ni siquiera existe para él.

Un agente que pide una llave nueva deja rastro: el cambio aparece en la firma, y el revisor ve de un vistazo que ese código ahora puede usar la red.

## Memoria y seguridad

Pacto no usa recolector de basura: la memoria se gestiona por propiedad, como en Rust, pero con reglas más simples para que el agente y el revisor no tengan que razonar sobre tiempos de vida.

- **Propiedad sin anotaciones de vida.** Un valor tiene un dueño; se presta como `ver` (lectura) o `mut` (escritura exclusiva), y el préstamo no puede salir de la función. A cambio de esa limitación desaparecen los `'a` de Rust.
- **Regiones (arenas).** Los datos que deben vivir más van a una `region` con tamaño declarado, que se libera entera de golpe. Es rápido y encaja con la memoria lineal de WASM.
- **Sin nulos ni punteros crudos** en el lenguaje normal. Los registros de hardware se tocan solo dentro de bloques `inseguro`, que exigen nivel de verificación 3 o la firma de un humano.
- **Límites comprobados** en cada acceso a lista o búfer. El nivel 3 elimina la comprobación cuando puede demostrar que sobra.
- **Pila acotada.** La recursión debe declarar una profundidad máxima, así el compilador calcula la pila de cada tarea. En el kernel, desbordar una pila no puede ocurrir nunca.

## Código direccionado por contenido y módulos

Cada función se guarda identificada por el hash de su árbol sintáctico normalizado, como en Unison. El nombre es solo una etiqueta, y eso cambia tres cosas:

- **Revisiones exactas.** Si el hash no cambia, el código no cambió, aunque el agente lo haya reformateado o renombrado. El revisor solo ve lo que de verdad es distinto.
- **Pruebas en caché.** Una prueba formal queda ligada al hash de la función y de su contrato. Recompilar no repite pruebas que ya pasaron.
- **Dependencias fijas.** Un módulo depende de hashes concretos, no de versiones aproximadas. No hay "funcionaba ayer".

Los módulos exponen solo firmas y contratos. Un manifiesto por paquete declara qué llaves puede llegar a pedir. Si una actualización amplía ese conjunto, hace falta aprobación humana explícita, aunque el código pase todas las pruebas.

Para trabajar con git y con editores normales, el código se sigue escribiendo en archivos de texto. El almacén de hashes es un índice que se regenera a partir de ellos.

## El compilador como profesor

El compilador de Pacto está pensado para dialogar con un agente: cada error dice qué falla, dónde, por qué y qué arreglos son válidos, en un formato que el agente puede aplicar sin interpretar texto.

```json
{
  "codigo": "E0412",
  "tipo": "efecto_no_declarado",
  "donde": { "hash": "a91f…", "funcion": "copiar", "linea": 14 },
  "falta": "red.enviar",
  "causa": "llamada a registro.subir en la línea 14",
  "arreglos": [
    { "accion": "declarar_efecto", "riesgo": "pide_revision" },
    { "accion": "quitar_llamada", "riesgo": "ninguno" }
  ]
}
```

El bucle de trabajo del agente:

1. Escribe o modifica la especificación (firma y contrato) y espera la aprobación humana si cambia algo público.
2. Genera la implementación.
3. Compila: tipos, efectos y llaves. Si falla, aplica un arreglo de la lista y vuelve al paso 2.
4. Verifica al nivel del módulo. Si hay contraejemplo, corrige el código o, si el contrato estaba mal, vuelve al paso 1.
5. Entrega al revisor un resumen: qué firmas cambiaron, qué llaves nuevas pide y qué quedó probado.

Este mismo bucle sirve para entrenar modelos en Pacto sin un gran corpus humano: el compilador y el verificador puntean cada intento, y los programas que pasan se convierten en datos de entrenamiento.

## Backends

Todo pasa por una representación intermedia común (Pacto IR), ya verificada y sin contratos. De ahí salen tres destinos principales. El primer compilador se escribe en Rust y, cuando el lenguaje madure, se reescribe en Pacto.

| Destino | Generación de código | Qué se compila ahí | Particularidades |
| --- | --- | --- | --- |
| ARM64 | Cranelift | Kernel, controladores y servicios de PactoOS en ARM | Las llaves se comprueban dos veces, al compilar y en el kernel |
| x86-64 | Cranelift | Lo mismo, en un PC | Mismo código que en ARM64; solo cambia lo aislado como dependiente de la arquitectura |
| WASM | Cranelift o emisión directa | Proveedores de tipos, acciones y vistas; banco de pruebas del agente; PactoOS en el navegador | Un mismo paquete sirve en ARM64 y x86-64; más lento que lo nativo, así que nunca para el kernel ni los controladores |

Más adelante, cuando lleguen las cajas retro, se añadirá un backend m68k.

El orden de los bytes no se deja al azar: los tipos `Be32` y `Le32` son distintos, y leer datos big-endian (red, formatos de archivo antiguos) obliga a convertir de forma explícita. El compilador detecta el error en vez de dejarlo para la ejecución.

## Flujo de revisión humana

El humano revisa contratos y permisos, no líneas de implementación. `pacto revisa` genera un informe por cambio, ordenado por riesgo:

1. **Llaves y efectos nuevos.** Lo primero que se ve: qué puede hacer ahora el programa que antes no podía.
2. **Contratos cambiados.** Diferencias entre el `requiere`/`garantiza` anterior y el nuevo, en texto.
3. **Bloques `inseguro`** añadidos o modificados, con su justificación.
4. **Estado de la verificación.** Qué quedó probado formalmente, qué solo se probó por propiedades y qué quedó en comprobación en ejecución.
5. **Implementación.** Solo las funciones cuyo hash cambió, plegadas por defecto.

Tres cosas exigen siempre la firma de una persona: ampliar las llaves de un paquete, bajar el nivel de verificación de un módulo y añadir código `inseguro`. Todo lo demás puede fusionarlo el agente si la verificación pasa, según la política del proyecto.

## Hoja de ruta y riesgos

El orden busca tener pronto un compilador capaz de construir el núcleo de PactoOS, y añadir la verificación fuerte después.

1. **Fase 0 · Núcleo.** Analizador, formato canónico, tipos y errores en JSON. Intérprete sobre la IR para probar. *Puerta:* el agente escribe 50 programas pequeños y corrige sus propios errores sin ayuda.
2. **Fase 1 · Efectos y llaves.** Comprobación de efectos, tipos `Llave`, propiedad y regiones. *Puerta:* un programa sin la llave de red no compila si intenta usar la red.
3. **Fase 2 · Backends.** WASM primero, para el bucle del agente; después ARM64 y x86-64. *Puerta:* el mismo programa corre en los tres, y un núcleo mínimo arranca en QEMU en las dos arquitecturas nativas.
4. **Fase 3 · Contratos.** Niveles 1 y 2: aserciones y pruebas por propiedades. `pacto revisa` con su informe.
5. **Fase 4 · Prueba formal.** Nivel 3 con Z3, caché de pruebas por hash y contraejemplos para el agente. *Puerta:* las llaves y los canales del kernel de PactoOS, verificados.
6. **Fase 5 · Ecosistema.** Almacén por contenido, manifiestos de paquetes y biblioteca estándar; conjunto de datos generado para entrenar modelos.

| Riesgo | Por qué importa | Mitigación |
| --- | --- | --- |
| Los modelos escriben mal un lenguaje nuevo | No hay corpus previo | Sintaxis cercana a Rust; bucle con el compilador; datos sintéticos verificados |
| La prueba formal es lenta o no cierra | Z3 puede agotar el tiempo | Niveles: solo el código crítico exige nivel 3; caché por hash |
| WASM se queda corto para proveedores pesados | Es más lento que el código nativo | Proveedores nativos como excepción, con nivel 3 y aprobación humana |
| Las reglas de propiedad simplificadas se quedan cortas | Algunas estructuras necesitan referencias largas | Regiones y, como último recurso, bloques `inseguro` revisados |
| Contratos mal escritos que "verifican" lo que no era | Probar lo incorrecto da falsa seguridad | El humano revisa siempre los contratos; pruebas por propiedades como segunda opinión |
