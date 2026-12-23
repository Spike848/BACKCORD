//! Discord's "Automatically convert emoticons in your messages to emoji"
//! (`text_and_images.convert_emoticons` in the account's settings, on by
//! default): an emoticon typed as a word of its own, such as `:)`, goes as
//! its emoji. Code, inline or in a block, is left as written. The table is
//! Discord's emoji shortcuts.

/// Each emoticon and the emoji it becomes, by its Discord name's emoji.
const EMOTICONS: &[(&str, &str)] = &[
    // angry
    (">:(", "😠"),
    (">:-(", "😠"),
    (">=(", "😠"),
    (">=-(", "😠"),
    // blush
    (":\")", "😊"),
    (":-\")", "😊"),
    ("=\")", "😊"),
    ("=-\")", "😊"),
    // broken_heart
    ("</3", "💔"),
    ("<\\3", "💔"),
    // confused
    (":-\\", "😕"),
    (":-/", "😕"),
    ("=-\\", "😕"),
    ("=-/", "😕"),
    // cry
    (":'(", "😢"),
    (":'-(", "😢"),
    (":,(", "😢"),
    (":,-(", "😢"),
    ("='(", "😢"),
    ("='-(", "😢"),
    ("=,(", "😢"),
    ("=,-(", "😢"),
    // frowning
    (":(", "😦"),
    (":-(", "😦"),
    ("=(", "😦"),
    ("=-(", "😦"),
    // heart
    ("<3", "❤️"),
    ("♡", "❤️"),
    // imp
    ("]:(", "👿"),
    ("]:-(", "👿"),
    ("]=(", "👿"),
    ("]=-(", "👿"),
    // innocent
    ("o:)", "😇"),
    ("O:)", "😇"),
    ("o:-)", "😇"),
    ("O:-)", "😇"),
    ("0:)", "😇"),
    ("0:-)", "😇"),
    ("o=)", "😇"),
    ("O=)", "😇"),
    ("o=-)", "😇"),
    ("O=-)", "😇"),
    ("0=)", "😇"),
    ("0=-)", "😇"),
    // joy
    (":')", "😂"),
    (":'-)", "😂"),
    (":,)", "😂"),
    (":,-)", "😂"),
    (":'D", "😂"),
    (":'-D", "😂"),
    (":,D", "😂"),
    (":,-D", "😂"),
    ("=')", "😂"),
    ("='-)", "😂"),
    ("=,)", "😂"),
    ("=,-)", "😂"),
    ("='D", "😂"),
    ("='-D", "😂"),
    ("=,D", "😂"),
    ("=,-D", "😂"),
    // kissing
    (":*", "😗"),
    (":-*", "😗"),
    ("=*", "😗"),
    ("=-*", "😗"),
    // laughing
    ("x-)", "😆"),
    ("X-)", "😆"),
    // neutral_face
    (":|", "😐"),
    (":-|", "😐"),
    ("=|", "😐"),
    ("=-|", "😐"),
    // open_mouth
    (":o", "😮"),
    (":-o", "😮"),
    (":O", "😮"),
    (":-O", "😮"),
    ("=o", "😮"),
    ("=-o", "😮"),
    ("=O", "😮"),
    ("=-O", "😮"),
    // rage
    (":@", "😡"),
    (":-@", "😡"),
    ("=@", "😡"),
    ("=-@", "😡"),
    // smile
    (":D", "😄"),
    (":-D", "😄"),
    ("=D", "😄"),
    ("=-D", "😄"),
    // slight_smile
    (":)", "🙂"),
    (":-)", "🙂"),
    ("=)", "🙂"),
    ("=-)", "🙂"),
    // smiling_imp
    ("]:)", "😈"),
    ("]:-)", "😈"),
    ("]=)", "😈"),
    ("]=-)", "😈"),
    // sob
    (":,'(", "😭"),
    (":,'-(", "😭"),
    (";(", "😭"),
    (";-(", "😭"),
    ("=,'(", "😭"),
    ("=,'-(", "😭"),
    // stuck_out_tongue
    (":P", "😛"),
    (":-P", "😛"),
    ("=P", "😛"),
    ("=-P", "😛"),
    // sunglasses
    ("8-)", "😎"),
    ("B-)", "😎"),
    // sweat
    (",:(", "😓"),
    (",:-(", "😓"),
    (",=(", "😓"),
    (",=-(", "😓"),
    // sweat_smile
    (",:)", "😅"),
    (",:-)", "😅"),
    (",=)", "😅"),
    (",=-)", "😅"),
    // unamused
    (":s", "😒"),
    (":-S", "😒"),
    (":z", "😒"),
    (":-Z", "😒"),
    (":$", "😒"),
    (":-$", "😒"),
    ("=s", "😒"),
    ("=-S", "😒"),
    ("=z", "😒"),
    ("=-Z", "😒"),
    ("=$", "😒"),
    ("=-$", "😒"),
    // wink
    (";)", "😉"),
    (";-)", "😉"),
];

/// The emoji `word` stands for, when it's one of Discord's emoticons.
fn emoji(word: &str) -> Option<&'static str> {
    EMOTICONS
        .iter()
        .find(|(emoticon, _)| *emoticon == word)
        .map(|(_, emoji)| *emoji)
}

/// `text` with each emoticon that's a word of its own (between spaces or
/// line ends) as its emoji, outside code. Borrowed when nothing changes.
pub fn convert(text: &str) -> std::borrow::Cow<'_, str> {
    let mut out = String::new();
    let mut copied = 0;
    let mut at = 0;
    while let Some(next) = text[at..].chars().next() {
        if next == '`' {
            at = crate::blocks::past_code(text, at);
            continue;
        }
        // Only where a word starts.
        if next.is_whitespace() || text[..at].ends_with(|c: char| !c.is_whitespace()) {
            at += next.len_utf8();
            continue;
        }
        let end = text[at..]
            .find(char::is_whitespace)
            .map_or(text.len(), |space| at + space);
        if let Some(emoji) = emoji(&text[at..end]) {
            out.push_str(&text[copied..at]);
            out.push_str(emoji);
            copied = end;
            at = end;
        } else {
            at += next.len_utf8();
        }
    }
    if copied == 0 {
        return std::borrow::Cow::Borrowed(text);
    }
    out.push_str(&text[copied..]);
    std::borrow::Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::convert;

    #[test]
    fn emoticons_as_words_of_their_own_become_emoji() {
        assert_eq!(convert("hi :) how are you :D"), "hi 🙂 how are you 😄");
        assert_eq!(convert(":P\n<3 ;)"), "😛\n❤️ 😉");
        assert_eq!(convert("</3 :'( >:("), "💔 😢 😠");
    }

    #[test]
    fn emoticons_inside_words_links_and_code_stay() {
        assert_eq!(convert("see https://x.com/:)"), "see https://x.com/:)");
        assert_eq!(convert("a:)b"), "a:)b");
        assert_eq!(convert("`:)` and :)"), "`:)` and 🙂");
        assert_eq!(convert("`a`:)"), "`a`:)");
        assert_eq!(convert("it`s :)"), "it`s 🙂");
        assert_eq!(convert("```\n:)\n``` :)"), "```\n:)\n``` 🙂");
        assert!(matches!(
            convert("nothing here"),
            std::borrow::Cow::Borrowed(_)
        ));
    }
}
