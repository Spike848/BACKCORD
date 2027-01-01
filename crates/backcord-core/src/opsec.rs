//! OpSec Autocorrect, in Settings › Security: what this account sends is
//! written the same tidy way whoever types it, so its quirks (missing
//! apostrophes and accents, common misspellings, doubled punctuation,
//! stray spaces, lowercase sentence starts) don't tell who wrote it. Links,
//! mentions, emoji, code and slash commands are left as they are.

use std::borrow::Cow;

/// English words missing their apostrophe, unambiguous ones only.
const ENGLISH_CONTRACTIONS: &[(&str, &str)] = &[
    ("im", "I'm"),
    ("ive", "I've"),
    ("youre", "you're"),
    ("youve", "you've"),
    ("youll", "you'll"),
    ("theyre", "they're"),
    ("theyve", "they've"),
    ("theyll", "they'll"),
    ("weve", "we've"),
    ("cant", "can't"),
    ("dont", "don't"),
    ("doesnt", "doesn't"),
    ("didnt", "didn't"),
    ("isnt", "isn't"),
    ("arent", "aren't"),
    ("wasnt", "wasn't"),
    ("werent", "weren't"),
    ("havent", "haven't"),
    ("hasnt", "hasn't"),
    ("hadnt", "hadn't"),
    ("shouldnt", "shouldn't"),
    ("wouldnt", "wouldn't"),
    ("couldnt", "couldn't"),
    ("thats", "that's"),
    ("whats", "what's"),
    ("theres", "there's"),
];

/// Common English misspellings.
const ENGLISH_SPELLING: &[(&str, &str)] = &[
    ("teh", "the"),
    ("recieve", "receive"),
    ("recieved", "received"),
    ("seperate", "separate"),
    ("occured", "occurred"),
    ("definately", "definitely"),
    ("enviroment", "environment"),
    ("goverment", "government"),
    ("neccessary", "necessary"),
    ("necesary", "necessary"),
    ("succesful", "successful"),
    ("accomodate", "accommodate"),
    ("acheive", "achieve"),
    ("begining", "beginning"),
    ("calender", "calendar"),
    ("grammer", "grammar"),
    ("immediatly", "immediately"),
    ("noticable", "noticeable"),
    ("tommorow", "tomorrow"),
    ("tomorow", "tomorrow"),
    ("truely", "truly"),
    ("untill", "until"),
    ("wierd", "weird"),
    ("beleive", "believe"),
    ("freind", "friend"),
    ("alot", "a lot"),
    ("thier", "their"),
];

/// Italian words missing their accent or apostrophe, and common
/// misspellings and chat shorthand.
const ITALIAN: &[(&str, &str)] = &[
    ("perche", "perché"),
    ("perchè", "perché"),
    ("poiche", "poiché"),
    ("poichè", "poiché"),
    ("affinche", "affinché"),
    ("affinchè", "affinché"),
    ("finche", "finché"),
    ("finchè", "finché"),
    ("benche", "benché"),
    ("benchè", "benché"),
    ("nonche", "nonché"),
    ("nonchè", "nonché"),
    ("anziche", "anziché"),
    ("anzichè", "anziché"),
    ("cioe", "cioè"),
    ("cioé", "cioè"),
    ("piu", "più"),
    ("piú", "più"),
    ("puo", "può"),
    ("puó", "può"),
    ("gia", "già"),
    ("giá", "già"),
    ("pero", "però"),
    ("peró", "però"),
    ("percio", "perciò"),
    ("cosi", "così"),
    ("cosí", "così"),
    ("citta", "città"),
    ("universita", "università"),
    ("verita", "verità"),
    ("lunedi", "lunedì"),
    ("martedi", "martedì"),
    ("mercoledi", "mercoledì"),
    ("giovedi", "giovedì"),
    ("venerdi", "venerdì"),
    ("laggiu", "laggiù"),
    ("lassu", "lassù"),
    ("quà", "qua"),
    ("quì", "qui"),
    ("fà", "fa"),
    ("stò", "sto"),
    ("sò", "so"),
    ("pò", "po'"),
    ("qualè", "qual è"),
    ("qual'è", "qual è"),
    ("un'altro", "un altro"),
    ("unaltro", "un altro"),
    ("cè", "c'è"),
    ("comè", "com'è"),
    ("cosè", "cos'è"),
    ("dovè", "dov'è"),
    ("daccordo", "d'accordo"),
    ("davero", "davvero"),
    ("sopratutto", "soprattutto"),
    ("pultroppo", "purtroppo"),
    ("propio", "proprio"),
    ("efficente", "efficiente"),
    ("sufficente", "sufficiente"),
    ("ingegniere", "ingegnere"),
    ("perfavore", "per favore"),
    ("vabene", "va bene"),
    ("apposto", "a posto"),
    ("avvolte", "a volte"),
    ("infondo", "in fondo"),
    ("cmq", "comunque"),
    ("nn", "non"),
    ("ke", "che"),
    ("xke", "perché"),
    ("xché", "perché"),
    ("xké", "perché"),
    ("xò", "però"),
    ("qnd", "quando"),
    ("qndi", "quindi"),
];

/// `text` as OpSec Autocorrect sends it.
pub fn corrected(text: &str) -> Cow<'_, str> {
    if text.trim_start().starts_with('/') {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    // A sentence starts at the beginning, and after . ! ? and a space.
    let mut sentence = true;
    for (plain, part) in parts(text) {
        if plain {
            out.push_str(&tidy(part, &mut sentence));
        } else {
            out.push_str(part);
            sentence = false;
        }
    }
    let out = trim_lines(&out);
    if out == text {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(out)
    }
}

/// `text` cut into what may be changed (true) and what's left as it is:
/// code, links, mentions, custom emoji, `:emoji:`, @everyone and @here.
fn parts(text: &str) -> Vec<(bool, &str)> {
    let mut parts = Vec::new();
    let mut plain_from = 0;
    let mut at = 0;
    let bytes = text.as_bytes();
    while at < text.len() {
        let rest = &text[at..];
        let kept = if let Some(code) = rest.strip_prefix("```") {
            Some(code.find("```").map_or(rest.len(), |end| end + 6))
        } else if let Some(code) = rest.strip_prefix('`') {
            code.find(['`', '\n']).map(|end| end + 2)
        } else if rest.starts_with("http://")
            || rest.starts_with("https://")
            || rest.starts_with("www.")
        {
            Some(rest.find(char::is_whitespace).unwrap_or(rest.len()))
        } else if rest.starts_with('<') {
            rest.find(['>', ' ', '\n'])
                .filter(|end| bytes[at + end] == b'>')
                .map(|end| end + 1)
        } else if rest.starts_with('@') {
            Some(
                rest.find(|c: char| c.is_whitespace() || ",.!?;".contains(c))
                    .unwrap_or(rest.len()),
            )
        } else if let Some(name) = rest.strip_prefix(':') {
            name.find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '~'))
                .filter(|end| *end > 0 && rest[1 + end..].starts_with(':'))
                .map(|end| end + 2)
        } else {
            None
        };
        match kept {
            Some(length) if length > 0 => {
                if plain_from < at {
                    parts.push((true, &text[plain_from..at]));
                }
                let end = (at + length).min(text.len());
                parts.push((false, &text[at..end]));
                at = end;
                plain_from = end;
            }
            _ => at += rest.chars().next().map_or(1, char::len_utf8),
        }
    }
    if plain_from < text.len() {
        parts.push((true, &text[plain_from..]));
    }
    parts
}

/// Plain text corrected: its words, its spaces and punctuation, and its
/// sentences' first letters.
fn tidy(text: &str, sentence: &mut bool) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_alphabetic() {
            let start = i;
            while i < chars.len()
                && (chars[i].is_alphabetic()
                    || (chars[i] == '\'' && chars.get(i + 1).is_some_and(|c| c.is_alphabetic())))
            {
                i += 1;
            }
            let mut word: String = chars[start..i].iter().collect();
            // Italian's "e'" for "è".
            if word.eq_ignore_ascii_case("e") && chars.get(i) == Some(&'\'') {
                word = if word == "E" {
                    "È".into()
                } else {
                    "è".into()
                };
                i += 1;
            } else {
                word = replaced(&word).unwrap_or(word);
            }
            if std::mem::take(sentence) {
                let mut letters = word.chars();
                if let Some(first) = letters.next() {
                    word = first.to_uppercase().chain(letters).collect();
                }
            }
            out.push_str(&word);
            continue;
        }
        match c {
            ' ' | '\t' => {
                // One space between words, none before punctuation.
                while i + 1 < chars.len() && matches!(chars[i + 1], ' ' | '\t') {
                    i += 1;
                }
                let mark = |c: &&char| ",.!?".contains(**c);
                let marks = chars[i + 1..].iter().take_while(mark).count();
                // A word may start with one, as .env and !help do.
                let ends = chars
                    .get(i + 1 + marks)
                    .is_none_or(|after| after.is_whitespace());
                if marks == 0 || !ends || out.is_empty() {
                    out.push(' ');
                }
            }
            '!' | '?' | ',' => {
                let apart = out.chars().next_back().is_none_or(char::is_whitespace);
                out.push(c);
                while chars.get(i + 1) == Some(&c) {
                    i += 1;
                }
                // One a word starts with, as in !help, ends no sentence.
                let starts = apart && chars.get(i + 1).is_some_and(|next| next.is_alphanumeric());
                if c != ',' && !starts {
                    *sentence = true;
                }
            }
            '.' => {
                let mut dots = 1;
                while chars.get(i + 1) == Some(&'.') {
                    dots += 1;
                    i += 1;
                }
                out.push_str(if dots >= 3 { "..." } else { "." });
                // A full stop ends a sentence; one between letters, as in
                // a version or a file name, doesn't, nor an ellipsis.
                if dots < 3 && chars.get(i + 1).is_none_or(|next| next.is_whitespace()) {
                    *sentence = true;
                }
            }
            '\n' => {
                out.push(c);
                *sentence = true;
            }
            _ => {
                if !c.is_whitespace() {
                    *sentence = false;
                }
                out.push(c);
            }
        }
        i += 1;
    }
    out
}

/// The word as it's corrected, keeping its first capital or capitals.
fn replaced(word: &str) -> Option<String> {
    let lower = word.to_lowercase();
    let with = [ENGLISH_CONTRACTIONS, ENGLISH_SPELLING, ITALIAN]
        .iter()
        .flat_map(|list| list.iter())
        .find(|(from, _)| *from == lower)
        .map(|(_, to)| *to)?;
    let shouting = word.chars().count() > 1 && word.chars().all(|c| !c.is_lowercase());
    Some(if shouting {
        with.to_uppercase()
    } else if word.chars().next().is_some_and(char::is_uppercase) {
        let mut letters = with.chars();
        letters
            .next()
            .map(|first| first.to_uppercase().chain(letters).collect())
            .unwrap_or_default()
    } else {
        with.to_owned()
    })
}

/// No spaces at the end of a line.
fn trim_lines(text: &str) -> String {
    text.split('\n')
        .map(|line| line.trim_end_matches([' ', '\t']))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::corrected;

    #[test]
    fn words_spaces_punctuation_and_sentences_are_tidied() {
        assert_eq!(
            corrected("ciao  perche nn vieni??"),
            "Ciao perché non vieni?"
        );
        assert_eq!(
            corrected("i dont know!!! teh end ."),
            "I don't know! The end."
        );
        assert_eq!(
            corrected("e' gia tardi... cmq ok"),
            "È già tardi... comunque ok"
        );
        assert_eq!(corrected("IM HERE"), "I'M HERE");
    }

    #[test]
    fn links_mentions_emoji_code_and_commands_are_left_alone() {
        let kept = "/giphy perche";
        assert_eq!(corrected(kept), kept);
        assert_eq!(
            corrected("vedi https://x.it/perche?? e <@123> :perche: `perche`"),
            "Vedi https://x.it/perche?? e <@123> :perche: `perche`"
        );
        assert_eq!(corrected("```\nperche  nn\n```"), "```\nperche  nn\n```");
        assert_eq!(corrected("@everyone  ciao"), "@everyone ciao");
        assert_eq!(corrected("version 1.8.0 ok"), "Version 1.8.0 ok");
    }

    #[test]
    fn tidy_text_stays_borrowed() {
        assert!(matches!(
            corrected("Già fatto."),
            std::borrow::Cow::Borrowed(_)
        ));
    }

    #[test]
    fn a_word_that_starts_with_a_mark_stays_apart() {
        assert_eq!(corrected("open the .env file"), "Open the .env file");
        assert_eq!(corrected("type !help now"), "Type !help now");
        assert_eq!(corrected("wait ... what"), "Wait... what");
    }
}
