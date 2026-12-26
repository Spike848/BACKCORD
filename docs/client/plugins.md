# Adding a plug-in

Most cards of Settings → Plugins come in batches. A batch is a page of
Settings, `settings/pages/*_page.rs`, with its plug-ins' names, switches and
dialogs, and a module of the same name that does their work. The batches are
in one list, `plugin_batches!` in `plugin_batches.rs`, from which these are
made:

| What | Where |
| --- | --- |
| The variants of `Pref`, `Extra` and `Message` | `with_batches!`, around each enum |
| The `*_on` and `*_text` maps of `layout::Prefs` | `with_batches!`, around the struct |
| Which module gets a message | `plugin_batches::update` |
| The cards, their sections and pages, the dialogs, what a switch does | `settings/pages/batches.rs` |
| What a chat window leaves off | `batches::leave_to_main_window` |
| What Settings Backup may take, and the names it shows | `settings/backup/rules.rs` |

The other cards (the tools, the look plug-ins, the tweaks and the like) are
older and each wired by hand; their pages are in `plugin_homes.rs`. See
[A plug-in outside the batches](#a-plug-in-outside-the-batches).

## A plug-in in a batch

In the batch's page:

1. Add a variant to its enum and to `ALL`, at the card's place, and raise
   `ALL`'s length.
2. The compiler asks for its `key`, `name`, `about`, `group` (its section
   of Plugins) and, in most batches, `home` (the page it shows on instead of
   Plugins, or `None`). The key is saved in `layout.json`: never change it
   once released. The name and the text go in `i18n.tsv` with their Italian.
3. Add its line to `BACKUP`: its key, the rule of its switch, and each of
   its settings with its own. `Safe` comes over, `Ask` only if the person
   ticks it, `Here` never does: a key, a password or a path of this computer
   is `Here`. A plug-in left out fails a test.
4. If it has settings, add its arm to the `*_extra` method, which makes its
   dialog; if not, say so in `has_settings`.
5. If two windows running it would do its work twice or write the same file,
   add it to `main_window_only`.
6. If it starts on, say so in `is_on`; the others start off.
7. Give it a row in `docs/FUNZIONI.md` with its Italian name and run
   `scripts/feature-pictures.py`, which writes the number of features too.

Then write its work in the batch's module, with a test. A plug-in that is
off should cost nothing: no timer, no request, no redraw
(`tests/plugin_audit.rs` looks at the timers and the redraws). While it works,
its timer wakes the window only when what it shows changed
(`export_ticks` in `tool_plugins.rs`).

## A plug-in outside the batches

A new one goes in a batch. What each of the older ones is wired in, and the test
that fails where one is left out:

| What | Where | Test |
| --- | --- | --- |
| Its `Pref` and what the switch does | `settings/pages/mod.rs`, or its family's page | the compiler |
| What's kept | a field of `layout::Prefs` (`layout.rs`; read by `kept_by_field!` in `plugin_batches.rs`, which knows the serde attributes a field may have), or its family's map | `tests/every_setting.rs`, `tests/plugin_audit.rs` |
| Its card | `extras/cards.rs`, or its family's `ALL` | `tests/every_setting.rs` |
| Its section of Plugins | `PluginGroup::of` in `extras.rs` | `tests/settings_plugins.rs` |
| Its page, if not Plugins | `plugin_homes.rs` | none: it stays in Plugins |
| Its dialog | `Extra` in `extras.rs`, `extras/dialogs.rs` | the compiler |
| Its dialog's settings | `PLUGINS` in `tests/every_setting.rs` | that test |
| What Settings Backup may take | `settings/backup/rules.rs` | `settings/backup/every_setting.rs` |
| Its name and text in Italian | `i18n.tsv` | `tests/every_setting.rs`, for the name |
| Its row in the list of features | `docs/FUNZIONI.md` | `tests/feature_list.rs` |

Plugins' and Settings' search and the command palette list the cards themselves
(`settings::plugin_switches`), so they need nothing. "Reset this page"
(`page_reset.rs`) leaves plug-ins as they are: `tests/plugin_audit.rs` fails for
one it changes.

## A new batch

1. Write `settings/pages/<name>_page.rs`. `reply_extras_page.rs` is a short
   one to follow. The list expects of it the enum, named as the batch, with
   `ALL`, `key`, `name`, `about` and `group`; its `BatchPlugin`; `is_on`;
   `Setting`, whose `On(plugin, bool)` is the switch; `set`; and the dialogs'
   method on `Page`.
2. Write its module, with an `Event` and
   `pub fn update(app: &mut App, event: Event) -> Task<Message>`. A batch
   that needs no messages of its own has none, and its brackets in the list
   are empty.
3. Declare both: `pub mod <name>_page;` in `settings/pages/mod.rs` and
   `mod <name>;` in `lib.rs`.
4. Add its line to `plugin_batches!`, where its cards should show. The tools'
   cards come right before Small Tools' and the purges' right before
   Automation's (`plugin_cards` in `extras/cards.rs`). The names of its two maps
   are saved in `layout.json`: never change them once released, and add them
   to `tests/plugin_batches.rs`, which holds them.

What only some batches need stays by hand, where it happens: what a batch
keeps while BACKCORD runs (a field of `App`), what it sets up at the start
(`App::new`), what it does after every update (`shell.rs`) and the dialogs it
opens over the window (`app/layers.rs`; see
[Adding a screen](structure.md#adding-a-screen)).

`tests/plugin_batches.rs` fails for a page that isn't in the list, a plug-in
with no card or out of its order, a home that shows no cards, and a switch
read from another batch's map. The tests of `settings/backup/rules.rs` fail
for a plug-in or a setting with no rule.
