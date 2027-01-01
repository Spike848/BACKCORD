//! Mermaid Diagrams, in Plugins (`settings/pages/reply_extras_page.rs`): each
//! `mermaid` code block of the messages loaded is drawn as a picture under
//! its message. BACKCORD has no mermaid of its own: the block's code goes
//! to mermaid.ink, or the server set, in the address of the picture asked
//! for, with no cookie or account (`plugin_fetch`). The pictures are kept
//! while BACKCORD runs, the last [`KEPT`] of them.

use std::{
    cell::RefCell,
    collections::VecDeque,
    hash::{Hash, Hasher},
    sync::Arc,
};

use backcord_core::chat::ChatMessage;
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Element, Task,
    widget::{image::Handle, mouse_area, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    ctx::Ctx,
    layout::Prefs,
    reply_extras::{Event, Frame},
    settings::reply_extras_page::{self as plugins, ReplyExtras},
};

/// The server that draws unless another is set.
pub const MERMAID_INK: &str = "https://mermaid.ink";
/// How a block starts.
const FENCE: &str = "```mermaid";
/// The longest code drawn, the most diagrams kept, the most asked for at
/// once, and the widest and tallest one shows.
const LONGEST: usize = 6000;
const KEPT: usize = 24;
const AT_ONCE: usize = 4;
const WIDEST: f32 = 520.0;
const TALLEST: f32 = 640.0;
/// How many times one that wasn't drawn is asked for again, and how long
/// after the first time; twice as long after each.
const TRIES: u8 = 4;
const AGAIN: std::time::Duration = std::time::Duration::from_secs(60);
/// The largest side of a picture taken.
const SIDE: u32 = 4096;

enum Diagram {
    /// On its way, after this many that failed.
    Asking(u8),
    Drawn {
        picture: Handle,
        width: u32,
        height: u32,
        /// The picture's address, which a click opens.
        address: String,
    },
    /// Why, when, and how many times it failed.
    Failed(String, std::time::Instant, u8),
}

impl Diagram {
    /// Whether one that failed is to be asked for again.
    fn due(&self) -> bool {
        matches!(self, Diagram::Failed(_, at, times)
            if *times <= TRIES && at.elapsed() >= AGAIN * (1 << (times - 1)))
    }
}

#[derive(Default)]
struct Diagrams {
    /// By the key of server, look and code, oldest first.
    known: VecDeque<(u64, Diagram)>,
    /// What the messages loaded were when they were last read for blocks.
    read: u64,
    /// The server's address is being typed: nothing is asked of one half
    /// written.
    held: bool,
}

thread_local! {
    static DIAGRAMS: RefCell<Diagrams> = RefCell::default();
}

/// Holds what's asked for while the server's address is typed, or lets it go.
pub fn hold(held: bool) {
    DIAGRAMS.with_borrow_mut(|diagrams| diagrams.held = held);
}

/// The `mermaid` blocks' code in a message's text, each trimmed.
pub fn blocks(body: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut rest = body;
    while let Some(at) = find_fence(rest) {
        let after = &rest[at + FENCE.len()..];
        // The language ends its line.
        let Some(line_end) = after.find('\n') else {
            break;
        };
        if !after[..line_end].trim().is_empty() {
            rest = after;
            continue;
        }
        let code = &after[line_end + 1..];
        let Some(end) = code.find("```") else {
            break;
        };
        let block = code[..end].trim();
        if !block.is_empty() && block.len() <= LONGEST {
            found.push(block);
        }
        rest = &code[end + 3..];
    }
    found
}

fn find_fence(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut from = 0;
    while let Some(at) = text[from..].find("```") {
        let at = from + at;
        let end = at + FENCE.len();
        if bytes.len() >= end && bytes[at..end].eq_ignore_ascii_case(FENCE.as_bytes()) {
            return Some(at);
        }
        from = at + 3;
    }
    None
}

/// Whether a message's text may hold a block, cheaply.
fn may_hold(body: &str) -> bool {
    find_fence(body).is_some()
}

/// The server set, without a slash at its end.
fn server(prefs: &Prefs) -> &str {
    let set = plugins::text_of(prefs, plugins::MERMAID_SERVER).trim();
    if set.is_empty() { MERMAID_INK } else { set }.trim_end_matches('/')
}

fn light(prefs: &Prefs) -> bool {
    plugins::text_of(prefs, plugins::MERMAID_LOOK) == "light"
}

fn key(prefs: &Prefs, code: &str) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    server(prefs).hash(&mut hasher);
    light(prefs).hash(&mut hasher);
    code.hash(&mut hasher);
    hasher.finish()
}

/// `bytes` in base64's alphabet for addresses, padded.
fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let group = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let bits = u32::from(group[0]) << 16 | u32::from(group[1]) << 8 | u32::from(group[2]);
        for (place, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if place <= chunk.len() {
                out.push(char::from(LETTERS[(bits >> shift & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The address of `code`'s picture on `server`, as mermaid.ink takes it.
pub fn address(server: &str, light: bool, code: &str) -> String {
    let look = if light {
        "theme=default&bgColor=!white"
    } else {
        "theme=dark&bgColor=1e1f22"
    };
    format!("{server}/img/{}?type=png&{look}", base64(code.as_bytes()))
}

fn picture(bytes: &[u8]) -> Result<Frame, String> {
    let unread = || "The server's answer isn't a picture.".to_owned();
    let picture = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .map_err(|_| unread())?
        .into_rgba8();
    if picture.width() == 0 || picture.width() > SIDE || picture.height() > SIDE {
        return Err(unread());
    }
    Ok(Frame {
        width: picture.width(),
        height: picture.height(),
        rgba: picture.into_raw(),
    })
}

/// Of the blocks' `codes` and their keys, the newest first, the ones to ask
/// for now, noted as asked for: at most [`AT_ONCE`] on their way, and only
/// among the newest [`KEPT`] diagrams, so none of those is let go for
/// another and asked for again.
fn choose<'a>(
    diagrams: &mut Diagrams,
    asking: usize,
    codes: impl Iterator<Item = (u64, &'a str)>,
) -> Vec<(u64, &'a str)> {
    let mut wanted: Vec<(u64, &str)> = Vec::new();
    // The diagrams to keep: the newest, each once.
    let mut shown: Vec<u64> = Vec::new();
    for (key, code) in codes {
        if asking + wanted.len() >= AT_ONCE {
            // Read again once these came.
            diagrams.read = 0;
            break;
        }
        if !shown.contains(&key) {
            if shown.len() >= KEPT {
                break;
            }
            shown.push(key);
        }
        let known = diagrams.known.iter();
        if known
            .filter(|(_, diagram)| !diagram.due())
            .all(|(known, _)| *known != key)
            && wanted.iter().all(|(known, _)| *known != key)
        {
            wanted.push((key, code));
        }
    }
    for (key, _) in &wanted {
        let failed = diagrams.known.iter().position(|(known, _)| known == key);
        let times = match failed.and_then(|at| diagrams.known.remove(at)) {
            Some((_, Diagram::Failed(_, _, times))) => times,
            _ => 0,
        };
        if diagrams.known.len() >= KEPT {
            // The oldest of those not kept: there's one, as fewer than
            // [KEPT] kept ones are known with this one not yet.
            let old = diagrams
                .known
                .iter()
                .position(|(known, _)| !shown.contains(known))
                .unwrap_or(0);
            diagrams.known.remove(old);
        }
        diagrams.known.push_back((*key, Diagram::Asking(times)));
    }
    wanted
}

/// After the window took in what changed: the blocks of the messages
/// loaded that aren't drawn yet are asked for, a few at a time.
pub fn sync(app: &App) -> Task<Message> {
    let prefs = &app.layout.prefs;
    if !plugins::is_on(prefs, ReplyExtras::Mermaid) {
        return Task::none();
    }
    let lanes = crate::timeline::lanes(app);
    let aside = lanes.aside.map_or(&[][..], |aside| &aside.messages[..]);
    let messages = || lanes.timeline.messages.iter().chain(aside);
    // Read again only when a message came, went or changed, or a setting.
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    key(prefs, "").hash(&mut hasher);
    for message in messages() {
        Arc::as_ptr(message).hash(&mut hasher);
    }
    let read = hasher.finish();
    let wanted: Vec<(u64, String)> = DIAGRAMS.with_borrow_mut(|diagrams| {
        // Some are still on their way: what's left is asked for after.
        let asking = diagrams
            .known
            .iter()
            .filter(|(_, diagram)| matches!(diagram, Diagram::Asking(_)))
            .count();
        let due = diagrams.known.iter().any(|(_, diagram)| diagram.due());
        if diagrams.held || diagrams.read == read && asking == 0 && !due {
            return Vec::new();
        }
        diagrams.read = read;
        // The newest first: they're the ones in view.
        let codes = messages()
            .rev()
            .filter(|message| may_hold(&message.body))
            .flat_map(|message| blocks(&message.body))
            .map(|code| (key(prefs, code), code));
        choose(diagrams, asking, codes)
            .into_iter()
            .map(|(key, code)| (key, address(server(prefs), light(prefs), code)))
            .collect()
    });
    Task::batch(wanted.into_iter().map(|(key, address)| {
        let asked = address.clone();
        Task::perform(
            async move {
                let bytes = backcord_core::backcord_discord::plugin_fetch::get(asked).await?;
                tokio::task::spawn_blocking(move || picture(&bytes))
                    .await
                    .unwrap_or_else(|_| Err("The diagram couldn't be drawn.".to_owned()))
            },
            move |came| Message::ReplyExtras(Event::Diagram(key, address, came)),
        )
    }))
}

/// A diagram's picture came, or why not.
pub fn came(key: u64, address: String, came: Result<Frame, String>) {
    DIAGRAMS.with_borrow_mut(|diagrams| {
        let Some((_, diagram)) = diagrams.known.iter_mut().find(|(known, _)| *known == key) else {
            return;
        };
        *diagram = match came {
            Ok(frame) => Diagram::Drawn {
                picture: crate::paint::straight_handle(frame.width, frame.height, frame.rgba),
                width: frame.width,
                height: frame.height,
                address,
            },
            Err(error) => {
                let before = match diagram {
                    Diagram::Asking(times) => *times,
                    _ => 0,
                };
                Diagram::Failed(error, std::time::Instant::now(), before + 1)
            }
        };
    });
}

/// Under a message's text: its blocks' diagrams, as far as they came.
pub fn under<'a>(ctx: Ctx<'a>, message: &ChatMessage) -> Vec<Element<'a, Message>> {
    let prefs = &ctx.layout.prefs;
    if !plugins::is_on(prefs, ReplyExtras::Mermaid) || !may_hold(&message.body) {
        return Vec::new();
    }
    let theme = ctx.look.theme;
    let small =
        |words: String| -> Element<'a, Message> { text(words).size(13).color(theme.muted).into() };
    DIAGRAMS.with_borrow(|diagrams| {
        blocks(&message.body)
            .into_iter()
            .filter_map(|code| {
                let key = key(prefs, code);
                let (_, diagram) = diagrams.known.iter().find(|(known, _)| *known == key)?;
                Some(match diagram {
                    Diagram::Asking(_) => small(tr("Drawing the diagram...").to_owned()),
                    Diagram::Failed(error, ..) => {
                        small(t(format!("Diagram not drawn: {}", t(error.clone()))))
                    }
                    Diagram::Drawn {
                        picture,
                        width,
                        height,
                        address,
                    } => {
                        #[expect(clippy::cast_precision_loss, reason = "a picture's sides")]
                        let (wide, tall) = (*width as f32, *height as f32);
                        let scale = (WIDEST / wide).min(TALLEST / tall).min(1.0);
                        mouse_area(
                            iced::widget::image(picture.clone())
                                .width(wide * scale)
                                .height(tall * scale),
                        )
                        .interaction(iced::mouse::Interaction::Pointer)
                        .on_press(Message::Link(address.clone(), iced::Point::ORIGIN))
                        .by_keys(tr("Image"), theme.text)
                    }
                })
            })
            .collect()
    })
}

/// How many diagrams are known, and how many of them drawn, for the tests.
#[cfg(test)]
pub fn counts() -> (usize, usize) {
    DIAGRAMS.with_borrow(|diagrams| {
        (
            diagrams.known.len(),
            diagrams
                .known
                .iter()
                .filter(|(_, diagram)| matches!(diagram, Diagram::Drawn { .. }))
                .count(),
        )
    })
}

/// The keys of the diagrams being asked for, for the tests.
#[cfg(test)]
pub fn asking() -> Vec<u64> {
    DIAGRAMS.with_borrow(|diagrams| {
        diagrams
            .known
            .iter()
            .filter(|(_, diagram)| matches!(diagram, Diagram::Asking(_)))
            .map(|(key, _)| *key)
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mermaid_blocks_are_found_and_others_left() {
        let body = "look:\n```mermaid\ngraph TD\n  A-->B\n```\nand\n```rust\nfn x() {}\n```\n```Mermaid\npie\n \"a\": 1\n```";
        assert_eq!(blocks(body), ["graph TD\n  A-->B", "pie\n \"a\": 1"]);
        assert!(blocks("```mermaids\nx\n```").is_empty());
        assert!(blocks("```mermaid\nnever closed").is_empty());
        assert!(blocks("```mermaid\n\n```").is_empty());
        assert!(!may_hold("no code here") && may_hold(body));
    }

    /// On the CPU, which the tests draw with, a picture is BGRA.
    #[test]
    fn a_diagram_keeps_its_colours() {
        DIAGRAMS.with_borrow_mut(|diagrams| diagrams.known.push_back((7, Diagram::Asking(0))));
        let frame = Frame {
            width: 1,
            height: 1,
            rgba: vec![255, 0, 0, 255],
        };
        came(7, String::new(), Ok(frame));
        DIAGRAMS.with_borrow(|diagrams| {
            let Some((
                _,
                Diagram::Drawn {
                    picture: Handle::Rgba { pixels, .. },
                    ..
                },
            )) = diagrams.known.back()
            else {
                panic!("not drawn");
            };
            assert_eq!(&pixels[..], &[0, 0, 255, 255]);
        });
    }

    #[test]
    fn a_diagrams_address_carries_its_code() {
        assert_eq!(base64(b"a"), "YQ==");
        assert_eq!(base64(b"ab"), "YWI=");
        assert_eq!(base64(b"abc"), "YWJj");
        assert_eq!(base64(b"\xfb\xff"), "-_8=");
        assert_eq!(
            address(MERMAID_INK, false, "graph TD\nA-->B"),
            "https://mermaid.ink/img/Z3JhcGggVEQKQS0tPkI=?type=png&theme=dark&bgColor=1e1f22"
        );
        assert!(
            address("https://my.example", true, "x")
                .starts_with("https://my.example/img/eA==?type=png&theme=default")
        );
    }

    /// With more blocks than are kept, only the newest [KEPT] are asked
    /// for, each once, and none of them is let go for another.
    #[test]
    fn more_blocks_than_kept_are_asked_for_once() {
        let codes: Vec<(u64, String)> = (0..KEPT as u64 + 10)
            .map(|key| (key, key.to_string()))
            .collect();
        let mut diagrams = Diagrams::default();
        let mut asked = Vec::new();
        for _ in 0..100 {
            let wanted = choose(
                &mut diagrams,
                0,
                codes.iter().map(|(key, code)| (*key, code.as_str())),
            );
            if wanted.is_empty() {
                break;
            }
            asked.extend(wanted.iter().map(|(key, _)| *key));
            // Each answer comes before the next read.
            for (_, diagram) in &mut diagrams.known {
                *diagram = Diagram::Failed(String::new(), std::time::Instant::now(), 1);
            }
        }
        asked.sort_unstable();
        assert_eq!(asked, (0..KEPT as u64).collect::<Vec<_>>());
        assert_eq!(diagrams.known.len(), KEPT);
    }

    #[test]
    fn only_a_png_is_a_picture() {
        assert!(picture(b"<html>").is_err());
        let mut png = Vec::new();
        image::ImageEncoder::write_image(
            image::codecs::png::PngEncoder::new(&mut png),
            &[0, 0, 0, 255, 255, 255, 255, 255],
            2,
            1,
            image::ExtendedColorType::Rgba8,
        )
        .expect("a PNG");
        let read = picture(&png).expect("read");
        assert_eq!((read.width, read.height, read.rgba.len()), (2, 1, 8));
    }

    #[test]
    fn a_diagram_that_failed_is_asked_for_again_later_and_not_for_ever() {
        let mut diagrams = Diagrams::default();
        let asked = |diagrams: &mut Diagrams| choose(diagrams, 0, [(7, "pie")].into_iter()).len();
        assert_eq!(asked(&mut diagrams), 1);
        let Some(long_ago) = std::time::Instant::now().checked_sub(AGAIN * 2) else {
            return;
        };
        diagrams.known[0].1 = Diagram::Failed("no".into(), std::time::Instant::now(), 1);
        assert_eq!(asked(&mut diagrams), 0, "not at once");
        diagrams.known[0].1 = Diagram::Failed("no".into(), long_ago, 1);
        assert_eq!(asked(&mut diagrams), 1);
        assert_eq!(diagrams.known.len(), 1);
        assert!(matches!(diagrams.known[0].1, Diagram::Asking(1)));
        diagrams.known[0].1 = Diagram::Failed("no".into(), long_ago, TRIES + 1);
        assert_eq!(asked(&mut diagrams), 0, "given up");
    }
}
