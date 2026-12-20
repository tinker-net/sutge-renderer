# Disco completo con Sutge Renderer: la última pista suena entera

Noche del 20 al 21 de diciembre de 2026, Raspberry Pi «HWW-RPiDSK».

Además de la prueba del disco completo, el informe recoge lo que salió esa misma
noche: el aviso USB del kernel al final de la cola (§7), los underruns oídos durante el
podcast (§8) y el arreglo del E30 II Lite al despertar del reposo (§9).

## 1. Resumen

Repetición de la **prueba 3** («disco completo») del plan del hilo
[UPnP session lifecycle](https://community.audirvana.com/t/upnp-session-lifecycle/47507),
del 24 de noviembre, esta vez con **Sutge Renderer**, el renderer nuevo escrito en Rust. En
noviembre las pruebas se hicieron con gmrender-audirvana y con MPD + upmpdcli.

**Resultado: la última pista del disco sonó entera.** No se reproduce la hipótesis H2 del hilo:
Audirvāna no mandó el Stop antes de tiempo.

1. Un disco de Steven Wilson de 12 pistas, reproducido de principio a fin con gapless, de
   **22:17:39 a 23:11:53**, en PCM 352,8 kHz / 32 bits.
2. La última pista, «The Old God Is Buried», terminó de forma natural:
   `played to the end (2:02.253 of 2:02.253)` a las 23:11:53.424.
3. Audirvāna mandó el `Stop` **38 ms después** del fin natural y luego vació `NextURI` y
   `CurrentURI`. Es la limpieza normal del final de la cola.
4. Las 12 descargas se completaron, no hubo reintentos ni underruns, y la suma de las
   duraciones coincide con el tiempo real transcurrido con una diferencia de 0,2 s (§4).
5. El log de Audirvāna no tiene ningún error durante la sesión, y la aplicación no mostró
   ningún aviso. **Matiz importante:** la sesión se controló con un cliente propio de
   Audirvāna Remote, no con la app oficial de Android, y ese cliente no provoca los errores
   de WebSocket. La falta de errores de Remote no dice nada, por tanto, sobre la app de
   Android ni sobre la hipótesis H4 (§5).

Es el mismo patrón que la captura con *Halcyon Digest* del 24 de noviembre a las 13:36:53: fin
natural y, unos milisegundos después, la secuencia Stop → NextURI vacía → CurrentURI vacía.
Esa secuencia **no es por sí misma una señal de corte**. Solo lo sería si llegara antes del fin
natural.

## 2. Contexto

- **Audirvāna 3.5.0** en Debian 13 (i7-7700T, 192.168.0.232), con upsampling a **PCM 352,8 kHz,
  32 bits, estéreo** (2 822 400 bytes por segundo). Universal Gapless desactivado: Audirvāna sirve cada
  pista como una URI propia (`audio_f_N.wav`) y el renderer las encadena sin hueco con
  `SetNextAVTransportURI`.
- **Raspberry Pi 4** con DietPi. DAC Topping E30 II Lite por USB.
- **Mando:** un cliente propio de Audirvāna Remote, desarrollado por el autor de las pruebas,
  en lugar de la app oficial Audirvāna Remote para Android. Con ese cliente no aparecen los
  errores `Remote: event websocket lost` que provoca la app de Android.
- **Sutge Renderer 0.1.0**, unidad temporal de systemd `sutge-renderer-test`, reiniciada a las
  22:15:42 con dos cambios que se publican junto a este informe:
  - **Memoria:** los búferes de audio se devuelven al sistema al parar (§6).
  - **Registro:** cada `Stop`, pausa, salto o seek indica la posición y la duración de la pista
    (`at 7:28.912 of 7:29.000`), el fin natural dice hasta dónde llegó, y cada pista lleva su
    título de los metadatos DIDL. Esto es lo que permite comprobar H2 directamente.
- **Reloj:** la Pi **no está sincronizada por NTP** esta noche. Las horas del renderer y las de
  Audirvāna pueden diferir unos segundos. No afecta a las conclusiones: los errores de
  Audirvāna quedan a más de 50 minutos de la sesión (§5), y los tiempos dentro del renderer son
  todos del mismo reloj.

## 3. Cronología del final del disco

| Hora | Suceso (registro del renderer) |
|---|---|
| 23:09:47.927 | Descarga de «Wheel» completa (`response closed at byte 660479276 (complete)`). Pide la siguiente: `GET audio_f_194.wav`, `HTTP 200, length 345047852` |
| 23:09:51.255 | `now playing audio_f_194.wav (gapless) "The Old God Is Buried"` |
| — | Audirvāna **no manda** otra `SetNextAVTransportURI`: es la última pista de la cola |
| 23:11:50.178 | Descarga de la última pista completa (345 047 852 bytes). Quedan unos 3,2 s de audio en el búfer del renderer |
| 23:11:53.424 | `played to the end (2:02.253 of 2:02.253)`: fin natural |
| 23:11:53.462 | `Stop` de Audirvāna (+38 ms) |
| 23:11:53.463 | `SetNextAVTransportURI` con `NextURI` vacía |
| 23:11:53.465 | `SetAVTransportURI` con `CurrentURI` vacía |

Esta vez Audirvāna **no asignó `audioTest.pcm`** después de vaciar las URIs. En la captura del
24 de noviembre sí lo hizo, 40 ms después. Queda por ver de qué depende.

## 4. Las doce pistas

Duración calculada del tamaño del archivo: (bytes − 44 de cabecera WAV) / 2 822 400.

| # | Título | URI | Empieza a sonar | Bytes | Duración |
|---|---|---|---|---|---|
| 1 | Swirl in a Lark’s Eye | `audio_f_182` | 22:17:39.646 | 456 777 260 | 2:41.840 |
| 2 | Requiem for a Village | `audio_f_184` | 22:20:21.736 | 1 343 462 444 | 7:56.000 |
| 3 | The Same River Twice | `audio_f_185` | 22:28:17.752 | 573 135 404 | 3:23.067 |
| 4 | Now Departing | `audio_f_186` | 22:31:40.798 | 1 242 458 156 | 7:20.213 |
| 5 | Hireath | `audio_f_187` | 22:39:01.094 | 407 103 020 | 2:24.240 |
| 6 | On Chapel Slope | `audio_f_188` | 22:41:25.293 | 828 355 628 | 4:53.493 |
| 7 | Murmuration | `audio_f_189` | 22:46:18.748 | 1 229 813 804 | 7:15.733 |
| 8 | Curcus Fingerprint | `audio_f_190` | 22:53:34.515 | 455 949 356 | 2:41.547 |
| 9 | A Basket of Bees | `audio_f_191` | 22:56:15.999 | 769 724 972 | 4:32.720 |
| 10 | Great Green Map | `audio_f_192` | 23:00:48.757 | 870 616 364 | 5:08.467 |
| 11 | Wheel | `audio_f_193` | 23:05:57.181 | 660 479 276 | 3:54.013 |
| 12 | The Old God Is Buried | `audio_f_194` | 23:09:51.255 | 345 047 852 | 2:02.253 |

**Las cuentas cuadran:**

- Suma de las doce duraciones: **54:13.59**.
- Tiempo real desde el inicio (22:17:39.646) hasta el fin natural (23:11:53.424): **54:13.78**.
- La diferencia es de 0,19 s en casi una hora, lo que tarda el renderer en notar cada cambio
  de pista. No se perdió ni se repitió audio, y no hubo huecos entre pistas.
- Cada cambio de pista coincide con la duración de la anterior con unos 250 ms de margen. Por
  ejemplo, la pista 1 debía acabar a las 22:20:21.486 y la 2 se registra a las 22:20:21.736.

**Una rareza de Audirvāna, sin efecto:** al empezar (22:17:39.955) anunció como siguiente
`audio_f_183.wav`, «Requiem for a Village», y 1,3 s después (22:17:41.264) la sustituyó por
`audio_f_184.wav` con el mismo título. Sonó la 184. El renderer reemplazó la siguiente pista sin
problema.

**Uso de Remote:** hubo cuatro cambios de volumen desde el cliente propio entre 22:18:07 y 22:18:09. Después
nadie tocó el mando. Esta sesión no sirve, por tanto, como prueba 6 («sin Remote»), aunque solo
hubo actividad al principio.

## 5. Log de Audirvāna

Los únicos errores del día (`audirvana-2026-12-20-extracto.log`):

| Hora | Error |
|---|---|
| 19:00:04 | `Remote: event websocket lost with error: Connection reset by peer` |
| 19:21:12 | `Remote: event websocket lost with error: Connection reset by peer` |
| 21:10:24 | `RemoteServer: received malformed /view/stack request` |
| 21:25:01 | `Remote: event websocket lost with error: Connection reset by peer` |

Ninguno cae entre 22:17 y 23:12. No hubo ningún HTTP 401 en todo el día. No aparece ninguna
línea `ended for good` (el aviso que Audirvāna escribe cuando da una pista por terminada antes de
tiempo, visto en la investigación del podcast del 19 de diciembre).

**La ausencia de errores de Remote durante la sesión se debe al mando usado**, no a que el
problema haya desaparecido. La sesión se controló con el cliente propio, que no provoca los
errores de WebSocket. Los errores de 19:00 a 21:25 son de antes de la sesión.

Por eso esta sesión **no sirve para evaluar la hipótesis H4** del hilo (que un fallo de Remote
provoque un reinicio de la sesión UPnP). Para eso hay que repetir la prueba con la app oficial de
Android y buscar si cada `event websocket lost` o 401 va seguido de un `Stop`, URIs vacías o
`audioTest.pcm` en el registro del renderer.

## 6. Memoria del renderer

Los búferes de audio a 352,8 kHz ocupan unos 8,5 MB cada uno. Hasta hoy, glibc los guardaba
después de usarlos: tras una noche a 352,8 kHz el renderer se quedaba en unos 22 MB aunque
estuviera parado.

- **Causa:** glibc sube su umbral de `mmap` la primera vez que se libera un bloque grande. A
  partir de ahí los búferes se sirven desde la arena de un hilo, cuyo final `malloc_trim` nunca
  devuelve al sistema.
- **Arreglo:** el umbral se fija en 256 KiB al arrancar (`mallopt(M_MMAP_THRESHOLD)` en
  `main.rs`). Cada búfer grande tiene su propio `mmap` y vuelve al sistema al liberarse. Además,
  el búfer de lectura se reserva una sola vez con su tamaño exacto (`source.rs`), y a los 2 s de
  parar se liberan los búferes del motor y se llama a `malloc_trim` (`player.rs`).

Medido esta noche cada 5 s (`rss-2026-12-20.log`):

| Momento | Memoria (RSS) |
|---|---|
| En reposo, recién arrancado | 3,0 MB |
| Reproduciendo a 352,8 kHz / 32 bits | 8,0 – 12,9 MB |
| 2 s después del final del disco | 3,4 MB |

## 7. Aviso USB del kernel al final de la cola

Al terminar el disco, el registro del kernel muestra:

```
23:11:53.428 xhci_hcd 0000:01:00.0: ERROR Transfer event for disabled endpoint slot 2 ep 1
```

Es el mismo aviso que el §9 del hilo atribuía al cierre de la salida ALSA con MPD en
GentooPlayer. Se han revisado todas las apariciones desde que arrancó la Pi (18 de
diciembre a las 13:07) en `kernel-usb-2026-12-18-a-21.log`.

**Con Sutge Renderer sale solo al final natural de una cola**, unos 4 ms después de que el
renderer deje sonar lo que queda (`snd_pcm_drain`) y cierre el DAC:

| Final natural de la cola | Aviso del kernel |
|---|---|
| 19-12 02:46:10.068 (podcast truncado por Audirvāna) | 02:46:10.072 |
| 20-12 23:11:53.424 (último tema del disco) | 23:11:53.428 |

- En el disco llega **antes** del `Stop` de Audirvāna (23:11:53.462). Lo provoca el cierre
  del propio renderer, no Audirvāna.
- **Nunca** aparece cuando un `Stop` corta una pista a mitad. En ese caso el renderer
  descarta el audio pendiente (`snd_pcm_drop`) en lugar de dejarlo sonar. Esa noche hubo
  muchos.
- No depende del renderer. El 18 de diciembre salió 26 veces con gmrender-audirvana y
  Sutge-Render (C++), una de ellas justo en un fin de stream (23:03:35). En noviembre salió
  con MPD.
- No corta audio ni desconecta el DAC: cuando aparece, ya ha sonado todo.

**Interpretación:** es una carrera en el controlador USB de la Pi. Al cerrar el canal de
audio después de un drain, todavía llega un último aviso de transferencia para un canal que
ya está desactivado. Se confirma lo que decía el hilo: es una **consecuencia** del cierre y
no la causa de ningún corte.

**Decisión: se deja como está.** Es inofensivo y no hay ningún fallo audible que arreglar.
No se hará nada al respecto.

## 8. Underruns durante el podcast

Después del disco se escuchó un podcast, también a 352,8 kHz / 32 bits. Hubo tres cortes
breves, **oídos por el usuario**:

| Underrun | Audio esperando en el búfer de red | Actividad en la Pi |
|---|---|---|
| 22:15:12 | 2,4 MB | Compilación del renderer (22:14:17 → 22:15:29) |
| 23:17:43 | 8,5 MB (búfer lleno) | `cargo test --release` (23:15:22 → 23:18:01) |
| 23:17:45 | 8,5 MB (búfer lleno) | ídem |

- **Los provocaron las compilaciones** hechas en la Pi mientras sonaba la música. En la
  hora del disco no se compiló nada y no hubo ninguno.
- El búfer de red estaba lleno, así que no fue Audirvāna ni la red. El compilador agotó la
  memoria de la Pi (1 GB) y el kernel sacó de la RAM partes del renderer. El hilo del
  reproductor acumuló **162 fallos de página mayores** (esperas a releer páginas de la
  tarjeta SD o del swap) y se quedó parado más de 220 ms, lo que dura el búfer de ALSA.
- El renderer no fija su memoria en RAM (`mlockall`) ni usa prioridad de tiempo real, aunque
  la unidad de `dist/` lo permite. Con un uso normal de la Pi no hace falta. **Decisión:**
  dejarlo así y no compilar en la Pi mientras se escucha.

## 9. El E30 II Lite al despertar del reposo

**Síntoma conocido:** con Audirvāna, el E30 II Lite no se encendía desde el reposo al dar
play. Con el E30 y el D10s no pasa: una regla udev los suspende por USB cuando nadie toca, y
despiertan al abrir el audio. Las pruebas de esa noche
(`sutge-renderer-2026-12-20-despertar-e30.log`, `energia-usb-e30-2026-12-20.log`) explican
por qué.

### 9.1 Lo que hace el DAC

- Sin autosuspend (`power/control=on`, como estaba esta Pi), el kernel no suspende nunca el
  DAC y este no recibe ninguna señal para despertar.
- Con autosuspend (`power/control=auto`, 2 s), el kernel lo suspende 2 s después de que el
  renderer lo suelte, y el DAC entra en reposo **60 s después** de esa suspensión.
- **Desde el reposo completo**, al abrirlo, el kernel lo reactiva y el DAC se enciende, pero
  **se reconecta al USB**: desaparece del bus entre 0,18 y 1,22 s después de abrirlo (cuatro
  medidas) y vuelve unos 0,7 s más tarde. La reproducción en curso falla con
  `Input/output error`, Audirvāna manda `Stop` y vacía la cola. El primer play solo enciende
  el DAC y hay que darle otra vez.
- **Dentro del minuto entre la suspensión y el reposo**, al reactivarlo **no** se reconecta:
  acepta el audio por USB sin ningún error y **no suena**. Sigue mudo en las pistas
  siguientes, hasta su siguiente reposo completo. Pasó a las 23:53:05 (50 s después de
  suspenderlo) y a las 23:53:36 (1,7 s después). Desde el ordenador no se nota nada.
- Una **reconexión forzada** (escribir 0 y luego 1 en `authorized`, en sysfs) lo saca de ese
  estado. Prueba a las 00:03: mudo a las 00:02:54, reconexión a las 00:03:10, play a las
  00:03:30 y suena.

### 9.2 El arreglo

| Pieza | Qué hace | Commit |
|---|---|---|
| Regla udev `dist/90-topping-e30ii-lite-autosuspend.rules` | Autosuspend a 2 s, aplicado de nuevo en cada reconexión. Permite al grupo `audio` escribir `authorized` | `8f7834a`, `bb37bfd` |
| A-DAC-1 en el renderer | Si el DAC desaparece en los 5 s siguientes a abrirlo, el renderer no da error: mantiene la pista en TRANSITIONING, espera hasta 10 s a que vuelva y sigue desde lo ya oído | `8f7834a` |
| A-DAC-2 en el renderer (`wake_reset_seconds=75`) | Si una pista empieza con el DAC suspendido y soltado hace menos de 75 s, el renderer fuerza la reconexión antes de mandar audio y sigue como en A-DAC-1 | `bb37bfd` |

### 9.3 Comprobación en el DAC real

| Hora | Estado del DAC al dar play | Qué hizo el renderer | Del play al sonido |
|---|---|---|---|
| 23:52:05 | Reposo completo | Desconexión a los 183 ms, vuelve a los 0,76 s, sigue desde 0:00.061 | ~1,4 s |
| 00:10:20 | Reposo completo | Desconexión a los 1,22 s, vuelve, sigue desde 0:01.115 | ~2,2 s |
| 00:10:38 | Suspendido hace 5,3 s | Reconexión forzada, vuelve en 0,76 s | ~0,8 s |
| 00:11:05 | Suspendido hace 19,8 s | Reconexión forzada, vuelve en 0,76 s | ~0,8 s |

Con un solo play suena en los tres estados posibles: activo, suspendido dentro del minuto y
en reposo completo.

**Limitaciones:**
- El renderer guarda en memoria cuándo soltó el DAC. El primer play después de reiniciar el
  renderer no sabe si el DAC está en el minuto mudo.
- El arreglo solo cubre Sutge Renderer. Con la salida local de Audirvāna u otros renderers,
  el primer play seguirá perdiéndose.
- Solo hay cuatro medidas del momento de la desconexión. Todas caen dentro del margen de
  5 s.

## 10. Estado de las pruebas del hilo

| # | Prueba | Estado |
|---|---|---|
| 1 | Última pista sola | Hecha en noviembre con gmrender (Deerhunter, 7:29, completa). Pendiente con Sutge Renderer |
| 2 | Penúltima + última | Pendiente |
| 3 | Disco completo | **Hecha hoy: última pista completa, Stop 38 ms después del fin natural** |
| 4 | Disco completo + una pista añadida al final | Pendiente. Es la que más información da si el corte existe |
| 5 | Varias pistas con gapless desactivado | Pendiente |
| 6 | Disco completo sin tocar Remote | Pendiente (hoy hubo cambios de volumen al principio) |
| — | Disco completo con la app oficial de Android | Pendiente: necesaria para evaluar H4 |

## 11. Datos

- `sutge-renderer-2026-12-20-disco-completo.log`: registro del renderer de 22:15:40 a 23:12:30
  (`journalctl -u sutge-renderer-test -o short-iso-precise`), sin las consultas periódicas
  `GetPositionInfo`, `GetTransportInfo`, `GetVolume` y `GetMute`.
- `audirvana-2026-12-20-extracto.log`: los errores del log de Audirvāna de ese día.
- `rss-2026-12-20.log`: memoria del renderer cada 5 s, solo las muestras que cambian.
- `kernel-usb-2026-12-18-a-21.log`: avisos USB del kernel desde el arranque de la Pi
  (`disabled endpoint`, desconexiones y reconexiones del DAC).
- `sutge-renderer-2026-12-20-despertar-e30.log`: registro del renderer durante las pruebas
  de despertar del E30 II Lite (23:34 a 00:12), sin las consultas periódicas.
- `energia-usb-e30-2026-12-20.log`: estado de energía USB del DAC cada 0,5 s, solo los
  cambios.

## Summary for Audirvāna (English)

Repeat of test 3 ("complete album") from the thread *UPnP session lifecycle*, now with
Sutge Renderer, a new UPnP renderer written from scratch for Audirvāna that logs every SOAP
action, HTTP request and end of stream with millisecond timestamps, plus the playback position
on every Stop. Audirvāna 3.5.0 (Linux), PCM 352.8 kHz/32-bit, a 12-track Steven Wilson album
played gapless from 22:17:39 to 23:11:53.

The last track played in full: the renderer logged a natural end of stream at 23:11:53.424
(2:02.253 of 2:02.253), and Audirvāna sent `Stop` 38 ms later, followed by an empty `NextURI`
and an empty `CurrentURI`. All 12 downloads completed. The sum of the track durations matches the
elapsed wall-clock time to within 0.2 s, so no audio was lost. There were no errors in
Audirvāna's log during the session. Its only errors that day (three Remote WebSocket
"Connection reset by peer" and one "malformed /view/stack request") happened more than 50
minutes before it.

Important caveat: the session was controlled with a custom Audirvāna Remote client written by
the tester, not with the official Audirvāna Remote app for Android. That client does not trigger
the WebSocket errors, so their absence here says nothing about the Android app, and this session
cannot be used to evaluate whether Remote errors cause UPnP session resets (H4). That needs a
repeat with the official Android app.

This confirms that the Stop → empty NextURI → empty CurrentURI sequence is Audirvāna's normal
end-of-queue cleanup and not by itself a sign of truncation. The early-stop hypothesis (H2) was
not reproduced in this session. Tests 1, 2, 4, 5 and 6 are still to be repeated.

The kernel message `xhci_hcd … ERROR Transfer event for disabled endpoint` was logged 4 ms
after the natural end of the queue, when the renderer closed the DAC after draining it, and
before Audirvāna's `Stop`. It appears only at natural ends (never on a mid-track `Stop`), and
also with other renderers. It is a harmless USB teardown message after all audio has played,
not the cause of any interruption.

Separately, the Topping E30 II Lite explains why "auto power on" fails with it: woken from
standby by a USB resume, it drops off the USB bus and reconnects 0.2–1.2 s later, so the first
stream fails, Audirvāna stops and clears its queue, and a second Play is needed. Woken within
the 60 s between a USB suspend and its standby, it stays silent without any error until it is
forced to reconnect. Sutge Renderer now handles both cases, so one Play is enough.
