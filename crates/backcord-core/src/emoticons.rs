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
    let mut code: Option<&str> = None;
    let mut at = 0;
    let bytes = text.as_bytes();
    while at < text.len() {
        // Code spans and blocks, by their run of backticks.
        if bytes[at] == b'`' {
            let run = text[at..].bytes().take_while(|byte| *byte == b'`').count();
            let fence = &text[at..at + run];
            match code {
                Some(open) if open == fence => code = None,
                None => code = Some(fence),
                _ => {}
            }
            at += run;
            continue;
        }
        if code.is_some() || bytes[at].is_ascii_whitespace() {
            at += text[at..].chars().next().map_or(1, char::len_utf8);
            continue;
        }
        // A word: up to the next whitespace.
        let end = text[at..]
            .find(|c: char| c.is_whitespace())
            .map_or(text.len(), |space| at + space);
        let word = &text[at..end];
        if !word.contains('`')
            && let Some(emoji) = emoji(word)
        {
            out.push_str(&text[copied..at]);
            out.push_str(emoji);
            copied = end;
            at = end;
            continue;
        }
        // A word holding a backtick is walked a letter at a time, so its
        // code opens.
        if word.contains('`') {
            at += word.find('`').unwrap_or(word.len());
        } else {
            at = end;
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
        assert_eq!(convert("```\n:)\n``` :)"), "```\n:)\n``` 🙂");
        assert!(matches!(
            convert("nothing here"),
            std::borrow::Cow::Borrowed(_)
        ));
    }
}
