<p align="center">
  <img src="docs/images/meme-discord-vs-backcord-v2.jpg" width="720" alt="Discord user contro BACKCORD user">
</p>

<p align="center">
  <img src="docs/images/meme-backcord-salva-la-ram.jpg" width="720" alt="BACKCORD arriva a salvare la RAM: Discord è stato fermato!">
</p>

<p align="center">
  <b>Il client Discord non regolamentato.</b><br>
  Nativo, scritto in Rust, senza un browser dentro: si apre all'istante, pesa niente e fa tutto quello che Discord non ti lascia fare.<br>
  <a href="https://discord.gg/backdoor666"><b>💬 Server Discord di BACKCORD</b></a>
</p>

<p align="center">
  <img src="docs/images/backy.gif" width="171" alt="Backy, la mascotte di BACKCORD, che arde tra le fiamme"><br>
  <sub><b>Backy</b>, la nostra mascotte</sub>
</p>

<p align="center">
  <a href="https://github.com/Spike848/BACKCORD/releases/latest"><img src="docs/images/download-button.png" width="440" alt="Scarica BACKCORD"></a>
</p>

---

## ⚡ Si apre in 0,15 secondi

Niente Electron, niente pagina web da caricare: con la cache già pronta BACKCORD passa
da finestra chiusa a chat pronta in **0,15 secondi**, cronometrati sul video dell'avvio.
Il tempo di un battito di ciglia.

## 🪶 Pesa niente: RAM, CPU e GPU

**Discord su Windows arriva a mangiarsi 4 GB di RAM**: è così tanto che Discord ha dovuto
mettere un riavvio automatico dell'app quando li supera
([fonte](https://www.techspot.com/news/110542-discord-force-restarting-itself-windows-11-stop-eating.html)).
**BACKCORD resta sotto i 120 MB anche mentre sei in diretta.** Fanno 35 volte meno.

Messo a confronto con Discord:

| | RAM Discord | **RAM BACKCORD** | CPU Discord | **CPU BACKCORD** |
| --- | --- | --- | --- | --- |
| A riposo | 724 MB | **30 MB (−96%)** | 0,11% | **0,015% (−86%)** |
| Canale pieno di immagini | 706 MB | **41 MB (−94%)** | 0,17% | **0,008% (−95%)** |
| In chiamata | 888 MB | **44 MB (−95%)** | 0,46% | **0,33% (−28%)** |
| In diretta (1080p a 30 fps) | 1.013 MB | **113 MB (−89%)** | 2,15% | **1,1% (−48%)** |
| Dopo ore di uso | **fino a 4.000 MB** | **113 MB al massimo (−97%)** | | |

- **GPU**: nessun browser da far girare sulla scheda video. Quando vai in diretta BACKCORD
  codifica sulla GPU (NVENC) e lascia libero il processore.
- La **barra delle prestazioni** mostra CPU, RAM e GPU di BACKCORD in tempo reale nella barra del titolo:
  controlla tu stesso.

<sub>Misure su Ryzen 9 9900X, 32 GB di RAM e RTX 3090. Come sono state fatte: [`docs/measurements`](docs/measurements/README.md).</sub>

## 🔥 Non regolamentato

BACKCORD non segue le regole del client ufficiale. I nostri plug-in fanno quello che
Discord non vuole che tu faccia, e si accendono con un clic da **Impostazioni → Plug-in**.

- **Selezione multipla ovunque**: Ctrl + clic su persone in vocale, membri e messaggi, poi
  un solo menu per tutti. Sposti un canale intero in un colpo, silenzi, disconnetti,
  dai timeout, espelli e banni in massa, inoltri o cancelli decine di messaggi insieme.
- **Missioni in automatico**: Questify completa da solo le missioni video e di gioco,
  si iscrive alle nuove e ti lascia solo il riscatto.
- **Plug-in fuori da ogni regola**: Nitro finto, badge e decorazioni gratis, registro dei
  messaggi eliminati, canali nascosti, soundboard ovunque, anti-disconnessione, auto-smuta,
  camera virtuale, bitrate a piacere, scrittura finta e invisibile, azioni di massa…
- **Plug-in tuoi**: carica plug-in in Luau scritti da te o da altri.

## 🧰 Tutte le funzioni (423)

Ogni singola cosa che BACKCORD sa fare, nessuna esclusa.

<p align="center">
  <img src="docs/images/funzioni/01-selezione-multipla.svg" width="1200" alt="Selezione multipla">
</p>

<p align="center">
  <img src="docs/images/funzioni/02-missioni-e-questify.svg" width="1200" alt="Missioni e Questify">
</p>

<p align="center">
  <img src="docs/images/funzioni/03-plug-in-fuori-da-ogni-regola.svg" width="1200" alt="Plug-in fuori da ogni regola">
</p>

<p align="center">
  <img src="docs/images/funzioni/04-altri-plug-in.svg" width="1200" alt="Altri plug-in">
</p>

<p align="center">
  <img src="docs/images/funzioni/05-privacy-e-sicurezza.svg" width="1200" alt="Privacy e sicurezza">
</p>

<p align="center">
  <img src="docs/images/funzioni/06-messaggi-e-chat.svg" width="1200" alt="Messaggi e chat">
</p>

<p align="center">
  <img src="docs/images/funzioni/07-voce-video-e-dirette.svg" width="1200" alt="Voce, video e dirette">
</p>

<p align="center">
  <img src="docs/images/funzioni/08-persone-e-profili.svg" width="1200" alt="Persone e profili">
</p>

<p align="center">
  <img src="docs/images/funzioni/09-gestione-dei-server.svg" width="1200" alt="Gestione dei server">
</p>

<p align="center">
  <img src="docs/images/funzioni/10-aspetto.svg" width="1200" alt="Aspetto">
</p>

<p align="center">
  <img src="docs/images/funzioni/11-scrittura-e-invio.svg" width="1200" alt="Scrittura e invio">
</p>

<p align="center">
  <img src="docs/images/funzioni/12-lettura-dei-messaggi.svg" width="1200" alt="Lettura dei messaggi">
</p>

<p align="center">
  <img src="docs/images/funzioni/13-server-canali-e-liste.svg" width="1200" alt="Server, canali e liste">
</p>

<p align="center">
  <img src="docs/images/funzioni/14-notifiche-e-avvisi.svg" width="1200" alt="Notifiche e avvisi">
</p>

<p align="center">
  <img src="docs/images/funzioni/15-chiamate-e-stream.svg" width="1200" alt="Chiamate e stream">
</p>

<p align="center">
  <img src="docs/images/funzioni/16-media-e-file.svg" width="1200" alt="Media e file">
</p>

<p align="center">
  <img src="docs/images/funzioni/17-stato-e-rich-presence.svg" width="1200" alt="Stato e rich presence">
</p>

<p align="center">
  <img src="docs/images/funzioni/18-automazioni.svg" width="1200" alt="Automazioni">
</p>

<p align="center">
  <img src="docs/images/funzioni/19-strumenti-e-integrazioni.svg" width="1200" alt="Strumenti e integrazioni">
</p>

<p align="center">
  <img src="docs/images/funzioni/20-plug-in-divertenti.svg" width="1200" alt="Plug-in divertenti">
</p>

<p align="center">
  <img src="docs/images/funzioni/21-plug-in-personali.svg" width="1200" alt="Plug-in personali">
</p>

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

## Avvertenze

⚠️ **Usare BACKCORD può causare un eccesso di testosterone.**

Effetti collaterali segnalati: senso di superiorità verso chi usa ancora il client
ufficiale, risate incontrollate guardando il Task Manager di Discord, dipendenza da
selezione multipla e voglia irrefrenabile di spostare interi canali vocali con un clic.
In caso di sintomi persistenti, apri Discord ufficiale per cinque minuti: passa subito.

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
