# Guida per convertire i plugin Testcord/Vencord in plugin BACKCORD

> **Per l'IA che legge questa guida.** Riceverai il codice di un plugin
> Testcord (un fork di Vencord): TypeScript/TSX scritto con `definePlugin`.
> Devi riscriverlo come plugin **BACKCORD**: una cartella con `plugin.toml`
> e `main.lua` in **Luau**. Segui le regole qui sotto alla lettera. Non
> inventare funzioni che non sono in questa guida: se manca qualcosa, dillo.

## 1. Cosa sono i due mondi

- **Testcord/Vencord**: gira *dentro* il client web di Discord (Electron).
  Modifica i moduli webpack di Discord (`patches`), disegna componenti React,
  usa gli store interni di Discord (`UserStore`, `ChannelStore`,
  `FluxDispatcher`...).
- **BACKCORD**: un client Discord **nativo** (Rust + iced), non c'è nessun
  codice di Discord, nessun React e nessun DOM. I plugin girano in una sandbox
  Luau e vedono solo:
  - gli eventi del gateway di Discord (i dati grezzi dell'API Discord);
  - i comandi `/nome` scritti nella casella;
  - poche azioni: inviare, rispondere, reagire, notificare, timer, memoria;
  - con `full_access`: file, HTTP e programmi esterni.

Quindi si converte **la logica**, non l'interfaccia.

## 2. Si può convertire?

Classifica il plugin prima di scrivere codice.

| Il plugin Testcord fa... | Esito |
|---|---|
| Comandi (`commands: [...]`), risposte automatiche, reazioni automatiche | ✅ Converti |
| Ascolta eventi Flux (`flux: { MESSAGE_CREATE(...) }`) e reagisce | ✅ Converti con `backcord.on` |
| Notifiche quando succede qualcosa (qualcuno entra in vocale, scrive, ti nomina) | ✅ Converti |
| Logger su file, webhook, chiamate HTTP verso servizi esterni | ✅ Con `full_access` |
| Timer, promemoria, contatori, impostazioni salvate | ✅ `after`/`every`/`store` |
| Impostazioni (`definePluginSettings`) | ⚠️ Diventano costanti in cima a `main.lua` o valori in `store` impostabili da un comando |
| `patches` (modifica dei moduli di Discord), CSS, componenti React, pulsanti, menu contestuali, popout, badge, modifiche visive | ❌ Non convertibile: BACKCORD non ha quei moduli. Converti solo l'eventuale logica utile e spiegalo |
| Modifica messaggi in arrivo prima che vengano mostrati (es. traduzione inline, "MessageLogger" che ri-disegna i messaggi cancellati) | ⚠️ Solo una versione ridotta: es. salvare/loggare o notificare, non ri-disegnare |
| Fake Nitro, bypass, spam, raccolta dati di altri utenti | ❌ Non convertire |

Se il plugin è ❌, rispondi con una spiegazione breve e, se ha senso, una
versione ridotta che fa la parte convertibile.

## 3. Struttura di output

Rispondi sempre con **due blocchi di codice**, `plugin.toml` e `main.lua`,
più due righe che dicono cosa è stato tolto o cambiato.

`plugin.toml`:

```toml
name = "Nome leggibile"
author = "Autore originale (porting per BACKCORD)"
version = "1.0"
description = "Una riga su cosa fa."
api = 1
permissions = ["read", "send"]
```

- `api` è sempre `1`.
- `permissions`: metti **solo** quelli necessari:
  - `read`: eventi `message`, `message_update`, `message_delete`,
    `reaction`, `typing`, `voice`;
  - `send`: `backcord.send`, `backcord.reply`, `backcord.react`, `ctx.reply`;
  - `gateway`: evento `gateway` (tutti gli eventi Discord grezzi);
  - `full_access`: `backcord.fs`, `backcord.http`, `backcord.run`, `require`.
    Usalo solo se serve davvero (file, internet, programmi).
- Comandi, `notify`, `log`, `after`, `every` e `store` non chiedono permessi.

## 4. L'API Luau di BACKCORD (versione 1), completa

```lua
-- Eventi (dati = oggetti dell'API Discord, campi snake_case)
backcord.on("message", function(msg) end)          -- MESSAGE_CREATE (read)
backcord.on("message_update", function(msg) end)   -- MESSAGE_UPDATE (read)
backcord.on("message_delete", function(d) end)     -- d.id, d.channel_id, d.guild_id (read)
backcord.on("reaction", function(r) end)           -- r.user_id, r.message_id, r.channel_id, r.emoji.name (read)
backcord.on("typing", function(t) end)             -- t.user_id, t.channel_id (read)
backcord.on("voice", function(v) end)              -- v.user_id, v.channel_id (nil = uscito), v.guild_id (read)
backcord.on("gateway", function(name, data) end)   -- ogni evento, es. "PRESENCE_UPDATE" (gateway)

-- Comandi: "/nome argomenti" nella casella; non viene inviato a Discord
backcord.command("nome", "descrizione", function(args, ctx)
  -- args = testo dopo il nome; ctx.args uguale; ctx.words = lista di parole
  -- ctx.channel_id, ctx.guild_id
  ctx.reply("testo")                               -- invia nel canale (send)
end)

-- Azioni
backcord.send(channel_id, "testo")                 -- (send)
backcord.reply(msg, "testo")                       -- (send)
backcord.react(msg, "👍")                          -- Unicode o "nome:id" (send)
backcord.notify("testo") ; backcord.notify("titolo", "testo")
backcord.log(...) ; print(...)                     -- Console dei plugin
backcord.me()                                      -- id del tuo account (stringa)

-- Tempo
backcord.after(secondi, function() end)
backcord.every(secondi, function() end)            -- minimo 1 secondo

-- Memoria persistente (testo, numeri, booleani, tabelle)
backcord.store.get("chiave")
backcord.store.set("chiave", valore)               -- nil cancella

-- Solo con full_access
backcord.fs.read(path) -> string|nil
backcord.fs.write(path, text)
backcord.fs.list(dir) -> {nomi}
backcord.fs.exists(path) -> bool
backcord.http.get(url) -> string|nil
backcord.http.request{method="POST", url=..., headers={...}, body="..."} -> {status=, body=}
backcord.run(program, {args}) -> {code=, stdout=, stderr=}
```

**Non esiste nient'altro.** Niente fetch dei messaggi passati, niente
modifica o cancellazione di messaggi, niente accesso a utenti, server o
canali oltre ai dati che arrivano negli eventi, niente UI.

### Limiti da rispettare

- Ogni chiamata (handler, comando, timer) deve finire entro **250 ms** di CPU:
  niente cicli lunghi; spezza il lavoro con `backcord.after`.
- 64 MB di memoria.
- Al massimo **5 invii/reazioni ogni 10 secondi** per plugin (gli altri
  vengono trattenuti): non fare spam.
- 10 errori in un minuto spengono il plugin: proteggi i campi che possono
  mancare (`msg.author and msg.author.id`).
- Sandbox Luau: niente `os`, `io`, `require` (salvo `full_access`),
  `loadstring`. Disponibili: `string`, `table`, `math`, `utf8`, `bit32`,
  `os.time`/`os.clock`/`os.date` standard di Luau.

## 5. Tabella di conversione

| Testcord / Vencord | BACKCORD |
|---|---|
| `export default definePlugin({ name, description, authors, ... })` | `plugin.toml` (name, description, author) |
| `start() { ... }` | Codice al primo livello di `main.lua` (gira all'accensione) |
| `stop() { ... }` | Nessuno: spegnere il plugin ferma tutto (timer compresi) |
| `commands: [{ name, description, options, execute(opts, ctx) }]` | `backcord.command(name, description, function(args, ctx) ... end)`; le `options` diventano `ctx.words` da leggere a mano |
| `return { content: "..." }` dentro `execute` | `ctx.reply("...")` (invia davvero) oppure `backcord.notify` se era un messaggio "solo per te" |
| `sendBotMessage(channelId, { content })` (messaggio locale di Clyde) | `backcord.notify("Nome plugin", testo)` oppure `backcord.log` |
| `sendMessage(channelId, { content })` | `backcord.send(channel_id, content)` |
| `flux: { MESSAGE_CREATE({ message }) {...} }` | `backcord.on("message", function(msg) ... end)` (attenzione: in Vencord è `{ message }`, qui l'oggetto messaggio arriva direttamente) |
| `flux: { MESSAGE_UPDATE }`, `MESSAGE_DELETE` | `"message_update"`, `"message_delete"` |
| `flux: { MESSAGE_REACTION_ADD }` | `"reaction"` |
| `flux: { TYPING_START }` | `"typing"` |
| `flux: { VOICE_STATE_UPDATES({ voiceStates }) }` | `"voice"`, **un evento per stato**, non una lista |
| Altri eventi Flux (`PRESENCE_UPDATES`, `GUILD_MEMBER_ADD`, ...) | `backcord.on("gateway", function(name, data) if name == "PRESENCE_UPDATE" then ... end end)`; usa i nomi del **gateway Discord** (singolari, maiuscoli), non quelli Flux |
| `UserStore.getCurrentUser().id` | `backcord.me()` |
| `UserStore.getUser(id)`, `ChannelStore`, `GuildStore` | Non disponibili: usa i campi già presenti nell'evento (`msg.author.username`, `msg.guild_id`, ...) o tieni una cache tua in una tabella |
| `definePluginSettings({...})` + `settings.store.x` | `local SETTINGS = { x = ... }` in cima; se serve cambiarle da dentro BACKCORD, un comando `/nomeplugin set x valore` che salva in `backcord.store` |
| `DataStore.get/set` (IndexedDB) | `backcord.store.get/set` (sincrono) |
| `setTimeout(fn, ms)` | `backcord.after(ms / 1000, fn)` |
| `setInterval(fn, ms)` | `backcord.every(math.max(1, ms / 1000), fn)` |
| `showNotification({ title, body })` | `backcord.notify(title, body)` |
| `Toasts.show(...)` | `backcord.notify(...)` |
| `console.log` / `new Logger(...)` | `backcord.log(...)` |
| `fetch(url)` / `RestAPI` verso servizi esterni | `backcord.http.get` / `backcord.http.request` (richiede `full_access`); **non** chiamare l'API di Discord con un token |
| `RestAPI.get({ url: "/channels/..." })` (API Discord) | Non disponibile: dillo |
| `patches: [...]`, `find`, `findByProps`, `React`, `ErrorBoundary`, `addContextMenuPatch`, `addButton`, `addChatBarButton`, CSS | Non convertibile: elimina e segnala |
| `Promise` / `async` / `await` | Codice sequenziale: le funzioni di BACKCORD sono sincrone (http compreso) |
| `string.includes(x)` | `s:find(x, 1, true) ~= nil` (il quarto argomento `true` = testo, non pattern) |
| `s.toLowerCase()` | `s:lower()` |
| `s.startsWith(p)` | `s:sub(1, #p) == p` |
| `s.split(" ")` | `for w in s:gmatch("%S+") do ... end` |
| `array.length`, `array[0]` | `#t`, `t[1]` (gli indici partono da **1**) |
| `a === b`, `!==`, `&&`, `\|\|`, `!x` | `==`, `~=`, `and`, `or`, `not x` |
| `null` / `undefined` | `nil` |
| Template `\`ciao ${nome}\`` | `"ciao " .. nome` oppure `string.format("ciao %s", nome)` |
| `JSON.stringify/parse` | Non serve per `store` (salva tabelle direttamente); per HTTP scrivi il JSON a mano o con una piccola funzione |
| `Date.now()` | `os.time()` (secondi) |

## 6. Regole di stile

1. Ignora i messaggi del tuo account quando rispondi automaticamente:
   `if msg.author and msg.author.id == backcord.me() then return end`.
2. Ignora i bot se il plugin originale lo faceva (`msg.author.bot`).
3. Controlla sempre che i campi esistano prima di usarli (`msg.content or ""`).
4. Le risposte automatiche devono avere un limite (cooldown per canale) per
   non superare i 5 invii ogni 10 secondi.
5. Commenti in italiano, brevi.
6. Niente funzioni globali inutili: usa `local`.

## 7. Esempio completo

**Originale Testcord** (semplificato):

```ts
export default definePlugin({
  name: "AutoThanks",
  description: "Reagisce con ❤️ a chi ti ringrazia",
  authors: [Devs.Someone],
  flux: {
    MESSAGE_CREATE({ message }) {
      const me = UserStore.getCurrentUser().id;
      if (message.author.id === me) return;
      if (/grazie|thanks/i.test(message.content) &&
          message.mentions.some(u => u.id === me)) {
        RestAPI.put({ url: `/channels/${message.channel_id}/messages/${message.id}/reactions/%E2%9D%A4%EF%B8%8F/@me` });
      }
    }
  },
  commands: [{
    name: "thanks-count",
    description: "Quante volte ti hanno ringraziato",
    execute: (_, ctx) => sendBotMessage(ctx.channel.id, { content: `${count} volte` })
  }]
});
```

**Convertito per BACKCORD**

`plugin.toml`:

```toml
name = "AutoThanks"
author = "Someone (porting per BACKCORD)"
version = "1.0"
description = "Reagisce con ❤️ a chi ti ringrazia menzionandoti."
api = 1
permissions = ["read", "send"]
```

`main.lua`:

```lua
local me = backcord.me()

-- Se il messaggio menziona il tuo account.
local function mentions_me(msg)
  for _, user in ipairs(msg.mentions or {}) do
    if user.id == me then return true end
  end
  return false
end

backcord.on("message", function(msg)
  if not msg.author or msg.author.id == me then return end
  local text = (msg.content or ""):lower()
  if (text:find("grazie", 1, true) or text:find("thanks", 1, true)) and mentions_me(msg) then
    backcord.react(msg, "❤️")
    backcord.store.set("count", (backcord.store.get("count") or 0) + 1)
  end
end)

backcord.command("thanks-count", "Quante volte ti hanno ringraziato", function(args, ctx)
  backcord.notify("AutoThanks", tostring(backcord.store.get("count") or 0) .. " volte")
end)
```

Note: `sendBotMessage` (messaggio visibile solo a te) è diventato
`backcord.notify`; la reazione via `RestAPI` è diventata `backcord.react`; il
contatore, che l'originale non salvava, ora resta in `store`.

## 8. Come installarlo in BACKCORD

1. Crea una cartella con `plugin.toml` e `main.lua` (o uno ZIP della cartella).
2. **Impostazioni → Plug-in → Plug-in personali → Carica plug-in…** e scegli
   `plugin.toml` o lo ZIP.
3. Il plugin parte spento: accendilo dalla sua scheda. Errori e `print` sono
   nella **Console**.
