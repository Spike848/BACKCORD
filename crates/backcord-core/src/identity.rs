//! Identity, in the title bar: this account's profile made over at random,
//! a press at a time. A gamer's or a Discord regular's username, checked
//! free on Discord (and changed only with the password), a display name,
//! a bio, pronouns, a banner colour and an avatar drawn here, none of
//! them anyone else's.

use std::io::Cursor;

use rand::Rng;

/// What Identity asks of Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IdentityAsk {
    /// A new random identity; the username changes too with the password.
    Randomize { password: Option<String> },
}

/// What came of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IdentityAnswer {
    Done(Result<IdentityDone, String>),
}

/// The identity taken: the username, if it changed, the display name, and
/// what didn't go through.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IdentityDone {
    pub username: Option<String>,
    pub display_name: String,
    pub notes: Vec<String>,
}

/// Identity's state in the window.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IdentityState {
    pub busy: bool,
    pub last: Option<Result<IdentityDone, String>>,
}

/// A random identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub username: String,
    pub display_name: String,
    pub bio: String,
    pub pronouns: String,
    pub accent: u32,
    /// The avatar, a PNG.
    pub avatar: Vec<u8>,
}

const ADJECTIVES: &[&str] = &[
    "shadow", "dark", "silent", "toxic", "frozen", "lucky", "crazy", "lazy", "salty", "hyper",
    "neon", "ghost", "void", "cyber", "pixel", "turbo", "mad", "lil", "sad", "chill", "sleepy",
    "quiet", "late", "numb", "cold", "faded", "hollow", "pale", "wild", "broken", "lost", "nova",
    "astro", "ultra", "mega", "fake", "real", "cursed", "cosmic", "feral", "spicy", "sneaky",
    "rusty", "golden", "silver", "crimson", "night", "storm", "frost", "blaze", "venom", "lunar",
    "solar", "glitch", "retro", "smol", "big",
];
const NOUNS: &[&str] = &[
    "wolf", "fox", "ninja", "gamer", "sniper", "viper", "panda", "demon", "reaper", "knight",
    "samurai", "raven", "tiger", "goblin", "potato", "noodle", "cookie", "kitten", "dragon",
    "phantom", "rogue", "slayer", "hunter", "bandit", "pirate", "wizard", "golem", "kraken",
    "cactus", "toast", "falcon", "cobra", "shark", "yeti", "ronin", "spectre", "hydra", "gremlin",
    "pickle", "waffle", "mochi", "otter", "badger", "lynx", "orca", "moth", "crow", "bean", "taco",
    "boi", "comet", "echo", "ember", "drift", "static", "signal", "mirage", "shade", "rift",
];
const GAMES: &[&str] = &[
    "valorant",
    "league",
    "cs2",
    "fortnite",
    "minecraft",
    "apex",
    "overwatch",
    "rocket league",
    "gta",
    "elden ring",
    "rainbow six",
    "warzone",
    "osu",
    "genshin",
    "fifa",
    "dead by daylight",
];
const VIBES: &[&str] = &[
    "just vibing",
    "sleep is for the weak",
    "probably gaming rn",
    "dm open (maybe)",
    "non rispondo ai dm",
    "mostly lurking",
    "touch grass? never heard of it",
    "ggs only",
    "carried by my teammates",
    "1v9 enjoyer",
    "certified tryhard",
    "casual, I swear",
    "lofi + headphones",
    "night owl",
    "here for the memes",
    "chronically online",
    "ranked è la mia terapia",
    "solo duo, mai solo queue",
    "gioco male ma con stile",
    "aim da patata",
    "mic sempre muto",
    "afk per sempre",
];
const PLACES: &[&str] = &[
    "Milano",
    "Roma",
    "Napoli",
    "Torino",
    "Bologna",
    "Firenze",
    "Palermo",
    "Genova",
    "Bari",
    "Verona",
    "Venezia",
    "Padova",
    "Catania",
    "somewhere",
    "the void",
    "your walls",
];
const EMOJI: &[&str] = &[
    "🎮", "🎧", "🌙", "🔥", "💤", "👾", "🖤", "⚡", "🍕", "🐺", "🦊", "☕",
];
const PRONOUNS: &[&str] = &["", "", "", "he/him", "she/her", "they/them", "any"];

/// Words for names in the dark, terminally online style: lowercase, a
/// slash in front, Italian and English mixed.
const EDGY: &[&str] = &[
    "killmefaster",
    "psychosocial",
    "sbirra",
    "larpette",
    "nessuno",
    "sonostanco",
    "insonnia",
    "ghiaccio",
    "veleno",
    "rovina",
    "vuoto",
    "lacrime",
    "spina",
    "fumo",
    "cenere",
    "corvo",
    "deadinside",
    "nofeelings",
    "lostcause",
    "bloodmoon",
    "nightcore",
    "sadboy",
    "badbitch",
    "ihatemondays",
    "letmesleep",
    "notokay",
    "brokenhalo",
    "fallenangel",
    "voidwalker",
    "cutecore",
    "dollface",
    "angelbaby",
    "devilish",
    "kiki",
    "bez",
    "cashy",
    "kay",
    "mimi",
    "lulu",
    "nyx",
    "zero",
    "jinx",
    "raven",
    "ash",
    "vex",
    "luna",
    "skye",
    "rem",
    "sasha",
    "nico",
    "dante",
    "kira",
    "yuki",
    "mori",
    "hex",
    "sin",
    "omen",
    "ruin",
    "haze",
    "nebbia",
    "mezzanotte",
    "silenzio",
    "eclisse",
    "notturno",
    "sbando",
    "stanchezza",
    "ombra",
    "lividi",
    "afterhours",
    "nosleep",
    "lowbattery",
    "offline",
    "staticnoise",
    "faded",
    "numb",
    "ghosted",
    "cold",
    "echo",
    "drift",
];
/// Short names put with a number, as many have.
const SHORT: &[&str] = &[
    "kiki", "bez", "cashy", "kay", "mimi", "lulu", "nyx", "jinx", "ash", "vex", "luna", "skye",
    "rem", "nico", "kira", "yuki", "mori", "hex", "sin", "omen", "dante", "sasha", "zoe", "ale",
    "fede", "gio", "marti", "sofi", "vale", "teo",
];
/// Lines for a bio in that style, each short.
const EDGY_LINES: &[&str] = &[
    "non chiedermi niente",
    "non rispondo ai dm",
    "dm chiusi",
    "sto bene (no)",
    "ho smesso di dormire nel 2019",
    "parlo solo di notte",
    "nessuno mi capisce e va bene così",
    "se mi cerchi non ci sono",
    "chronically online",
    "dead inside but still cute",
    "i don't care, really",
    "no feelings, only vibes",
    "silence is my love language",
    "touch grass? no",
    "trust no one",
    "born to lose, live to win",
    "tired of everything",
    "too far gone",
    "ʟᴏᴠᴇ ɪꜱ ᴀ ʟɪᴇ",
    "ɴᴏ ꜰᴇᴀʀ",
    "ᴅᴇᴀᴅ ɪɴꜱɪᴅᴇ",
    "ɪ'ᴍ ɴᴏᴛ ᴏᴋᴀʏ",
];
/// More lines, in the lowercase, half-Italian way bios are written.
const MORE_LINES: &[&str] = &[
    "parlo poco",
    "solo per gli amici",
    "non sono come pensi",
    "sempre stanco",
    "boh",
    "va bene così",
    "tra un anno non mi ricorderò di te",
    "scrivimi solo se serve",
    "ascolto musica troppo alta",
    "insonne cronico",
    "non sono online, sono in giro",
    "rispondo quando voglio",
    "ho perso il filo",
    "non mi va",
    "lowkey offline",
    "ignore me",
    "don't take it personal",
    "bad at texting",
    "music > people",
    "headphones on, world off",
    "lurker",
    "here and there",
    "no thoughts",
    "idc",
];
/// Made-up crews and groups a bio may name, none a real one.
const CREWS: &[&str] = &[
    "nocturne",
    "ashfall",
    "hollow",
    "eclipse",
    "insonnia",
    "voidclub",
    "ghiaccio",
    "zerodays",
    "mezzanotte",
    "cenere",
    "nebbia",
    "crowhouse",
];
/// Star signs, as bios often have.
const SIGNS: &[&str] = &[
    "♈", "♉", "♊", "♋", "♌", "♍", "♎", "♏", "♐", "♑", "♒", "♓",
];
/// Music a bio may say it listens to.
const MUSIC: &[&str] = &[
    "phonk",
    "drill",
    "trap",
    "emo rap",
    "lofi",
    "metal",
    "hyperpop",
    "shoegaze",
    "dark wave",
    "rap ita",
    "nightcore",
    "jersey club",
];
const DARK: &[&str] = &[
    "🥀", "⛓️", "🕸️", "🖤", "💀", "🩸", "⸸", "☠", "𖤐", "🦇", "🔪", "✝", "🌑", "🕯️", "⚰️",
];
/// Years and ages put in a bio, as many do.
const AGES: std::ops::RangeInclusive<u32> = 15..=24;

/// `word` in small capitals, letters without one kept as they are.
fn small_caps(word: &str) -> String {
    const FROM: &str = "abcdefghijklmnopqrstuvwxyz";
    const TO: [char; 26] = [
        'ᴀ', 'ʙ', 'ᴄ', 'ᴅ', 'ᴇ', 'ꜰ', 'ɢ', 'ʜ', 'ɪ', 'ᴊ', 'ᴋ', 'ʟ', 'ᴍ', 'ɴ', 'ᴏ', 'ᴘ', 'ǫ', 'ʀ',
        'ꜱ', 'ᴛ', 'ᴜ', 'ᴠ', 'ᴡ', 'x', 'ʏ', 'ᴢ',
    ];
    word.chars()
        .map(|c| FROM.find(c.to_ascii_lowercase()).map_or(c, |at| TO[at]))
        .collect()
}

fn pick<'a>(rng: &mut impl Rng, list: &[&'a str]) -> &'a str {
    list[rng.random_range(0..list.len())]
}

fn title(word: &str) -> String {
    let mut chars = word.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// A username as Discord takes one: 2 to 32 of a to z, 0 to 9, _ and ., no
/// two dots in a row.
pub fn valid_username(name: &str) -> bool {
    (2..=32).contains(&name.len())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '.')
        && !name.contains("..")
}

fn username(rng: &mut impl Rng, adjective: &str, noun: &str) -> String {
    let number = rng.random_range(0..100);
    let name = match rng.random_range(0..10) {
        0 => format!("{adjective}{noun}"),
        1 => format!("{adjective}_{noun}"),
        2 => format!("{noun}.{adjective}"),
        3 => format!("x{adjective}{noun}x"),
        4 => format!("{adjective}{noun}{number:02}"),
        5 => format!("itz{noun}{number}"),
        6 => format!("{noun}tv"),
        7 => format!("not.{noun}"),
        8 => format!("the{adjective}{noun}"),
        _ => format!("{noun}_{number:02}"),
    };
    let name: String = name.chars().take(32).collect();
    if valid_username(&name) {
        name
    } else {
        format!("{adjective}{noun}")
    }
}

fn display_name(rng: &mut impl Rng, adjective: &str, noun: &str) -> String {
    match rng.random_range(0..6) {
        0 => format!("{} {}", title(adjective), title(noun)),
        1 => format!("{adjective} {noun}"),
        2 => format!("{} ツ", title(noun)),
        3 => format!("{adjective}{noun}"),
        4 => format!("{} {}", title(noun), pick(rng, EMOJI)),
        _ => title(noun),
    }
}

fn bio(rng: &mut impl Rng) -> String {
    let mut lines = vec![
        format!("{} {} main", pick(rng, EMOJI), pick(rng, GAMES)),
        pick(rng, VIBES).to_owned(),
    ];
    if rng.random_bool(0.6) {
        lines.push(format!("📍 {}", pick(rng, PLACES)));
    }
    if rng.random_bool(0.4) {
        lines.push(format!("lv. {}", rng.random_range(1..100)));
    }
    let bio = lines.join("\n");
    bio.chars().take(190).collect()
}

/// An avatar drawn here: a mirrored five by five pattern, as an identicon,
/// over a colour it goes with, 256 pixels square.
pub fn avatar(rng: &mut impl Rng) -> Vec<u8> {
    const SIZE: u32 = 256;
    const CELLS: u32 = 5;
    let hue = rng.random_range(0.0..360.0f32);
    let back = hsl(hue, 0.45, 0.22);
    let front = hsl((hue + rng.random_range(120.0..240.0)) % 360.0, 0.7, 0.62);
    let mut cells = [[false; CELLS as usize]; CELLS as usize];
    for row in &mut cells {
        for column in 0..3 {
            let on = rng.random_bool(0.5);
            row[column] = on;
            row[CELLS as usize - 1 - column] = on;
        }
    }
    let margin = SIZE / 8;
    let cell = (SIZE - 2 * margin) / CELLS;
    let picture = image::RgbImage::from_fn(SIZE, SIZE, |x, y| {
        let inside =
            x >= margin && y >= margin && x < margin + cell * CELLS && y < margin + cell * CELLS;
        if inside && cells[((y - margin) / cell) as usize][((x - margin) / cell) as usize] {
            image::Rgb(front)
        } else {
            image::Rgb(back)
        }
    });
    let mut png = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(picture)
        .write_to(&mut png, image::ImageFormat::Png)
        .expect("a PNG writes to memory");
    png.into_inner()
}

fn hsl(hue: f32, saturation: f32, lightness: f32) -> [u8; 3] {
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let part = hue / 60.0;
    let second = chroma * (1.0 - (part % 2.0 - 1.0).abs());
    let (r, g, b) = match part as u32 {
        0 => (chroma, second, 0.0),
        1 => (second, chroma, 0.0),
        2 => (0.0, chroma, second),
        3 => (0.0, second, chroma),
        4 => (second, 0.0, chroma),
        _ => (chroma, 0.0, second),
    };
    let light = lightness - chroma / 2.0;
    let byte = |value: f32| ((value + light) * 255.0).round().clamp(0.0, 255.0) as u8;
    [byte(r), byte(g), byte(b)]
}

/// A username in the dark style: the word, maybe with a number or an
/// underscore, all Discord takes.
fn edgy_username(rng: &mut impl Rng, word: &str) -> String {
    let number = rng.random_range(0..100);
    let name = match rng.random_range(0..6) {
        0 => word.to_owned(),
        1 => format!("{word}{number:02}"),
        2 => format!("_{word}"),
        3 => format!("{word}_"),
        4 => format!("{word}.{}", rng.random_range(1..10)),
        _ => format!("x{word}"),
    };
    let name: String = name.chars().take(32).collect();
    if valid_username(&name) {
        name
    } else {
        word.chars().take(32).collect()
    }
}

/// A display name in the dark style: a slash in front, small capitals,
/// crosses round it, a short name with a number.
fn edgy_display_name(rng: &mut impl Rng, word: &str) -> String {
    let name = match rng.random_range(0..8) {
        0 | 1 => format!("/{word}"),
        2 => small_caps(word),
        3 => format!("† {word} †"),
        4 => format!("{} {}", word, pick(rng, DARK)),
        5 => format!("{}{}", pick(rng, SHORT), rng.random_range(0..100)),
        6 => title(word),
        _ => word.to_owned(),
    };
    name.chars().take(32).collect()
}

/// A bio in the dark style: a line or two, maybe an age and a symbol; or,
/// as often, a single line of bits kept apart by a dot or a bar.
fn edgy_bio(rng: &mut impl Rng) -> String {
    if rng.random_bool(0.4) {
        return bits_bio(rng);
    }
    let lines = if rng.random_bool(0.5) {
        EDGY_LINES
    } else {
        MORE_LINES
    };
    let first = pick(rng, lines);
    let mut lines = vec![match rng.random_range(0..3) {
        0 => format!("{} {first}", pick(rng, DARK)),
        _ => first.to_owned(),
    }];
    if rng.random_bool(0.5) {
        let second = pick(rng, EDGY_LINES);
        if second != first {
            lines.push(second.to_owned());
        }
    }
    if rng.random_bool(0.5) {
        let age = rng.random_range(AGES);
        lines.push(match rng.random_range(0..3) {
            0 => format!("{age}"),
            1 => format!("{age}y"),
            _ => format!("{age} {}", pick(rng, DARK)),
        });
    }
    if rng.random_bool(0.3) {
        lines.push(pick(rng, DARK).repeat(rng.random_range(1..4)));
    }
    lines.join("\n").chars().take(190).collect()
}

/// A bio as one line of bits: an age or a year, a sign, a flag, music,
/// a made-up crew, a short line, in any order.
fn bits_bio(rng: &mut impl Rng) -> String {
    use rand::seq::SliceRandom;
    let mut bits: Vec<String> = Vec::new();
    let age = rng.random_range(AGES);
    bits.push(match rng.random_range(0..3) {
        0 => format!("{age}"),
        1 => format!("'{:02}", (2026 - age) % 100),
        _ => format!("{age}y"),
    });
    if rng.random_bool(0.6) {
        bits.push(pick(rng, SIGNS).to_owned());
    }
    if rng.random_bool(0.5) {
        bits.push("🇮🇹".to_owned());
    }
    if rng.random_bool(0.5) {
        bits.push(pick(rng, MUSIC).to_owned());
    }
    if rng.random_bool(0.5) {
        bits.push(format!("/{}", pick(rng, CREWS)));
    }
    bits.push(pick(rng, MORE_LINES).to_owned());
    if rng.random_bool(0.4) {
        bits.push(pick(rng, DARK).to_owned());
    }
    bits.shuffle(rng);
    let gap = pick(rng, &[" · ", " | ", " ✦ ", " / ", "  "]);
    bits.join(gap).chars().take(190).collect()
}

/// A new random identity: mostly in the dark, terminally online style,
/// sometimes a gamer's.
pub fn random(rng: &mut impl Rng) -> Identity {
    if rng.random_bool(0.75) {
        let word = pick(rng, EDGY);
        return Identity {
            username: edgy_username(rng, word),
            display_name: edgy_display_name(rng, word),
            bio: edgy_bio(rng),
            pronouns: pick(rng, PRONOUNS).to_owned(),
            accent: rng.random_range(0..=0xff_ffff),
            avatar: avatar(rng),
        };
    }
    let adjective = pick(rng, ADJECTIVES);
    let noun = pick(rng, NOUNS);
    Identity {
        username: username(rng, adjective, noun),
        display_name: display_name(rng, adjective, noun),
        bio: bio(rng),
        pronouns: pick(rng, PRONOUNS).to_owned(),
        accent: rng.random_range(0..=0xff_ffff),
        avatar: avatar(rng),
    }
}

/// `base`, then names like it to try when it's taken: a number after it,
/// then an underscore or a dot and a number.
pub fn username_variants(base: &str) -> impl Iterator<Item = String> + '_ {
    std::iter::once(base.to_owned())
        .chain((1..10).map(move |n| format!("{base}{n}")))
        .chain((10..100).step_by(7).map(move |n| format!("{base}_{n}")))
        .chain((100..1000).step_by(97).map(move |n| format!("{base}.{n}")))
        .map(|name| name.chars().take(32).collect::<String>())
        .filter(|name| valid_username(name))
}

/// The usernames to try, in turn, for an identity whose own is `base`:
/// `base` and those like it, then other random ones and those like them,
/// each once, up to `most`.
pub fn username_candidates(rng: &mut impl Rng, base: &str, most: usize) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut names: Vec<String> = username_variants(base)
        .filter(|name| seen.insert(name.clone()))
        .take(most)
        .collect();
    // A few rounds with nothing new end it, should the words run out.
    let mut idle = 0;
    while names.len() < most && idle < 50 {
        let other = random(rng).username;
        let before = names.len();
        for name in username_variants(&other).take(3) {
            if names.len() < most && seen.insert(name.clone()) {
                names.push(name);
            }
        }
        idle = if names.len() == before { idle + 1 } else { 0 };
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn username_candidates_start_with_the_identitys_own_and_go_on_unrepeated() {
        let names = username_candidates(&mut rand::rng(), "evadendo", 200);
        assert_eq!(names[0], "evadendo");
        assert!(names.len() > 40, "past the identity's own: {}", names.len());
        assert!(names.len() <= 200);
        let unique: std::collections::HashSet<_> = names.iter().collect();
        assert_eq!(unique.len(), names.len(), "each once");
        assert!(names.iter().all(|name| valid_username(name)));
    }

    #[test]
    fn identities_are_what_discord_takes() {
        let mut rng = rand::rng();
        for _ in 0..200 {
            let identity = random(&mut rng);
            assert!(valid_username(&identity.username), "{}", identity.username);
            assert!(identity.display_name.chars().count() <= 32);
            assert!(identity.bio.chars().count() <= 190);
            assert!(identity.accent <= 0xff_ffff);
            let avatar = image::load_from_memory(&identity.avatar).unwrap();
            assert_eq!((avatar.width(), avatar.height()), (256, 256));
        }
    }

    #[test]
    fn bios_of_bits_say_a_few_things_within_discords_length() {
        let mut rng = rand::rng();
        for _ in 0..500 {
            let bio = bits_bio(&mut rng);
            assert!(!bio.is_empty() && bio.chars().count() <= 190, "{bio}");
            assert!(!bio.contains('\n'), "one line: {bio}");
        }
    }

    #[test]
    fn variants_add_a_number() {
        let names: Vec<String> = username_variants("evadendo").take(3).collect();
        assert_eq!(names, ["evadendo", "evadendo1", "evadendo2"]);
        assert!(username_variants("evadendo").all(|name| valid_username(&name)));
        assert!(!valid_username("Bad Name"));
        assert!(!valid_username("a..b"));
    }
}
