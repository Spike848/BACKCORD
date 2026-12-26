# Plugin personali

BACKCORD carica plugin scritti in **Luau** (il Lua di Roblox). Ogni plugin
gira isolato: può fare solo ciò che BACKCORD gli dà e che i suoi permessi
consentono. Si gestiscono in **Impostazioni → Plugin → Plugin personali**.

## Com'è fatto

Una cartella con due file:

```
saluti/
├── plugin.toml
└── main.lua
```

`plugin.toml`:

```toml
name = "Saluti"
author = "Tu"
version = "1.0"
description = "Risponde con 👋 a chi scrive ciao."
api = 1
permissions = ["read", "send"]
```

`main.lua`:

```lua
backcord.on("message", function(msg)
  if msg.author.id ~= backcord.me() and msg.content:lower():find("ciao") then
    backcord.react(msg, "👋")
  end
end)
```

Per installarlo: **Carica plugin…** e scegli il suo `plugin.toml` (o uno ZIP
della cartella). Parte spento: accendilo dalla sua scheda. In alternativa
copia la cartella in **Apri cartella plugin** e premi **Guarda di nuovo**.

## Permessi

| Permesso | Cosa consente |
|---|---|
| `read` | eventi `message`, `message_update`, `message_delete`, `reaction`, `typing`, `voice` |
| `send` | `backcord.send`, `backcord.reply`, `backcord.react`, `ctx.reply` |
| `gateway` | evento `gateway`: ogni evento di Discord, senza token e id di sessione |
| `files` | `backcord.fs` solo nella cartella del plugin |
| `network` | `backcord.http` solo verso i siti elencati in `domains` |
| `full_access` | `backcord.fs`, `backcord.http`, `backcord.run`, `require` |

I plugin girano solo nella finestra principale: con una chat aperta in una
finestra sua rispondono una volta sola, e i comandi scritti lì passano alla
principale.

Senza il permesso giusto la funzione dà errore. `full_access` dà al
plugin accesso a file, programmi e internet: accendi solo plugin di cui
ti fidi.

Accendendo un plugin gli permetti ciò che la sua scheda dice in quel momento,
e nient'altro. Se poi il suo `plugin.toml` chiede un permesso o un sito in
più, comunque sia cambiato (una versione nuova, un file modificato a mano),
il plugin si spegne al prossimo avvio, **Ricarica** o **Guarda di nuovo**: la
scheda dice cosa chiede in più, e riaccendendolo glielo permetti. Chiedere di
meno, o un sito sotto uno già permesso (`a.example.com` con
`*.example.com`), non lo spegne. Ciò che è stato permesso sta in
`plugins/allowed.json`; i plugin già accesi prima che esistesse restano accesi
con i permessi che avevano. **Impostazioni → Servizi e privacy** ha la tabella
di cosa può usare ogni plugin.

## API (versione 1)

### Eventi

`backcord.on(nome, funzione)`. I dati sono quelli di Discord, così come
arrivano (gli stessi campi dell'API di Discord), tranne token, password e
id di sessione del tuo account, che nessun plugin riceve.

- `message`, `message_update`: `msg.id`, `msg.channel_id`, `msg.guild_id`,
  `msg.content`, `msg.author.id`, `msg.author.username`,
  `msg.author.global_name`, `msg.author.bot`, `msg.mentions`, …
- `message_delete`: `id`, `channel_id`, `guild_id`
- `reaction`: `user_id`, `message_id`, `channel_id`, `emoji.name`
- `typing`: `user_id`, `channel_id`
- `voice`: `user_id`, `channel_id` (nil quando esce), `guild_id`
- `gateway`: `funzione(nome, dati)` per ogni evento, es. `"PRESENCE_UPDATE"`

### Comandi

`backcord.command(nome, descrizione, funzione(args, ctx))`: scrivendo
`/nome argomenti` nella casella di scrittura il comando gira nel plugin
e non viene inviato a Discord.

`ctx.channel_id`, `ctx.guild_id`, `ctx.args` (testo), `ctx.words` (parole),
`ctx.reply(testo)` (invia nel canale, serve `send`).

### Azioni

- `backcord.send(channel_id, testo)`
- `backcord.reply(msg, testo)`
- `backcord.react(msg, emoji)`: emoji Unicode o `nome:id`
- `backcord.notify(testo)` / `backcord.notify(titolo, testo)`: notifica
- `backcord.log(...)` e `print(...)`: nella Console dei plugin
- `backcord.me()`: l'id del tuo account

Al massimo 5 messaggi o reazioni ogni 10 secondi per plugin: gli altri
vengono trattenuti, per non far bloccare l'account.

### Tempo

- `backcord.after(secondi, funzione)` (almeno 0,05 secondi)
- `backcord.every(secondi, funzione)` (almeno 1 secondo)

### Memoria

`backcord.store.get(chiave)` e `backcord.store.set(chiave, valore)`:
valori che restano tra un avvio e l'altro (testo, numeri, tabelle).
`set(chiave, nil)` cancella. Rimuovendo il plugin si cancella anche questa
memoria; installandone una versione nuova sopra resta.

### File nella propria cartella (`files`)

`backcord.fs.read`, `write`, `list` ed `exists` come sotto, ma con percorsi
relativi alla cartella del plugin (`"note/oggi.txt"`). Un percorso assoluto,
con `..`, con un'unità o che passa da un collegamento dà errore. Il plugin
può leggere ma non riscrivere il suo `plugin.toml` e il suo `main.lua`, così
non può darsi permessi da solo né cambiare il codice installato.
`backcord.fs.list()` senza argomenti elenca la cartella stessa.

### Internet verso siti dichiarati (`network`)

In `plugin.toml`:

```toml
permissions = ["network"]
domains = ["api.github.com", "*.example.com"]
```

Un `main.lua` da solo, installato da URL, li dichiara in cima come il resto:

```lua
-- permissions: network
-- domains: api.github.com, *.example.com
```

`backcord.http.get` e `backcord.http.request` come sotto, ma solo verso quei
siti (`*.example.com` vale per quelli sotto `example.com`, non per
`example.com` stesso). La scheda del plugin mostra i siti prima che tu lo
accenda. Tutto il resto è bloccato: indirizzi scritti come numeri, questo
computer (`localhost`) e la rete locale, anche quando un nome della lista
porta lì o un rinvio (redirect) porta altrove, e così un rinvio da https a
http.

Con un proxy o Tunnel VLESS acceso in BACKCORD le richieste dei plugin sono
rifiutate, anche con `full_access`, perché ci passerebbero accanto:
`http.request` dà errore e `http.get` restituisce nil. Il DNS cifrato e il
firewall delle richieste di Sicurezza valgono anche per loro: con il DNS cifrato
acceso, un nome che solo la rete locale conosce non si trova.

### Accesso completo (`full_access`)

- `backcord.fs.read(percorso)` → testo o nil, `backcord.fs.write(percorso,
  testo)`, `backcord.fs.list(cartella)`, `backcord.fs.exists(percorso)`
- `backcord.http.get(url)` → testo o nil
- `backcord.http.request{method=, url=, headers=, body=}` → `{status, body}`
- `backcord.run(programma, {argomenti})` → `{code, stdout, stderr}`. Dopo 60
  secondi il programma viene fermato e la chiamata dà errore: intanto gli
  altri plugin aspettano. Dell'uscita si tengono i primi 16 MB

## Limiti

- Ogni chiamata a un plugin può durare al massimo 250 ms (il tempo
  passato su file e rete non conta): oltre, si ferma con "took too long".
- `string.find` e `string.split` danno errore se cercano un testo enorme in
  uno enorme (oltre 4 GB di confronti, come 2 MB in 4 MB).
- 64 MB di memoria per plugin.
- Al massimo 512 richieste in attesa (messaggi, reazioni, notifiche, timer,
  comandi) in una chiamata, 1000 timer e 200 comandi per plugin.
- Un messaggio ha al massimo 4000 caratteri: oltre, la funzione dà errore.
  Le righe della Console e i testi delle notifiche si tagliano a 2000, i
  titoli a 200.
- Messaggi, risposte e reazioni vogliono id di Discord veri, come testo
  (`"123456789012345678"`: un numero così grande perde cifre).
- `backcord.store` tiene fino a 16 MB per plugin, con tabelle annidate
  fino a 64 livelli: oltre, `set` dà errore e resta il valore di prima.
- Uno ZIP può contenere fino a 2000 file e 64 MB in tutto. Collegamenti
  (link), anche in una cartella, e nomi che portano fuori non sono ammessi.
- Se un plugin tiene fermi gli altri, con 4096 eventi in attesa quelli
  nuovi si perdono.
- Dopo 10 errori in un minuto il plugin si spegne da solo. Gli errori e i
  `print` sono nella **Console**.

## Esempi

In [`docs/plugin-examples`](plugin-examples) ci sono tre plugin pronti:
`dado` (un comando), `saluti` (reazioni) e `promemoria` (memoria e timer).
