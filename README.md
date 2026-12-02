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


## Novità della 1.7.5

**Voce e video**
- **Più scorciatoie globali**, come su Discord:
  - accendi e spegni la videocamera;
  - avvia o ferma la condivisione schermo;
  - esci dal canale vocale;
  - apri la soundboard, anche "tenendo premuto";
  - apri e chiudi la chat del canale vocale;
  - push to talk e attivazione vocale con priorità, che abbassa gli altri mentre parli.
- **Interruttore per ogni scorciatoia**: puoi disattivarla senza cancellarla.
- **Vai alla chiamata in corso** con Ctrl+Maiusc+Alt+V.
- **Riquadri della chiamata come su Discord Phoenix**: chi non ha la cam ha lo sfondo del colore del suo avatar (tinta unita: il colore personalizzato del profilo, altrimenti il colore principale dell'avatar; chi ha i colori del tema Nitro ha la sua sfumatura, scurita come su Discord). I profili di chi è in chiamata si scaricano da soli, uno alla volta, con la forma scelta nel tema. Il nome sta in una piccola etichetta scura con il suo stile, le icone di muto, cuffie, telefono o console, e accanto il gioco a cui sta giocando; al passaggio compare il pulsante "…".
- **Angoli della finestra arrotondati su Windows**: il cursore "Arrotondamento angoli della finestra" ora funziona davvero, con il raggio scelto (squadrati a finestra massimizzata).
- **Muto come su Discord Phoenix**: l'icona è grigia se la persona si è mutata o ha tolto l'audio da sola, rossa solo se lo ha fatto il server, con i tooltip "Silenziato dal server" e "Audio disattivato dal server".
- **Audio di BACKCORD nella diretta**: quando condividi lo schermo con l'audio, i video e i messaggi vocali che riproduci in BACKCORD si sentono nella diretta, mentre le voci della chiamata restano fuori.
- **Finestra separata**: una diretta o la videocamera di qualcuno si apre in una finestra a parte, che può restare **sopra le altre app**.
- **Cam e dirette stabili** quando qualcuno entra o esce dal vocale: niente più lampeggi, zoom scambiati o cam che si spengono.
- **Modalità avanzata** in Voce e video, spenta di base; senza di essa il test del microfono sta sotto i volumi.
- I canali vocali creati o eliminati compaiono subito, con chi c'è dentro.
- **Schermo intero della chiamata** con i controlli di Discord che appaiono quando muovi il mouse.
- **Stream Proof** nella barra del titolo.

**Chat**
- **Messaggi salvati** (segnalibri) nell'inbox, sincronizzati con Discord.
- **Schede dei canali**: tieni aperti più canali e DM.
  - Apri in nuova scheda, anche con il clic centrale.
  - Fissa e chiudi le schede.
  - Riapri quelle chiuse di recente.
  - Ctrl+T, Ctrl+W, Ctrl+Tab.
- **Zoom nel visualizzatore di immagini**: tasti + / - / 0, rotellina e trascinamento.
- **Modifica allegato** prima dell'invio: rinomina il file e aggiungi il testo alternativo. Le immagini ricevute con una descrizione mostrano **ALT**.
- **Contatore dei caratteri** vicino al limite, e "Carica come file" (message.txt) per i testi lunghi.
- **Ctrl+B / Ctrl+I / Ctrl+U** per grassetto, corsivo e sottolineato. **Incolla come testo semplice** con Ctrl+Maiusc+V.
- Suggerimento dei **timestamp** quando scrivi `<t:`.
- Le faccine come :) diventano emoji, seguendo l'impostazione di Discord.
- **Slowmode visibile** nel compositore, con il conto alla rovescia.
- **Comandi slash usati spesso** in cima.
- **Pulsanti dei bot come su Discord**: mostrano la loro emoji (anche personalizzata) invece di ":nome:", vanno a capo su più righe invece di essere tagliati, e le immagini PNG trasparenti restano trasparenti anche in piccolo.
- **Lo zoom non sfarfalla più**: con Ctrl +/- e Ctrl+rotellina immagini e GIF restano visibili a ogni passo, e anche il visualizzatore di immagini non lampeggia tornando alla dimensione normale.
- **Bio selezionabili e copiabili**: nella scheda profilo, nel profilo completo e nel pannello dei DM, col mouse, Ctrl+C o tasto destro → Copia, Copia testo, Copia link.
- **Emoji scritte come :nome: negli embed dei bot** (es. :slight_frown:) ora appaiono come emoji, anche nel titolo, nell'autore e nel piè di pagina.
- **Codice colorato** per linguaggio e pulsante **Copia** nei blocchi di codice.
- **Anteprima dei file di testo e di codice** allegati.
- **Moderatori**: rimuovi tutte le reazioni, o quelle di una sola emoji.
- **Togli gli embed** da un messaggio.
- Selettore del **tono della pelle** delle emoji.
- **Nascondi reazioni**.
- **Visualizzazione compatta**.
- **Spoiler**: mostrali al clic, nei server che moderi o sempre.
- **"Fidati dei link di questo dominio"** nell'avviso dei link.
- Conferma prima di **"Segna tutto come letto"**.
- **Notifiche delle reazioni** ai tuoi messaggi: Tutte, Solo DM o Mai.

**Server e canali**
- **Impostazioni dei canali vocali**: limite utenti, bitrate, regione e qualità video.
- Avvisi di Discord quando provi a riordinare un canale fissato, o canali con "Mostra tutti i canali" spento.
- **Comprimi tutte le categorie** e **Chiudi tutte le cartelle**.
- **Visualizza il server come ruolo**.
- **Canali annunci**:
  - Pubblica e Segui;
  - attiva o disattiva il canale annunci.
- **Membri**:
  - filtri per ruolo, data d'ingresso ed età dell'account;
  - selezione multipla con ban, kick, timeout e ruoli in blocco;
  - "Seleziona da lista";
  - motivi di ban predefiniti.
- **Pulizia dei membri inattivi**, **inviti temporanei**, **eventi ricorrenti**.
- **Webhook**: crea, rinomina, sposta, copia l'URL ed elimina.
- **Suoni della soundboard del server**: carica, modifica ed elimina.
- **Avvisi di attività sospetta** (raid) e il loro canale.
- **Candidature per entrare**: approva o rifiuta.
- Durata di archiviazione predefinita dei thread.

**App e utente**
- **Privacy e sicurezza**:
  - DM dai membri dei server, anche per singolo server;
  - chi può mandarti richieste d'amicizia;
  - filtro spam dei DM;
  - filtro dei contenuti sensibili;
  - privacy del profilo.
- **Privacy delle attività**, anche per server, e "gli amici possono unirsi".
- **Stato a tempo**: Inattivo, Non disturbare o Invisibile per 15 minuti, 1 ora, 8 ore, 24 ore, 3 giorni o per sempre.
- **Scheda dei badge come su Discord**: clic su un badge del profilo per vedere tutti i badge della persona, le date, come si ottiene e i livelli (Nitro, boost e altri) con quelli ancora da raggiungere; "Visualizza i tuoi badge" mostra i tuoi.
- **Pagina Temi più chiara**: ogni colore ha un nome che dice quale parte dell'app cambia e una breve descrizione, raggruppati per zona (barra dei server, lista canali, chat, messaggi, menu, chiamate, finestra). 17 colori in più si possono cambiare (menzioni, evidenziazioni, barre di scorrimento, stato Inattivo/Non disturbare, colori del codice e altri). L'anteprima compare solo mentre muovi un cursore o cambi un colore, mostra solo la parte che cambia e poi sparisce.
- **Neon anche sui riquadri con la sfumatura**: chi ha i colori del tema Nitro ora ha il bagliore quando parla, come gli altri.
- **Notifiche**:
  - rispondi a un messaggio direttamente dalla notifica;
  - accetta o ignora una richiesta d'amicizia.
- **Menu della tray**: stato, muto, cuffie e impostazioni.
- **Rispondi allo stato** di un amico dal suo profilo.
- Impostazioni → Avanzate: apri le cartelle dei **dati**, della **cache** e dei **log**.
- Nuovi temi e ritocchi: sfocatura della scheda profilo, angolo della chiamata arrotondato, icone e angoli della finestra.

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
