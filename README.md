<p align="center">
  <img src="docs/images/readme-banner.jpg" width="100%" alt="BACKCORD: il client Discord senza limiti">
</p>

<p align="center">
  <a href="https://github.com/Spike848/BACKCORD/releases/latest"><img src="docs/images/download-button.png" width="440" alt="Scarica BACKCORD"></a>
</p>

<p align="center">
  <b>Un client Discord nativo, scritto in Rust, senza browser dentro.</b><br>
  Leggero, veloce, con voce, video, dirette e funzioni aggiuntive integrate.<br>
  <a href="https://discord.gg/backdoor666"><b>💬 Server Discord di BACKCORD</b></a>
</p>

---

## Download e installazione (Windows 10/11)

1. Vai su [**Releases**](https://github.com/Spike848/BACKCORD/releases/latest) e scarica
   `BACKCORD-windows-x64.zip`.
2. Estrai lo zip in una cartella a tua scelta.
3. Avvia `BACKCORD.exe`.

Il programma non è firmato digitalmente, quindi al primo avvio Windows
SmartScreen potrebbe mostrare "Windows ha protetto il PC": clicca
**Ulteriori informazioni → Esegui comunque**.

Al primo avvio accedi con il tuo account Discord. Impostazioni, temi e cache
vengono salvati in `%LOCALAPPDATA%\Spike848\BACKCORD\data`. Il token
dell'account resta nel Gestore credenziali di Windows e la cache su disco è
cifrata.


## Novità della 1.7.7

- **Overlay di gioco trasparente e sopra i giochi**: niente più rettangolo nero dietro i nomi; resta sopra i giochi in finestra senza bordi, non prende i clic e non finisce nelle catture. Con i giochi a schermo intero esclusivo non si può: Impostazioni → Overlay lo dice.
- **Avviso per un nuovo dispositivo audio**: quando colleghi cuffie o un microfono, BACKCORD chiede se passare l'audio lì (ingresso, uscita o entrambi), con "Non suggerire più".
- **Perché il microfono non si sente**: il test del microfono dice se è silenziato o a volume 0 in Windows (con il link alle impostazioni) o spento dal tasto della cuffia.
- **Preferiti**: tasto destro su un canale o un DM → "Aggiungi ai preferiti"; la stella in cima alla barra dei server li raccoglie, anche da server diversi, con le tue categorie. Si sincronizzano con Discord.
- **Canali con limite d'età**: prima di aprirli chiede conferma, come Discord (una volta per server).
- **Domande di benvenuto dei server complete**: ora si vedono e si compilano tutte, con quello che ogni risposta ti dà (canali e ruoli).
- **Eccezioni di AutoMod**: nelle regole scegli i ruoli e i canali a cui non si applicano.
- **Vista moderatore**: dal menu di un membro, una scheda con quando è entrato e come, ruoli, permessi da moderatore, messaggi recenti e azioni rapide (timeout, espelli, banna, soprannome).
- **Lista amici ordinabile e gruppi di amici**: per attività, alfabetica o per gioco, chi è nello stesso vocale insieme, sezioni che si chiudono, e gruppi di amici tuoi.
- **Disattiva tutti i suoni**: un interruttore in Notifiche (e nel menu dell'icona vicino all'orologio) che spegne tutti i suoni di BACKCORD.
- **App e bot del server**: in Impostazioni del server → Integrazioni ci sono le schede "Canali seguiti" (con "Smetti di seguire") e "Bot e app" (chi li ha aggiunti, permessi, "Rimuovi app").
- **Link d'invito personalizzato**: nei server di livello 3 si sceglie il proprio discord.gg/nome da Vantaggi dei Boost, con il numero di usi.
- **Tag del server**: chi gestisce il server sceglie nome (2-4 lettere), simbolo e colori del tag.
- **I tuoi Boost e i regali**: nuova sezione Fatturazione con i server che potenzi, sposta un Boost su un altro server, annulla o ripristina; l'inventario dei regali con "Genera link", copia e revoca, e il riscatto di un codice.
- **Qualità delle clip**: risoluzione, fotogrammi al secondo e qualità delle clip si scelgono in Impostazioni → Clip.
- **Togli un messaggio fissato dal pannello**: una X sul messaggio, con la conferma di Discord (Maiusc la salta).
- **Chiudi, blocca e riapri thread e post**: dal menu del thread, per i moderatori (chi l'ha aperto può chiuderlo), con gli avvisi sopra la barra di scrittura.
- **Ruoli dal profilo**: "+" per dare un ruolo e X per toglierlo, se hai il permesso.
- **Il vocale nel profilo**: il profilo dice in che vocale, chiamata o Stage è la persona, con Entra o Apri.
- **Copia i link del profilo**: link al profilo, all'avatar e al banner dal menu della persona.
- **Messaggi più completi**: le bozze restano anche dopo il riavvio; gli orari `<t:...>` mostrano la data completa e si aggiornano da soli; passando sull'ora di un messaggio vedi giorno e ora; icone di autore e piè di pagina negli embed; i comandi citati (/help) si cliccano.
- **Immagini e video**: più immagini si dispongono a mosaico come su Discord; il lettore video ha velocità e salti di 10 secondi, si mette in pausa quando riduci la finestra e spiega perché un video non parte.
- **Scrittura**: barra di avanzamento mentre i file salgono, "Cancellare il messaggio?" prima di un comando, spiegazione di cosa è disattivato nel canale, Inoltra che mostra in grigio dove non si può e trova anche amici senza DM, "Condividi con chi ti segue" nei canali annunci, e il dado con /roll-dice.
- **Attività**: la scheda dell'attività in chat, i volti di chi partecipa sotto il canale vocale, l'invito a un'attività e messaggi chiari quando non si può usare.
- **Stage**: avviso a @everyone all'avvio, Stage "In diretta" nella lista canali con Ascolta, ricerca nel pubblico e richieste in attesa, etichette su chi chiede di parlare, invito agli amici, distintivo da moderatore, benvenuto la prima volta e limite del video.
- **Eventi**: Aggiungi al calendario (Google, Yahoo, .ics), modifica o annulla una sola data di un evento ricorrente, invito agli amici, creazione in tre passi con anteprima e conferme come Discord.
- **Soundboard e vocale**: reazioni emoji in chiamata, "Entra senza suono d'ingresso", da dove viene un suono, suggeriti sincronizzati con gli altri dispositivi, carica e modifica suoni direttamente dalla chiamata.
- **Notifiche di Windows**: Rispondi e Rifiuta sulla chiamata, "Segna come letto", "Silenzia 1 ora", una sola notifica per chat che sparisce quando leggi, avviso di messaggio non inviato, "X ha iniziato a giocare a Y" (spento di base).
- **Finestra e account**: notifiche dentro l'app, Modalità Concentrazione, Modalità gioco, icona del tray per muto e cuffie mute, uscita dalla chiamata se resti solo, "Entra come" negli inviti con più account, avvio con --account.
- **App esterne**: "Apri nell'app" dal sito di Discord, app come Streamkit, Stream Deck e OBS (con la tua autorizzazione) e inviti dei giochi dal Rich Presence.
- **Inviti ai giochi**: gli inviti di un gioco in chat hanno il pulsante Entra, che ti porta nella partita se il gioco è aperto; nel profilo di un amico c'è "Chiedi di unirti" quando la sua partita lo permette.
- **"Apri nell'app" sempre disponibile**: i link dal sito di Discord arrivano a BACKCORD anche con la condivisione dell'attività spenta (si può disattivare in Avanzate).
- **Ospiti nei vocali**: chi è entrato con un invito da ospite ha "(Ospite)" accanto al nome e "Visitatore (non membro)" quando chiede di parlare in uno Stage.
- **Suoni più usati nel server**: nuova sezione nella soundboard della chiamata.
- **Sondaggi**: se non hai finito la verifica di un server, il sondaggio dice perché non puoi votare.
- **Negozio (Shop)**: nella lista dei DM, sotto Amici. Decorazioni dell'avatar, effetti del profilo, targhette e pacchetti con anteprima sul tuo profilo, prezzi in euro e in Orb, ricerca e filtri. Compri con un metodo di pagamento già salvato (con prezzo, tasse e totale mostrati prima, e un solo addebito per clic), con gli Orb o come regalo per un amico; la conferma della banca e l'aggiunta di carte si fanno nel browser. "Usa ora" per quello che hai già.
- **Video in chat nel lettore integrato**: ora partono anche i video dell'iPhone (HEVC), gli mp4/mov/webm/mkv senza tipo, i video senza anteprima, i messaggi che sono solo un link a un .mp4 e le gifv di Imgur. Tasti: spazio, frecce, M per il muto, F per lo schermo intero; se un video proprio non si può riprodurre, ci sono Scarica e Apri nel browser.
- **Negozio più fluido**: le immagini si caricano subito e restano anche cambiando filtro, senza sfarfallii; la pagina d'acquisto tiene tutti i testi dentro i bordi anche con la finestra stretta.
- **Clip, seconda parte**: la modalità Manuale oppure Auto & Manuale con le regole vere: 3 voci per 1,5 s, la traccia della tua voce se la attivi e gli screenshot con "Salva screenshot". L'editor delle clip permette di tagliare, ritagliare, aggiungere testo e immagini e scegliere le tracce audio.
- **Spotify "Ascolta insieme"**: dal profilo di un amico ascolti con lui (serve Premium) e parte dal punto in cui è lui; dal menu + c'è "Invita ad ascoltare".
- **Richiedi tutti i miei dati**: in Privacy scegli cosa includere e chiedi i tuoi dati a Discord; BACKCORD mostra l'attesa e il link per scaricarli entro 30 giorni.
- **Consensi sull'uso dei dati**: personalizzazione di Discord e miglioramento del servizio si danno e si tolgono dalle impostazioni.
- **Preferenze email**: nella pagina Notifiche scegli quali email ricevere da Discord.
- **Segnala messaggio, utente o profilo**: dal tasto destro, guidata dal menu di Discord passo dopo passo; alla fine "Grazie per la segnalazione" con Blocca, Ignora ed Elimina messaggio.
- **Accesso da un posto nuovo**: Discord chiede la verifica via email, incolli il link o il token nella schermata di accesso (SMS per chi ha il telefono).
- **Recupero dell'account dentro l'app**: password dimenticata e link di accesso una tantum, "annulla le modifiche all'account" dal link ricevuto, e per l'account sospeso la richiesta di riesame.
- **Studio emoji**: caricando un'emoji la ritagli, ingrandisci, ruoti e specchi; le GIF animate vengono ritagliate fotogramma per fotogramma.
- **Super reazioni**: con Nitro, una reazione speciale in un riquadro a parte con l'alone nel colore di Discord.
- **Messaggi ufficiali del server**: nelle impostazioni del server la pagina Messaggi ufficiali (con il colore) e lo stile dei messaggi ufficiali in chat.
- **Permessi dei comandi delle app**: per ogni comando di un'app scegli ruoli, utenti e canali che possono usarlo.
- **DM con una persona bloccata**: una barra "hai bloccato questa persona" sopra la scrittura.
- **Anteprima del canale vocale**: guardi chi c'è e cosa succede in un canale vocale senza entrare.
- **Suggerimenti sulla schermata di caricamento**: mentre BACKCORD si avvia compare un suggerimento utile.
- **Animazione delle super reazioni**: quando arriva una super reazione (o ci passi sopra) l'emoji esplode con scintille nei colori della reazione; segue l'impostazione delle animazioni e non rallenta la chat.
- **Password dimenticata con la verifica in due passaggi**: il reset ora chiede il codice dell'app di autenticazione, via SMS o di backup e poi ti fa entrare; i link di reset di Discord si aprono direttamente in BACKCORD.
- **Numero dei non letti sull'icona della barra delle applicazioni**: un pallino rosso con il numero di menzioni e DM, e il lampeggio della barra; tutti e due si spengono in Notifiche.
- **Comandi integrati di Discord**: /shrug, /me, /tableflip, /unflip, /spoiler, /nick e /tts nell'elenco dei comandi, sotto "Integrati".
- **Backup delle impostazioni**: in Avanzate esporti tutte le impostazioni in un file e le reimporti vedendo prima cosa cambia; dentro non finiscono mai login, password o token.
- **Ctrl+K più completo**: incolli un link a un messaggio o un invito e ti porta lì; a ricerca vuota mostra Bozze, Menzioni e Non letti.
- **Ricordamelo**: dal menu di un messaggio scegli tra 30 minuti, 1 ora, 4 ore, domani, lunedì o un'ora a piacere; i promemoria stanno nella Posta in arrivo con Posticipa e Fatto, arriva una notifica quando scadono e sono sincronizzati con Discord.
- **Messaggi di sistema che mancavano**: boost e livelli del server, chiamate perse con la durata, aggiunte, uscite e cambi del gruppo, avvisi di AutoMod, Stage, azioni di sicurezza, canali seguiti e altri, con le frasi di Discord.
- **Registro messaggi completo**: tiene i messaggi cancellati e modificati di tutti i canali anche dopo il riavvio (cifrati), salva su disco le immagini cancellate, ha una finestra per cercarli e sfogliarli, esclusioni per bot, utenti, canali e server, e avvisa dei ghost ping.
- **Traduci messaggi**: "Traduci" nel menu del messaggio con il servizio che scegli tu (LibreTranslate, DeepL o Google con la tua chiave); a scelta traduce anche quello che scrivi prima dell'invio. Finché non scegli un servizio non viene mandato niente a nessuno.
- **Pulsanti fiammeggianti**: i pulsanti della chiamata e del tuo account in basso a sinistra sono crepati e consumati e ardono di un fuoco in pixel art animato a 60 fotogrammi al secondo, più alto sotto il puntatore; microfono silenziato, cuffie disattivate e camera accesa restano riconoscibili dal colore. Si spengono in Temi → Bagliore e movimento e restano ferme con animazioni ridotte, Modalità gioco o finestra non in primo piano; con la finestra in primo piano ardono di continuo, e in chiamata accanto al pulsante della riduzione rumore brucia in loop Backy, la nostra mascotte, col suo ciclo d'animazione completo.
- **Icone e testi al neon**: in basso a sinistra la scritta "Vocale connessa" con la sua icona e tutte le icone del pannello, e nella vista della chiamata le icone della barra dei controlli e il pulsante rosso per riagganciare, i pulsanti in alto nella vista della chiamata, i pulsanti e gli indicatori di microfono e cuffie sui riquadri, e nella lista dei canali l'icona del canale vocale in cui sei e gli indicatori delle persone, hanno un bagliore neon morbido e fermo del loro stesso colore. Si regola in Temi → Bagliore e movimento, con l'intensità.
- **Neon degli avatar**: un bagliore neon morbido intorno agli avatar rotondi nei riquadri della chiamata, di un solo colore oppure con i colori dell'avatar stesso lungo il bordo (un avatar blu a sinistra e rosso a destra brilla blu a sinistra e rosso a destra), con la sua intensità separata; è spento di base e si accende in Temi → Bagliore e movimento. Sia il neon degli avatar sia quello di icone e testi possono avere un colore a scelta (colori pronti o codice esadecimale).

## Novità della 1.7.6

- **Volume nel player audio**: i file audio nei messaggi hanno il pulsante del volume come su Discord (clic per silenziare, passa sopra per il cursore); il volume resta anche dopo il riavvio.
- **Video di YouTube, TikTok e Instagram dentro BACKCORD**, come su Discord: premi play sull'anteprima e il video parte nel messaggio con il player del sito (controlli, volume, schermo intero), senza programmi esterni. Su Windows; si spegne in Funzioni aggiuntive → "Riproduci i video nei messaggi" e allora si aprono nel browser.
- **Luce neon sfumata**: il bagliore di chi parla nei riquadri della chiamata ora sfuma piano, senza tagli netti ai bordi o sui riquadri vicini.
- **Le dirette non si chiudono più quando Discord perde la connessione**: chi trasmette e chi guarda si ricollegano da soli in pochi secondi, come su Discord; l'errore lungo con il link di rustls non compare più.
- **Riquadri della chiamata disposti come su Discord Phoenix**: tutti uguali in una griglia che riempie lo spazio, dirette comprese, con avatar grandi al centro; "Guarda in diretta" apre la diretta in grande.
- **"Imposta uno stato del canale"** sotto il canale vocale in cui sei, se hai il permesso: clic per scriverlo (Invio salva, Esc annulla).
- **Luci di chi parla nei colori del profilo** (Temi → Bagliore e movimento, spento di base): il cerchio e il bordo verdi di chi parla, nella lista della vocale e nei riquadri della chiamata, e il tuo cerchio in basso a sinistra mentre parli, prendono la sfumatura o la tinta unita del profilo, con luce neon.
- **Auto-bump** in Funzioni aggiuntive (spento di base): manda /bump di DISBOARD da solo ogni 2 ore nel canale scelto con il suo ID. Attenzione: automatizzare comandi da un account utente va contro le regole di Discord e DISBOARD.

## Cosa fa

- Server, canali, messaggi diretti, thread, forum, sondaggi, reazioni, emoji e GIF,
  con la scheda degli inviti sotto i messaggi (Entra in un clic) e l'anteprima
  dei messaggi linkati
- Chiamate vocali e video, condivisione schermo e visione delle dirette altrui,
  con limitatore, compressore, passa-alto e gate sulle voci degli altri
- **Stage**: entri nel pubblico, alzi la mano per parlare, accetti o rifiuti
  l'invito; i moderatori avviano lo Stage con un argomento, lo modificano, lo
  terminano, invitano a parlare e spostano nel pubblico
- **Account e dispositivi** in Impostazioni: cambi nome utente, email e
  password, attivi o togli l'autenticazione a due fattori con un'app (codice
  QR), vedi i codici di backup, e disconnetti i dispositivi collegati uno per
  uno o tutti insieme
- Messaggi vocali: registri, riascolti e invii dalla chat
- Stati dei canali vocali, profili, ruoli, decorazioni e targhette
- **Esporta chat**: tasto destro su un canale, una DM o un gruppo → **Esporta chat…**,
  in testo (TXT), pagina web (HTML) o JSON; tutta la chat, gli ultimi N messaggi o da
  una data, con gli allegati come link o senza. Mostra quanti messaggi ha scaricato,
  si può fermare e salva il file in Download (o dove scegli)
- Temi **BACKDOOR** (predefinito, nero e rosso), **Discord Phoenix**, **Inferno Red**, **Cyberpunk Purple**, **Premium Gold** e **Frost Blue**, con editor per creare i tuoi temi

### Funzioni aggiuntive

Attivabili da **Impostazioni → Funzioni aggiuntive**, ognuna con il suo interruttore
e le opzioni avanzate dall'ingranaggio:

| Funzione | Cosa fa |
| --- | --- |
| Ruoli cliccabili | Clic su un ruolo nel profilo per vederne i dettagli |
| Visualizzatore permessi | Tasto destro su un membro → **Permessi**: i suoi permessi effettivi nel server o nel canale aperto (con le eccezioni del canale), ognuno con spunta verde o croce rossa e il ruolo o l'eccezione che lo concede o lo toglie; proprietario e Amministratore hanno tutto, il timeout lascia solo vedere e leggere. **I miei permessi** nel menu di un server, canale o categoria; **Permessi** nella scheda di un ruolo per ciò che dà il ruolo |
| No Push To Talk | Parla a rilevamento vocale anche dove il server impone il push-to-talk (spento di default) |
| Dividi messaggi lunghi | Un messaggio più lungo di quanto Discord consente (2.000 caratteri, 4.000 con Nitro) parte in più messaggi, divisi a fine riga e tra le parole, senza spezzare blocchi di codice, menzioni e link |
| Message Logger | Tiene i messaggi eliminati (in rosso) e la cronologia delle modifiche, volendo anche i propri; tasto destro → rimuovi dalla chat (spento di default) |
| Silent Typing | Nasconde "sta scrivendo…" |
| View Icons | Apre avatar, banner e icone in grande (fino a 1024 px, anche animati), con download |
| Stream Proof | Nasconde la finestra di BACKCORD dalle catture e dirette dello schermo |
| Emula piattaforme | Mostra accanto ai nomi da quali piattaforme le persone sono online (desktop, telefono, web, console, VR), nel colore del loro stato; sceglie la piattaforma su cui Discord ti vede, a tre livelli di emulazione |
| Anti-disconnessione | Rientra subito nel canale vocale da cui ti hanno disconnesso, se esiste ancora e puoi entrarci (spento di default) |
| Rientro in vocale | Se BACKCORD si riavvia, va in crash o viene chiuso mentre sei in un canale vocale di un server, ti ci rimette appena Discord è collegato; se esci tu dal canale, o ti disconnettono mentre sei collegato, se ne dimentica. Non vale per le chiamate nei messaggi diretti (acceso di default) |
| Segui | Tasto destro su una persona → Segui: entri nei canali vocali in cui va, nei server in comune, finché non lo togli |
| Anteprime dei link a messaggi | Sotto un messaggio con un link a un messaggio di Discord (anche DM, ptb e canary) mostra una scheda con autore, canale, testo e prima immagine; clic per andarci. Al massimo 2 per messaggio |
| Avviso amicizie | Ti avvisa (notifica e scheda **Avvisi amicizie** nella posta in arrivo) quando qualcuno ti invia una richiesta d'amicizia o accetta la tua, quando un amico ti rimuove o ti blocca, una richiesta di amicizia viene rifiutata o ritirata, vieni rimosso da un gruppo o cacciato/bannato da un server (o il server viene eliminato); all'avvio segnala anche cosa è cambiato mentre BACKCORD era chiuso. Non segnala ciò che fai tu. Ogni tipo di avviso si attiva a parte |
| Finto muto / finte cuffie mute | Dalla freccetta del microfono o delle cuffie: gli altri ti vedono mutato, ma parli e senti lo stesso |
| Nitro finto | Senza Nitro puoi scegliere nel selettore le emoji di tutti i server (anche animate) e gli sticker degli altri server: quelli che non potresti usare partono come link alla loro immagine, mascherati come `[nome](https://…)` o nudi, con dimensione delle emoji a scelta. I link di emoji ricevuti si vedono come emoji nel testo. Nessun trucco sulla qualità dello streaming (spento di default) |
| Attività personalizzata | Mostra sul profilo una Rich Presence creata da te: nome, tipo (gioca, in streaming, ascolta, guarda, in gara), due righe con link, tempi (da quando la imposti, ora del giorno o da un'ora a un'altra), immagini grande e piccola da un link (per esempio Imgur), due pulsanti cliccabili e gruppo, con l'anteprima della scheda come la vedono gli altri. Si vede con la condivisione dell'attività attiva (spento di default) |
| Stati automatici vocale | Quando lo stato del canale vocale in cui sei è vuoto o viene cambiato, rimette quello scelto, con emoji (anche animate) e testo formattato, se puoi impostarlo; al massimo 5 volte in un minuto. Ha uno stato senza emoji per i canali dove non puoi usare emoji esterne, la modalità apprendimento (imposti lo stato a mano e viene copiato) e i canali esclusi (spento di default) |
| Auto-smuta | Se un server ti silenzia o ti toglie l'audio in un canale vocale dove puoi silenziare e togliere l'audio ai membri, lo annulla subito; si ferma dopo 5 volte in un minuto (spento di default) |
| Anti-cambio nickname | Se qualcun altro ti cambia o toglie il nickname in un server dove puoi cambiarlo tu, lo rimette com'era; vale anche per un cambio fatto da un altro tuo dispositivo (spento di default) |
| Anti chiamata di gruppo | Le chiamate nei gruppi DM non squillano; quando ne parte una esci dalla chiamata e dal gruppo, senza il messaggio che sei uscito. Per chiamare tu un gruppo va spenta (spento di default) |
| Auto-eliminazione | Cancella i messaggi che invii dopo il tempo scelto dall'ingranaggio, da 30 secondi a 7 giorni (5 minuti di default); quelli scaduti a BACKCORD chiuso vanno alla riapertura (spento di default) |
| Badge spoofer | Mostra sul tuo profilo (scheda, profilo completo, scheda del tuo account) i badge che scegli come se li avessi: Staff, Partner, Alunni programmi moderatori, Eventi HypeSquad, casata HypeSquad (Bravery, Brilliance, Balance), Cacciatore di bug (normale e d'oro), Sviluppatore attivo, Sviluppatore di bot verificato della prima ora, Sostenitore della prima ora, Missione completata, Nitro con i livelli di anzianità (da Bronzo a Opale) e Booster del server (da 1 mese a 2 anni), nell'ordine di Discord e con le sue immagini ufficiali; volendo accanto ai tuoi badge reali. Solo estetico e locale: li vedi solo tu su questo PC, a Discord non viene inviato nulla (spento di default) |

## Avvertenze

BACKCORD **non è affiliato, approvato o supportato da Discord**. È un client
non ufficiale: i Termini di Servizio di Discord non consentono i client di
terze parti, quindi usarlo comporta il rischio di provvedimenti sull'account.
Lo usi a tuo rischio.

## Compilare dal sorgente

Serve Linux (o WSL su Windows) con [Nix](https://nixos.org/download/) e i flake attivi.

```sh
git clone https://github.com/Spike848/BACKCORD.git
cd BACKCORD

# Linux
nix develop path:./nix --command cargo build --release

# Windows (cross-compilazione da Linux/WSL)
nix develop path:./nix#windows --command bash -c '
  source scripts/release-env x86_64-pc-windows-msvc &&
  export BACKCORD_RELEASE=1 &&
  cargo build --locked --release --target x86_64-pc-windows-msvc \
    --no-default-features --features desktop,discord'
# → target/x86_64-pc-windows-msvc/release/BACKCORD.exe
```

Documentazione tecnica in [`docs/`](docs/). Per proporre modifiche leggi
[`CONTRIBUTING.md`](CONTRIBUTING.md) o passa sul
[server Discord di BACKCORD](https://discord.gg/backdoor666).
