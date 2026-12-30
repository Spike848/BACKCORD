# The interface's languages

Every label is written in English in the code and goes through
`backcord_iced_kit::i18n`: `tr` for a fixed one, `t` for text made at run
time, `tf` for a template filled with names as they are. A language is a
table from that English to its own words. English and Italian are offered;
Spanish and French are begun, and nobody is shown them yet.

| What | Where |
| --- | --- |
| Italian, whose keys are every language's | `crates/backcord-iced-kit/src/i18n.tsv` |
| The others | `crates/backcord-iced-kit/src/i18n/CODE.tsv`, or `CODE.partial.tsv` until whole |
| Lookup, plurals, thousands, "until" | `crates/backcord-iced-kit/src/i18n.rs` |
| The choice | `settings/pages/language.rs` (`language`, `show_language`) |
| Dates inside messages | `backcord-discord/src/message/text.rs` (`LanguageWords`) |
| Coverage | `scripts/translation-coverage` |

## How one is chosen and kept

The interface follows the system's language where it's offered, and English
elsewhere, until one is chosen in Settings, Language. Only the languages in
`Language::ALL` are listed, taken from the system or read back from
`layout.json`; those in `Language::PARTIAL` are none of these.

A table's text lies in the program's file, which the system reads as it's
needed. The map over it, its templates and the translations made lately are
made the first time that language shows, so one nobody chose takes no
memory. As BACKCORD starts, the shown language's are made on a thread
(`i18n::read_ahead`) beside what the window reads. Going from one language to another keeps the first one's map until
a restart. A partial file is left out of the program: only tests have it.

A text made at run time is tried against the templates that start with its
first letter and those that start with a `{}`, the longest first
(`Templates::may_fit`).

A line that's missing shows in English, alone or in a template's place, so
a label added to the code never breaks a language that hasn't got it yet. A
whole sentence without a line stays in English to its end: "{} or {}" and the
like join names and counts, not its parts.

## A table

One `English<TAB>translation` a line, the English exactly as the key in
`i18n.tsv`. A line with no tab is a comment. `{}` takes the English's words
in order, `{0}` and `{1}` by their place, for a language that says them in
another order.

### A word with two meanings

English says "Medium" of a level, a size and a strength, and "Stage" of a
channel and of a step, where another language has a word for each. The label
in the code then says which it is after `##`, and has a line of its own:

    Medium<TAB>Media
    Medium##size<TAB>Medio

`tr("Medium##size")` shows "Medium" in English, and the plain label's line in
a language that has none for that meaning. It's for `tr` alone: `t` and `tf`
show a `##` as it is, since it may be somebody's own words. The Audit Log's
words, which go through `t`, have a space after them instead (`audit_own`).

### Plurals

The code has a key for one and a key for several ("1 member",
"{} members"). Where a language needs more than that, its line for several
lists the forms, and the count in that place picks one:

    {} members<TAB>{0} {0#membre|membres}

The forms go in the order `Language::form` counts them: one, then other.
French's one is anything under two, Spanish's exactly 1. A language with
more forms, such as Polish, lists more and gets its rule in
`Language::form`. Italian's lines do the same where the code has only the key
for several ("{} uses left"), and `i18n.one.tsv` beside the table does it for
English, read only for a text with a 1 to count. With no number in that place, the last form shows. The
count itself has its thousands as `Language::thousands` says: 1,234 is 1.234
in Italian, 1234 in Spanish, and 1 234 in French, with a space that doesn't
break.

### Dates

The core writes dates in English, "14 November 2026", "Tomorrow at 21:41",
"in 5 minutes", and the table has a line for each month, day and length, so
they need no code. `{0}{0#er|} mai {1}` is how French writes "1er mai" and
"2 mai". Dates in messages go through the same lines once
`show_language` hands them on, with what the language puts after the day of
the week; Italian's are in `message/text.rs` itself. "Until" before a time or a
day takes an article in some languages ("hasta las 21:41", "jusqu'au 5
décembre"): `push_word` has a function for each.

Voice Narrator speaks Italian or English only, and the spellcheck has its own
languages.

## Adding one

1. Write `i18n/CODE.partial.tsv`, its first line starting with `# PARTIAL`.
2. In `i18n.rs`, add the language to `Language` and `Language::PARTIAL`, and
   answer for it in `code`, `native`, `form`, `thousands`, `words` and
   `language`. In `show_language`, say what follows its day of the week.
3. Fill the table: `scripts/translation-coverage --missing CODE` lists what
   it lacks. A new string's key is in `i18n.tsv` first.
4. Once whole, and read by someone who speaks it, name the file `CODE.tsv`,
   take `# PARTIAL` out, include it in every build in `words`, and move the
   language from `PARTIAL` to `ALL`, which lists it in Settings.
   `scripts/translation-coverage --min 95` fails while an offered one has
   less.

The kit's tests check that each line's key exists, once, with the same
places as its English, and that a partial language is never offered. In a
window test, `i18n::language_here(Language::Spanish)` shows a language on
that test's thread, as `italian_here` does Italian.
