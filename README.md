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


## Novità della 1.7.8

- **Meno chiusure improvvise su Windows**: BACKCORD ha più memoria per le schermate complesse (si chiudeva di colpo senza messaggi) e non si blocca più su immagini, sfondi, clip o dispositivi audio con dimensioni a zero.
- **Rapporto degli arresti anomali**: se BACKCORD si chiude da solo, alla riapertura lo dice e offre "Apri cartella" e "Copia rapporto" da mandare a chi lo sviluppa. Il rapporto resta sul tuo computer, non viene inviato a nessuno e non contiene token o password.

## Novità della 1.7.7

**Aspetto**
- **Pulsanti fiammeggianti** (spenti di base, si accendono in Temi → Bagliore e movimento): i pulsanti della chiamata e del tuo account in basso a sinistra diventano crepati e consumati e ardono di un fuoco in pixel art animato, più alto sotto il puntatore. Microfono silenziato, cuffie disattivate e camera accesa restano riconoscibili dal colore. Il fuoco si ferma con animazioni ridotte, in Modalità gioco o con la finestra in secondo piano.
- **Backy, la nostra mascotte**: con i pulsanti fiammeggianti accesi, in chiamata brucia in loop accanto al pulsante della riduzione rumore.
- **Icone e testi al neon** (spenti di base, Temi → Bagliore e movimento): un bagliore neon morbido e fermo intorno alla scritta "Vocale connessa", alle icone del pannello in basso a sinistra, ai pulsanti della chiamata e dei riquadri, agli indicatori di microfono e cuffie e all'icona del canale vocale in cui sei. Ogni elemento brilla del suo colore oppure di un colore a scelta, con la sua intensità.
- **Neon degli avatar** (spento di base, Temi → Bagliore e movimento): un bagliore intorno agli avatar nei riquadri della chiamata, di un solo colore a scelta oppure con i colori dell'avatar lungo il bordo, con la sua intensità.
- **Animazione delle super reazioni**: quando arriva una super reazione (o ci passi sopra) l'emoji esplode con scintille nei suoi colori.
- **Suggerimenti sulla schermata di caricamento** mentre BACKCORD si avvia.

**Chat e messaggi**
- **Ricordamelo**: dal menu di un messaggio scegli tra 30 minuti, 1 ora, 4 ore, domani, lunedì o un'ora a piacere. I promemoria stanno nella Posta in arrivo con Posticipa e Fatto, arriva una notifica quando scadono e sono sincronizzati con Discord.
- **Vai a una data**: dal menu del canale o dalla ricerca un calendario porta ai messaggi di quel giorno; scorrendo, in alto compare la data dei messaggi che stai guardando.
- **Traduci messaggi**: "Traduci" nel menu del messaggio con il servizio che scegli tu (LibreTranslate, DeepL o Google con la tua chiave); a scelta traduce anche quello che scrivi prima dell'invio. Finché non scegli un servizio non viene mandato niente a nessuno.
- **Registro messaggi completo**: tiene i messaggi cancellati e modificati di tutti i canali anche dopo il riavvio (cifrati), salva le immagini cancellate, ha una finestra per cercarli, esclusioni per bot, utenti, canali e server, e avvisa dei ghost ping.
- **Messaggi più completi**: le bozze restano dopo il riavvio; gli orari `<t:...>` mostrano la data completa e si aggiornano da soli; passando sull'ora vedi giorno e ora; icone di autore e piè di pagina negli embed; i comandi citati (/help) si cliccano.
- **Messaggi di sistema che mancavano**: boost e livelli del server, chiamate perse con la durata, cambi del gruppo, avvisi di AutoMod, Stage, azioni di sicurezza, canali seguiti e altri, con le frasi di Discord.
- **Immagini e video**: più immagini a mosaico come su Discord. Il lettore integrato apre anche i video dell'iPhone (HEVC), gli mp4/mov/webm/mkv, i link diretti a un .mp4 e le gifv di Imgur, con velocità, salti di 10 secondi e tasti (spazio, frecce, M, F); si mette in pausa quando riduci la finestra e, se un video non si può riprodurre, offre Scarica e Apri nel browser.
- **Scrittura**: barra di avanzamento mentre i file salgono, "Cancellare il messaggio?" prima di un comando, spiegazione di cosa è disattivato nel canale, Inoltra che trova anche amici senza DM, "Condividi con chi ti segue" nei canali annunci e il dado con /roll-dice.
- **Comandi integrati di Discord**: /shrug, /me, /tableflip, /unflip, /spoiler, /nick e /tts sotto "Integrati".
- **Super reazioni**: con Nitro, una reazione speciale con l'alone nel colore di Discord.
- **Togli un messaggio fissato dal pannello**: una X sul messaggio, con la conferma di Discord (Maiusc la salta).
- **Thread e post**: chiudi, blocca e riapri dal menu del thread, con gli avvisi sopra la barra di scrittura.
- **Sondaggi**: se non hai finito la verifica di un server, il sondaggio dice perché non puoi votare.
- **DM con una persona bloccata**: una barra "hai bloccato questa persona" sopra la scrittura.
- **Ctrl+K più completo**: incolli un link a un messaggio o un invito e ti porta lì; a ricerca vuota mostra Bozze, Menzioni e Non letti.

**Voce, video e chiamate**
- **Griglia della chiamata come su Discord**: dal tasto destro su un riquadro nascondi la tua camera, chi non ha il video o i nomi; prima di accendere la camera compare l'anteprima "Pronto per la videochiamata?".
- **Anteprima del canale vocale**: guardi chi c'è e cosa succede senza entrare.
- **Avviso per un nuovo dispositivo audio**: quando colleghi cuffie o un microfono BACKCORD chiede se passare l'audio lì, con "Non suggerire più".
- **Perché il microfono non si sente**: il test del microfono dice se è silenziato o a volume 0 in Windows o spento dal tasto della cuffia.
- **Overlay di gioco trasparente e sopra i giochi**: niente rettangolo nero dietro i nomi; resta sopra i giochi in finestra senza bordi, non prende i clic e non finisce nelle catture.
- **Soundboard**: reazioni emoji in chiamata, "Entra senza suono d'ingresso", da dove viene un suono, suoni più usati nel server, suggeriti sincronizzati, e carica o modifica i suoni dalla chiamata.
- **Clip**: risoluzione, fotogrammi e qualità in Impostazioni → Clip; modalità Manuale o Auto & Manuale, la traccia della tua voce, "Salva screenshot" e un editor per tagliare, ritagliare, aggiungere testo e immagini e scegliere le tracce audio.
- **Stage**: avviso a @everyone all'avvio, Stage "In diretta" nella lista canali con Ascolta, ricerca nel pubblico e richieste in attesa, invito agli amici, distintivo da moderatore e limite del video.
- **Ospiti nei vocali**: "(Ospite)" accanto al nome di chi è entrato con un invito da ospite.
- **Attività**: la scheda dell'attività in chat, i volti di chi partecipa sotto il canale vocale e l'invito a un'attività.
- **Spotify "Ascolta insieme"**: dal profilo di un amico ascolti con lui (serve Premium); dal menu + c'è "Invita ad ascoltare".

**Server e moderazione**
- **Notifiche dei server nuovi**: i server in cui entri prendono subito le impostazioni di notifica che hai scelto.
- **Preferiti**: tasto destro su un canale o un DM → "Aggiungi ai preferiti"; la stella in cima alla barra dei server li raccoglie con le tue categorie, sincronizzati con Discord.
- **Domande di benvenuto complete**, **canali con limite d'età** con la conferma come Discord, ed **eccezioni di AutoMod** per ruoli e canali.
- **Vista moderatore**: dal menu di un membro, quando è entrato e come, ruoli, permessi, messaggi recenti e azioni rapide.
- **Impostazioni del server**: "Canali seguiti" e "Bot e app" in Integrazioni, link d'invito personalizzato nei server di livello 3, tag del server, pagina Messaggi ufficiali e permessi dei comandi delle app per ruoli, utenti e canali.
- **Eventi**: Aggiungi al calendario (Google, Yahoo, .ics), modifica o annulla una sola data di un evento ricorrente, invito agli amici e creazione in tre passi come Discord.

**Profilo, amici e account**
- **Lista amici ordinabile e gruppi di amici**: per attività, alfabetica o per gioco, chi è nello stesso vocale insieme e sezioni che si chiudono.
- **Profilo**: ruoli da dare e togliere con "+" e X, il vocale in cui è la persona con Entra o Apri, e i link a profilo, avatar e banner da copiare.
- **Inviti ai giochi**: il pulsante Entra sugli inviti di un gioco in chat e "Chiedi di unirti" nel profilo di un amico.
- **Negozio (Shop)**: nella lista dei DM, sotto Amici. Decorazioni, effetti del profilo, targhette e pacchetti con anteprima sul tuo profilo, prezzi in euro e in Orb, ricerca e filtri. Compri con un metodo di pagamento già salvato (prezzo, tasse e totale mostrati prima), con gli Orb o come regalo; le immagini si caricano subito e la pagina d'acquisto tiene tutti i testi nei bordi.
- **I tuoi Boost e i regali**: in Fatturazione sposti, annulli o ripristini un Boost, gestisci l'inventario dei regali e riscatti un codice.
- **Accesso e recupero dell'account dentro l'app**: verifica via email da un posto nuovo, password dimenticata (anche con la verifica in due passaggi, con codice dell'app, SMS o di backup), link di accesso una tantum, "annulla le modifiche all'account" e richiesta di riesame per l'account sospeso.
- **Privacy**: richiedi tutti i tuoi dati a Discord, dai o togli i consensi sull'uso dei dati e scegli quali email ricevere.
- **Segnala messaggio, utente o profilo**: dal tasto destro, guidata come su Discord, con Blocca, Ignora ed Elimina messaggio alla fine.
- **Studio emoji**: caricando un'emoji la ritagli, ingrandisci, ruoti e specchi, anche le GIF animate.

**Notifiche e finestra**
- **Notifiche di Windows**: Rispondi e Rifiuta sulla chiamata, "Segna come letto", "Silenzia 1 ora", una sola notifica per chat che sparisce quando leggi, avviso di messaggio non inviato e "X ha iniziato a giocare a Y" (spento di base).
- **Numero dei non letti sull'icona della barra delle applicazioni** e lampeggio della barra, che si spengono in Notifiche.
- **Disattiva tutti i suoni**: un interruttore in Notifiche e nel menu dell'icona vicino all'orologio.
- **Finestra e account**: notifiche dentro l'app, Modalità Concentrazione, Modalità gioco, icona del tray per muto e cuffie mute, uscita dalla chiamata se resti solo, "Entra come" negli inviti con più account e avvio con --account.
- **App esterne**: "Apri nell'app" dal sito di Discord sempre disponibile, Streamkit, Stream Deck e OBS (con la tua autorizzazione) e inviti dei giochi dal Rich Presence.
- **Backup delle impostazioni**: in Avanzate esporti tutte le impostazioni in un file e le reimporti vedendo prima cosa cambia; dentro non finiscono mai login, password o token.

**Tolto**
- Le soundmoji: chi usa Discord normale non le vede e non le sente.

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
