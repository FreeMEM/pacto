# Red y servidor web: diseño (F9)

Fecha: 2026-12-25. Estado: aprobado por Francisco el mismo día.

El plan aceptado el 2026-12-24 acaba en un servidor web pequeño: red y muchos a la vez, para AliadaOS. Hoy un programa de Pacto no puede usar la red de ninguna forma. Este documento dice qué se añade al lenguaje, qué se escribe en Pacto encima y en qué orden.

## Principios

- **La red se ve en la firma y se pide.** Sin llave no hay red, y la persona dice qué puerta se abre.
- **Nada nuevo para hacer cosas a la vez.** Ni hilos sueltos, ni candados, ni `async`. Ya hay `par for`, que no se puede romper; basta con darle trabajo.
- **Lo mínimo en el lenguaje, lo demás en Pacto.** El lenguaje da conexiones y bytes. HTTP es una biblioteca escrita en Pacto.
- Lo mismo interpretado que compilado, y en el compilador de Rust que en el de Pacto.

## Decisión 1: cómo se atiende a muchos a la vez

| | Cómo | A favor | En contra |
| --- | --- | --- | --- |
| **A. Por lotes** (propuesto) | Se recoge todo lo que ha llegado, se contesta a la vez con `par for`, se envía y se vuelve a empezar | No añade nada al lenguaje. Sin carreras. El estado se cambia entre lote y lote, sin candados | Una petición lenta retrasa a las de su lote. Al contestar a la vez no se puede leer del disco |
| B. Un hilo por conexión | Cada una con su función, que espera cuando hace falta | Es lo que todo el mundo conoce. Una lenta no estorba | Para compartir algo hacen falta canales o candados, que Pacto no tiene |
| C. `async` | Funciones que se pueden parar a medias | Miles de conexiones con poca memoria | Parte el lenguaje en dos clases de funciones, y complica los préstamos y el compilador |

Se propone **A**. B es lo que pedirán los agentes de AliadaOS, que son actores con canales: merece su propio diseño, y este no lo estorba.

A ya se puede escribir hoy. Un programa de prueba con lotes de 256 respuestas da lo mismo con cualquier número de hilos, y tarda 75 ms con uno, 25 con cuatro y 22 con dieciséis.

## Decisión 2: qué hay que pedir para escuchar

Se propone una llave nueva, `Key[Listen]`, que **el sistema no da si no se le dice**, como `Key[Run]`:

- `--allow Listen=8080`: solo esa puerta, y solo desde esta máquina (`127.0.0.1` y `::1`).
- `--allow Listen=0.0.0.0:8080`: esa puerta, desde cualquier sitio. Hay que escribirlo entero.
- `--allow Listen`: cualquier puerta, solo desde esta máquina.

Se puede repetir; de una misma puerta manda el último que la nombra.

Sin ella, el programa no arranca (R0007), y el mensaje dice qué escribir.

## Lo que se añade al lenguaje

### `Key[Listen]`

| Método | Efecto | Da |
| --- | --- | --- |
| `listen(puerta)` | `net.listen` | `Result[(), NetError]` |
| `wait(ms)` | `net.listen` | `List[NetEvent]` |
| `send(con, bytes)` | `net.listen` | `Result[(), NetError]` |
| `close(con)` | `net.listen` | `()` |
| `restrict(puerta)` | ninguno | Una llave que solo abre esa puerta |

```
enum NetEvent {
    Open(con: U64),
    Data(con: U64, bytes: List[U8]),
    Closed(con: U64),
}

enum NetError {
    InUse,
    Denied,
    Closed,
    Invalid(reason: Text),
}
```

- **La llave lleva las conexiones.** No hay un tipo "conexión": una es un número que no se repite nunca. Así se guarda en una lista sin reglas nuevas de propiedad, y usar una que ya se cerró es un error (`Closed`), no un fallo de memoria. Al acabar el programa se cierra todo.
- **`wait(ms)`** espera hasta que haya algo, o ese tiempo, y da todo lo que haya. De cada conexión, en su orden.
- **`send`** no espera: guarda lo que no cabe y lo manda según se pueda.
- **`close`** cierra cuando se haya mandado lo pendiente, y espera un poco a que el otro lo lea.
- **`Closed`** quiere decir que el otro no va a mandar más. Lo que se le mande antes del siguiente `wait` aún le llega: hay quien manda su petición, cierra su lado y se queda escuchando.

### Los límites

Los pone el sistema, no el programa, para que nadie de fuera pueda agotar la memoria:

- 1024 conexiones a la vez. Las demás esperan en la cola del sistema.
- 64 KB de cada conexión en cada `wait`. Lo demás se queda en el sistema operativo, y quien manda tiene que esperar.
- 1 MB pendiente de mandar. Si el otro no lee y, con eso ya esperando, se le manda más, se cierra. Una respuesta de más de 1 MB sí cabe, si no hay nada delante.

Los tiempos de espera son de la biblioteca de HTTP, que sabe qué es ir lento.

### Dónde no hay red

En WASM la llave no se concede, como `Key[Run]`. El patio lo dice con el mismo error.

## La biblioteca: `bibliotecas/http.pacto`

HTTP/1.1, escrito en Pacto, sin C y sin llaves: funciones puras de bytes a peticiones y al revés. Se puede probar sin red.

Hecha el 2026-12-31. Lo principal:

```
pub type Peticion { con: U64, metodo: Text, sitio: Text, ruta: Text, consulta: Text, cabeceras: List[Cabecera], cuerpo: List[U8], ultima: Bool }
pub type Respuesta { codigo: U16, cabeceras: List[Cabecera], cuerpo: List[U8] }
pub type Turno { peticion: Peticion, respuesta: Respuesta }
pub type Salida { con: U64, bytes: List[U8], cierra: Bool }

pub fn llega(s: mut Servidor, eventos: List[NetEvent], ahora: U64) -> List[Turno] effects { alloc }
pub fn salen(s: mut Servidor, lote: ref List[Turno]) -> List[Salida] effects { alloc }
```

`llega` junta los trozos de cada conexión y da las peticiones que ya están enteras, cada una con su respuesta por poner. `salen` da lo que hay que mandar: esas respuestas y lo que la biblioteca contesta sola (un 400, un 408, `100 Continue`). Un programa queda así:

```
fn main(red: Key[Listen], reloj: Key[Clock]) -> Result[(), NetError] effects { net.listen, clock.read, alloc, par } {
    red.listen(8080)?;
    let mut s = http.servidor();
    let mut estado = Estado { visitas: 0 };
    while true {
        let mut lote = http.llega(mut s, red.wait(1000), reloj.now_ms());
        par for i in 0..lote.len() with mut lote {
            lote[i].respuesta = responde(ref lote[i].peticion, ref estado);
        }
        estado.visitas += lote.len();
        for x in http.salen(mut s, ref lote) {
            let _ido = red.send(x.con, x.bytes);
            if x.cierra { red.close(x.con); }
        }
    }
    Ok(())
}
```

- Entiende conexiones que se reutilizan, cuerpos con `Content-Length` y a trozos, y `HEAD`.
- **Ante la duda, 400 y se cierra.** Dos `Content-Length`, o uno con `Transfer-Encoding`, no se interpretan: de ahí salen los ataques que cuelan una petición dentro de otra.
- Topes: 16 KB de cabeceras, 1 MB de cuerpo, 64 MB a medias entre todas, 10 s para que llegue una petición entera, 60 s sin usarse. Se cambian en `s.topes`.
- `trozos` parte y descifra una ruta sin dejar que salga de su carpeta; `datos`, una consulta o un formulario.
- Una cabecera de respuesta no puede llevar saltos de línea: sale un 500 en su lugar.
- Lo que necesita el disco se lee antes de contestar, en el bucle, o se tiene ya en memoria.

**Queda fuera**: HTTPS (delante va un servidor que lo ponga, como Caddy o nginx; más adelante, una biblioteca de C con F7), HTTP/2, WebSocket y conectarse a otros sitios. Para eso último hará falta otra llave, `Key[Connect]`, que se limite a un dominio: es lo que necesita un agente que solo habla con un proveedor.

## Cómo se hace

- **La parte de red, una sola vez**, en `sintaxis/src/red.rs`, como `proceso.rs`: la usan el intérprete y lo compilado. Con `epoll` en Linux y solo con `libc`; otros sistemas, cuando hagan falta.
- **Comprobador, MIR y LLVM**: la llave, sus métodos y las dos enumeraciones, como se hizo con `Key[Run]`.
- **Lo mismo en `propio/`**, en el mismo PR: las pruebas comparan los dos compiladores.
- `pacto traza` cuenta cada método como un efecto. De los bytes, solo cuántos son.

## Orden

| Fase | Qué | Se acaba cuando |
| --- | --- | --- |
| F9.1 (hecha) | `Key[Listen]` en los dos compiladores | Un servidor de eco aguanta 1.000 conexiones a la vez, y otro que no lee no le hace gastar más memoria |
| F9.2 (hecha) | `bibliotecas/http.pacto` | Contesta bien a `curl` y a peticiones rotas, partidas por cualquier byte y al azar |
| F9.3 (hecha) | `ejemplos/web.pacto` y su medida en `bancos/` | Sirve una carpeta y una lista de notas en JSON, y se sabe cuánto da frente a uno igual en C |

Cada fase, en su rama y con su PR.

## Pruebas

- Un programa por error y por límite, en `oro/red/` y `oro/red-mal/`, con puertas que elige el sistema para no chocar.
- Clientes que se portan mal: mandan de byte en byte, se van a medias, no leen, abren y callan.
- AddressSanitizer y ThreadSanitizer en lo compilado, y las reservas vivas al acabar.
- `http.pacto`, sin red: cada petición buena, partida por todos los sitios posibles, tiene que dar lo mismo.

## Lo que decide Francisco

1. **Por lotes** (A), y los actores con canales más adelante.
2. **`Key[Listen]` se pide al arrancar**, y sin decir más solo escucha en esta máquina.
