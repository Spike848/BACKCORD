# The "text_extras" plug-ins

Twelve small plug-ins, each a card in Settings → Plugins, off unless turned
on. Their switches are kept in `layout.json` as `mp2_on`, their settings as
`mp2_text`, both by key (`settings/pages/text_extras_page.rs`). What they are set
to is one `text_extras::Config`, made again as a setting changes and read where
it's needed.

| Card | What it does | Where |
| --- | --- | --- |
| ANSI Colours | An `ansi` code block shows its escape codes' colours, grounds, bold and underline. | `markdown::parse`, `text_extras::ansi_runs` |
| Colour Text | `/color red text` is sent as the `ansi` block that shows it coloured. | `composer.rs`, `text_extras::coloured` |
| Greentext | A line starting with `>` right before its text shows green. | `text_extras::greentext` |
| Highlight Words | The words chosen are coloured in messages, as whole words. | `text_extras::highlight_words` |
| Script Badge | A message mostly in a script not among those read gets a small line naming it. | `text_extras::script_badge` |
| Bridge Names | A bot's or webhook's "[TG] Alice" shows as Alice with a TG badge in APP's place. | `message/mod.rs`, `text_extras::bridged` |
| Custom Quote | Quote, in a message's menu, writes it in the composer in the format chosen. | `writing_extras::menu_act`, `text_extras::quote` |
| Edit Messages Locally | Edit Locally, in a message's menu, changes its text on this screen until BACKCORD closes. | `writing_extras`, `timeline/rows.rs` |
| External Editor | Write in External Editor, in the composer's + menu, opens the draft in an editor and takes back what it leaves, as its chat's draft if another is open. Its file, in the folder for temporary files, is the account's alone to read. | `writing_extras::open_editor` |
| Skip Confirmations | Deleting a message and blocking someone don't ask. | `writing_extras::guard` |
| Confirm First | A reaction on an old message, and every call, ask first. | `writing_extras::guard` |
| Auto-Save Files | Files that come in a DM or group DM while its chat is loaded are saved in a folder per person. | `writing_extras::arrived` |

The text plug-ins work on a message's body once it's laid out
(`text_extras::dress`, from `timeline::rows::body_of`), so a change to their
settings lays the rows out again. Skip Confirmations and Confirm First stand
between the window and the core in `Client::dispatch`: `guard` answers a
question at once, or holds the action until the plug-in's own dialog is
answered. Auto-Save Files looks at each `Event::Timeline` of a direct room
in `Client::apply` and asks the core to save the files of other people's
messages sent since BACKCORD started or it was turned on, through `Command::SaveAttachment`:
a thread of its own (`Arrived::save`) finds each a free name and makes the
person's folder, as the disk may sleep or its server not answer. It
doesn't tell of each file saved. A file Suspicious Files would warn of (a
program, a document with macros, a name that hides what it is) is left for
the person to save, whether that switch is on or not.
