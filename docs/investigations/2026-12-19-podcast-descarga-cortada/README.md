# Podcast cortado en el 8:35: la descarga de Audirvāna falla y no se reintenta

Noche del 18 al 19 de diciembre de 2026, Raspberry Pi «HWW-RPiDSK».

## 1. Resumen

Durante la primera sesión larga con **Sutge Renderer** (unos podcasts escuchados de noche), un
episodio se cortó a las **02:46**, cuando llevaba **8:35** de reproducción, y Audirvāna paró la
cola entera en vez de pasar al episodio siguiente.

**Conclusión:** el fallo está en Audirvāna, no en el renderer.

1. A las 02:27:43, Audirvāna descargaba el MP3 del episodio desde el CDN del podcast
   (`traffic.megaphone.fm`). La conexión HTTP/2 se rompió a los **8 388 608 bytes** (8 MiB
   exactos) con «Stream error in the HTTP/2 framing layer».
2. Audirvāna **no volvió a pedir el resto** del archivo. Dio la pista por terminada en el
   punto hasta el que había decodificado y no lo indicó en su interfaz.
3. Sirvió al renderer solo lo que tenía (8:35), luego un trozo vacío y, al llegar al final,
   mandó `Stop` y vació la cola.

El fallo del servidor fue **transitorio**: unos minutos después, el mismo archivo se descargó
completo desde la Pi, tanto por HTTP/2 como por HTTP/1.1 (§5). Los otros episodios de la noche
se reprodujeron enteros.

El renderer se comportó como debía en todo momento: leyó a ritmo constante, encadenó sin hueco
los trozos de 2 GiB en que Audirvāna parte los episodios largos y se paró solo cuando Audirvāna
se lo ordenó.

## 2. Contexto

- **Audirvāna 3.5.0** en Debian 13 (i7-7700T, 192.168.0.232), con upsampling a **PCM 352,8 kHz,
  32 bits, estéreo** (2 822 400 bytes por segundo).
- **Raspberry Pi 4** con DietPi. DAC Topping E30 II Lite.
- **Sutge Renderer 0.1.0** (commit `814fcf0`) en marcha desde las 00:23:43 como unidad temporal
  de systemd `sutge-renderer-test`. Registro: `sudo journalctl -u sutge-renderer-test`.
- **Fuente:** podcasts de Internet en MP3 a unos 128 kbit/s.

## 3. Cómo sirve Audirvāna un episodio largo

Un episodio de una hora a 352,8 kHz y 32 bits ocupa más de 10 GB en PCM. Audirvāna **lo parte en
trozos** de 2 147 467 300 bytes (2 147 467 256 de audio más la cabecera WAV de 44), es decir
**12:40,9** cada uno. Cada trozo es una URI propia (`audio_f_<n>.wav`) y se encadena con
`SetNextAVTransportURI`. El último trozo es más corto.

El registro de la noche muestra dos episodios completos servidos así y reproducidos sin hueco
(`(gapless)` en cada cambio de trozo):

| Episodio | Trozos (URI y tamaño) | Inicio | Fin | Audio total |
|---|---|---|---|---|
| 1 | `f_0`, `f_1`, `f_3`, `f_5`, `f_7` de 2 147 467 300 bytes + `f_9` de 1 277 750 228 (7:32,7) | 00:25:28 | 01:38:58 | 70:57 |
| 2 | `f_27`, `f_28`, `f_30`, `f_32` de 2 147 467 300 bytes + `f_34` de 1 259 789 324 (7:26,4) | 01:39:24 | 02:37:31 | 58:10 |
| 3 | `f_36` de 1 454 028 268 (8:35,2) + `f_37` de **44 bytes** (solo cabecera) | 02:37:31 | 02:46:10 | **8:35 de unos 74 min** |

En el episodio 1 hubo una pausa de 2:38 (01:18:55 a 01:21:33). Entre 01:39:02 y 01:39:24 se
cambió de episodio varias veces a mano (`f_11`, `f_15`, `f_19`, `f_23`) hasta elegir el
episodio 2.

**Esto no es un fallo:** los trozos de 12:41 encajan sin hueco y el episodio suena entero.

## 4. Cronología del corte

Horas de los dos equipos, sincronizados por NTP. Fuentes: extracto del log de Audirvāna
(`audirvana-2026-12-19-extracto.log`) y registro del renderer
(`sutge-renderer-2026-12-19-noche-podcast.log`).

| Hora | Equipo | Suceso |
|---|---|---|
| 02:27:43.051 | Audirvāna | Mientras suena el episodio 2, precarga el 3 desde megaphone: «the connection from byte 0 ended after **8388608 bytes** in 0.3 s (24101 kB/s): Stream error in the HTTP/2 framing layer, the download fails» |
| 02:27:46.601 | Audirvāna | «Error reading MP3 file … : -1» y «Fatal error reading audio file … aborting loading at frame 181753528 (… 22972276 source frames read)» |
| 02:37:31 | renderer | El trozo `f_34` (fin del episodio 2) se recibe completo. Pide `f_36`: `HTTP 200, length 1454028268` |
| 02:37:31.826 | Audirvāna | «UPnP trackId 36 ended for good at frame 181753528, **245.691267 s before its announced end**: 1454028224 bytes of audio served instead of 2147467256 (a Range from there is answered 416)» |
| 02:37:34 | renderer | `now playing audio_f_36.wav (gapless)` |
| 02:41:48 a 02:42:09 | Audirvāna | Una petición de 1 MiB cada 0,37 s: «sending audio from 4:17 playing 4:13 **loaded to 8:35**». El renderer va 3-4 s por delante de lo que suena |
| 02:46:06 | renderer | `f_36` recibido completo (1 454 028 268 bytes). Pide `f_37`: `HTTP 200, length 44`, solo la cabecera |
| 02:46:10 | renderer | `played to the end` |
| 02:46:10 | Audirvāna → renderer | `SetNextAVTransportURI` con `f_39` y, en el mismo segundo, `Stop`, `NextURI` vacía y `CurrentURI` vacía |

**Las cuentas cuadran:**

- 8 388 608 bytes de MP3 → 22 972 276 muestras a 44,1 kHz = **520,9 s** (8:41), que corresponden
  a unos 128,8 kbit/s.
- 181 753 528 muestras a 352,8 kHz = **515,2 s** (8:35) = 1 454 028 224 bytes de PCM, lo que
  Audirvāna sirvió. Los 5,7 s de diferencia con el punto anterior son el último tramo que el
  decodificador no llegó a entregar.
- Lo anunciado para ese trozo eran 2 147 467 256 bytes (12:40,9). Faltaban 245,7 s, lo que dice
  el log.
- El episodio completo pesa 71 431 382 bytes, unos **74 minutos**. Se perdieron unos 65 minutos.

## 5. El archivo sí se puede descargar

Hacia las 02:50, desde la Pi, el mismo enlace (redirigido a `dcs-cached.megaphone.fm`):

| Protocolo | Resultado | Bytes | Tiempo |
|---|---|---|---|
| HTTP/2 | 200, completo | 71 431 382 | 6,7 s |
| HTTP/1.1 | 200, completo | 71 431 382 | 6,4 s |

El corte de las 02:27 fue un error puntual del CDN o del camino de red. Que fuera justo a los
8 MiB apunta a un límite o reinicio en el lado del servidor HTTP/2, pero no se ha podido
reproducir.

## 6. Qué falla en Audirvāna

1. **No reintenta la descarga.** Tras un corte de red en el byte 8 388 608, bastaba una petición
   `Range: bytes=8388608-` al mismo servidor, que admite rangos. Audirvāna trata el corte como
   un error fatal del archivo.
2. **Trunca en silencio.** El log lo dice («ended for good … before its announced end»), pero en
   la interfaz el episodio parece terminar con normalidad, 65 minutos antes de tiempo.
3. **Sirve un trozo vacío y para la cola.** Tras el trozo truncado entrega `f_37` con solo la
   cabecera WAV y, al terminar, manda `Stop` y vacía las URIs en lugar de seguir con el siguiente
   elemento de la cola (`f_39`, que llegó a anunciar).

## 7. Qué hizo el renderer (correcto)

- Leyó a ritmo de reproducción con una ventaja acotada (A-HTTP-2): 1 MiB cada 0,37 s ≈ 2,82 MB/s.
- Aceptó el tamaño truncado que Audirvāna le dio (1 454 028 268) y dio el trozo por completo.
- Trató la cabecera de 44 bytes de `f_37` como una pista vacía y comunicó el final.
- Obedeció el `Stop` y la limpieza de URIs.
- No hubo underruns, reintentos ni errores en toda la noche (00:23 a 02:47).

**Mejora menor pendiente:** `source.rs` trata cualquier respuesta distinta de 200/206 como
error y la reintenta. Si alguna vez Audirvāna anuncia el tamaño completo y luego responde **416**
en el byte de corte (como indica su log), convendría tratar ese 416 como fin de pista, sin
reintentos. Esta noche no hizo falta, porque Audirvāna ya envió el tamaño truncado.

## 8. Otros avisos en el log (sin relación)

`Remote: event websocket lost with error: Connection reset by peer` a las 02:41:56 y 02:42:19,
con un nuevo inicio de sesión de la app Remote 6.2.5 a las 02:42:08. Es el problema ya conocido
de la app Remote de Android. Afecta solo al mando, no al audio.

## 9. Datos

- `audirvana-2026-12-19-extracto.log`: líneas relevantes del log de Audirvāna, con las
  peticiones repetidas de depuración resumidas.
- `sutge-renderer-2026-12-19-noche-podcast.log`: registro completo del renderer de 00:23 a 02:47
  (`journalctl -u sutge-renderer-test -o short-iso`).

## Summary for Audirvāna (English)

Audirvāna 3.5.0 (Linux), UPnP output to a PCM 352.8 kHz/32-bit renderer, playing an Internet
podcast (MP3, `traffic.megaphone.fm`, ~74 min). At 02:27:43 the source download failed after
exactly 8 388 608 bytes with *"Stream error in the HTTP/2 framing layer, the download fails"*.
Audirvāna did not retry or resume with a Range request. It logged *"Fatal error reading audio
file … aborting loading"*, served the track truncated at 8:35 (*"ended for good … 245.69 s
before its announced end"*), then served the next 2 GiB segment as a 44-byte header with no
audio, and finally sent `Stop` and cleared the transport URIs instead of moving on to the next
queue item. About 65 minutes of the episode were silently lost. The same file downloaded
completely a few minutes later over both HTTP/2 and HTTP/1.1, so the server error was
transient. Expected behaviour: resume the download from the last byte received
(`Range: bytes=8388608-`), or at least report the error and continue with the queue.
