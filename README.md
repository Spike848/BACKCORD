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


## Novità della 1.8.1

Un mega aggiornamento: sicurezza, plug-in, chiamate, palchi e Attività di Discord.

**Attività di Discord**
- Nuovo pulsante **Attività** (joystick) nel dock della chiamata: Putt Party, Watch Together e le altre attività ufficiali, con ricerca. Si avviano o ci si unisce a quelle in corso, e si aprono in una finestra loro.

**Palchi e chiamate**
- I palchi mostrano di nuovo le cam e gli stream degli speaker anche quando sei nel pubblico; titoli, nomi del pubblico e la scheda "Live" non strabordano più.
- La barra della chiamata a schermo intero ha il **limite di qualità ricevuta** accanto alla soundboard (microfono e cuffie restano nel dock).
- **Narratore vocale**: dice chi entra ed esce dal canale con la voce **Loquendo Roberto** integrata (velocità 1.5x), legge i nickname senza caratteri strani, si abbassa da solo quando qualcuno parla e tace durante i cambi di canale.
- Avviso quando qualcuno avvia uno stream, chiamate silenziose, bitrate del microfono (fino a 510 kbit/s) e dello stream (fino a 20 Mbit/s), anteprima dello stream personalizzata, SoundPad, Stream Peek, statistiche del tempo in vocale.

**Plug-in personali**
- Sistema di plug-in in **Luau**: carica i tuoi plug-in (plugin.toml + main.lua o ZIP) da Impostazioni → Plug-in. Ognuno chiede i suoi permessi; console per gli errori; comandi `/` personalizzati. Guida in `docs/PLUGINS.md`, guida per convertire i plugin Testcord in `docs/CONVERTI-TESTCORD.md`.

**Sicurezza e privacy**
- Messaggi cifrati (AES-256-GCM) tra utenti BACKCORD, blocco dell'app con password, segnalibri privati, archivi ZIP cifrati, upload cifrati con Anon.li Drop.
- Rimozione dei metadati dalle immagini e nomi file anonimi, rimozione dei caratteri invisibili, OpSec Autocorrect.
- Avvisi su file sospetti e link di truffa, Controlla link (redirect, certificato, domini sosia), link mascherati rivelati.
- **Cancellazione pulita** ora attiva di default: prima di cancellare un tuo messaggio lo modifica in un punto.

**Plug-in inclusi e altro**
- Immagini originali, ricerca inversa delle immagini, salva tutti gli allegati, anteprima ZIP e PDF, Auto ZIP, divisione dei file grandi, upload esterni (Catbox/Litterbox), riordino degli allegati, anteprima del messaggio, messaggi a tempo, messaggi lunghi come file, citazione come immagine, Picture in Picture per i video, coda di invio, rotazione dello stato, amici che ti stanno scrivendo, colori dei ruoli ovunque, decorazione locale.
- Modalità portatile (dati accanto al programma), finestre per più account, icona dell'app personalizzata, GPU a basso consumo, riduci animazioni, memoria liberata quando sei via, log dettagliati.
- Più log per capire i problemi del login con il codice QR.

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

## Crediti

Il Narratore vocale parla con **Loquendo TTS** e la voce **Roberto**, © Loquendo S.p.A. (oggi Nuance), inclusi nelle build di BACKCORD su licenza. I file di Loquendo non sono in questo repository: la build Windows li prende da un archivio indicato da `BACKCORD_LOQUENDO`; senza, il Narratore usa le voci di Windows.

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
