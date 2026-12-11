# Plug-in personali

BACKCORD carica plug-in scritti in **Luau** (il Lua di Roblox). Ogni plug-in
gira isolato: può fare solo ciò che BACKCORD gli dà e che i suoi permessi
consentono. Si gestiscono in **Impostazioni → Plug-in → Plug-in personali**.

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

Per installarlo: **Carica plug-in…** e scegli il suo `plugin.toml` (o uno ZIP
della cartella). Parte spento: accendilo dalla sua scheda. In alternativa
copia la cartella in **Apri cartella plug-in** e premi **Guarda di nuovo**.

## Permessi

| Permesso | Cosa consente |
|---|---|
| `read` | eventi `message`, `message_update`, `message_delete`, `reaction`, `typing`, `voice` |
| `send` | `backcord.send`, `backcord.reply`, `backcord.react`, `ctx.reply` |
| `gateway` | evento `gateway`: ogni evento di Discord, grezzo |
| `files` | `backcord.fs` solo nella cartella del plug-in |
| `network` | `backcord.http` solo verso i siti elencati in `domains` |
| `full_access` | `backcord.fs`, `backcord.http`, `backcord.run`, `require` |

Senza il permesso giusto la funzione dà errore. `full_access` dà al
plug-in accesso a file, programmi e internet: accendi solo plug-in di cui
ti fidi.

## API (versione 1)

### Eventi

`backcord.on(nome, funzione)`. I dati sono quelli di Discord, così come
arrivano (gli stessi campi dell'API di Discord).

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
`/nome argomenti` nella casella di scrittura il comando gira nel plug-in
e non viene inviato a Discord.

`ctx.channel_id`, `ctx.guild_id`, `ctx.args` (testo), `ctx.words` (parole),
`ctx.reply(testo)` (invia nel canale, serve `send`).

### Azioni

- `backcord.send(channel_id, testo)`
- `backcord.reply(msg, testo)`
- `backcord.react(msg, emoji)`: emoji Unicode o `nome:id`
- `backcord.notify(testo)` / `backcord.notify(titolo, testo)`: notifica
- `backcord.log(...)` e `print(...)`: nella Console dei plug-in
- `backcord.me()`: l'id del tuo account

Al massimo 5 messaggi o reazioni ogni 10 secondi per plug-in: gli altri
vengono trattenuti, per non far bloccare l'account.

### Tempo

- `backcord.after(secondi, funzione)`
- `backcord.every(secondi, funzione)` (almeno 1 secondo)

### Memoria

`backcord.store.get(chiave)` e `backcord.store.set(chiave, valore)`:
valori che restano tra un avvio e l'altro (testo, numeri, tabelle).
`set(chiave, nil)` cancella.

### File nella propria cartella (`files`)

`backcord.fs.read`, `write`, `list` ed `exists` come sotto, ma con percorsi
relativi alla cartella del plug-in (`"note/oggi.txt"`). Un percorso assoluto,
con `..`, con un'unità o che passa da un collegamento dà errore. Il plug-in
può leggere ma non riscrivere il suo `plugin.toml` e il suo `main.lua`, così
non può darsi permessi da solo né cambiare il codice installato.
`backcord.fs.list()` senza argomenti elenca la cartella stessa.

### Internet verso siti dichiarati (`network`)

In `plugin.toml`:

```toml
permissions = ["network"]
domains = ["api.github.com", "*.example.com"]
```

`backcord.http.get` e `backcord.http.request` come sotto, ma solo verso quei
siti (`*.example.com` vale per quelli sotto `example.com`, non per
`example.com` stesso). La scheda del plug-in mostra i siti prima che tu lo
accenda. Tutto il resto è bloccato: indirizzi scritti come numeri, questo
computer (`localhost`) e la rete locale, anche quando un nome della lista
porta lì o un rinvio (redirect) porta altrove. Non passa da proxy.

### Accesso completo (`full_access`)

- `backcord.fs.read(percorso)` → testo o nil, `backcord.fs.write(percorso,
  testo)`, `backcord.fs.list(cartella)`, `backcord.fs.exists(percorso)`
- `backcord.http.get(url)` → testo o nil
- `backcord.http.request{method=, url=, headers=, body=}` → `{status, body}`
- `backcord.run(programma, {argomenti})` → `{code, stdout, stderr}`

## Limiti

- Ogni chiamata a un plug-in può durare al massimo 250 ms (il tempo
  passato su file e rete non conta): oltre, si ferma con "took too long".
- 64 MB di memoria per plug-in.
- Dopo 10 errori in un minuto il plug-in si spegne da solo. Gli errori e i
  `print` sono nella **Console**.

## Esempi

In [`docs/plugin-examples`](plugin-examples) ci sono tre plug-in pronti:
`dado` (un comando), `saluti` (reazioni) e `promemoria` (memoria e timer).
