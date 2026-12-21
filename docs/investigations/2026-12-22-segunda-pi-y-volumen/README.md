# Segunda Pi con Sutge Renderer, y el volumen (PCM y DSD)

Madrugada del 22 de diciembre de 2026, de 00:00 a 00:55.

## 1. Resumen

- **Segunda Pi:** la Raspberry Pi 3 Model B «HWW-RPiBDRM» (192.168.0.185, solo WiFi, DAC
  Topping D10s) usa ahora Sutge Renderer como único servicio de audio. Se desactivaron el
  gmediarender de DietPi y avahi. El binario es el mismo que el de la Pi 4.
- **Nombres:** los renderers se llaman como sus Pis, «HWW-RPiDSK» y «HWW-RPiBDRM». Los
  identificadores se mantienen (el de la Pi 3 es el del gmediarender al que sustituye), así
  que Audirvāna conserva las zonas y sus ajustes.
- **Regla udev:** una sola regla repasada para los dos DAC, `dist/90-topping-usb-dac.rules`.
- **Volumen en porcentaje (A-CTL-9):** ahora sigue lo que se oye, como `alsamixer`.
- **Volumen con DSD (A-CTL-10):** el DAC pasa a 0 dB mientras suena DSD, los cambios se
  ignoran y el volumen del usuario vuelve para el PCM. Probado en la Pi 4.

## 2. La Pi 3 y el D10s

- DietPi con Debian 13 de 64 bits. Se gestiona desde la Pi 4 por SSH con Dropbear:
  `dbclient -i ~/.ssh/id_dropbear dietpi@192.168.0.185`.
- **D10s:** mismo identificador USB que el E30 II Lite (152a:8750, genérico de Thesycon).
  PCM hasta 384 kHz y DSD nativo (`DSD_U32_BE`) hasta 384 000 palabras/s, es decir **DSD256
  como máximo**. Control de volumen `D10s ` (con un espacio al final), de −127 a 0 dB.
- El renderer no encontraba ese control por el espacio: ahora compara los nombres sin el
  relleno (commit `905c23a`).
- Instalado como servicio de verdad: `/usr/local/bin/sutge-renderer`,
  `/etc/sutge-renderer.conf`, `sutge-renderer.service`. Arranca solo al encender.
- WiFi con buena señal (−51 dBm) y ahorro de energía desactivado (DietPi ya lo hacía).
- **Primeras pruebas** (00:25–00:31): PCM 352,8 kHz/32 bits y 44,1 kHz/16 bits sin
  underruns, con un 1,3 % de CPU y 12 MB de memoria. DSD256 abrió el D10s en el formato
  correcto. Sonó muy fuerte con el volumen al 3 %: el D10s reproduce el DSD a nivel máximo
  aunque el mezclador diga otra cosa. Eso llevó al cambio del §5.
- Registro: [sutge-renderer-2026-12-22-primeras-pruebas-pi3.log](sutge-renderer-2026-12-22-primeras-pruebas-pi3.log).

## 3. La regla udev

La regla que tenía la Pi 3 (`99-topping.rules`) era correcta. La de la Pi 4 solo
contemplaba el E30. Las dos se sustituyeron por `90-topping-usb-dac.rules` (commit `2f1bf4c`):

- se aplica solo cuando se conecta el propio dispositivo USB, no sus interfaces ni otros
  eventos;
- comprueba que el fabricante sea Topping, porque 152a:8750 lo usan otras marcas;
- pone la suspensión automática a los 2 s, como antes;
- da al grupo `audio` permiso sobre `authorized` para el arreglo A-DAC-2 (en la Pi 3,
  `wake_reset_seconds=0` hasta saber si el D10s lo necesita).

Comprobada en la Pi 4: cambiados los dos valores a mano, la regla los volvió a poner.
Copias de las anteriores: `~/99-topping.rules.bak` en la Pi 3.

## 4. Volumen en porcentaje (A-CTL-9)

Antes el porcentaje de Audirvāna se repartía por igual entre los pasos del mezclador. Con
un rango de −127 a 0 dB, todo lo que se oye quedaba entre el 80 y el 90 % del control.
Ahora se usa el reparto de `alsamixer` (60 dB por década): 50 % ≈ −18 dB, 25 % ≈ −35 dB,
10 % ≈ −58 dB. Al leer el volumen se devuelve el mismo porcentaje que se pidió, para que el
control no salte (commit `edd0aac`).

## 5. Volumen con DSD (A-CTL-10)

Comportamiento pedido por el usuario. En el DSD el volumen no se puede bajar, así que un
volumen bajo solo es una trampa para la siguiente pista en PCM.

1. Antes de preparar el DAC para DSD: se guarda el volumen y el mezclador pasa a 0 dB.
2. Mientras suena DSD: `SetVolume` y `SetVolumeDB` se ignoran sin dar error, y al leer el
   volumen se devuelve el guardado.
3. Antes de preparar el DAC para PCM, y al cerrarlo (Stop): vuelve el volumen guardado.

Opción `dsd_volume=off`, activada por defecto (commit `b484286`). El usuario cambia de DSD a
PCM siempre a propósito y con un Stop por medio, así que el paso directo entre pistas es
solo una protección.

**Prueba real en la Pi 4 (00:50):**

- 00:50:05 DSD256: «mixer to its maximum, level 0.00 dB kept for PCM».
- El E30 se reconectó al despertar en mitad del DSD. Mientras no estaba no se pudo tocar el
  mezclador; al volver, el renderer restauró y volvió a poner 0 dB, y siguió sonando.
- 00:50:09–00:50:12: trece cambios de volumen, del 36 al 100 %, ignorados.
- 00:50:18 Stop: «mixer back to 0.00 dB».
- 00:50:34 PCM: el volumen vuelve a funcionar; el 68 % deja el E30 en −10 dB.

El volumen guardado antes del DSD era 0 dB, así que la restauración devolvió el mismo valor.
Registro: [sutge-renderer-2026-12-22-volumen-dsd-pi4.log](sutge-renderer-2026-12-22-volumen-dsd-pi4.log).

**Limitación:** el volumen guardado está en memoria. Si el renderer se reinicia en pleno
DSD, el mezclador se queda a 0 dB. Apuntado en `pendientes.md`.

## 6. Pendiente

- Pi 3: DSD256 un buen rato, para ver si el WiFi aguanta.
- Pi 3: Stop, esperar 10–20 s y Play, para ver si el D10s se queda mudo al despertar.
