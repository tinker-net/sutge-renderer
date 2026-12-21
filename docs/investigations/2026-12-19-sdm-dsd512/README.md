# Microcortes en DSD512: investigación del aviso «SDM filter has diverged»

Noche del 18 al 19 de diciembre de 2026, Raspberry Pi «HWW-RPiDSK».

## 1. Resumen

Durante la primera prueba real de **Sutge Renderer**, el renderer nuevo escrito en Rust,
aparecieron microcortes al escuchar en DSD512. Cada corte venía precedido por este aviso en el
log de Audirvāna:

```
[warning]: SDM filter has diverged on channel 1 => resetting it
```

Al principio parecía un fallo del renderer nuevo, porque nunca lo habías visto con otros. Se
probó la **misma pista**, en DSD512 y con el mismo DAC, con tres renderers distintos:

| Renderer | Modo que usa Audirvāna | Aviso del SDM | Microcorte oído | Underruns en el renderer |
|---|---|---|---|---|
| Sutge Renderer (Rust) | por pistas (`audio_f_N.dff`) | sí | sí | ninguno en el registro con horas |
| Sutge Renderer con la identidad de Sutge-Render | por pistas | sí | no se anotó | ninguno |
| Sutge-Render 0.3.0 (C++) | gapless continuo (`gaplessAudio_f_0.dff`) | sí | sí | ninguno |
| gmrender-audirvana (GStreamer) | por pistas | sí | sí (ver §4.6) | ninguno |

**Conclusión:** el fallo está en Audirvāna, no en los renderers. El aviso lo genera su
modulador sigma-delta al convertir esa pista a DSD512. El salto que produce su reinicio queda
grabado en el propio audio DSD antes de salir hacia la Pi, y cualquier renderer bit-perfect lo
reproduce tal cual. El corte se oye aproximadamente un minuto después del aviso porque
Audirvāna calcula la conversión por delante de lo que suena.

## 2. Contexto

- **Audirvāna 3.5.0** en Debian 13 (i7-7700T, 192.168.0.232), con upsampling a **DSD512**.
- **Raspberry Pi 4** (1 GB) con DietPi y Debian 13. DAC **Topping E30 II Lite** (`hw:CARD=Lite,DEV=0`):
  DSD nativo como `DSD_U32_BE` a 705 600 Hz para DSD512.
- **La pista:** «césped falso», de Aiko el grupo (álbum «Señales Brutales»), 2:46. En DSD512
  Audirvāna la sirve como un DFF de **938 366 850 bytes**. Ese tamaño aparece en todas las
  pruebas con modo por pistas, lo que confirma que se repitió siempre la misma pista.
- **Renderers probados**, uno cada vez, porque solo uno puede usar el DAC:
  - **Sutge Renderer 0.1.0**: Rust, escrito desde cero (`~/sutge-renderer`).
  - **Sutge-Render 0.3.0**: C++, el servicio habitual (`sutge-render`).
  - **gmrender-audirvana**: el fork de gmrender-resurrect con GStreamer (`gmrender-audirvana`).

## 3. Qué es el SDM y por qué el corte llega más tarde

Para convertir PCM en DSD, Audirvāna usa un **modulador sigma-delta (SDM)**. Es un filtro
con realimentación que reduce la señal a 1 bit y empuja el ruido de cuantización fuera de la
banda audible. Los moduladores de orden alto son muy buenos, pero pueden volverse
**inestables** («divergir») con tramos de mucho nivel, cerca del máximo. Cuando Audirvāna lo
detecta, reinicia el estado del filtro («resetting it»). En ese instante la salida DSD tiene una
discontinuidad: el **microcorte**.

Audirvāna no convierte en tiempo real a medida que suena. Calcula la conversión **por
delante**, y en el modo por pistas genera un archivo DFF completo de 938 MB que el renderer va
descargando. El aviso sale en el log **cuando se calcula** el tramo problemático; el corte se
oye **cuando ese tramo llega al altavoz**. De ahí el retraso de unos 40 a 60 segundos que
observaste («es diferido el corte»).

El SDM pertenece a Audirvāna. El renderer recibe los bytes ya convertidos y los pasa al DAC sin
tocarlos (regla del bit-perfect), así que no puede provocar el aviso ni evitar el corte.

## 4. Cronología

Todas las horas son locales. Las del renderer salen de sus registros; las del aviso y del corte,
de lo que tú observaste en Audirvāna y oíste, salvo la de las 23:56:54, que está en el log
descargado.

### 4.1 Primera sesión con Sutge Renderer (23:50 – 00:03)

- **23:50:35.** Audirvāna registra «bound device selection failed» tres veces. La zona estaba
  ligada al renderer anterior, que tenía otro identificador y estaba parado. Es el momento en
  que eliges Sutge Renderer, no un fallo.
- Pruebas de PCM 192 kHz/24 bits, PCM 44,1 kHz/24 y 16 bits, DSD64 y DSD512. Todas abrieron el
  DAC en el formato exacto y sin conversión: PCM como `S32_LE` a su frecuencia, DSD64 como
  `DSD_U32_BE` a 88 200 Hz y DSD512 como `DSD_U32_BE` a 705 600 Hz.
- **23:55:19.** Audirvāna registra tres veces «UPnP live read: 0 is neither decoded nor at the
  decoded edge, answering end of stream». Alguien pidió el byte 0 de un flujo en directo ya
  avanzado. Con el registro de entonces, sin horas, no se pudo saber qué acción lo provocó.
- **DSD512.** Audirvāna cortó la conexión a unos 34 s de pista (byte 191 941 618). El renderer
  retomó la descarga en ese mismo byte y siguió sin error.
- **Avisos del SDM:** 23:56:54 (está en el log de Audirvāna), 23:58:56 y 00:00:28. En este último
  oíste el microcorte.
- En el registro del renderer de esta sesión hay **dos underruns** durante DSD512. Ese registro
  no tenía horas, así que no se puede saber si coincidieron con algún aviso. Ver §6.

### 4.2 Registro con horas (00:03:31)

Para poder cruzar los datos con el log de Audirvāna, al renderer se le añadió la hora de cada
línea con milisegundos, cada acción de control, cada petición de audio con su rango y su cierre,
y en cada underrun los bytes que quedaban por llegar de la red.

### 4.3 Sutge Renderer con su identidad propia (00:05:59 – 00:07:28)

```
00:05:59.891 player: play …/audirvana/z17/audio_f_0.dff from 0 ms
00:05:59.893 GET audio_f_0.dff from byte 0: HTTP 200, length Some(938366850)
00:05:59.910 DSD512 (22579200 Hz) 2 ch -> DSD_U32_BE @ 705600 Hz
00:07:28.789 Pause
```

- **Aviso del SDM a las 00:06:21. Microcorte hacia las 00:07.**
- Entre el inicio y la pausa no hay ninguna línea: ni underruns, ni cortes de conexión, ni
  reintentos. El DAC tuvo datos en todo momento.

### 4.4 Sutge Renderer con la identidad de Sutge-Render (00:13:53 – 00:16:06)

**Hipótesis probada:** Audirvāna guarda ajustes por dispositivo, y un identificador nuevo
podría tener otros ajustes. Se arrancó el renderer nuevo con el UUID y el nombre de
Sutge-Render 0.3.0 (`3b506560-cbd2-5ee9-84ec-9909c6724c95`, comprobado en la captura de red).

```
00:13:53.188 GET audio_f_1.dff from byte 0: HTTP 200, length Some(938366850)
00:13:53.198 DSD512 (22579200 Hz) 2 ch -> DSD_U32_BE @ 705600 Hz
00:16:01.240 SetNextAVTransportURI NextURI=…/audio_f_2.dff
00:16:04.981 Pause
00:16:06.564 Stop
00:16:06.564 audio_f_1.dff: dropped at byte 759225730
```

- **Aviso del SDM a las 00:14.** La identidad del dispositivo queda descartada.
- 2 minutos y 13 segundos de DSD512 sin ningún underrun ni corte de conexión.
- Ya habías aclarado antes que el dispositivo nuevo lo habías configurado tú, así que esa
  hipótesis tenía poca base.

### 4.5 Sutge-Render 0.3.0 (00:16:23 – 00:20)

- Con Sutge 0.3.0, Audirvāna usa el **modo gapless continuo** (`gaplessAudio_f_0.dff`, título
  «Audirvana gapless playback»), no el modo por pistas. Durante unos minutos esto pareció la
  explicación: dos caminos distintos dentro de Audirvāna.
- Al principio dijiste «no hay error», pero la pista aún no había llegado al punto conflictivo.
- **Aviso del SDM a las 00:17. Microcorte a las 00:18.**
- El journal de Sutge 0.3.0, que anota cada underrun como «ALSA underrun #N», no tiene ninguno.
- Con esto también queda descartado que la causa sea el modo de Audirvāna: sale tanto en modo
  por pistas como en continuo.

### 4.6 gmrender-audirvana (00:20:05 – 00:23)

- Audirvāna vuelve al modo por pistas (`audio_f_0.dff`, 938 366 850 bytes). La pista empieza a
  las 00:20:25.
- **Aviso del SDM hacia las 00:20.** Primero dijiste que no habías llegado a oír el corte.
- A las 00:21:54, con la pista en 1:28, escribiste «ahora». Lo interpreté como que acababas de
  oír el corte. Si querías decir otra cosa, esta fila de la tabla queda como «aviso sí, corte
  dudoso», y la conclusión no cambia.
- gmrender no registró ningún error ni underrun.

### 4.7 Vuelta a Sutge Renderer (00:23:44)

Sutge Renderer queda en marcha como unidad temporal de systemd (`sutge-renderer-test`) para
escuchar un podcast durante la noche. A las 00:25:28 empieza el podcast: PCM a 352,8 kHz y
32 bits, con la pista siguiente ya en cola.

## 5. Hipótesis consideradas y descartadas

| Hipótesis | Prueba | Resultado |
|---|---|---|
| El renderer se queda sin datos (underrun) | registro con horas y bytes pendientes | descartada: ningún underrun en las sesiones con horas |
| Corte de red o reintento mal empalmado | registro de cada petición y su cierre | descartada: sin cortes en las sesiones con horas |
| Error al empaquetar el DSD | 38 pruebas byte a byte, incluido DSD64 a `DSD_U32_BE` | descartada: un fallo así sería ruido continuo, no un corte aislado |
| Ajustes distintos por dispositivo en Audirvāna | renderer nuevo con la identidad de Sutge-Render | descartada: el aviso sale igual |
| Modo por pistas frente a gapless continuo | Sutge 0.3.0 usa el modo continuo | descartada: sale en los dos modos |
| Volumen en dB (solo el renderer nuevo lo admite bien) | Sutge 0.3.0 responde igual en volumen y aun así sale | descartada |
| La compilación quitaba CPU | carga de 1,4 sobre 4 núcleos; se repitió sin compilar | descartada como causa de los avisos |
| Algo del renderer que afecte a cualquier formato | el podcast en PCM 352,8 kHz con Sutge Renderer | descartada: en PCM no aparece el aviso (Audirvāna no usa el SDM en PCM) |
| **Fallo del modulador SDM de Audirvāna con esa pista en DSD512** | sale con los tres renderers y sin underruns en ninguno | **confirmada** |

Confirmación adicional (00:30): con el mismo renderer y Audirvāna haciendo upsampling a **PCM**
(el podcast, a 352,8 kHz y 32 bits), el aviso **no aparece**. Encaja: el SDM solo interviene al
convertir a DSD.

## 6. Lo que queda abierto

1. **Los dos underruns de la primera sesión.** Ocurrieron en DSD512, con el registro antiguo sin
   horas. Puede que Audirvāna parara un momento el envío al reiniciar el modulador, o que fuera
   otra cosa. En las sesiones con horas no se ha repetido ninguno. Si vuelve a pasar, el registro
   anotará la hora y los bytes que quedaban por llegar de la red, y con eso se sabrá.
2. **El byte 0 pedido a las 23:55:19.** No se repitió con el registro nuevo.
3. **El corte de conexión en DSD512 (byte 191 941 618).** El renderer se recuperó bien. Por qué
   cortó Audirvāna no consta en su log.
4. **Recuperación tras un underrun.** El renderer espera a juntar 1 s completo de audio antes de
   volver a sonar, y eso alarga el corte. Mejora prevista: reanudar con menos margen.

## 7. Recomendaciones

> **Actualización del 21-12:** la zona usaba el modulador **B de 7.º orden** con −3 dB de
> reducción segura, ajustes que aquí no se tuvieron en cuenta. Con un modulador de **4.º orden**
> (A o B) y −3 dB el aviso desaparece; con B7 y −6 dB sigue saliendo. Ver
> [2026-12-21-modulador-dsd512](../2026-12-21-modulador-dsd512/README.md).

- **Para escuchar sin cortes:** pon esa música a **DSD256** en lugar de DSD512, para darle más
  margen al modulador. Si tu versión de Audirvāna permite elegir otro tipo de modulador o bajar
  un poco el nivel antes de convertir, también puede servir.
- **Reportarlo a Audirvāna.** Los datos útiles: versión 3.5.0 en Debian 13, upsampling a DSD512,
  la pista, el texto exacto del aviso y sus horas, y que pasa con tres renderers distintos sin
  underruns en ninguno. Texto en inglés listo para pegar:

  > Audirvāna 3.5.0 on Linux (Debian 13), upsampling to DSD512 for a UPnP renderer with a
  > native-DSD DAC. On the track "césped falso" (Aiko el grupo, "Señales Brutales"), the log shows
  > "SDM filter has diverged on channel 1 => resetting it", and about one minute later an audible
  > micro-dropout is heard: the time Audirvāna converts ahead of playback. It happens with three
  > different UPnP renderers (two of our own and gmrender-resurrect), in both per-track and
  > gapless-stream modes, and none of the renderers reports a buffer underrun or a network
  > interruption at that time. The dropout appears to be the modulator reset itself, embedded in
  > the DSD data.

## 8. Errores míos durante la noche

- **Fallo del mezclador en Sutge Renderer.** Al arrancarlo por primera vez con el DAC, el proceso
  se cerraba con la primera lectura del volumen: abría el mezclador y lo cerraba sin querer en
  ese mismo momento. Ninguna prueba lo detectó porque ninguna usa un mezclador real. Corregido
  y subido (commit `74a5f2d`).
- **Lanzamiento con el PID equivocado.** Guardaba el PID de la shell intermedia en vez del del
  renderer, y por eso una vez no se paró. No era un fallo del renderer: con la señal directa se
  paró al momento.
- **Una conclusión precipitada.** Cuando dijiste que con Sutge 0.3.0 «no hay error», concluí
  que la causa estaba en mi renderer y empecé a buscar qué cambiar. La prueba no había llegado
  aún al punto conflictivo, y al llegar salió el mismo aviso. No llegué a cambiar nada.

## 9. Estado del renderer nuevo al cerrar la noche

- **Repositorio:** `tinker-net/sutge-renderer`, rama `main`. Último commit `c199a81` (registro con
  horas). CI en verde. 38 pruebas automáticas más la prueba de humo UPnP.
- **Probado con Audirvāna real:**
  - PCM 44,1/16, 44,1/24, 192/24 y 352,8/32;
  - DSD64 y DSD512 nativos;
  - pistas encoladas con `SetNextAVTransportURI`;
  - pausa, parada y lectura del volumen del DAC (100 %, 0 dB, rango de −127 a 0 dB);
  - recuperación de un corte de conexión en el byte exacto.
- **Pendiente de probar a fondo:** seek, cambiar el volumen desde Audirvāna, pistas gapless del
  mismo formato sin hueco y sesiones largas (el podcast de esta noche sirve como primera prueba).
- **Memoria:** 2,6 MB en reposo, 27 MB reproduciendo DSD512 y 50 MB de pico tras DSD512. Sutge
  0.3.0 usa unos 32 MB en reposo y gmrender 11 MB.
- **Ejecución:** unidad temporal `sutge-renderer-test`. No hay nada instalado ni habilitado. Si la
  Pi se reinicia, arranca Sutge-Render 0.3.0, que sigue habilitado.
- **Siguientes pasos:** revisar el registro de la noche, probar seek y volumen, mejorar la
  recuperación tras un underrun y, si todo va bien, instalarlo como servicio en lugar de Sutge 0.3.0.

## Anexo: dónde están los datos

- Log de Audirvāna de esta noche, hasta las 23:58: `~/audirvana-capture/audirvana-log/debuglogs-3.txt`.
  Contiene enlaces con token: no compartirlo tal cual.
- Registros de Sutge Renderer de esta noche: copiados junto a este informe en
  `~/audirvana-capture/report/sutge-renderer-2026-12-19-*.log`.
- Registro de la noche (podcast): `sudo journalctl -u sutge-renderer-test`.
- Registros de Sutge 0.3.0 y gmrender: `sudo journalctl -u sutge-render` y `-u gmrender-audirvana`.
