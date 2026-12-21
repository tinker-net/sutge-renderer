# Rapport pour le support Audirvāna : DSD512 (« SDM filter has diverged ») et fin de file UPnP

Tests du 18 au 21 décembre 2026, Audirvāna 3.5.0 (Linux) vers un renderer UPnP sur
Raspberry Pi.

## 1. Résumé

Ce rapport réunit deux séries de tests et des observations faites sur des podcasts, avec
**Sutge Renderer**, un renderer UPnP écrit pour Audirvāna. Il enregistre chaque action SOAP, chaque requête audio et chaque fin de flux
à la milliseconde.

1. **DSD512 : micro-coupures précédées de « SDM filter has diverged ».** Le même morceau,
   suréchantillonné en DSD512, a été joué avec trois renderers différents. L'avertissement
   et la micro-coupure apparaissent avec les trois, sans aucun underrun ni coupure réseau
   côté renderer. **La coupure vient du modulateur sigma-delta d'Audirvāna** : elle est déjà
   présente dans les données DSD envoyées au renderer.
2. **Fin d'album : la dernière piste est jouée en entier.** C'est la répétition du test
   « album complet » du fil [UPnP session lifecycle](https://community.audirvana.com/t/upnp-session-lifecycle/47507).
   La dernière piste atteint sa fin naturelle (`2:02.253 of 2:02.253`), et Audirvāna envoie
   `Stop` **38 ms plus tard**, suivi d'un `NextURI` vide puis d'un `CurrentURI` vide. Cette
   séquence est le **nettoyage normal de fin de file**. Elle n'indique pas une troncature.
   L'hypothèse d'un arrêt prématuré (H2 du fil) n'a pas été reproduite.
3. **Podcasts : les problèmes observés se situent aussi côté Audirvāna** (§6). Le 19 décembre,
   un épisode a été tronqué à 8:35 parce qu'Audirvāna n'a pas repris un téléchargement
   interrompu. Le 20 décembre, son chargement de la source a ralenti, alors que le renderer
   recevait l'audio exactement au rythme de la lecture.

En annexe (§8), deux observations sans lien avec Audirvāna mais utiles pour interpréter les
journaux : un message USB bénin du noyau à la fin de chaque file, et le comportement du DAC
Topping E30 II Lite au réveil.

## 2. Configuration

| Élément | Détail |
|---|---|
| Serveur | Audirvāna 3.5.0 sous Debian 13 (Intel i7-7700T). Test 2 : Universal Gapless désactivé |
| Renderer | Sutge Renderer 0.1.0 sur Raspberry Pi 4 (1 Go), DietPi / Debian 13 |
| DAC | Topping E30 II Lite en USB : PCM jusqu'à 768 kHz, DSD natif jusqu'au DSD512 (`DSD_U32_BE`) |
| Télécommande | Test 2 : un client Audirvāna Remote développé par l'utilisateur, **pas** l'application Android officielle (voir §6) |
| Horloge | La Raspberry Pi n'était pas synchronisée par NTP. Les heures du renderer et d'Audirvāna peuvent différer de quelques secondes, sans effet sur les conclusions |

## 3. Le renderer utilisé comme instrument de mesure

Sutge Renderer est écrit en Rust, sans code hérité. Il n'implémente que ce qu'Audirvāna
utilise, d'après une spécification rédigée à partir de captures d'Audirvāna 3.5.0. Les
propriétés qui rendent ses journaux fiables pour ce rapport :

- **Bit-perfect.** Sortie ALSA directe `hw:`, sans conversion, rééchantillonnage, mixage ni
  volume logiciel. Le DSD reste du DSD natif. Les échantillons ne sont que placés dans le
  conteneur accepté par le DAC (par exemple du 16 bits dans le haut d'un mot de 32 bits).
- **Journal horodaté à la milliseconde :**
  - chaque action SOAP reçue (`SetAVTransportURI`, `SetNextAVTransportURI`, `Stop`, etc.) ;
  - chaque requête HTTP audio, avec sa plage d'octets et sa fin (`complete`, coupure,
    reprise) ;
  - chaque underrun, avec la quantité d'audio déjà téléchargée en attente ;
  - le **point exact de la piste** à chaque `Stop`, pause ou seek, par exemple
    `stop at 7:28.912 of 7:29.000` ;
  - la fin naturelle, par exemple `played to the end (2:02.253 of 2:02.253)`.
- **Reprise à l'octet exact** si Audirvāna coupe une connexion audio.
- **42 tests de bout en bout** avec un DAC simulé, qui vérifient octet par octet que ce qui
  est « entendu » est ce qui a été envoyé (PCM, DSD64, gapless, seek, reprise, pause).

C'est donc un témoin fiable : si l'audio est coupé ou tronqué, le journal le montre. S'il ne
montre rien, le renderer a reçu et joué tout ce qu'Audirvāna lui a envoyé.

## 4. Test 1 : DSD512 et « SDM filter has diverged »

Nuit du 18 au 19 décembre 2026.

### 4.1 Symptôme

En DSD512, des micro-coupures audibles, chacune précédée environ une minute plus tôt par cet
avertissement dans le journal d'Audirvāna :

```
[warning]: SDM filter has diverged on channel 1 => resetting it
```

### 4.2 Méthode : le même morceau avec trois renderers

Morceau : « césped falso » d'Aiko el grupo (album « Señales Brutales »), 2:46. En DSD512,
Audirvāna le sert comme un fichier DFF de **938 366 850 octets**. Cette taille identique dans
tous les essais en mode par piste confirme qu'il s'agit bien du même morceau à chaque fois.
Un seul renderer à la fois utilisait le DAC.

| Renderer | Mode utilisé par Audirvāna | Avertissement SDM | Micro-coupure entendue | Underruns côté renderer |
|---|---|---|---|---|
| Sutge Renderer (Rust) | par piste (`audio_f_N.dff`) | oui | oui | aucun |
| Sutge Renderer avec l'identité de Sutge-Render | par piste | oui | non noté | aucun |
| Sutge-Render 0.3.0 (C++) | flux gapless continu (`gaplessAudio_f_0.dff`) | oui | oui | aucun |
| gmrender-resurrect (GStreamer) | par piste | oui | oui (probable) | aucun |

Exemple avec Sutge Renderer :

```
00:05:59.893 GET audio_f_0.dff from byte 0: HTTP 200, length Some(938366850)
00:05:59.910 DSD512 (22579200 Hz) 2 ch -> DSD_U32_BE @ 705600 Hz
00:07:28.789 Pause
```

Avertissement SDM à 00:06:21, micro-coupure vers 00:07. Entre le début et la pause, **aucune
ligne** dans le journal : pas d'underrun, pas de coupure réseau, pas de reprise. Le DAC a
toujours eu des données.

### 4.3 Hypothèses écartées

| Hypothèse | Vérification | Résultat |
|---|---|---|
| Underrun côté renderer | journal horodaté avec l'audio en attente | écartée : aucun underrun |
| Coupure réseau ou reprise mal raccordée | journal de chaque requête et de sa fin | écartée : aucune coupure |
| Erreur d'empaquetage du DSD | tests octet par octet, DSD64 et DSD512 en `DSD_U32_BE` | écartée : ce serait un bruit continu, pas une coupure isolée |
| Réglages différents par appareil dans Audirvāna | Sutge Renderer lancé avec l'UUID et le nom de Sutge-Render | écartée : même avertissement |
| Mode par piste contre flux continu | Sutge-Render 0.3.0 reçoit un flux continu | écartée : même avertissement dans les deux modes |
| Problème du renderer quel que soit le format | même renderer, suréchantillonnage en PCM 352,8 kHz | écartée : en PCM l'avertissement n'apparaît pas (pas de SDM) |
| **Le modulateur SDM d'Audirvāna diverge sur ce morceau en DSD512** | trois renderers, deux modes, aucun underrun | **confirmée** |

### 4.4 Explication

Pour convertir le PCM en DSD, Audirvāna utilise un modulateur sigma-delta (SDM). Avec un
ordre élevé, il peut devenir instable sur des passages proches du niveau maximal.
Audirvāna réinitialise alors le filtre (« resetting it »), ce qui crée une discontinuité dans
le flux DSD : la micro-coupure.

Audirvāna calcule la conversion **en avance** sur la lecture. L'avertissement apparaît dans le
journal au moment du calcul, et la coupure s'entend environ 40 à 60 s plus tard, quand ce
passage atteint le DAC. Un renderer bit-perfect ne peut ni provoquer ni corriger cette
coupure : elle est déjà dans les octets reçus.

**Mise à jour du 21 décembre (après les réponses du forum) :** la zone utilisait le **filtre
de type B d'ordre 7** (identique au C) avec une **réduction de volume de sécurité de −3 dB**
avant le suréchantillonnage DSD, réglages dont je n'avais pas tenu compte. Même morceau, un
seul changement à la fois : B7 à −3 dB et à −6 dB (deux passages) donnent l'avertissement au
même instant à chaque fois ; **A d'ordre 4 et B d'ordre 4 à −3 dB n'en donnent aucun**. La
cause est l'ordre élevé du modulateur, pas la marge de niveau. Détails dans
`docs/investigations/2026-12-21-modulador-dsd512/`.

## 5. Test 2 : fin d'album et séquence Stop / URI vides

Soirée du 20 décembre 2026.

### 5.1 Ce que le test devait vérifier

Le fil *UPnP session lifecycle* (24 novembre 2026) décrivait une séquence envoyée par
Audirvāna lors de la réinitialisation d'un renderer :
`Stop` → `SetNextAVTransportURI` vide → `SetAVTransportURI` vide → `audioTest.pcm`.

La question était de savoir si cette séquence peut arriver **avant** la fin réelle de la
dernière piste d'un album, ce qui expliquerait des fins d'album tronquées (hypothèse H2). Une
capture de novembre avec gmrender montrait déjà la séquence juste après une fin naturelle. Ce
test répète l'essai « album complet » avec Sutge Renderer, qui journalise la position exacte
à l'arrivée du `Stop`.

### 5.2 Déroulement

Un album de Steven Wilson de 12 pistes, joué en entier et sans interruption de 22:17:39 à
23:11:53, en PCM 352,8 kHz / 32 bits. Chaque piste est servie comme une URI distincte
(`audio_f_N.wav`) et enchaînée sans silence par `SetNextAVTransportURI`.

| Heure | Événement (journal du renderer) |
|---|---|
| 23:09:51.255 | `now playing audio_f_194.wav (gapless) "The Old God Is Buried"` (dernière piste) |
| — | Audirvāna n'envoie plus de `SetNextAVTransportURI` : c'est la fin de la file |
| 23:11:50.178 | Téléchargement de la dernière piste terminé (345 047 852 octets, `complete`). Il reste environ 3,2 s d'audio dans le tampon |
| 23:11:53.424 | `played to the end (2:02.253 of 2:02.253)` : **fin naturelle** |
| 23:11:53.462 | `Stop` d'Audirvāna (**+38 ms**) |
| 23:11:53.463 | `SetNextAVTransportURI` avec `NextURI` vide |
| 23:11:53.465 | `SetAVTransportURI` avec `CurrentURI` vide |

### 5.3 Vérifications

- **Téléchargements :** les 12 se sont terminés entièrement, sans reprise ni underrun.
- **Aucun audio perdu :** la somme des 12 durées (calculées d'après la taille des fichiers)
  donne **54:13.59**. Le temps réel écoulé entre le début et la fin naturelle est de
  **54:13.78**. L'écart de 0,19 s sur près d'une heure correspond au temps que met le renderer
  à constater chaque changement de piste.
- **Journal d'Audirvāna :** aucune erreur pendant la session. Ses seules erreurs de la journée
  (`Remote: event websocket lost` à 19:00, 19:21 et 21:25, et
  `RemoteServer: received malformed /view/stack request` à 21:10) sont toutes antérieures
  d'au moins 50 minutes. Aucune ligne `ended for good`. Aucun HTTP 401.
- **`audioTest.pcm` :** cette fois, Audirvāna n'a pas assigné l'URI de test après avoir vidé
  les URI. En novembre, il l'avait fait 40 ms après.
- **Particularité sans conséquence :** au démarrage, Audirvāna a annoncé `audio_f_183.wav`
  comme piste suivante, puis l'a remplacée 1,3 s plus tard par `audio_f_184.wav`, avec le même
  titre. C'est `audio_f_184.wav` qui a été jouée.

### 5.4 Conclusion du test 2

La séquence `Stop` → `NextURI` vide → `CurrentURI` vide est le **nettoyage normal de fin de
file**, envoyé quelques millisecondes **après** la fin naturelle. La voir dans un journal ne
prouve pas une troncature. Seul un `Stop` arrivant avant la fin naturelle le prouverait, et
Sutge Renderer l'indique désormais directement (`stop at … of …`).

Le seul cas réel de piste arrêtée trop tôt observé avec ce renderer est celui d'un podcast,
décrit au §6 : la cause était côté Audirvāna.

## 6. Podcasts : les erreurs se situent côté Audirvāna

Deux sessions de podcasts (MP3 d'Internet, suréchantillonnés en PCM 352,8 kHz / 32 bits) ont
montré des problèmes. Dans les deux cas, le journal du renderer montre qu'il a reçu et joué
tout ce qu'Audirvāna lui a servi.

### 6.1 Épisode tronqué à 8:35 (19 décembre)

| Heure | Source | Événement |
|---|---|---|
| 02:27:43.051 | Audirvāna | En préchargeant l'épisode depuis le CDN du podcast : `the connection from byte 0 ended after 8388608 bytes in 0.3 s (24101 kB/s): Stream error in the HTTP/2 framing layer, the download fails` |
| 02:27:46.601 | Audirvāna | `Fatal error reading audio file … aborting loading at frame 181753528` |
| 02:37:31.826 | Audirvāna | `UPnP trackId 36 ended for good at frame 181753528, 245.691267 s before its announced end` |
| 02:37:34 | renderer | Début de l'épisode, enchaîné sans silence |
| 02:46:06 | renderer | Segment tronqué reçu en entier (1 454 028 268 octets), puis un segment de **44 octets** (en-tête WAV seul) |
| 02:46:10 | Audirvāna → renderer | `Stop`, `NextURI` vide, `CurrentURI` vide, au lieu de passer à l'élément suivant de la file, pourtant déjà annoncé |

- **Audirvāna n'a pas repris le téléchargement.** Une requête `Range: bytes=8388608-` vers le
  même serveur, qui accepte les plages, aurait suffi.
- **La troncature est silencieuse :** le journal la signale, mais l'interface montre une fin
  normale. Environ **65 minutes** de l'épisode (74 min au total) ont été perdues.
- **L'erreur du CDN était passagère :** quelques minutes plus tard, le même fichier s'est
  téléchargé en entier depuis la Raspberry Pi, en HTTP/2 comme en HTTP/1.1.
- **Le renderer a fait ce qu'il fallait :** lecture au rythme normal, enchaînement sans silence
  des segments, arrêt seulement sur ordre d'Audirvāna. Aucun underrun ni reprise de la nuit.

**Conclusion : la coupure de cet épisode est entièrement due à Audirvāna.** Il a abandonné le
téléchargement après une erreur réseau passagère, a terminé la piste en silence 65 minutes trop
tôt, puis a arrêté toute la file. Le renderer n'y est pour rien : il a joué jusqu'au dernier
octet tout ce qu'Audirvāna lui a servi.

### 6.2 Chargement ralenti (20 décembre)

Vers 23:22, pendant un autre épisode, l'interface d'Audirvāna a montré un **ralentissement du
chargement** de la source. Côté renderer, au même moment :

- l'audio arrivait d'Audirvāna exactement au rythme de la lecture : **2,83 Mo/s mesurés** pour
  2,82 Mo/s nécessaires ;
- le premier segment de 2 Gio (2 147 467 300 octets) a été reçu en entier (`complete`), et le
  suivant s'est enchaîné sans silence ;
- aucune erreur de téléchargement, aucune reprise, aucune troncature.

Le ralentissement concernait donc le téléchargement de la source par Audirvāna depuis Internet.
Cette fois, il n'a pas interrompu la lecture. S'il avait pris du retard sur la lecture ou s'était
coupé, on serait retombé dans le cas du §6.1.

Les trois brèves coupures entendues pendant ce podcast ne viennent pas d'Audirvāna. Elles ont
été causées par une compilation lancée sur la Raspberry Pi pendant l'écoute (le tampon réseau
du renderer était plein à ce moment-là), et sont hors sujet ici.

### 6.3 Ce qui n'est pas une erreur

Audirvāna découpe un long épisode en segments d'environ 2 Gio (12:40,9 chacun à 352,8 kHz /
32 bits), servis chacun comme une URI distincte et enchaînés par `SetNextAVTransportURI`. Le
renderer les joue sans silence : ce découpage est normal.

## 7. Télécommande et erreurs WebSocket

Pendant le test 2, Audirvāna était piloté par **un client Audirvāna Remote développé par
l'utilisateur**, et non par l'application Android officielle. Ce client ne provoque pas les
erreurs `Remote: event websocket lost with error: Connection reset by peer`.

**Pourquoi un client maison.** Depuis plus d'un an, l'application Android perd régulièrement
son canal d'événements WebSocket (`event websocket lost … Connection reset by peer`) et reçoit
des HTTP 401 en série, jusqu'à sept ou huit messages d'erreur d'affilée sur le téléphone. C'est
pourtant le seul moyen de piloter Audirvāna. Le protocole de Remote (authentification, API HTTP
et canal d'événements WebSocket) n'est pas documenté, et le support n'a pas apporté de réponse.
L'utilisateur a donc dû l'étudier par **rétro-ingénierie** pour écrire son propre client. Avec ce
client, les déconnexions WebSocket et les 401 disparaissent. Le problème semble donc lié à la
façon dont l'application Android gère la session, et non au réseau ni au serveur.

**L'absence d'erreurs Remote pendant la session s'explique donc par le client utilisé.** Elle ne
dit rien de l'application Android, ni de l'hypothèse H4 du fil (une erreur Remote qui
déclencherait une réinitialisation de la session UPnP). Pour évaluer H4, il faut refaire le
test avec l'application Android officielle et vérifier si chaque `event websocket lost` ou
HTTP 401 est suivi d'un `Stop`, d'URI vides ou de `audioTest.pcm` dans le journal du renderer.

## 8. Annexes : observations sans lien avec Audirvāna

### 8.1 Message USB du noyau en fin de file

```
23:11:53.428 xhci_hcd 0000:01:00.0: ERROR Transfer event for disabled endpoint slot 2 ep 1
```

- Il apparaît environ 4 ms après chaque **fin naturelle** de file, quand le renderer ferme le
  DAC après l'avoir vidé (`snd_pcm_drain`), et avant le `Stop` d'Audirvāna.
- Il n'apparaît jamais lors d'un `Stop` en cours de piste (`snd_pcm_drop`).
- Il apparaît aussi avec gmrender-resurrect, Sutge-Render et MPD.

C'est une course bénigne dans le contrôleur USB de la Raspberry Pi à la fermeture du canal
audio, alors que tout l'audio a déjà été joué. C'est une **conséquence** de la fermeture, pas
la cause d'une coupure. Aucune action n'est prévue.

### 8.2 Le Topping E30 II Lite au réveil

Avec Audirvāna, le E30 II Lite ne semblait pas s'allumer depuis la veille au premier Play.
Les mesures du 20 et du 21 décembre montrent pourquoi. Ce comportement vient du firmware du DAC,
pas d'Audirvāna.

- Avec la mise en veille USB automatique (règle udev `power/control=auto`), le noyau suspend le
  DAC 2 s après sa fermeture, et le DAC passe en veille **60 s plus tard**.
- **Réveillé depuis la veille complète,** le DAC s'allume mais **se reconnecte à l'USB**. Il
  disparaît du bus 0,18 à 1,22 s après l'ouverture (quatre mesures) et revient environ 0,7 s
  plus tard. Le flux en cours échoue (`Input/output error`), Audirvāna envoie `Stop` et vide sa
  file, et il faut appuyer une seconde fois sur Play.
- **Réveillé dans la minute qui suit la suspension,** le DAC ne se reconnecte pas. Il accepte
  le flux sans erreur mais **reste muet** jusqu'à sa prochaine veille complète. Une
  reconnexion USB forcée le débloque.

Sutge Renderer gère maintenant les deux cas :
- si le DAC disparaît dans les 5 s qui suivent son ouverture, le renderer garde la piste,
  attend son retour (10 s au maximum) et reprend là où il en était ;
- si le DAC est suspendu depuis moins de 75 s au démarrage d'une piste, le renderer force la
  reconnexion avant d'envoyer l'audio.

Un seul Play suffit désormais : son à environ 2,2 s depuis la veille complète, et à environ
0,8 s dans la minute critique. Avec d'autres renderers, ou avec la sortie locale d'Audirvāna, le
premier Play reste perdu avec ce DAC.

## 9. Questions pour l'équipe Audirvāna

1. **SDM en DSD512 :** une stabilisation du modulateur est-elle prévue pour les passages proches
   du niveau maximal ? Par exemple une marge de niveau avant la conversion, un modulateur d'ordre
   plus faible en option, ou un redémarrage sans discontinuité audible.
   *Mise à jour : la marge avant conversion et les modulateurs d'ordre plus faible existent déjà
   comme réglages (« Safe volume reduction » et « DSD Sigma-Delta Modulator Filter Type ») ; un
   modulateur d'ordre 4 supprime l'avertissement sur ce morceau. La question d'un redémarrage
   sans discontinuité reste posée.*
2. **Fin de file :** pouvez-vous confirmer que `Stop` → `NextURI` vide → `CurrentURI` vide est
   envoyé uniquement après la fin de lecture signalée par le renderer ? Dans quelles conditions
   `audioTest.pcm` est-il ensuite assigné, et pourquoi pas systématiquement ?
3. **Sources Internet :** pourquoi un téléchargement interrompu n'est-il pas repris par une
   requête `Range` à partir du dernier octet reçu, plutôt que de terminer la piste en silence
   (`ended for good`) ? Est-il possible d'afficher au moins une erreur dans l'interface ?
4. **Remote :** les erreurs `event websocket lost` et HTTP 401 de l'application Android
   peuvent-elles déclencher une réinitialisation de la session UPnP d'une zone active ?
5. **Protocole Remote :** pouvez-vous corriger la gestion du canal WebSocket et de
   l'authentification dans l'application Android, et publier une documentation du protocole
   (authentification, API, événements) pour les clients tiers ? Il a fallu le reconstituer par
   rétro-ingénierie.

## 10. Données disponibles

Les rapports détaillés et les journaux bruts sont dans le dépôt public de Sutge Renderer,
[tinker-net/sutge-renderer](https://github.com/tinker-net/sutge-renderer), dossier
`docs/investigations/` :

- `2026-12-19-sdm-dsd512/` : rapport détaillé du test 1 (en espagnol) et journaux des renderers.
- `2026-12-21-modulador-dsd512/` : essais d'ordre du modulateur et de réduction de volume (en
  espagnol, avec un résumé en anglais), journal du renderer, avertissements SDM et extrait du
  debug info.
- `2026-12-20-repeticion-disco-completo/` : rapport détaillé du test 2 (en espagnol), journal du
  renderer pendant l'album, erreurs d'Audirvāna de la journée, journal USB du noyau et mesures
  du réveil du E30 II Lite.
- `2026-12-19-podcast-descarga-cortada/` : le podcast tronqué (`ended for good`), avec l'extrait du
  journal d'Audirvāna.

Le journal complet d'Audirvāna de la nuit du test 1 contient des liens avec jeton. Il faudra
en retirer ces jetons avant de le transmettre.
