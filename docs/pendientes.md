# Pendientes

Temas abiertos de Sutge Renderer, con dónde se detectaron. Al cerrar uno, se borra de aquí
y se cita el commit en el informe correspondiente.

## Renderer

| Tema | Detalle | Origen |
|---|---|---|
| Volumen durante una reconexión del DAC | Si Audirvāna pide el volumen justo cuando el DAC está fuera del bus USB, el renderer no puede abrir el mezclador y contesta `501` («Hardware volume control unavailable»). Audirvāna lo anota como `UPnP Error 501 getting audio volume`. Visto el 20-12 a las 23:37:40 y el 21-12 a las 00:03:10, ambas veces con la reproducción ya terminada en error (antes del arreglo A-DAC-1 y en una reconexión forzada a mano). No ha salido en las reconexiones automáticas. Posible mejora: contestar el último volumen leído mientras el DAC vuelve. Decisión del 21-12: dejarlo como está por ahora. | [2026-12-20](investigations/2026-12-20-repeticion-disco-completo/README.md) |
| Primer play tras reiniciar el renderer (A-DAC-2) | El momento en que se soltó el DAC se guarda en memoria: tras un reinicio, el primer play no sabe si el E30 II Lite está en el minuto mudo. Se podría guardar en un archivo. | [2026-12-20](investigations/2026-12-20-repeticion-disco-completo/README.md), §9.3 |
| Respuesta 416 al final de una pista truncada | `source.rs` reintenta cualquier respuesta distinta de 200/206. Si Audirvāna anuncia el tamaño completo y responde 416 en el byte de corte, convendría tratarlo como fin de pista sin reintentos. | [2026-12-19 podcast](investigations/2026-12-19-podcast-descarga-cortada/README.md), §7 |
| Recuperación tras un underrun | Espera a juntar 1 s completo de audio antes de volver a sonar, lo que alarga el corte. Mejora prevista: reanudar con menos margen. | [2026-12-19 DSD512](investigations/2026-12-19-sdm-dsd512/README.md), §6 |
| Volumen guardado durante el DSD | Con `dsd_volume=off`, el volumen del usuario se guarda en memoria mientras suena DSD (mezclador a 0 dB). Si el renderer muere o se reinicia en pleno DSD, el mezclador se queda a 0 dB y el siguiente PCM sonaría al máximo. Mejora: guardarlo en un archivo y restaurarlo al arrancar. Mientras tanto, no reiniciar el renderer con DSD sonando. | [A-CTL-10](audirvana-spec.md) |
| Instalación como servicio | Sigue funcionando como unidad temporal `sutge-renderer-test`. Si la Pi se reinicia, arranca Sutge-Render 0.3.0. | [2026-12-19 DSD512](investigations/2026-12-19-sdm-dsd512/README.md), §9 |

## Segunda Pi (Pi 3B «HWW-RPiBDRM», D10s, WiFi)

| Tema | Detalle |
|---|---|
| Prueba de escucha | Instalado el 22-12 sin reproducir nada aún. Probar PCM y DSD256 (máximo del D10s) desde Audirvāna y mirar underruns: la Pi 3B solo tiene WiFi y comparte el bus USB 2.0. |
| Despertar del D10s | No se sabe si el D10s tiene el «minuto mudo» del E30. Si al dar Play tras un Stop no suena, poner `wake_reset_seconds=75` (la regla udev ya da el permiso). |

## DSD512 y el modulador de Audirvāna

Causa encontrada el 21-12: el orden alto del modulador (B7). Con 4.º orden (A o B) y −3 dB no
hay aviso. Ver [2026-12-21](investigations/2026-12-21-modulador-dsd512/README.md).

| Tema | Detalle |
|---|---|
| Elegir modulador para el uso diario | Decidir entre A4 y B4 a oído, y si DSD256 puede seguir con B7. |
| Límite de orden | No se probaron los órdenes 5.º y 6.º con esta pista. |
| Resultados en el foro | Publicar la respuesta a Jud con las pruebas del 21-12. |

## Pruebas del hilo «UPnP session lifecycle»

| # | Prueba | Estado |
|---|---|---|
| 1 | Última pista sola | Pendiente con Sutge Renderer |
| 2 | Penúltima + última | Pendiente |
| 4 | Disco completo + una pista añadida al final | Pendiente |
| 5 | Varias pistas con gapless desactivado | Pendiente |
| 6 | Disco completo sin tocar Remote | Pendiente |
| — | Disco completo con la app oficial de Android | Pendiente: necesaria para evaluar H4 |

La prueba 3 (disco completo) está hecha: [2026-12-20](investigations/2026-12-20-repeticion-disco-completo/README.md).
