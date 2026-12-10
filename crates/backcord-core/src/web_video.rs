//! Videos of YouTube, TikTok and Instagram played in their message's card,
//! as Discord's client plays them: the site's own embedded player, in a
//! web page of BACKCORD's own that holds it in a frame, shown by the
//! desktop's web view over the card's picture (`backcord-iced`'s
//! `web_video.rs`). This module only works out, from a card's link, which
//! player to show; every address it gives is built from the video's
//! checked id, so nothing else from a message reaches the web view.

/// The site a video is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Site {
    YouTube,
    TikTok,
    /// A post (`p`, also IGTV's `tv`) or a reel.
    Instagram {
        reel: bool,
    },
}

/// A video whose site's player can show in a card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebVideo {
    pub site: Site,
    /// YouTube's 11 characters, TikTok's number, Instagram's short code.
    pub id: String,
    /// Where to start, in whole seconds: YouTube's `t=` or `start=`.
    pub start: u64,
}

impl WebVideo {
    /// The video a card's link leads to; none for another site's, or for a
    /// short link (`vm.tiktok.com`) whose video only its site knows.
    pub fn of(url: &str) -> Option<Self> {
        let (host, path, rest) = split(url)?;
        let (site, id) = match host {
            "youtu.be" | "youtube.com" | "music.youtube.com" | "youtube-nocookie.com" => {
                (Site::YouTube, youtube_id(host, path, rest)?)
            }
            "tiktok.com" => (Site::TikTok, tiktok_id(path)?),
            "instagram.com" | "instagr.am" => {
                let (reel, id) = instagram_id(path)?;
                (Site::Instagram { reel }, id)
            }
            _ => return None,
        };
        let start = match site {
            Site::YouTube => start_seconds(rest).unwrap_or(0),
            _ => 0,
        };
        Some(Self {
            site,
            id: id.to_owned(),
            start,
        })
    }

    /// The video of a card's link, starting where it says, or else where a
    /// link to the same video in the message's `body` says, as a YouTube
    /// link's card shows the link's page without its time.
    pub fn in_message(url: &str, body: &str) -> Option<Self> {
        let mut video = Self::of(url)?;
        if video.start == 0 && video.site == Site::YouTube {
            video.start = body
                .split(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '(' | ')'))
                .filter_map(Self::of)
                .find(|other| other.site == video.site && other.id == video.id)
                .map_or(0, |other| other.start);
        }
        Some(video)
    }

    /// The site's embedded player, as Discord's client frames it: playing
    /// at once, with sound, from the start asked.
    pub fn player(&self) -> String {
        self.player_on(crate::mp5_invidious::host().as_deref())
    }

    /// [`Self::player`], a YouTube video's on the Invidious instance
    /// `invidious` when Invidious Embeds has one (`mp5_invidious.rs`).
    pub fn player_on(&self, invidious: Option<&str>) -> String {
        let id = &self.id;
        if let (Site::YouTube, Some(host)) = (self.site, invidious) {
            return if self.start > 0 {
                format!("https://{host}/embed/{id}?autoplay=1&start={}", self.start)
            } else {
                format!("https://{host}/embed/{id}?autoplay=1")
            };
        }
        match self.site {
            Site::YouTube if self.start > 0 => format!(
                "https://www.youtube.com/embed/{id}?autoplay=1&start={}",
                self.start
            ),
            Site::YouTube => format!("https://www.youtube.com/embed/{id}?autoplay=1"),
            Site::TikTok => format!("https://www.tiktok.com/player/v1/{id}?autoplay=1&rel=0"),
            Site::Instagram { reel: true } => format!("https://www.instagram.com/reel/{id}/embed/"),
            Site::Instagram { reel: false } => format!("https://www.instagram.com/p/{id}/embed/"),
        }
    }

    /// The video's own page, which opens in the browser where it can't
    /// play in its card.
    pub fn page(&self) -> String {
        let id = &self.id;
        match self.site {
            Site::YouTube if self.start > 0 => {
                format!("https://www.youtube.com/watch?v={id}&t={}s", self.start)
            }
            Site::YouTube => format!("https://www.youtube.com/watch?v={id}"),
            Site::TikTok => format!("https://www.tiktok.com/embed/v2/{id}"),
            Site::Instagram { reel: true } => format!("https://www.instagram.com/reel/{id}/"),
            Site::Instagram { reel: false } => format!("https://www.instagram.com/p/{id}/"),
        }
    }

    /// The page the web view opens: the player alone, in a frame filling
    /// it, allowed to play with sound and to go full screen, as Discord's
    /// client frames it. A frame, rather than the player opened as the
    /// page, gives the site the referrer its embeds ask for. TikTok's
    /// player starts muted, and no address of it starts with sound (its
    /// `player/v1` takes `force_muted` alone): the page asks it for sound
    /// through its messages as it's ready, as its embed's own page lets a
    /// site do.
    pub fn frame_page(&self) -> String {
        let script = match self.site {
            Site::TikTok => TIKTOK_SOUND,
            _ => "",
        };
        // YouTube Ad Block: where the video plays when YouTube won't.
        let elsewhere = crate::mr2_youtube::page_script(self);
        format!(
            "<!DOCTYPE html><html><head><meta charset=\"utf-8\">\
             <meta name=\"referrer\" content=\"strict-origin-when-cross-origin\">\
             <style>html,body{{margin:0;height:100%;overflow:hidden;background:#000}}\
             iframe{{border:0;width:100%;height:100%;display:block}}</style></head><body>\
             <iframe src=\"{}\" allow=\"autoplay; encrypted-media; fullscreen; picture-in-picture\" \
             allowfullscreen referrerpolicy=\"strict-origin-when-cross-origin\"></iframe>\
             {script}{elsewhere}</body></html>",
            self.player()
        )
    }
}

/// Asks TikTok's player for sound with its `unMute` message
/// (developers.tiktok.com/doc/embed-player) as it's ready and as it first
/// plays, once each: the sound then stays as the player's own button
/// leaves it.
const TIKTOK_SOUND: &str = "<script>(()=>{let ready=false,playing=false;\
     addEventListener('message',e=>{let d=e.data;\
     if(typeof d==='string'){try{d=JSON.parse(d)}catch(_){return}}\
     if(!d||!d['x-tiktok-player'])return;\
     if(d.type==='onPlayerReady'&&!ready)ready=true;\
     else if(d.type==='onStateChange'&&d.value===1&&!playing)playing=true;\
     else return;\
     e.source.postMessage({type:'unMute','x-tiktok-player':true},'*')})})()</script>";

/// A link's host (lower case, without `www.` or `m.`), its path, and what
/// follows the path.
fn split(url: &str) -> Option<(&'static str, &str, &str)> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, rest) = rest.split_at(end);
    let host = host.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    let host = host.strip_prefix("m.").unwrap_or(host);
    // The hosts this module knows, as static names, so the match above
    // doesn't hold on to the lowered copy.
    let host = [
        "youtu.be",
        "youtube.com",
        "music.youtube.com",
        "youtube-nocookie.com",
        "tiktok.com",
        "instagram.com",
        "instagr.am",
    ]
    .into_iter()
    .find(|known| *known == host)?;
    let path_end = rest.find(['?', '#']).unwrap_or(rest.len());
    let (path, rest) = rest.split_at(path_end);
    Some((host, path, rest))
}

/// A YouTube video's id: a watch page's `v=`, a youtu.be link's path, or
/// an embed, Shorts, live or old `/v/` path.
fn youtube_id<'a>(host: &str, path: &'a str, rest: &'a str) -> Option<&'a str> {
    let id = if host == "youtu.be" {
        path.trim_start_matches('/').split('/').next()
    } else {
        match path.trim_matches('/').split_once('/') {
            Some(("embed" | "shorts" | "live" | "v" | "e", id)) => id.split('/').next(),
            None if path.trim_matches('/') == "watch" => parameter(rest, "v"),
            _ => None,
        }
    }?;
    (id.len() == 11
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'))
    .then_some(id)
}

/// A TikTok video's number: `/@name/video/ID`, `/v/ID.html`, or an embed's
/// `/embed/v2/ID` or `/player/v1/ID`. A photo post isn't a video, and a
/// short link (`/t/...` or `vm.tiktok.com`) names none until followed.
fn tiktok_id(path: &str) -> Option<&str> {
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    let id = match parts.as_slice() {
        [user, "video", id, ..] if user.starts_with('@') => *id,
        ["v", id] => id.strip_suffix(".html").unwrap_or(id),
        ["embed", "v2", id] | ["embed", id] | ["player", "v1", id] => *id,
        _ => return None,
    };
    (!id.is_empty() && id.len() <= 24 && id.bytes().all(|byte| byte.is_ascii_digit())).then_some(id)
}

/// An Instagram post's or reel's short code, and whether it's a reel:
/// `/p/CODE`, `/reel/CODE`, `/reels/CODE` or `/tv/CODE`, also after a
/// profile's name.
fn instagram_id(path: &str) -> Option<(bool, &str)> {
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    let (kind, id) = match parts.as_slice() {
        [kind, id, ..] if matches!(*kind, "p" | "reel" | "reels" | "tv") => (*kind, *id),
        [_, kind, id, ..] if matches!(*kind, "p" | "reel" | "reels" | "tv") => (*kind, *id),
        _ => return None,
    };
    (id.len() >= 5
        && id.len() <= 64
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'))
    .then_some((matches!(kind, "reel" | "reels"), id))
}

/// Where a link starts its video, in seconds: its `t=` or `start=`, in
/// its query or after its `#`, as seconds (`90`, `90s`) or hours,
/// minutes and seconds (`1h2m3s`).
fn start_seconds(rest: &str) -> Option<u64> {
    let time = parameter(rest, "t").or_else(|| parameter(rest, "start"))?;
    let mut seconds = 0u64;
    let mut number = String::new();
    for c in time.chars() {
        let unit = match c {
            '0'..='9' => {
                number.push(c);
                continue;
            }
            'h' => 3600,
            'm' => 60,
            's' => 1,
            _ => return None,
        };
        seconds = seconds.checked_add(number.parse::<u64>().ok()?.checked_mul(unit)?)?;
        number.clear();
    }
    if !number.is_empty() {
        seconds = seconds.checked_add(number.parse::<u64>().ok()?)?;
    }
    (seconds > 0).then_some(seconds)
}

/// A query's or fragment's `name=` value, from the text after a URL's path.
fn parameter<'a>(rest: &'a str, name: &str) -> Option<&'a str> {
    rest.split(['?', '#', '&'])
        .filter_map(|pair| pair.split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value)
        .filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "dQw4w9WgXcQ";

    fn youtube(url: &str) -> Option<String> {
        WebVideo::of(url)
            .filter(|video| video.site == Site::YouTube)
            .map(|video| video.id)
    }

    #[test]
    fn invidious_embeds_plays_youtube_alone_on_the_instance() {
        let video = WebVideo::of("https://youtu.be/dQw4w9WgXcQ?t=90").unwrap();
        assert_eq!(
            video.player_on(Some("yewtu.be")),
            "https://yewtu.be/embed/dQw4w9WgXcQ?autoplay=1&start=90"
        );
        assert_eq!(
            video.player_on(None),
            "https://www.youtube.com/embed/dQw4w9WgXcQ?autoplay=1&start=90"
        );
        let short = WebVideo::of("https://www.youtube.com/shorts/dQw4w9WgXcQ").unwrap();
        assert_eq!(
            short.player_on(Some("inv.example.org")),
            "https://inv.example.org/embed/dQw4w9WgXcQ?autoplay=1"
        );
        let tiktok = WebVideo::of("https://www.tiktok.com/@a/video/7234567890123456789").unwrap();
        assert_eq!(tiktok.player_on(Some("yewtu.be")), tiktok.player_on(None));
    }

    #[test]
    fn every_kind_of_youtube_link_gives_its_video() {
        for url in [
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://youtube.com/watch?feature=share&v=dQw4w9WgXcQ&t=5",
            "http://m.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://music.youtube.com/watch?v=dQw4w9WgXcQ&list=RD",
            "https://youtu.be/dQw4w9WgXcQ",
            "https://youtu.be/dQw4w9WgXcQ?si=abc&t=42",
            "https://www.youtube.com/embed/dQw4w9WgXcQ",
            "https://www.youtube.com/embed/dQw4w9WgXcQ?start=30",
            "https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ",
            "https://www.youtube.com/shorts/dQw4w9WgXcQ",
            "https://www.youtube.com/live/dQw4w9WgXcQ?feature=shared",
            "https://WWW.YouTube.com/watch?v=dQw4w9WgXcQ",
        ] {
            assert_eq!(youtube(url).as_deref(), Some(ID), "{url}");
        }
    }

    #[test]
    fn other_links_give_no_video() {
        for url in [
            "https://www.youtube.com/",
            "https://www.youtube.com/@channel",
            "https://www.youtube.com/playlist?list=PL123",
            "https://www.youtube.com/watch?v=short",
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ;rm",
            "https://youtu.be/",
            "https://notyoutube.com/watch?v=dQw4w9WgXcQ",
            "https://example.com/youtu.be/dQw4w9WgXcQ",
            "https://vimeo.com/123",
            "youtube.com/watch?v=dQw4w9WgXcQ",
            "javascript:alert(1)//youtube.com/watch?v=dQw4w9WgXcQ",
            // TikTok's short links, photos and profiles.
            "https://vm.tiktok.com/ZMabcdef/",
            "https://vt.tiktok.com/ZSabcdef/",
            "https://www.tiktok.com/t/ZTabcdef/",
            "https://www.tiktok.com/@someone/photo/7300000000000000000",
            "https://www.tiktok.com/@someone",
            "https://www.tiktok.com/@someone/video/12ab",
            // Instagram's profiles, stories and other pages.
            "https://www.instagram.com/someone/",
            "https://www.instagram.com/stories/someone/3300000000/",
            "https://www.instagram.com/explore/",
            "https://www.instagram.com/p/a\"b/",
        ] {
            assert_eq!(WebVideo::of(url), None, "{url}");
        }
    }

    #[test]
    fn the_start_comes_from_t_or_start() {
        let at = |url| WebVideo::of(url).map(|video| video.start);
        assert_eq!(at("https://youtu.be/dQw4w9WgXcQ?t=42"), Some(42));
        assert_eq!(at("https://youtu.be/dQw4w9WgXcQ?t=42s"), Some(42));
        assert_eq!(
            at("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=1m30s"),
            Some(90)
        );
        assert_eq!(
            at("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=1h2m3s"),
            Some(3723)
        );
        assert_eq!(
            at("https://www.youtube.com/embed/dQw4w9WgXcQ?start=30"),
            Some(30)
        );
        assert_eq!(
            at("https://www.youtube.com/watch?v=dQw4w9WgXcQ#t=15"),
            Some(15)
        );
        assert_eq!(at("https://www.youtube.com/watch?v=dQw4w9WgXcQ"), Some(0));
        assert_eq!(at("https://youtu.be/dQw4w9WgXcQ?t=soon"), Some(0));
        assert_eq!(
            at("https://youtu.be/dQw4w9WgXcQ?t=99999999999999999999h"),
            Some(0)
        );
    }

    #[test]
    fn a_youtube_cards_video_starts_where_the_messages_link_says() {
        let card = "https://www.youtube.com/watch?v=dQw4w9WgXcQ";
        let video = |body| WebVideo::in_message(card, body).map(|video| video.start);
        assert_eq!(
            video("from here <https://youtu.be/dQw4w9WgXcQ?t=1m5s>"),
            Some(65)
        );
        assert_eq!(video("another https://youtu.be/aaaaaaaaaaa?t=9"), Some(0));
        assert_eq!(
            WebVideo::in_message(
                "https://youtu.be/dQw4w9WgXcQ?t=3",
                "https://youtu.be/dQw4w9WgXcQ?t=9"
            )
            .map(|video| video.start),
            Some(3),
            "the card's own time first"
        );
    }

    #[test]
    fn each_sites_player_is_its_embed() {
        let player = |url| WebVideo::of(url).map(|video| video.player());
        assert_eq!(
            player("https://youtu.be/dQw4w9WgXcQ").as_deref(),
            Some("https://www.youtube.com/embed/dQw4w9WgXcQ?autoplay=1")
        );
        assert_eq!(
            player("https://www.youtube.com/shorts/dQw4w9WgXcQ?t=7").as_deref(),
            Some("https://www.youtube.com/embed/dQw4w9WgXcQ?autoplay=1&start=7")
        );
        assert_eq!(
            player("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=1m").as_deref(),
            Some("https://www.youtube.com/embed/dQw4w9WgXcQ?autoplay=1&start=60")
        );
        for url in [
            "https://www.tiktok.com/@some.one/video/7311111111111111111?is_from_webapp=1",
            "https://tiktok.com/@some_one/video/7311111111111111111/",
            "https://m.tiktok.com/v/7311111111111111111.html",
            "https://www.tiktok.com/embed/v2/7311111111111111111",
            "https://www.tiktok.com/player/v1/7311111111111111111?autoplay=1",
        ] {
            assert_eq!(
                player(url).as_deref(),
                Some("https://www.tiktok.com/player/v1/7311111111111111111?autoplay=1&rel=0"),
                "{url}"
            );
        }
        for (url, embed) in [
            (
                "https://www.instagram.com/p/C1a2B3c4D5e/",
                "https://www.instagram.com/p/C1a2B3c4D5e/embed/",
            ),
            (
                "https://instagram.com/p/C1a2B3c4D5e?igsh=abc",
                "https://www.instagram.com/p/C1a2B3c4D5e/embed/",
            ),
            (
                "https://www.instagram.com/tv/C1a2B3c4D5e/",
                "https://www.instagram.com/p/C1a2B3c4D5e/embed/",
            ),
            (
                "https://www.instagram.com/reel/C1a2B3c4D5e/?utm_source=ig_web_copy_link",
                "https://www.instagram.com/reel/C1a2B3c4D5e/embed/",
            ),
            (
                "https://www.instagram.com/reels/C1a2B3c4D5e/",
                "https://www.instagram.com/reel/C1a2B3c4D5e/embed/",
            ),
            (
                "https://www.instagram.com/someone/reel/C1a2B3c4D5e/",
                "https://www.instagram.com/reel/C1a2B3c4D5e/embed/",
            ),
        ] {
            assert_eq!(player(url).as_deref(), Some(embed), "{url}");
        }
    }

    #[test]
    fn the_frame_page_holds_only_the_checked_player() {
        let video = WebVideo::of("https://youtu.be/dQw4w9WgXcQ?t=5").unwrap();
        let page = video.frame_page();
        assert!(page.contains(
            "<iframe src=\"https://www.youtube.com/embed/dQw4w9WgXcQ?autoplay=1&start=5\""
        ));
        assert!(page.contains("allow=\"autoplay; encrypted-media; fullscreen"));
        assert!(page.contains("allowfullscreen"));
        assert_eq!(page.matches("<iframe").count(), 1);
        assert_eq!(
            video.page(),
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=5s"
        );
        assert!(!page.contains("<script"), "YouTube's starts with sound");
    }

    #[test]
    fn tiktoks_frame_page_asks_its_player_for_sound() {
        let video =
            WebVideo::of("https://www.tiktok.com/@someone/video/7311111111111111111").unwrap();
        let page = video.frame_page();
        assert!(page.contains("type:'unMute','x-tiktok-player':true"));
        assert!(page.contains("onPlayerReady"));
        assert_eq!(page.matches("<script").count(), 1);
    }
}
