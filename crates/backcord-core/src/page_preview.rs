//! Page Preview (web_extras, `settings/pages/web_extras_page.rs`): what a web page
//! under a link says, read from its HTML as plain words, as a card under
//! the message. iced has no web view to draw a page in, and BACKCORD runs
//! nothing of it: the page is fetched once, with no cookie or account,
//! and only its title, site, description, first paragraphs and its
//! picture are read out of it. No script, style, frame or form is ever
//! run or followed; this module only reads text.

/// The largest page and picture fetched.
pub const PAGE_BYTES: usize = 1024 * 1024;
pub const PICTURE_BYTES: usize = 2 * 1024 * 1024;
/// The most paragraphs kept and the most letters of each, for the panel
/// beside the chat; the first of them, cut shorter, for a message's card.
const PARAGRAPHS: usize = 40;
const LONGEST: usize = 1500;
const IN_CARD: usize = 4;
const LETTERS: usize = 420;
/// The fewest letters a paragraph needs to count: shorter lines are mostly
/// menus and buttons.
const FEWEST: usize = 50;
/// The picture's largest side once made smaller, and the largest read.
const PICTURE_WIDTH: u32 = 400;
const PICTURE_HEIGHT: u32 = 225;
const PICTURE_SIDE: u32 = 6000;

/// What the card shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PagePreview {
    pub title: String,
    pub site: String,
    pub description: String,
    pub paragraphs: Vec<String>,
    /// The page's picture's address, over HTTPS.
    pub picture: Option<String>,
}

impl PagePreview {
    /// The first paragraphs, as long as a card under a message takes.
    pub fn in_card(&self) -> impl Iterator<Item = String> + '_ {
        self.paragraphs
            .iter()
            .take(IN_CARD)
            .map(|paragraph| cut(paragraph, LETTERS))
    }
}

/// Reads the page at `address` out of `html`.
pub fn read(html: &str, address: &str) -> PagePreview {
    let mut preview = PagePreview::default();
    let lower = html.to_ascii_lowercase();
    // The <head>'s title and meta tags.
    if let Some(start) = lower.find("<title")
        && let Some(open_end) = lower[start..].find('>')
        && let Some(end) = lower[start + open_end..].find("</title")
    {
        let from = start + open_end + 1;
        preview.title = clean(&html[from..start + open_end + end]);
    }
    let mut picture = None;
    for tag in tags(html, &lower, "meta") {
        let name = attribute(tag, "property")
            .or_else(|| attribute(tag, "name"))
            .unwrap_or_default()
            .to_ascii_lowercase();
        let Some(content) = attribute(tag, "content") else {
            continue;
        };
        let content = clean(&content);
        match name.as_str() {
            "og:title" | "twitter:title" if preview.title.is_empty() => preview.title = content,
            "og:site_name" => preview.site = content,
            "description" | "og:description" | "twitter:description"
                if preview.description.is_empty() =>
            {
                preview.description = content;
            }
            "og:image" | "og:image:url" | "og:image:secure_url" | "twitter:image"
                if picture.is_none() =>
            {
                picture = Some(content);
            }
            _ => {}
        }
    }
    preview.picture = picture.and_then(|picture| resolve(address, &picture));
    if preview.site.is_empty() {
        host(address)
            .unwrap_or_default()
            .clone_into(&mut preview.site);
    }
    preview.title = cut(&preview.title, 200);
    preview.description = cut(&preview.description, LETTERS);
    preview.paragraphs = paragraphs(html, &lower)
        .into_iter()
        .filter(|paragraph| *paragraph != preview.description)
        .take(PARAGRAPHS)
        .collect();
    preview
}

/// The opening tags named `name` in `html` (`lower` its lower case),
/// each as the text between `<name` and `>`.
fn tags<'a>(html: &'a str, lower: &'a str, name: &'a str) -> impl Iterator<Item = &'a str> + 'a {
    let opening = format!("<{name}");
    let mut at = 0;
    std::iter::from_fn(move || {
        loop {
            let start = at + lower.get(at..)?.find(&opening)?;
            let after = start + opening.len();
            let end = after + lower.get(after..)?.find('>')?;
            at = end + 1;
            // "<meta" but not "<metadata".
            if html[after..].starts_with(|c: char| c.is_whitespace() || c == '/' || c == '>') {
                return Some(&html[after..end]);
            }
        }
    })
}

/// An attribute's value in a tag's text, quoted either way or not at all.
fn attribute(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut at = 0;
    while let Some(found) = lower[at..].find(name) {
        let start = at + found;
        at = start + name.len();
        let before = lower[..start].chars().next_back();
        if before.is_some_and(|c| !c.is_whitespace()) {
            continue;
        }
        let rest = tag[at..].trim_start();
        let Some(rest) = rest.strip_prefix('=') else {
            continue;
        };
        let rest = rest.trim_start();
        let value = match rest.chars().next() {
            Some(quote @ ('"' | '\'')) => rest[1..].split(quote).next().unwrap_or(""),
            _ => rest
                .split(|c: char| c.is_whitespace() || c == '>')
                .next()
                .unwrap_or(""),
        };
        return Some(value.to_owned());
    }
    None
}

/// The page's readable paragraphs: the words of its paragraphs, headings,
/// list items and quotes, outside scripts, styles and the like, long
/// enough to be more than a menu.
fn paragraphs(html: &str, lower: &str) -> Vec<String> {
    const SKIPPED: [&str; 8] = [
        "script", "style", "noscript", "template", "svg", "head", "nav", "footer",
    ];
    const BLOCKS: [&str; 9] = [
        "p",
        "h1",
        "h2",
        "h3",
        "li",
        "blockquote",
        "pre",
        "td",
        "article",
    ];
    let mut found: Vec<String> = Vec::new();
    let mut words = String::new();
    let mut skipping: Option<&str> = None;
    let mut at = 0;
    let finish = |words: &mut String, found: &mut Vec<String>| {
        let paragraph = clean(words);
        words.clear();
        if paragraph.chars().count() >= FEWEST && !found.contains(&paragraph) {
            found.push(cut(&paragraph, LONGEST));
        }
    };
    while at < html.len() && found.len() < PARAGRAPHS + 1 {
        let Some(open) = lower[at..].find('<').map(|found| at + found) else {
            if skipping.is_none() {
                words.push_str(&html[at..]);
            }
            break;
        };
        if skipping.is_none() {
            words.push_str(&html[at..open]);
        }
        // A comment, to its end.
        if lower[open..].starts_with("<!--") {
            at = lower[open..]
                .find("-->")
                .map_or(html.len(), |end| open + end + 3);
            continue;
        }
        let Some(close) = lower[open..].find('>').map(|found| open + found) else {
            break;
        };
        let inside = &lower[open + 1..close];
        let closing = inside.starts_with('/');
        let name: String = inside
            .trim_start_matches('/')
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect();
        at = close + 1;
        match skipping {
            Some(skipped) => {
                if closing && name == skipped {
                    skipping = None;
                }
            }
            None if !closing && SKIPPED.contains(&name.as_str()) && !inside.ends_with('/') => {
                finish(&mut words, &mut found);
                skipping = SKIPPED.iter().copied().find(|skipped| *skipped == name);
            }
            None if BLOCKS.contains(&name.as_str()) || name == "br" || name == "div" => {
                finish(&mut words, &mut found);
            }
            None => {}
        }
    }
    finish(&mut words, &mut found);
    found.truncate(PARAGRAPHS + 1);
    found
}

/// Text as it reads: entities decoded, tags dropped, space collapsed.
pub fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut in_tag = false;
    while let Some(c) = rest.chars().next() {
        rest = &rest[c.len_utf8()..];
        match c {
            '<' => in_tag = true,
            '>' if in_tag => {
                in_tag = false;
                out.push(' ');
            }
            _ if in_tag => {}
            '&' => {
                let end = rest.bytes().take(11).position(|byte| byte == b';');
                match end.and_then(|end| entity(&rest[..end]).map(|c| (end, c))) {
                    Some((end, decoded)) => {
                        out.push(decoded);
                        rest = &rest[end + 1..];
                    }
                    None => out.push('&'),
                }
            }
            _ => out.push(c),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// An entity's character, without its `&` and `;`.
fn entity(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "ndash" => '–',
        "mdash" => '—',
        "hellip" => '…',
        "laquo" => '«',
        "raquo" => '»',
        "rsquo" => '’',
        "lsquo" => '‘',
        "rdquo" => '”',
        "ldquo" => '“',
        "copy" => '©',
        _ => {
            let number = name.strip_prefix('#')?;
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => number.parse().ok()?,
            };
            char::from_u32(code)?
        }
    })
}

/// `text` to at most `letters`, with an ellipsis where it's cut.
fn cut(text: &str, letters: usize) -> String {
    if text.chars().count() <= letters {
        return text.to_owned();
    }
    let mut kept: String = text.chars().take(letters).collect();
    kept.push('…');
    kept
}

/// An address's host, without `www.`.
pub fn host(address: &str) -> Option<&str> {
    let rest = address.split_once("://")?.1;
    let host = rest.split(['/', '?', '#']).next()?;
    let host = host.rsplit('@').next()?;
    Some(host.strip_prefix("www.").unwrap_or(host))
}

/// `link` read on the page at `base`, kept only over HTTPS.
pub fn resolve(base: &str, link: &str) -> Option<String> {
    let link = link.trim();
    let resolved = if link.starts_with("https://") || link.starts_with("http://") {
        link.to_owned()
    } else if let Some(rest) = link.strip_prefix("//") {
        format!("https://{rest}")
    } else {
        let (scheme, rest) = base.split_once("://")?;
        let origin_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let origin = format!("{scheme}://{}", &rest[..origin_end]);
        if link.starts_with('/') {
            format!("{origin}{link}")
        } else {
            let path = rest[origin_end..].split(['?', '#']).next().unwrap_or("");
            let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
            format!("{origin}{folder}/{link}")
        }
    };
    resolved.starts_with("https://").then_some(resolved)
}

/// A link's page can be previewed: a web address that isn't Discord's
/// own, nor a picture, a video or a file Discord already shows.
pub fn previewable(link: &str) -> bool {
    let Some(host) = host(link) else {
        return false;
    };
    let lower = link.to_ascii_lowercase();
    let path = lower.split(['?', '#']).next().unwrap_or(&lower);
    let media = [
        ".png", ".jpg", ".jpeg", ".gif", ".webp", ".mp4", ".webm", ".mov", ".mp3", ".ogg", ".zip",
        ".pdf", ".exe",
    ];
    (lower.starts_with("https://") || lower.starts_with("http://"))
        && !host.is_empty()
        && ![
            "discord.com",
            "discord.gg",
            "discordapp.com",
            "cdn.discordapp.com",
            "media.discordapp.net",
        ]
        .iter()
        .any(|discord| host == *discord || host.ends_with(&format!(".{discord}")))
        && !media.iter().any(|ending| path.ends_with(ending))
}

/// A page's picture, made at most [`PICTURE_WIDTH`] by
/// [`PICTURE_HEIGHT`]: its width, height and RGBA pixels.
pub fn picture(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(PICTURE_SIDE);
    limits.max_image_height = Some(PICTURE_SIDE);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader.decode().ok()?;
    let small = decoded.thumbnail(PICTURE_WIDTH, PICTURE_HEIGHT).to_rgba8();
    Some((small.width(), small.height(), small.into_raw()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = r#"<!doctype html><html><head>
        <title>Rust &amp; Friends — A Blog</title>
        <meta name="description" content="All about &quot;Rust&quot;.">
        <meta property="og:site_name" content='The Blog'>
        <meta property="og:image" content="/pics/cover.png">
        <metadata name="description" content="not a meta">
        <script>document.write("<p>never shown, not run, a very long paragraph that would count</p>")</script>
        <style>p { color: red }</style>
      </head><body>
        <nav><a href="/">Home</a> <a href="/about">About this blog and its many many friends</a></nav>
        <h1>Rust &amp; Friends</h1>
        <p>This is the first paragraph, which is long enough to be read as one of the page's own.</p>
        <!-- <p>A comment holds a paragraph that is long enough to count but never shows.</p> -->
        <p>Short.</p>
        <div><p>Second paragraph: with <b>bold</b> words, &#8220;quotes&#8221; and &#x2014; dashes, long enough.</p></div>
        <script src="x.js"></script>
      </body></html>"#;

    #[test]
    fn a_page_reads_as_its_title_site_description_and_paragraphs() {
        let preview = read(PAGE, "https://blog.example.com/posts/1?x=2");
        assert_eq!(preview.title, "Rust & Friends — A Blog");
        assert_eq!(preview.site, "The Blog");
        assert_eq!(preview.description, "All about \"Rust\".");
        assert_eq!(
            preview.picture.as_deref(),
            Some("https://blog.example.com/pics/cover.png")
        );
        assert_eq!(
            preview.paragraphs,
            [
                "This is the first paragraph, which is long enough to be read as one of the page's own.",
                "Second paragraph: with bold words, \u{201c}quotes\u{201d} and \u{2014} dashes, long enough.",
            ]
        );
        assert!(
            !format!("{preview:?}").contains("never shown"),
            "no script's text"
        );
        assert!(!format!("{preview:?}").contains("comment"));
    }

    /// The panel beside the chat has more to read than a message's card.
    #[test]
    fn a_long_page_is_kept_longer_than_its_card_shows() {
        // Each its own: a paragraph said twice is kept once.
        let words = "word ".repeat(200);
        let html: Vec<String> = (0..60).map(|n| format!("<p>{n} {words}</p>")).collect();
        let html = html.concat();
        let preview = read(&html, "https://a.io/");
        assert_eq!(preview.paragraphs.len(), PARAGRAPHS);
        assert!(preview.paragraphs[0].chars().count() > LETTERS);
        let card: Vec<String> = preview.in_card().collect();
        assert_eq!(card.len(), IN_CARD);
        assert!(card.iter().all(|cut| cut.chars().count() == LETTERS + 1));
    }

    #[test]
    fn a_bare_page_falls_back_to_its_host() {
        let preview = read("<p>hi</p>", "https://www.example.org/a");
        assert_eq!(preview.site, "example.org");
        assert_eq!(preview.title, "");
        assert!(preview.paragraphs.is_empty());
        let titled = read(
            "<meta property=og:title content=Plain><title></title>",
            "https://x.io/",
        );
        assert_eq!(titled.title, "Plain");
    }

    #[test]
    fn links_resolve_against_the_page_and_keep_to_https() {
        let base = "https://a.io/x/y.html?q=1";
        assert_eq!(
            resolve(base, "z.png").as_deref(),
            Some("https://a.io/x/z.png")
        );
        assert_eq!(
            resolve(base, "/z.png").as_deref(),
            Some("https://a.io/z.png")
        );
        assert_eq!(
            resolve(base, "//cdn.io/z.png").as_deref(),
            Some("https://cdn.io/z.png")
        );
        assert_eq!(resolve(base, "http://b.io/z.png"), None);
        assert_eq!(resolve("http://a.io/", "z.png"), None);
    }

    #[test]
    fn which_links_are_previewed() {
        assert!(previewable("https://example.com/article"));
        assert!(previewable("http://example.com/"));
        assert!(!previewable("https://discord.com/channels/1/2"));
        assert!(!previewable(
            "https://cdn.discordapp.com/attachments/1/2/a.png"
        ));
        assert!(!previewable("https://example.com/cat.PNG?size=2"));
        assert!(!previewable("ftp://example.com/"));
        assert!(!previewable("example.com"));
    }

    #[test]
    fn text_is_cleaned_and_cut() {
        assert_eq!(
            clean("  a&amp;b &lt;c&gt;  &#65;&#x42; &bogus; & d "),
            "a&b <c> AB &bogus; & d"
        );
        assert_eq!(clean("x<b>y</b>z"), "x y z");
        assert_eq!(cut("abcdef", 3), "abc…");
        assert_eq!(cut("abc", 3), "abc");
        assert_eq!(
            attribute(r#" name="a" content = 'b c' "#, "content").as_deref(),
            Some("b c")
        );
        assert_eq!(
            attribute(" data-content=x content=y", "content").as_deref(),
            Some("y")
        );
    }

    #[test]
    fn pictures_are_made_small() {
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(800, 450, image::Rgba([1, 2, 3, 255]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let (width, height, rgba) = picture(&png).unwrap();
        assert_eq!((width, height), (400, 225));
        assert_eq!(rgba.len(), 400 * 225 * 4);
        assert!(picture(b"not a picture").is_none());
    }
}
