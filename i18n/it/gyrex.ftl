# Gyrex, Italian (notes for translators are in the English file)

## Common

decimal-separator = ,
common-choose = Scegli…
common-cancel = Annulla
common-close = Chiudi
common-no = No
common-yes-stop = Sì, interrompi
common-time-left = mancano { $time }
common-view-drag-hint = trascina per girare, rotella per lo zoom
key-delete = Canc

## File menu

menu-file = File
menu-file-open-video = Apri video…
menu-file-open-folder = Apri cartella…
menu-file-import = Importa…
menu-file-settings = Impostazioni…
menu-file-quit = Esci

## View menu

menu-view = Vista
menu-view-stabilization = Stabilizzazione
menu-view-rolling-shutter = Correzione rolling shutter
menu-view-dynamic-seam = Cucitura dinamica
menu-view-show-seam = Mostra la giunzione
menu-view-format = Formato
menu-view-panel = Pannello impostazioni
menu-view-color = Regolazioni colore…
menu-view-camera-info = Informazioni sulla camera…
menu-view-planet = Pianetino
menu-view-tunnel = Tubo
menu-view-reset = Vista al centro

## Framing menu

menu-framing = Inquadratura
menu-framing-add = Aggiungi/aggiorna punto chiave
menu-framing-remove-here = Togli il punto chiave qui
menu-framing-previous = Punto precedente
menu-framing-next = Punto successivo
menu-framing-follow = Segui soggetto…
menu-framing-follow-end = Smetti di seguire
menu-framing-clear = Togli tutti i punti chiave…

## Export menu

menu-export = Esporta
menu-export-mark-in = Segna inizio del tratto
menu-export-mark-out = Segna fine del tratto
range-remove = Togli il tratto
range-remove-all = Togli tutti i tratti
menu-export-video = Esporta video…
menu-export-batch = Esporta tutti i video in 360…

## Help menu and About window

menu-help = Aiuto
menu-help-manual = Manuale (in inglese)
menu-help-report = Segnala un problema…
menu-help-about = Informazioni su Gyrex…

about-title = Informazioni su Gyrex
about-version = Versione { $version }
about-description = Lettore ed esportatore di video 360 per le camere Insta360.
about-site = Sito web
about-manual = Manuale (in inglese)
about-code = Codice sorgente
about-report = Segnala un problema
about-license = Licenza GPL-3.0-or-later
about-no-warranty = Software libero, senza alcuna garanzia.
about-independent = Progetto indipendente, non legato a Insta360.

## Main window

app-open-video-title = Apri video 360
app-video-filter = Video Insta360
app-open-folder-title = Cartella dei video
app-library-title = Video ({ $count })
app-exporting = Esportazione in corso: il lettore riprende alla fine
app-clear-keyframes-title = Togli tutti i punti chiave
app-clear-keyframes-question =
    { $count ->
        [one] Togliere il punto chiave di questo video?
       *[other] Togliere tutti i { $count } punti chiave di questo video?
    }
app-clear-keyframes-yes = Sì, toglili

## Start screen

welcome-intro =
    Trascina qui un video o una cartella, oppure sceglili dal disco.
    Vanno bene gli .insv originali delle camere Insta360 e gli .mp4.
welcome-open-file-shortcut = Ctrl+O
welcome-open-folder-shortcut = Ctrl+Maiusc+O
welcome-pick-video = Scegli un video dall'elenco a sinistra
welcome-no-video = Nessun video selezionato

## Player

player-back = Indietro di 5 secondi (freccia sinistra)
player-forward = Avanti di 5 secondi (freccia destra)
player-pause = Pausa (spazio)
player-play = Play (spazio)
player-preparing = Preparo il video…
player-range = tratto { $start } { $arrow } { $end }  ({ $length })
player-range-of = tratto { $number } di { $count }: { $start } { $arrow } { $end }  ({ $length })
player-ranges = { $count } tratti  ({ $length } in tutto)
player-range-hint = da esportare: I = inizio, O = fine. Fuori da un tratto ne segnano uno nuovo
player-range-remove-hint = togli il tratto
player-mute = Muto (M)
player-no-audio = senza audio
player-zoom-all = tutto il video
player-zoom-in = ingrandisci la timeline (Ctrl + rotella)
player-zoom-out = rimpicciolisci la timeline
player-view-closer = avvicina di 1° (Maiusc + rotella o cursore: zoom fine)
player-view-wider = allarga di 1° (Maiusc + rotella o cursore: zoom fine)
player-keyframes = punti chiave: { $count }
player-free-view = vista libera: F la salva come punto, Play torna ai punti
follow-choose-hint = Disegna un riquadro il più preciso possibile attorno al soggetto: trascina da un angolo all'altro
follow-choose-keys = Per girare la vista: trascina col tasto destro, o con Ctrl · rotella: zoom · Esc: annulla
follow-hint = Seguo il soggetto · T per smettere
follow-waiting = Attendere… cerco il soggetto
follow-remove = Togli il percorso seguito
follow-button = Segui soggetto
follow-button-cancel = Annulla
follow-button-hint = la vista segue da sola chi scegli (T)
keyframe-button = Aggiungi punto chiave
keyframe-button-hint = salva l'inquadratura che vedi nel punto della barra bianca (F); se lì c'è già un punto chiave, lo aggiorna
follow-colors = Percorso seguito: verde = sicuro, arancione = da controllare, rosso = forse perso
player-dropped = saltati { $count }
player-decoded-by-other = { $card } non decodifica bene questo video: lo fa { $other }.
player-decoded-by-cpu = { $card } non decodifica bene questo video: lo fa il processore, e può andare a scatti.
player-low-memory-other = { $card } ha poca memoria libera: questo video lo decodifica { $other }. Chiudi gli altri programmi che la usano.
player-low-memory-cpu = { $card } ha poca memoria libera: questo video lo decodifica il processore, e può andare a scatti. Chiudi gli altri programmi che la usano.
player-reduced = Immagine ridotta nel lettore, per farla scorrere senza scatti: l'esportazione resta a piena risoluzione.
player-reduced-try = Per vederla intera prova la scheda { $other } (File, Impostazioni).
player-notice-close = chiudi
player-panel-title = Impostazioni
player-panel-close = chiudi (si riapre dal menu Vista)
player-stabilize = Stabilizza (G)
player-no-gyro = niente giroscopio: stabilizzazione non disponibile
player-format = Formato
player-rolling-shutter-hint = toglie la deformazione delle vibrazioni: il sensore legge l'immagine riga per riga mentre la camera si muove
player-rolling-shutter-unavailable = serve la stabilizzazione attiva, e un video che dica quanto dura la lettura del sensore
player-dynamic-seam-hint = allinea le due lenti sulla giunzione fotogramma per fotogramma
player-seam-on = Cucitura dinamica ACCESA
player-seam-off = Cucitura dinamica SPENTA

## Aspect ratios and stabilization

aspect-free = Libero
aspect-portrait-menu = 9:16 (Reels, Storie)
aspect-feed-menu = 4:5 (feed Instagram)
aspect-landscape-hint = orizzontale: YouTube, TV, montaggio
aspect-portrait-hint = verticale: Reels, Storie, TikTok, Shorts
aspect-feed-hint = verticale: post nel feed di Instagram
aspect-square-hint = quadrato: post quadrati
stabilization-off = Spenta
stabilization-horizon = Orizzonte
stabilization-locked = Bloccata

## Timeline

timeline-curve-smooth = Morbido
timeline-curve-linear = Lineare
timeline-curve-ease-in = Ease in
timeline-curve-ease-out = Ease out
timeline-curve-quick = Rapido
timeline-curve-cut = Stacco netto
timeline-curve-continuous = Continuo
timeline-curve-back = Rimbalzo
timeline-curve-elastic = Elastico
timeline-curve-continuous-elastic = Continuo elastico
timeline-curve-smooth-hint = parte piano, accelera e rallenta prima di arrivare
timeline-curve-linear-hint = sempre alla stessa velocità, con partenza e arrivo netti
timeline-curve-ease-in-hint = parte piano e arriva veloce
timeline-curve-ease-out-hint = parte veloce e arriva piano
timeline-curve-quick-hint = come Morbido, ma più rapido al centro
timeline-curve-cut-hint = resta fermo, poi salta all'inquadratura successiva
timeline-curve-continuous-hint = passa per i punti chiave senza fermarsi
timeline-curve-back-hint = supera un po' il punto di arrivo, poi torna indietro
timeline-curve-elastic-hint = oscilla come una molla prima di fermarsi
timeline-curve-continuous-elastic-hint = come Continuo, ma può andare un po' oltre un punto chiave
timeline-keyframe-last = ultimo punto chiave: da qui la vista resta ferma
timeline-keyframe-stretch = { $from } { $arrow } { $to } · { $seconds } s
timeline-menu-at-time = a { $time }
timeline-mark-in-here = Segna inizio qui
timeline-mark-out-here = Segna fine qui
timeline-add-keyframe-here = Aggiungi punto chiave qui
timeline-follow-from-here = Segui soggetto da qui…
timeline-follow-end-here = Smetti di seguire qui
timeline-export-range = Esporta questo tratto…
timeline-overview-hint = parte visibile: clic o trascina per spostarla, doppio clic per tutto il video
timeline-keyframe-at = punto chiave a { $time }
timeline-keyframe-go = Vai al punto
timeline-keyframe-remove = Togli il punto
timeline-keyframe-curve = Curva verso il punto successivo
timeline-zoom-hint = Ctrl + rotella per ingrandire

## Copy and paste of the keyframes

keyframes-copy = Copia punto chiave
keyframes-copy-all = Copia tutti i punti chiave
keyframes-paste =
    { $count ->
        [0] Incolla punto chiave
        [one] Incolla il punto chiave
       *[other] Incolla i { $count } punti chiave
    }
keyframes-paste-here =
    { $count ->
        [0] Incolla punto chiave qui
        [one] Incolla il punto chiave qui
       *[other] Incolla i { $count } punti chiave da qui
    }
keyframes-copied =
    { $count ->
        [one] Punto chiave copiato
       *[other] { $count } punti chiave copiati
    }
keyframes-none-here = Per copiare un punto chiave fermati sul suo rombo.
keyframes-left-out =
    { $count ->
        [one] Un punto chiave non è stato incollato: andrebbe oltre la fine del video.
       *[other] { $count } punti chiave non sono stati incollati: andrebbero oltre la fine del video.
    }
app-paste-keyframes-title = Incolla punti chiave
app-paste-keyframes-question =
    { $count ->
        [one] Dove vuoi incollarli c'è già un punto chiave. Sostituirlo?
       *[other] Dove vuoi incollarli ci sono già { $count } punti chiave. Sostituirli?
    }
app-paste-keyframes-yes = Sì, sostituisci

## Ready-made camera moves

menu-framing-moves = Movimenti
move-seconds = { $seconds } s
move-spiral = Caduta a spirale
move-spiral-hint = dal pianetino alla strada, con un giro e mezzo
move-bounce = Caduta con rimbalzo
move-bounce-hint = dal pianetino alla strada: la supera di poco e torna indietro
move-from-tube = Dal tubo alla strada
move-from-tube-hint = dal cielo in mezzo allo schermo fino alla strada, con mezzo giro
move-take-off = Decollo girando
move-take-off-hint = dalla strada al pianetino, girando mentre sale
move-rolling-take-off = Decollo con avvitamento
move-rolling-take-off-hint = dalla strada al pianetino, con una capriola
move-planet-turn = Pianetino che gira
move-planet-turn-hint = un giro lento del pianetino
move-planet-to-tube = Dal pianetino al tubo
move-planet-to-tube-hint = il mondo si rovescia e il cielo finisce in mezzo
move-leap = Salto
move-leap-hint = sale al pianetino, fa un giro e torna sulla strada
move-full-turn = Giro completo
move-full-turn-hint = un giro intorno a te: a metà si alza e rallenta
move-roll = Capriola
move-roll-hint = la vista gira su se stessa
move-added = Movimento aggiunto: premi Play per vederlo. Trascina il suo ultimo rombo per farlo più lento o più veloce.
move-no-room = Il video finisce prima: per questo movimento servono almeno { $seconds } secondi.
move-remove = Togli il movimento
move-line-hint = movimento pronto: trascina l'ultimo rombo per farlo più lento o più veloce, tasto destro per toglierlo
app-move-title = Aggiungi movimento
app-move-question =
    { $count ->
        [one] Durante il movimento c'è già un punto chiave. Sostituirlo?
       *[other] Durante il movimento ci sono già { $count } punti chiave. Sostituirli?
    }

## Information on a video of the list

video-info = Informazioni sul video
video-info-recorded = Registrato il
video-info-duration = Durata
# After the duration, in brackets
video-info-frames = { $count } fotogrammi
# Size in pixels and frames per second
video-info-image = Immagine
video-info-encoding = Codifica
video-info-bits = { $bits } bit
video-info-audio = Audio
video-info-channels =
    { $count ->
        [one] { $count } canale
       *[other] { $count } canali
    }
# No audio, no small copy
video-info-none = no
video-info-size = Dimensione
video-info-two-files = { $size }, in due file
# The small copy that the camera records beside the video
video-info-small = File ridotto (LRV)
video-info-camera = Camera
video-info-stabilization = Stabilizzazione
video-info-gyroscope = dati del giroscopio presenti
video-info-no-gyroscope = nessun dato del giroscopio

## Camera

camera-credit-image = Immagine: { $credit }
camera-credit-photo = Foto: { $credit }
camera-lenses-factory = lenti di fabbrica
camera-lenses-default = lenti predefinite
camera-badge-hint = Informazioni sulla camera
camera-title = Informazioni sulla camera
camera-no-video = Nessun video aperto.
camera-unknown = non indicato
camera-model = Modello
camera-serial = Numero di serie
camera-lenses = Lenti
camera-lenses-from-file = calibrazione di fabbrica (dal file)
camera-lenses-measured = valori predefiniti (misurati su una ONE X2)
camera-no-calibration =
    Il file non contiene una calibrazione leggibile:
    la giunzione fra le lenti potrebbe essere meno precisa.

## Video list

library-date = { $day }/{ $month }/{ $year } { $time }
library-remove = Togli dall'elenco
library-remove-hint = togli dall'elenco il video selezionato (il file resta sul disco)
library-empty = svuota l'elenco
library-empty-note = I file restano sul disco.
library-empty-yes = Sì, svuota l'elenco
library-archive = Archivia
library-archive-hint = archivia il video selezionato (il file resta dov'è)
library-bring-back = Riporta nell'elenco
library-bring-back-hint = riporta nell'elenco il video selezionato
library-archived = Archiviati ({ $count })
library-missing = file non trovato
library-find = Trova il file…
library-find-title = Dov'è adesso { $name }?
library-drop = Rilascia per aggiungere
library-copies = { $count ->
    [one] Un video era già nell'elenco, da un'altra cartella: resta una riga sola.
   *[other] { $count } video erano già nell'elenco, da un'altra cartella: resta una riga sola per ciascuno.
}
library-nothing = Apri un video o una cartella dal menu File, oppure trascinali qui.
sort-hint = ordina l'elenco
sort-name = Nome
sort-date = Data di ripresa
sort-duration = Durata
sort-size = Dimensione
sort-ascending = Crescente
sort-descending = Decrescente
sort-hand = A mano
sort-hand-note = Trascina le righe nell'elenco.

## Export window

export-title = Esporta
export-button = Esporta
export-video = Video:
export-what = Da esportare:
export-what-ranges = Tratti
export-what-ranges-disabled = nessun tratto segnato: usa I e O, o il tasto destro sulla timeline
export-ranges-all = Tutti
export-ranges-none = Nessuno
export-ranges-chosen =
    { $chosen ->
        [one] { $chosen } tratto su { $count }  ({ $length } in tutto)
       *[other] { $chosen } tratti su { $count }  ({ $length } in tutto)
    }
export-what-all = Video intero
export-span = { $start } { $arrow } { $end }  (durata { $length })
export-join = Unisci in un file solo
export-join-hint = i tratti uno dopo l'altro, in ordine di tempo; altrimenti un file per ognuno
export-speeds = Applica i cambi di velocità
export-speeds-hint = come nel lettore: dove il video va più veloce o più lento l'audio è muto. Altrimenti si esporta tutto alla velocità della ripresa
export-speeds-length = { $recorded } diventano { $shown }
export-format = Formato:
export-format-flat = Piatto
export-note-spherical = Video 360 navigabile: si guarda girando la vista su YouTube, con un visore o in VLC (metadati sferici inclusi). Contiene tutto quello che c'è intorno; non è adatto al montaggio.
export-note-keyframes = Video normale con l'inquadratura che SI MUOVE seguendo i punti chiave della timeline, con le loro curve. Le forme verticali o quadrate mostrano un po' meno ai lati rispetto al 16:9, e di più sopra e sotto.
export-note-fixed = Video normale con un'inquadratura FISSA per tutto il tratto, quella scelta qui sotto. Per un'inquadratura che si muove metti i punti chiave nel lettore (F): se ci sono, vengono seguiti.
export-shape = Forma:
export-shape-cropped = un po' meno ai lati rispetto al 16:9, e di più sopra e sotto
export-resolution = Risoluzione:
# Seguito dalla grandezza: Originale (5760×2880)
export-original = Originale
export-center = Si apre verso:
export-center-hint = da che parte guarda il video quando si apre: 0° = davanti
export-center-take-hint = si apre dalla parte in cui guarda adesso il lettore
export-center-drag = oppure trascina l'anteprima a destra o a sinistra
export-framing = Inquadratura:
export-framing-follows =
    { $count ->
        [one] segue { $count } punto chiave
       *[other] segue { $count } punti chiave
    }
export-framing-follows-hint = per un'inquadratura fissa togli i punti chiave nel lettore
export-framing-take = Prendi dal lettore
export-framing-take-hint = copia l'inquadratura che si vede adesso nel lettore
export-framing-take-same = uguale a quella del lettore
export-codec-h264-hint = si apre ovunque (telefoni, TV, YouTube)
export-codec-h265-hint = file circa la metà, meno compatibile
export-codec-only-h265 = oltre i 4096 pixel di larghezza la scheda video può fare solo H.265
export-quality = Qualità:
export-quality-high = Alta
export-quality-high-hint = più dettaglio, file più grande
export-quality-medium = Media
export-quality-medium-hint = file più piccolo
export-speed = Velocità:
export-speed-cpu = Lenta, file più compatti
export-speed-cpu-hint = x264/x265 sul processore: la compressione migliore
export-speed-gpu = Veloce, sulla scheda video
export-speed-gpu-hint = più veloce (fino a circa il doppio), file un po' più grandi a parità di qualità
export-speed-gpu-unavailable = codifica sulla scheda video non disponibile su questo computer
export-stabilization = Stabilizzazione:
export-stabilization-unavailable = questo video non ha i dati del giroscopio
export-seam = Giunzione:
export-rolling-shutter = Correzione rolling shutter
export-dynamic-seam = Cucitura dinamica
export-file = File:
export-folder = Cartella:
export-save-title = Salva il video esportato
export-folder-title = Cartella per i video esportati
export-mp4-filter = Video MP4
export-file-exists = il file esiste già: verrà sovrascritto
export-files-exist =
    { $count ->
        [one] { $count } file esiste già: verrà sovrascritto
       *[other] { $count } file esistono già: verranno sovrascritti
    }
export-in-progress = esportazione in corso
export-choose-range = scegli almeno un tratto
export-starting = Preparazione…
export-finishing = Chiusura del file…
export-frame = Fotogramma { $done } di { $total }
export-range-of = Tratto { $number } di { $count }
export-slower-memory = Potrebbe richiedere più tempo: la scheda video non tiene i fotogrammi.
export-slower-other = Potrebbe richiedere più tempo. La scheda video non riesce a decodificare: decodifica { $other }.
export-slower-cpu = Potrebbe richiedere molto più tempo. La scheda video non riesce a decodificare: decodifica il processore.
export-stop-question = Interrompere l'esportazione?
export-overwrite-question =
    { $count ->
        [one] Il file esiste già: sovrascriverlo?
       *[other] { $count } file esistono già: sovrascriverli?
    }
export-overwrite = Sì, sovrascrivi
export-done = Esportato: { $name } · { $size } · in { $time }
export-done-files = Esportati: { $count } file · { $size } · in { $time }
export-open = Apri nel lettore di sistema
export-open-folder = Apri la cartella
export-cancelled = Esportazione annullata
export-failed = Esportazione interrotta: { $error }
export-finished-before =
    { $done ->
        [one] { $done } file su { $count } è pronto
       *[other] { $done } file su { $count } sono pronti
    }
export-preview = Anteprima
export-preview-exported-to = esportato fino a { $time }
export-preview-no-video = nessun video
export-preview-keyframes-hint = inquadratura dai punti chiave
export-preview-follows = l'inquadratura segue i punti chiave
export-preview-spherical = nel riquadro, quello che si vede all'apertura
export-preview-frame = mostra il fotogramma del lettore

## Export of all the videos

# Title of the window
batch-title = Esporta tutti i video in 360
batch-note = Esporta per intero i video spuntati qui sotto, uno dopo l'altro, come video 360 stabilizzati. I tratti, i punti chiave e i cambi di velocità non contano; le regolazioni colore di ogni video sì.
# Choice of the folder: each file in the folder of its video
batch-beside = Accanto a ogni video
batch-original = Originale (quella di ogni video)
batch-original-hint = la stessa grandezza di ogni video: 5760×2880 da un 5.7K, 7680×3840 da un 8K
batch-smaller-hint = o la grandezza del video, se è più piccola
batch-light = Anche una copia leggera (1920×960)
batch-light-hint = un file piccolo accanto all'altro, NOME_360_light.mp4, per riguardare i video e scegliere le riprese: H.264, qualità media. Si fanno tutti e due in una volta sola.
batch-wide-h265 = Oltre i 4096 pixel di larghezza la scheda video ha bisogno di H.265: per quei video si usa quello.
batch-redo = Esporta di nuovo i video già fatti
batch-redo-hint = altrimenti un video si salta se il suo file c'è già, fatto da Gyrex con la stessa stabilizzazione, lungo come il video e non più piccolo. I file non fatti da Gyrex non si sostituiscono mai.
# How many of the $count videos are ticked; the length is the sum
batch-videos = { $chosen } di { $count } video · { $time }
batch-videos-hint = i video della camera nell'elenco, senza quelli archiviati
batch-choose = scegli almeno un video
batch-empty = Nell'elenco non ci sono video della camera
batch-ready = { $ready } di { $count } pronti
batch-failed =
    { $count ->
        [one] { $count } non esportato
       *[other] { $count } non esportati
    }
batch-already-there = già fatto
batch-not-stabilized = senza dati del giroscopio: non stabilizzato
batch-not-ours = c'è già un file con questo nome, non fatto da Gyrex
batch-disk-away = Il disco non risponde: aspetto che torni.
batch-time-left = mancano { $time } in tutto

## Import window

import-title = Importa
import-button = Importa
import-same-folder = origine e destinazione sono la stessa cartella
import-no-space = spazio insufficiente nella destinazione: servono { $needed }, liberi { $free }
import-preview-unavailable =
    anteprima non disponibile:
    { $error }
import-preview-placeholder =
    Clicca una miniatura
    per l'anteprima
import-preview-close = chiudi l'anteprima
import-source = Origine
import-source-title = Cartella della camera o della microSD
import-source-none = Nessuna camera o microSD trovata: collegala o scegli la cartella.
import-source-card = { $volume } (camera/microSD) — { $path }
import-destination = Destinazione
import-destination-change = Cambia…
import-destination-title = Cartella dove copiare i video importati
import-destination-none = non ancora scelta
import-no-videos = nessun video .insv in questa cartella
import-select = Seleziona:
import-select-all = Tutti
import-select-new = Nuovi
import-select-new-hint = quelli non ancora nella destinazione
import-select-none = Nessuno
import-count = { $total } video
import-count-imported =
    { $imported ->
        [one] { $total } video · { $imported } già importato
       *[other] { $total } video · { $imported } già importati
    }
import-note-imported = già importato
import-note-previewing = in anteprima
import-check-hint = da importare
import-row-hint = anteprima
import-copying = Copia { $index } di { $total } · { $name }
import-verifying = Controllo { $index } di { $total } · { $name }
import-stop-question = Interrompere la copia?
import-selected =
    { $count ->
        [one] { $count } selezionato · { $size }
       *[other] { $count } selezionati · { $size }
    }
import-small = Includi anche i file ridotti (LRV)
import-small-hint = Copie a bassa risoluzione create dalla camera: rendono più veloci timeline e anteprime. Occupano spazio in più: circa il 40% con la ONE X2, il 5% con X3 e X4.
import-verify = Controlla i file copiati
import-verify-hint = Rilegge ogni file dalla camera e lo confronta con la copia: scopre e corregge gli errori di trasferimento. L'importazione dura circa il doppio.
import-disabled-destination = scegli prima la cartella di destinazione
import-disabled-selection = nessun video selezionato
import-done =
    { $copied ->
        [one] Importato { $copied } video · { $size } · in { $time }
       *[other] Importati { $copied } video · { $size } · in { $time }
    }
import-done-skipped =
    { $skipped ->
        [one] ({ $skipped } già presente, saltato)
       *[other] ({ $skipped } già presenti, saltati)
    }
import-done-repaired =
    { $files ->
        [one] { $files } file corretto durante il controllo
       *[other] { $files } file corretti durante il controllo
    }
import-cancelled =
    { $copied ->
        [one] Copia annullata: { $copied } video copiato
       *[other] Copia annullata: { $copied } video copiati
    }
import-failed = Copia interrotta: { $error }
import-show-folder = Mostra nell'elenco

## Settings window

settings-title = Impostazioni
language-name = Italiano
settings-theme = Tema
theme-classic = Classico
theme-midnight = Notte
theme-graphite = Grafite
theme-slate = Ardesia
theme-amber = Ambra
theme-black = Nero
theme-dusk = Tramonto
theme-light = Chiaro
settings-language = Lingua
settings-language-system = Come il sistema
settings-card = Scheda video
settings-card-auto = Automatica
settings-card-hint = decodifica e disegna i video
settings-card-own = { $name } · liberi { $free } di { $total } GB
settings-card-shared = { $name } · RAM del PC, liberi { $free } di { $total } GB
settings-card-in-use = in uso adesso: { $name }
settings-card-restart = La nuova scheda si usa dal prossimo avvio
settings-startup = All'avvio
settings-reopen-last = Ritrova l'elenco e l'ultimo video
settings-reopen-last-hint = il video si riapre dall'inizio, fermo
settings-remember-view = Ricorda le preferenze di visione
settings-remember-view-hint =
    stabilizzazione, cucitura dinamica, volume e muto, pannello impostazioni:
    se tolta, all'avvio si riparte dai valori predefiniti
settings-import = Importazione
settings-destination = Cartella di destinazione:
settings-reset-question = Ripristinare i valori predefiniti?
settings-reset-yes = Sì, ripristina
settings-reset = Ripristina predefiniti
settings-reset-hint =
    preferenze di visione e opzioni all'avvio;
    la cartella di destinazione resta
settings-file = file: { $path }
settings-file-hint = le impostazioni si salvano da sole

## Errors: files and video

error-open-file = impossibile aprire il file: { $error }
error-read = errore di lettura: { $error }
error-write = errore di scrittura: { $error }
error-create-path = impossibile creare { $path }: { $error }
error-write-path = impossibile scrivere { $path }: { $error }
error-read-folder = impossibile leggere la cartella { $path }: { $error }
error-no-videos-to-add = nessun video da aggiungere: di una cartella si prendono solo i file .insv
error-small-copy-alone = { $name } è la copia ridotta che la camera registra accanto a ogni video: serve l'originale (VID_…), che in questa cartella non c'è
error-file-not-found = file non trovato: { $path }
error-durations-thread = impossibile avviare il thread delle durate: { $error }
error-no-video-stream = nessun flusso video nel file
error-codec-parameters = parametri del codec non validi: { $error }
error-video-decoder = decoder video non disponibile: { $error }
error-video-seek = impossibile spostarsi nel video: { $error }
error-decode = errore di decodifica: { $error }
error-image-sizes = le due immagini hanno dimensioni incompatibili
error-decode-thread = impossibile avviare il thread di decodifica: { $error }
error-frame-not-found = fotogramma non trovato
error-no-frame-decoded = nessun fotogramma decodificato
error-playback-interrupted = la lettura del video si è interrotta: premi Play per riprovare da qui
error-color-unavailable = conversione colore non disponibile: { $error }
error-color = errore di conversione colore: { $error }
error-hw-download = copia dalla scheda video non riuscita: { $error }
error-seam-thread = impossibile avviare il thread della giunzione: { $error }

## Errors: audio

error-audio-open = audio: impossibile aprire il file: { $error }
error-audio-decoder = audio: decoder non disponibile: { $error }
error-audio-seek = audio: impossibile spostarsi: { $error }
error-audio-no-device = audio: nessun dispositivo di uscita
error-audio-config = audio: configurazione non disponibile: { $error }
error-audio-output-open = audio: impossibile aprire l'uscita: { $error }
error-audio-output-start = audio: impossibile avviare l'uscita: { $error }
error-audio-thread = audio: impossibile avviare il thread: { $error }
error-audio-interrupted = la lettura dell'audio si è interrotta: spostati in un altro punto per riprovare

## Errors: camera data and measurements

error-trailer-invalid = trailer non valido (dimensione { $size })
error-trailer-record = record { $id } troppo lungo ({ $bytes } byte)

## Errors: import

error-copy-thread = impossibile avviare il thread della copia: { $error }
error-free-space = spazio libero di { $path } non leggibile: { $error }
error-file-name = nome del file non valido
error-cannot-read = impossibile leggere: { $error }
error-disk-sync = errore di scrittura su disco: { $error }
error-copy-incomplete = copia incompleta ({ $written } byte invece di { $size })
error-copy-differs = la copia è diversa dall'originale e le riletture non coincidono: prova un altro cavo o un lettore di schede
error-rename = impossibile rinominare { $path }: { $error }

## Errors: export

error-export-thread = impossibile avviare il thread dell'esportazione: { $error }
error-save-path = impossibile salvare { $path }: { $error }
error-gpu-encoding-unavailable = codifica sulla scheda video non disponibile
error-gpu-memory = memoria insufficiente per la scheda video
error-gpu = scheda video: { $error }
error-gpu-drawing-stuck = la scheda video non risponde più, quindi l'esportazione si è fermata. Chiudi e riapri Gyrex, poi riprova; se succede ancora, riavvia il computer
error-gpu-read = lettura dalla GPU: { $error }
error-export-audio-read = lettura dell'audio: { $error }
error-export-audio-write = scrittura dell'audio: { $error }
error-export-audio-encode = codifica dell'audio: { $error }
error-export-audio-seek = impossibile spostarsi nell'audio: { $error }
error-export-encoder-missing = codificatore { $name } non disponibile
error-export-encoder = codificatore: { $error }
error-export-encoder-open = impossibile aprire il codificatore: { $error }
error-export-video-stream-create = impossibile creare il flusso video: { $error }
error-export-audio-stream-missing = flusso audio non trovato
error-export-audio-stream-create = impossibile creare il flusso audio: { $error }
error-export-header = impossibile scrivere l'intestazione: { $error }
error-export-video-stream-missing = flusso video non trovato
error-export-encode = codifica: { $error }
error-export-read = impossibile leggere il video a { $time }: il file potrebbe essere rovinato
error-export-gpu-encode = la scheda video non è riuscita a codificare il video ({ $error }). Riprova; se succede ancora, scegli la velocità «Lenta», che usa il processore
error-export-gpu-size = la scheda video non riesce a codificare un video di { $width }×{ $height } ({ $error }). Scegli la risoluzione 4K, o la velocità «Lenta», che usa il processore
error-export-gpu-stuck = la scheda video non risponde più, quindi l'esportazione si è fermata. Scegli la velocità «Lenta», che usa il processore, oppure riavvia Gyrex e riprova
error-export-gpu-memory = la memoria della scheda video non basta per esportare questo video. Chiudi gli altri programmi che la usano; se non basta, il video è troppo pesante per questo computer: serve un computer più potente, oppure riprese a risoluzione più bassa
error-export-no-frames = nessun fotogramma da esportare in questo tratto
error-export-close = impossibile chiudere il file: { $error }
error-export-video-write = scrittura del video: { $error }
error-360-metadata = metadati 360: { $error }
error-mp4-structure = struttura MP4 non valida
error-mp4-no-moov = box moov non trovato
error-mp4-box-too-large = box troppo grande
error-mp4-no-video-track = traccia video non trovata
error-mp4-empty = file vuoto
error-mp4-moov-not-last = il box moov non è in fondo al file

color-title = Regolazioni colore
color-saturation = Saturazione
color-contrast = Contrasto
color-shadows = Ombre
color-compare = Originale
color-compare-hint = tieni premuto per vedere i colori del file
color-reset = Azzera
color-note = Vale per questo video, anche in esportazione.

## Speed changes

speed-lane-hint = cambi di velocità: Maiusc+I = inizio, Maiusc+O = fine, oppure tasto destro
speed-hint = { $speed } da { $start } a { $end }: { $recorded } s diventano { $shown } s
speed-menu = velocità da { $start } a { $end }
speed-start = Inizio cambio di velocità
speed-end = Fine cambio di velocità
speed-start-here = Inizio cambio di velocità qui
speed-end-here = Fine cambio di velocità qui
speed-gradual = Passaggi graduali
speed-gradual-hint = la velocità cambia poco a poco, in mezzo secondo all'inizio e mezzo alla fine
speed-remove = Togli il cambio di velocità
speed-remove-all = Togli tutti i cambi di velocità
speed-few-frames = il video è a { $fps }: rallentato così andrebbe a scatti
speed-unknown-frames = il file non dice quanti fotogrammi al secondo ha
