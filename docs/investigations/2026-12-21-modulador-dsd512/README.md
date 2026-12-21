# DSD512: el orden del modulador decide si aparece «SDM filter has diverged»

Noche del 21 de diciembre de 2026, de 23:12 a 23:31. Raspberry Pi «HWW-RPiDSK», Sutge Renderer
como unidad `sutge-renderer-test`, DAC Topping E30 II Lite.

Continúa [2026-12-19-sdm-dsd512](../2026-12-19-sdm-dsd512/README.md), donde se demostró que el
microcorte en DSD512 viene del modulador sigma-delta (SDM) de Audirvāna y no del renderer.

## 1. Resumen

En el hilo del foro, Jud preguntó qué modulador se usaba y propuso probar los moduladores A y
los B de orden bajo. Otro usuario pidió el «debug info» y explicó la inestabilidad por
sobrecarga del modulador. Al revisar el debug info salió algo que **no se había tenido en
cuenta en las pruebas del 19-12**: Audirvāna tiene dos ajustes que solo aparecen con un destino
DSD:

- **DSD Sigma-Delta Modulator Filter Type**: tipo A, B o C y orden del filtro. Estaba en
  **B de 7.º orden**. Según Jud, B7 y C son el mismo modulador.
- **Safe volume reduction before DSD upsampling**: estaba en **−3 dB**. La pista no tiene
  ReplayGain, así que no se añadía ninguna reducción automática.

Se repitió la misma pista cambiando un ajuste cada vez:

| Prueba | Modulador | Reducción | Play | Aviso del SDM | Desde el Play | Escuchado hasta |
|---|---|---|---|---|---|---|
| 1 | B 7.º orden | −3 dB | 23:14:40.864 | 23:15:05.618 | 24,75 s | 2:21 |
| 2a | B 7.º orden | −6 dB | 23:19:01.146 | 23:19:25.903 | 24,76 s | 1:57 |
| 2b | B 7.º orden | −6 dB | 23:21:06.790 | 23:21:31.526 | 24,74 s | 0:58 |
| 3 | A 4.º orden | −3 dB | 23:24:08.845 | **ninguno** | — | 2:39 |
| 4 | B 4.º orden | −3 dB | 23:28:16.106 | **ninguno** | — | 2:35 |

**Conclusión:** la causa es el **orden alto** del modulador, no el tipo ni la falta de margen.

- Con B7 el aviso sale **siempre en el mismo instante**: 24,75 s después del Play, con 20 ms de
  diferencia entre las tres pasadas. Depende de un pasaje concreto de la pista, no del azar ni
  de la carga del equipo. (El Play sale del reloj de la Pi y el aviso del reloj del servidor;
  la Pi no está sincronizada por NTP, así que los 24,75 s incluyen un desfase desconocido entre
  los dos relojes. Ese desfase es el mismo en las tres pasadas, por lo que la coincidencia de
  20 ms sí vale.)
- Pasar de −3 a −6 dB de reducción **no lo cambia**.
- Bajando a 4.º orden desaparece, **tanto con el tipo A como con el B**, sin tocar la reducción.
- En ninguna prueba hubo underruns ni cortes de conexión en el renderer.

Lo que pedía la pregunta 1 del post del foro (margen antes de convertir, un modulador de orden
más bajo) ya existía como ajuste. Error nuestro, reconocido en el foro.

## 2. Configuración

- **Audirvāna 3.5.0** en Debian 13 (HP EliteDesk 800 G3 DM, i7-7700T de 35 W, 15 GB de RAM),
  zona «RPiDSK» ligada a Sutge Renderer.
- **Upsampling:** r8brain a DSD512, ancho de banda 93,1 %, atenuación de la banda de parada
  218 dB, fase lineal. En la zona «Main» (el E30 local) la atenuación es 150 dB; no se usó.
- **La pista:** «césped falso», de Aiko el grupo, 2:46. En DSD512, DFF de 938 366 850 bytes.
- **Renderer:** salida `DSD_U32_BE` a 705 600 Hz.
- **Control:** el cliente Remote propio del usuario, no la app oficial de Android.
- El DSD no admite volumen digital: la reducción segura es el único margen antes del modulador.

Extracto del debug info, sin datos personales: [audirvana-2026-12-21-debug-zona-rpidsk.txt](audirvana-2026-12-21-debug-zona-rpidsk.txt).

## 3. Método

- Misma pista, mismo destino y mismos parámetros de r8brain en todas las pruebas.
- En cada prueba se cambió solo el ajuste a comparar. La 3 vuelve a −3 dB para compararse con la 1.
- Antes de cada prueba, Stop y la pista desde el principio. Audirvāna calcula el DSD con 40 a
  60 s de adelanto, y lo que ya tiene calculado conserva los ajustes anteriores.
- Avisos copiados del log de Audirvāna: [audirvana-2026-12-21-avisos-sdm.log](audirvana-2026-12-21-avisos-sdm.log).
- Registro del renderer, sin las consultas periódicas de estado: [sutge-renderer-2026-12-21-pruebas-modulador.log](sutge-renderer-2026-12-21-pruebas-modulador.log).

## 4. Cronología

- **23:12:40 – 23:12:47.** Intento que no cuenta: pausa a los 2,9 s y Stop.
- **23:14:40. Prueba 1 (B7, −3 dB).** Aviso a las 23:15:05.618. El usuario cree oír el
  microcorte hacia las 23:16, sin estar seguro. Encaja con el retraso habitual: con el aviso a
  las 23:15:05, el corte debería oírse entre las 23:15:45 y las 23:16:05, hacia 1:05–1:25 de
  pista. Pausa y Stop a 2:21. El usuario decide no repetirla.
- **23:19:01. Prueba 2a (B7, −6 dB).** Aviso a las 23:19:25.903. Pausa y Stop a 1:57.
- **23:21:06. Prueba 2b (B7, −6 dB).** La repitió el usuario por iniciativa propia para tener
  dos pasadas. Aviso a las 23:21:31.526. Pausa a 0:58 y Stop 1:44 después (ver §5).
- **23:24:08. Prueba 3 (A 4.º orden, −3 dB).** Sin aviso. Pausa a 2:39.
- **23:28:16. Prueba 4 (B 4.º orden, −3 dB).** Sin aviso. Pausa a 2:35.

Las pruebas 3 y 4 no llegaron al final de la pista. No cambia el resultado: con B7 el aviso
salía a los 24,75 s del Play, y como Audirvāna calcula por delante, a esas alturas ya habría
procesado ese pasaje.

## 5. Notas sobre el registro del renderer

- **«the DAC went away … recovering from underrun: Input/output error» (23:14:41).** No es un
  underrun de datos. Es el E30 II Lite saliendo del standby y reconectándose al abrirlo
  (arreglo A-DAC-1). En las pruebas 1 y 2a pasó lo mismo, y el renderer siguió sonando desde
  0:00,279 y 0:00,074. En la 2b, la 3 y la 4 actuó A-DAC-2 («released … ago and is suspended:
  forcing it to reconnect»), con el sonido de vuelta en 0,77 s.
- **«stop at 0:58.381» en la prueba 2b.** Parecía que no cuadraba con los 2:44 que pasaron entre
  el Play y el Stop, pero el registro lo explica: Pause a las 23:22:06.524, a 0:58,381 de pista
  (59 s después de que volviera el DAC), y Stop a las 23:23:50 con la pista aún en pausa. La
  posición es correcta.
- Ningún underrun, corte de conexión ni reintento en toda la sesión.

## 6. Qué significa el orden del modulador

El modulador reduce cada muestra a 1 bit y usa un bucle de realimentación para apartar el
error (ruido de cuantización) a frecuencias ultrasónicas. El **orden** es el número de etapas
del bucle:

- **Más orden** → menos ruido en la banda audible y una subida más brusca del ruido por encima.
  A cambio, menor amplitud máxima estable (MSA): el bucle se descontrola antes en pasajes fuertes.
- **Menos orden** → un poco más de ruido ultrasónico, pero un bucle mucho más estable.

Las gráficas de Jud lo muestran: en DSD128 el ruido de los moduladores A pasa de −144 dB entre
50 y 60 kHz, y el de los B entre 55 y 65 kHz, con una subida más empinada cuanto más alto es el
orden. En DSD256 esos puntos suben a 90–130 kHz (A) y 130–150 kHz (B). En DSD512 se desplazan
todavía más arriba, así que un 4.º orden deja el ruido muy lejos de la banda audible.

Que −6 dB no bastara con B7 en esta pista indica que el margen necesario para un 7.º orden en
este pasaje es mayor de 6 dB, o que el problema no es solo de nivel. Con 4.º orden, −3 dB basta.

## 7. Recomendación

Para DSD512 con esta música: **modulador de 4.º orden (A o B) con −3 dB**. Queda por decidir cuál
de los dos suena mejor y si conviene en DSD256 seguir con B7.

## 8. Lo que queda abierto

- El instante exacto del microcorte oído en la prueba 1 no se anotó con precisión.
- No se probaron órdenes intermedios (5.º y 6.º) para saber dónde está el límite.
- No se ha comprobado si −3 dB es el valor de fábrica de la reducción segura.

## English summary

On the forum, Jud asked which SDM was used and suggested the A and lower-order B modulators.
Audirvāna's debug info showed the zone used **filter type B 7th order** (the same as C) with a
**-3 dB** safe volume reduction before DSD upsampling and no ReplayGain. Those settings had not
been considered in the 19 December tests. Same track ("césped falso", DSD512, r8brain 93.1 %,
218 dB, linear phase), one change at a time:

- B7, -3 dB: warning 24.75 s after Play.
- B7, -6 dB (two runs): warning at 24.76 s and 24.74 s.
- A 4th order, -3 dB: no warning.
- B 4th order, -3 dB: no warning.

With B7 the warning appears at the same instant every time (within 20 ms; the absolute
24.75 s includes an unknown offset between the Pi's clock, which is not NTP-synced, and the
server's), and 3 dB of extra headroom does not
prevent it. Dropping to 4th order removes it, with type A or B. The cause is the modulator's
high order, not the type or the headroom. No underruns or network interruptions on the renderer
side in any run.

## 9. Después de las pruebas: la radio en DSD512 (23:37)

Con el upsampling aún en DSD512, el usuario puso una radio. Audirvāna sirvió `audio_r_281.dff`
con solo los 130 bytes de la cabecera DFF y contestó fin de flujo («UPnP live read: 0 is neither
decoded nor at the decoded edge, answering end of stream»). Es el fallo ya conocido de la 3.5 con
la radio en DSD (A-FMT-4 de la especificación): **para la radio hay que usar PCM**.

El renderer lo empeoró: conservaba en cola «espectro» (`audio_f_280`), puesta a las 23:30:24.
Audirvāna mandó `Stop` y la URI de la radio sin vaciar antes la cola, y al terminar la radio el
renderer pidió esa pista ya borrada: seis `404` y parada («UPnP failed to send file info for not
found trackId 280» en el log de Audirvāna). **Corregido** (A-CTL-8): `SetAVTransportURI` con una
pista nueva vacía la cola. Renderer reiniciado a las 23:54:22 con el arreglo.

El aviso `event websocket lost` de las 23:40:44 lo provocó la app oficial de Android, según
comprobó después el usuario (estaban conectados los dos controladores). En el renderer no hubo
ninguna acción a esa hora: la última fue el `Stop` de las 23:37:33. Para H4 vale poco, porque no
había nada sonando y no había sesión que pudiera reiniciarse.

Registro: [sutge-renderer-2026-12-21-radio.log](sutge-renderer-2026-12-21-radio.log).
