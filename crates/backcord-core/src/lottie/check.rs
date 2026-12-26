//! Whether a sticker's JSON can be handed to ThorVG. Its reader takes the
//! file's word: the wrong kind of value, references that go in circles or a
//! count of a billion crash it, never end or take all the memory, and a crash
//! in C++ can't be caught. What it reads is looked at first, by the same keys
//! and kinds (its tvgLottieParser.cpp); keys it skips may hold anything.

use std::{
    borrow::Cow,
    cell::{OnceCell, RefCell},
    collections::HashMap,
};

/// The largest number of those drawn with.
const LARGEST: f64 = 1e7;
/// The most points one path has: ThorVG counts them in 16 bits.
const POINTS: usize = 20_000;
/// The most points a frame draws, what repeats and is used again included.
const DRAWN: f64 = 2e6;
/// How deep layers may hold, mask or follow each other.
const CHAIN: usize = 200;

/// One value, its object's keys in the file's order and as often as there.
enum Json<'a> {
    Null,
    Flag,
    Number(f64, Option<i64>),
    Text(Cow<'a, str>),
    List(Vec<Self>),
    Map(Vec<(Cow<'a, str>, Self)>),
}

impl<'de> serde::Deserialize<'de> for Json<'de> {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        from.deserialize_any(Reader)
    }
}

struct Reader;

/// C ends a text at a zero: past it ThorVG would read another one.
fn text<'a, E: serde::de::Error>(text: Cow<'a, str>) -> Result<Cow<'a, str>, E> {
    if text.contains('\0') {
        return Err(E::custom("a zero in a text"));
    }
    Ok(text)
}

/// A key or a text, borrowed from the file where it can be.
struct Key<'a>(Cow<'a, str>);

impl<'de> serde::Deserialize<'de> for Key<'de> {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        match Json::deserialize(from)? {
            Json::Text(key) => Ok(Self(key)),
            _ => Err(serde::de::Error::custom("a key that is no text")),
        }
    }
}

impl<'de> serde::de::Visitor<'de> for Reader {
    type Value = Json<'de>;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("JSON")
    }

    fn visit_unit<E>(self) -> Result<Self::Value, E> {
        Ok(Json::Null)
    }

    fn visit_bool<E>(self, _: bool) -> Result<Self::Value, E> {
        Ok(Json::Flag)
    }

    fn visit_i64<E>(self, number: i64) -> Result<Self::Value, E> {
        Ok(Json::Number(number as f64, Some(number)))
    }

    fn visit_u64<E>(self, number: u64) -> Result<Self::Value, E> {
        Ok(Json::Number(number as f64, i64::try_from(number).ok()))
    }

    fn visit_f64<E>(self, number: f64) -> Result<Self::Value, E> {
        Ok(Json::Number(number, None))
    }

    fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<Self::Value, E> {
        text(Cow::Owned(value.to_owned())).map(Json::Text)
    }

    fn visit_borrowed_str<E: serde::de::Error>(self, value: &'de str) -> Result<Self::Value, E> {
        text(Cow::Borrowed(value)).map(Json::Text)
    }

    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut from: A) -> Result<Self::Value, A::Error> {
        let mut list = Vec::new();
        while let Some(value) = from.next_element()? {
            list.push(value);
        }
        Ok(Json::List(list))
    }

    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut from: A) -> Result<Self::Value, A::Error> {
        let mut map = Vec::new();
        while let Some((Key(key), value)) = from.next_entry()? {
            map.push((key, value));
        }
        Ok(Json::Map(map))
    }
}

type Entries<'a> = [(Cow<'a, str>, Json<'a>)];

impl<'a> Json<'a> {
    fn map(&self) -> Option<&Entries<'a>> {
        match self {
            Self::Map(map) => Some(map),
            _ => None,
        }
    }

    fn list(&self) -> Option<&[Self]> {
        match self {
            Self::List(list) => Some(list),
            _ => None,
        }
    }

    fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }

    /// A number to draw with.
    fn number(&self) -> Option<f64> {
        match self {
            Self::Number(number, _) if number.abs() <= LARGEST => Some(*number),
            _ => None,
        }
    }

    /// A whole one, cut to what ThorVG keeps.
    fn whole(&self) -> Option<i32> {
        match self {
            Self::Number(_, whole) => whole.map(|whole| whole as i32),
            _ => None,
        }
    }

    fn flag(&self) -> Option<()> {
        matches!(self, Self::Flag).then_some(())
    }
}

/// The value of the one `key` in `map`; nothing at all when it's there twice,
/// as only one of them would be looked at.
fn one<'j, 'a>(map: &'j Entries<'a>, key: &str) -> Option<Option<&'j Json<'a>>> {
    let mut found = map.iter().filter(|(name, _)| name == key);
    let first = found.next().map(|(_, value)| value);
    found.next().is_none().then_some(first)
}

/// What an animated value is made of.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Number,
    /// A point: two numbers or more.
    Pair,
    /// A colour or a point in space: three or more.
    Triple,
    Stops,
    Path,
    Words,
    /// An effect's: numbers.
    Any,
}

/// What a value goes through while it plays.
#[derive(Default)]
struct Seen {
    highest: Option<f64>,
    /// Whether a number of it isn't zero.
    any: bool,
    /// The most points of its paths.
    points: usize,
    /// Whether one of its paths has none, or not as many of each kind.
    empty: bool,
    /// The numbers of each list of colour stops.
    stops: Vec<usize>,
    /// Whether it has moments.
    moving: bool,
    /// Whether a moment has no value of its own.
    hole: bool,
}

impl Seen {
    fn number(&mut self, number: f64) {
        self.highest = Some(self.highest.map_or(number, |highest| highest.max(number)));
        self.any |= number != 0.0;
    }
}

/// How two of a curve's four numbers go up and down, least and most: how it
/// leaves and how it arrives.
#[derive(Clone, Copy)]
struct Curve {
    least: (f64, f64),
    most: (f64, f64),
}

impl Curve {
    /// The least and the most of the way it ever is at: 0 and 1, or past them.
    fn reach(self) -> (f64, f64) {
        let at = |t: f64, (out, inside): (f64, f64)| {
            let left = 1.0 - t;
            3.0 * left * left * t * out + 3.0 * left * t * t * inside + t * t * t
        };
        (0..=100).fold((0.0, 1.0), |(least, most): (f64, f64), step| {
            let t = f64::from(step) / 100.0;
            (least.min(at(t, self.least)), most.max(at(t, self.most)))
        })
    }
}

/// A moment's easing: what ThorVG remembers its curve by, and how it goes up.
fn curve(moment: &Entries<'_>) -> Option<(Vec<u8>, (f64, f64))> {
    let of = |key: &str, axis: &str| {
        let value = moment.iter().rev().find(|(name, _)| name == key)?.1.map()?;
        let value = &value.iter().rev().find(|(name, _)| name == axis)?.1;
        match value {
            Json::List(list) => list.first()?.number(),
            number => number.number(),
        }
    };
    let or = |value: Option<f64>| value.unwrap_or_default();
    moment.iter().find(|(name, _)| name == "i")?;
    let named =
        moment
            .iter()
            .rev()
            .find(|(name, _)| name == "n")
            .and_then(|(_, name)| match name {
                Json::List(names) => names.first()?.text(),
                name => name.text(),
            });
    // It keeps the first twenty letters, and gives every moment of that name
    // the first one's curve.
    let name = match named {
        Some(name) => name.bytes().take(20).collect(),
        None => [("i", "x"), ("i", "y"), ("o", "x"), ("o", "y")]
            .map(|(key, axis)| format!("{:.2}", or(of(key, axis)) as f32))
            .join("_")
            .bytes()
            .take(19)
            .collect(),
    };
    Some((name, (or(of("o", "y")), or(of("i", "y")))))
}

/// The curves of all of `json`'s moments, by what ThorVG remembers them by.
fn curves(json: &Json<'_>, found: &mut HashMap<Vec<u8>, Curve>) {
    match json {
        Json::List(list) => list.iter().for_each(|value| curves(value, found)),
        Json::Map(map) => {
            if let Some((name, way)) = curve(map) {
                let known = found.entry(name).or_insert(Curve {
                    least: way,
                    most: way,
                });
                known.least = (known.least.0.min(way.0), known.least.1.min(way.1));
                known.most = (known.most.0.max(way.0), known.most.1.max(way.1));
            }
            map.iter().for_each(|(_, value)| curves(value, found));
        }
        _ => {}
    }
}

fn numbers(list: &[Json<'_>], least: usize) -> Option<()> {
    (list.len() >= least && list.iter().all(|number| number.number().is_some())).then_some(())
}

fn points(value: &Json<'_>) -> Option<usize> {
    let list = value.list()?;
    for point in list {
        numbers(point.list()?, 2)?;
    }
    (list.len() <= POINTS).then_some(list.len())
}

fn path(value: &Json<'_>, seen: &mut Seen) -> Option<()> {
    // Inside a moment it can come in a list of its own.
    let path = match value {
        Json::List(list) if list.len() == 1 => &list[0],
        path => path,
    };
    let map = path.map()?;
    if let Some((_, value)) = map.iter().find(|(key, _)| key == "c") {
        value.flag()?;
    }
    let mut counts = [0; 3];
    for (count, key) in counts.iter_mut().zip(["i", "o", "v"]) {
        if let Some(value) = one(map, key)? {
            *count = points(value)?;
        }
    }
    seen.points = counts.into_iter().fold(seen.points, usize::max);
    seen.empty |= counts[0] == 0 || counts != [counts[0]; 3];
    Some(())
}

fn words(value: &Json<'_>) -> Option<()> {
    let map = value.map()?;
    // Both are read without a look at whether they're there.
    one(map, "f")??;
    one(map, "t")??;
    for (key, value) in map {
        match &**key {
            "f" | "t" => {
                value.text()?;
            }
            "s" | "j" | "ca" | "tr" | "lh" | "ls" | "sw" => {
                value.number()?;
            }
            "fc" | "sc" => numbers(value.list()?, 3)?,
            "ps" | "sz" => numbers(value.list()?, 2)?,
            "of" => value.flag()?,
            _ => {}
        }
    }
    Some(())
}

/// One value, still or at a moment.
fn still(kind: Kind, value: &Json<'_>, seen: &mut Seen) -> Option<()> {
    match kind {
        Kind::Number | Kind::Any => match value {
            Json::List(list) => {
                // An empty one would have the reader end what holds it too.
                numbers(list, 1)?;
                seen.number(list[0].number()?);
            }
            number => seen.number(number.number()?),
        },
        Kind::Pair => numbers(value.list()?, 2)?,
        Kind::Triple => numbers(value.list()?, 3)?,
        Kind::Stops => {
            let list = value.list()?;
            numbers(list, 1)?;
            seen.stops.push(list.len());
        }
        Kind::Path => path(value, seen)?,
        Kind::Words => {
            words(value)?;
            seen.points = 1;
        }
    }
    Some(())
}

/// A moment's easing: how it leaves and how it arrives.
fn easing(value: &Json<'_>) -> Option<()> {
    for (key, value) in value.map()? {
        let numbers = match value {
            Json::List(list) => list.as_slice(),
            number => std::slice::from_ref(number),
        };
        if numbers.is_empty() {
            return None;
        }
        for number in numbers {
            let number = number.number()?;
            match &**key {
                "x" if number.abs() <= 100.0 => {}
                "y" if number.abs() <= 1e6 => {}
                _ => return None,
            }
        }
    }
    Some(())
}

fn moments(kind: Kind, list: &[Json<'_>], seen: &mut Seen) -> Option<()> {
    let mut given = false;
    seen.moving = true;
    for moment in list {
        let mut own = std::mem::take(&mut given);
        for (key, value) in moment.map()? {
            match &**key {
                "t" | "h" => {
                    value.number()?;
                }
                "s" => {
                    still(kind, value, seen)?;
                    own = true;
                }
                // The value the next one starts with.
                "e" => {
                    still(kind, value, seen)?;
                    given = true;
                }
                "i" | "o" => easing(value)?,
                "n" => match value {
                    Json::List(names) => {
                        names.iter().try_for_each(|name| name.text().map(drop))?;
                    }
                    name => {
                        name.text()?;
                    }
                },
                "ti" | "to" if matches!(kind, Kind::Pair | Kind::Triple) => match value {
                    Json::Null => {}
                    point => numbers(point.list()?, 2)?,
                },
                _ => {}
            }
        }
        seen.hole |= !own;
    }
    Some(())
}

/// The `k` of an animated value.
fn animated(kind: Kind, value: &Json<'_>, seen: &mut Seen) -> Option<()> {
    match value {
        Json::List(list) if matches!(list.first(), Some(Json::Map(_))) => moments(kind, list, seen),
        Json::List(list) if list.is_empty() => Some(()),
        Json::List(_) if matches!(kind, Kind::Path | Kind::Words) => None,
        value => still(kind, value, seen),
    }
}

/// An animated value, with what it goes through.
fn property(kind: Kind, value: &Json<'_>) -> Option<Seen> {
    let mut seen = Seen::default();
    let map = value.map()?;
    if let Some(value) = one(map, "k")? {
        animated(kind, value, &mut seen)?;
    }
    common(map)?;
    Some(seen)
}

/// The number and the name an animated value may have.
fn common(map: &Entries<'_>) -> Option<()> {
    for (key, value) in map {
        match &**key {
            "ix" => {
                value.number()?;
            }
            "sid" => {
                value.text()?;
            }
            _ => {}
        }
    }
    Some(())
}

/// `key`'s value, if it's one of `numbers` or `pairs`.
fn known(key: &str, value: &Json<'_>, numbers: &[&str], pairs: &[&str]) -> Option<()> {
    if numbers.contains(&key) {
        property(Kind::Number, value)?;
    } else if pairs.contains(&key) {
        property(Kind::Pair, value)?;
    }
    Some(())
}

fn name(key: &str, value: &Json<'_>) -> Option<()> {
    match key {
        "nm" => value.text().map(drop),
        "hd" => value.flag(),
        _ => Some(()),
    }
}

fn transform(map: &Entries<'_>) -> Option<()> {
    const NUMBERS: &[&str] = &["r", "o", "rx", "ry", "rz", "sk", "sa"];
    for (key, value) in map {
        name(key, value)?;
        match &**key {
            "or" => {
                property(Kind::Triple, value)?;
            }
            "p" => {
                property(Kind::Pair, value)?;
                for (key, value) in value.map()? {
                    // A text there is an expression, and those are skipped.
                    if matches!(&**key, "x" | "y") && !(key == "x" && value.text().is_some()) {
                        property(Kind::Number, value)?;
                    }
                }
            }
            key => known(key, value, NUMBERS, &["a", "s"])?,
        }
    }
    Some(())
}

/// A list of layers or of what they show, if each can be looked for among the
/// others in no time.
fn few<'j, 'a>(list: &'j Json<'a>) -> Option<&'j [Json<'a>]> {
    list.list().filter(|list| list.len() <= 10_000)
}

/// What one layer says of the others.
#[derive(Default)]
struct Layer {
    kind: u8,
    /// The composition it shows, by its name's hash.
    shows: Option<u32>,
    index: Option<i16>,
    parent: Option<i16>,
    matte: bool,
    matte_index: Option<i16>,
    /// The points it draws itself.
    points: f64,
}

struct Asset {
    id: u32,
    /// Its place in the compositions, if it's one and not a picture.
    layers: Option<usize>,
}

/// ThorVG's hash of a name, cut to the 32 bits it has on Windows: names it
/// takes for the same there or elsewhere are the same here.
fn hash(name: &str) -> u32 {
    name.bytes().fold(5381, |hash: u32, byte| {
        hash.wrapping_mul(33)
            .wrapping_add(i32::from(byte as std::ffi::c_char) as u32)
    })
}

/// Whether a text in `json` has braces that don't pair up. ThorVG looks for a
/// shape's kind by counting braces, those in texts too.
fn uneven(json: &Json<'_>) -> bool {
    let odd = |text: &str| {
        let mut open = 0i32;
        text.bytes().any(|byte| {
            open += i32::from(byte == b'{') - i32::from(byte == b'}');
            open < 0
        }) || open != 0
    };
    match json {
        Json::Text(text) => odd(text),
        Json::List(list) => list.iter().any(uneven),
        Json::Map(map) => map.iter().any(|(key, value)| odd(key) || uneven(value)),
        _ => false,
    }
}

struct Check<'j, 'a> {
    json: &'j Json<'a>,
    curves: OnceCell<HashMap<Vec<u8>, Curve>>,
    /// Whether a brace of the file is written as its number, and so isn't
    /// counted with the others.
    hidden_braces: bool,
    /// The names ThorVG is to read over.
    hidden: RefCell<Vec<&'j str>>,
}

impl<'j> Check<'j, '_> {
    /// The least and the most the number animated by `value` ever is.
    fn range(&self, value: &Json<'_>) -> Option<(f64, f64)> {
        let first = |value: &Json<'_>| match value {
            Json::List(list) => list.first().and_then(Json::number),
            number => number.number(),
        };
        let Some(k) = one(value.map()?, "k")? else {
            return Some((0.0, 0.0));
        };
        let moments = match k {
            Json::List(list) if matches!(list.first(), Some(Json::Map(_))) => list,
            k => {
                let number = first(k).unwrap_or_default();
                return Some((number, number));
            }
        };
        let curves = self.curves.get_or_init(|| {
            let mut found = HashMap::new();
            curves(self.json, &mut found);
            found
        });
        // Its own value, or what the one before says it starts with.
        let (mut starts, mut given) = (Vec::with_capacity(moments.len()), 0.0);
        for moment in moments {
            let moment = moment.map()?;
            starts.push(
                one(moment, "s")?
                    .map_or(Some(given), first)
                    .unwrap_or_default(),
            );
            given = one(moment, "e")?
                .map_or(Some(0.0), first)
                .unwrap_or_default();
        }
        let mut range = (starts[0], starts[0]);
        for (at, pair) in starts.windows(2).enumerate() {
            let reach = curve(moments[at].map()?)
                .and_then(|(name, _)| curves.get(&name))
                .map_or((0.0, 1.0), |curve| curve.reach());
            for way in [reach.0, reach.1] {
                let value = pair[0] + (pair[1] - pair[0]) * way;
                range = (range.0.min(value), range.1.max(value));
            }
        }
        Some(range)
    }

    /// The most the count in `map`'s `key` ever is: never under `least`, and
    /// not a number no sticker has.
    fn count(&self, map: &Entries<'_>, key: &str, least: f64) -> Option<f64> {
        let Some(value) = one(map, key)? else {
            return Some(0.0);
        };
        property(Kind::Number, value)?;
        let (lowest, highest) = self.range(value)?;
        // Cut to whole numbers, so nearly there is there.
        (lowest > least - 0.99 && highest <= 1000.0).then_some(highest.max(0.0))
    }

    /// What `shapes` draw, each `times` over.
    fn shapes(&self, shapes: &'j Json<'_>, times: f64) -> Option<f64> {
        let shapes = shapes.list()?;
        // What multiplies the points of its neighbours, and of theirs.
        let mut times = times;
        for shape in shapes {
            let map = shape.map()?;
            match one(map, "ty")?.and_then(Json::text) {
                Some("rp") => times *= self.count(map, "c", 0.0)?.max(1.0),
                Some("zz") => times *= self.count(map, "r", 0.0)? + 2.0,
                _ => {}
            }
        }
        let mut points = 0.0;
        for shape in shapes {
            points += self.shape(shape, times)?;
        }
        (points <= DRAWN).then_some(points)
    }

    fn shape(&self, shape: &'j Json<'_>, times: f64) -> Option<f64> {
        let map = shape.map()?;
        // Its first key is read before a look at whether there is one.
        let first = &map.first()?.0;
        let Some(kind) = one(map, "ty")? else {
            return Some(0.0);
        };
        if first != "ty" && (self.hidden_braces || uneven(shape)) {
            return None;
        }
        let kind = kind.text()?;
        if kind == "op" {
            // An outline moved out or in: ThorVG makes points of it that are
            // no numbers, and its strokes go round those for ever. Without it
            // the outline is drawn where it was.
            self.hidden.borrow_mut().push(kind);
        }
        let mut points = 0.0;
        for (key, value) in map {
            name(key, value)?;
            let key = &**key;
            match (kind, key) {
                ("gr", "it") => points += self.shapes(value, times)?,
                ("sh", "ks") => points += property(Kind::Path, value)?.points as f64 * times,
                ("rc" | "el" | "sh" | "sr", "d")
                | ("gr", "bm")
                | ("sr", "sy")
                | ("fl" | "gf", "r")
                | ("st" | "gs", "lc" | "lj" | "ml")
                | ("gf" | "gs", "t")
                | ("tm" | "rp", "m") => {
                    value.number()?;
                }
                ("fl" | "st", "c") => {
                    property(Kind::Triple, value)?;
                }
                ("fl" | "st", "fillEnabled") => value.flag()?,
                ("st" | "gs", "d") => dashes(value)?,
                ("gf" | "gs", "g") => gradient(value.map()?)?,
                ("rp", "tr") => {
                    for (key, value) in value.map()? {
                        known(key, value, &["r", "so", "eo"], &["a", "p", "s"])?;
                    }
                }
                ("rc", _) => known(key, value, &["r"], &["s", "p"])?,
                ("el", _) => known(key, value, &[], &["s", "p"])?,
                ("sr", _) => known(key, value, &["pt", "ir", "is", "or", "os", "r"], &["p"])?,
                ("rd", _) => known(key, value, &["r"], &[])?,
                ("fl", _) => known(key, value, &["o"], &[])?,
                ("st", _) => known(key, value, &["o", "w"], &[])?,
                ("gf" | "gs", _) => known(key, value, &["o", "h", "a", "w"], &["s", "e"])?,
                ("tm", _) => known(key, value, &["s", "e", "o"], &[])?,
                ("rp", _) => known(key, value, &["c", "o"], &[])?,
                ("pb", _) => known(key, value, &["a"], &[])?,
                ("zz", _) => known(key, value, &["s", "r", "pt"], &[])?,
                _ => {}
            }
        }
        match kind {
            "tr" => transform(map)?,
            "rc" | "el" => points += 13.0 * times,
            "sr" => {
                // A round one of no corner is closed at a point it hasn't.
                let mut round = false;
                for key in ["os", "is"] {
                    if let Some(value) = one(map, key)? {
                        round |= self.range(value)? != (0.0, 0.0);
                    }
                }
                let least = if round { 1.99 } else { 0.0 };
                let corners = self.count(map, "pt", least)?;
                if round && corners == 0.0 {
                    return None;
                }
                points += 2.0 * corners * times;
            }
            _ => {}
        }
        Some(points)
    }

    fn layer(&self, layer: &'j Json<'_>) -> Option<Layer> {
        let map = layer.map()?;
        let mut found = Layer {
            // ThorVG's own for one without: nothing drawn.
            kind: 3,
            points: 10.0,
            ..Layer::default()
        };
        let whole = |key| match one(map, key)? {
            Some(value) => value.whole().map(Some),
            None => Some(None),
        };
        let index = |key| Some(whole(key)?.map(|index| index as i16));
        if let Some(kind) = whole("ty")? {
            found.kind = kind as u8;
        }
        found.index = index("ind")?;
        found.parent = index("parent")?.filter(|parent| *parent != -1);
        found.matte = whole("tt")?.is_some_and(|matte| matte != 0);
        found.matte_index = index("tp")?.filter(|index| *index != -1);
        if let Some(shown) = one(map, "refId")? {
            found.shows = Some(hash(shown.text()?));
        }
        let own =
            one(map, "shapes")?.is_some_and(|shapes| shapes.list().is_none_or(|l| !l.is_empty()));
        if found.kind == 0 && (own || one(map, "t")?.is_some()) {
            // Its shapes would be taken for layers.
            return None;
        }
        for (key, value) in map {
            name(key, value)?;
            match &**key {
                "ddd" | "ao" | "bm" | "td" | "ip" | "op" | "st" | "w" | "h" | "sw" | "sh" => {
                    value.number()?;
                }
                // Time is divided by it.
                "sr" if value.number()?.abs() < 1e-3 => return None,
                "sc" => {
                    value.text()?;
                }
                "ks" => transform(value.map()?)?,
                "tm" => {
                    property(Kind::Number, value)?;
                }
                "shapes" => found.points += self.shapes(value, 1.0)?,
                "masksProperties" => found.points += masks(value)?,
                "t" => written(value.map()?)?,
                "ef" => effects(value.list()?)?,
                "au" => {
                    for (key, value) in value.map()? {
                        known(key, value, &["lv"], &[])?;
                    }
                }
                _ => {}
            }
        }
        Some(found)
    }

    fn layers(&self, layers: &'j Json<'_>) -> Option<Vec<Layer>> {
        let layers: Vec<_> = few(layers)?
            .iter()
            .map(|layer| self.layer(layer))
            .collect::<Option<_>>()?;
        parents(&layers)?;
        Some(layers)
    }

    fn letters(&self, letters: &'j Json<'_>) -> Option<()> {
        for letter in letters.list()? {
            let map = letter.map()?;
            for key in ["ch", "style", "fFamily"] {
                one(map, key)??.text()?;
            }
            for (key, value) in map {
                match &**key {
                    "size" | "w" => {
                        value.number()?;
                    }
                    "data" => {
                        for (key, value) in value.map()? {
                            if key != "shapes" {
                                return None;
                            }
                            self.shapes(value, 1.0)?;
                        }
                    }
                    _ => {}
                }
            }
        }
        Some(())
    }
}

/// A line's dashes and gaps. ThorVG goes along it dash by dash, so ones of
/// next to nothing would never end.
fn dashes(dashes: &Json<'_>) -> Option<()> {
    let list = dashes.list()?;
    let (mut length, mut any) = (0.0, false);
    for dash in list {
        let map = dash.map()?;
        let offset = match one(map, "n")? {
            Some(kind) => kind.text()? == "o",
            None => false,
        };
        if let Some(value) = one(map, "v")? {
            let seen = property(Kind::Number, value)?;
            if !offset {
                any = true;
                length += seen.highest.unwrap_or_default().max(0.0);
            }
        }
    }
    (list.len() <= 32 && (!any || length == 0.0 || length >= 0.05)).then_some(())
}

fn gradient(map: &Entries<'_>) -> Option<()> {
    let count = match one(map, "p")? {
        Some(count) => usize::try_from(count.whole()?)
            .ok()
            .filter(|count| *count <= 1000)?,
        None => 0,
    };
    if let Some(stops) = one(map, "k")? {
        let seen = property(Kind::Stops, stops)?;
        // All of the same length, as ThorVG goes from one to the next.
        let first = seen.stops.first().copied().unwrap_or_default();
        if first < count * 4 || seen.hole || seen.stops.iter().any(|stops| *stops != first) {
            return None;
        }
    }
    common(map)
}

fn masks(masks: &Json<'_>) -> Option<f64> {
    let mut points = 0.0;
    for mask in masks.list()? {
        let map = mask.map()?;
        let wider = match one(map, "x")? {
            Some(value) => property(Kind::Number, value)?.any,
            None => false,
        };
        if wider {
            // Moved out or in, for which it has to be there.
            let seen = property(Kind::Path, one(map, "pt")??)?;
            if seen.empty || seen.hole || seen.points == 0 {
                return None;
            }
        }
        for (key, value) in map {
            match &**key {
                "inv" => value.flag()?,
                "mode" => {
                    value.text()?;
                }
                "pt" => points += property(Kind::Path, value)?.points as f64,
                key => known(key, value, &["o", "x"], &[])?,
            }
        }
    }
    Some(points)
}

fn effects(effects: &[Json<'_>]) -> Option<()> {
    for effect in effects {
        let map = effect.map()?;
        let Some(kind) = one(map, "ty")? else {
            continue;
        };
        kind.whole()?;
        for (key, value) in map {
            match &**key {
                "nm" | "mn" => {
                    value.text()?;
                }
                "ix" | "en" => {
                    value.number()?;
                }
                _ => {}
            }
        }
        let Some(parts) = one(map, "ef")? else {
            continue;
        };
        for part in parts.list()? {
            let map = part.map()?;
            one(map, "ty")?;
            for (key, value) in map {
                match (&**key, value) {
                    ("v", Json::Map(_)) => {
                        property(Kind::Any, value)?;
                    }
                    ("v", value) => animated(Kind::Any, value, &mut Seen::default())?,
                    ("ty", value) => {
                        value.number()?;
                    }
                    ("nm" | "mn", value) => {
                        value.text()?;
                    }
                    _ => {}
                }
            }
        }
    }
    Some(())
}

/// Which letters a change of theirs is for.
fn chosen(map: &Entries<'_>) -> Option<()> {
    if one(map, "ne")?.is_some() && one(map, "xe")?.is_none() {
        // Eased by what only the other one makes.
        return None;
    }
    let of = |key| match one(map, key)? {
        Some(value) => property(Kind::Number, value).map(Some),
        None => Some(None),
    };
    // At random: divided by how many are left out, which can't be none.
    if one(map, "rn")?.is_some_and(|random| random.whole() != Some(0)) {
        let percent = one(map, "r")?.is_some_and(|unit| unit.whole() == Some(1));
        let still =
            |key| of(key)?.map_or(Some(0.0), |seen| (!seen.moving).then_some(seen.highest?));
        if !percent || still("e")? - still("s")? > 98.0 {
            return None;
        }
    }
    Some(())
}

/// A layer's words.
fn written(map: &Entries<'_>) -> Option<()> {
    const NUMBERS: &[&str] = &["t", "ls", "fo", "sw", "so", "o", "r"];
    let words = property(Kind::Words, one(map, "d")??)?;
    if words.hole || words.points == 0 {
        return None;
    }
    for (key, value) in map {
        match &**key {
            "a" => {
                for range in value.list()? {
                    let range = range.map()?;
                    if let Some(letters) = one(range, "s")? {
                        chosen(letters.map()?)?;
                    }
                    for (key, value) in range {
                        let part = match &**key {
                            "s" | "a" => value.map()?,
                            _ => continue,
                        };
                        for (inner, value) in part {
                            match (&**key, &**inner) {
                                ("s", "t" | "b" | "rn" | "sh" | "r") => {
                                    value.number()?;
                                }
                                ("s", inner) => {
                                    known(
                                        inner,
                                        value,
                                        &["xe", "ne", "a", "o", "sm", "s", "e"],
                                        &[],
                                    )?;
                                }
                                (_, "fc" | "sc") => {
                                    property(Kind::Triple, value)?;
                                }
                                (_, inner) => known(inner, value, NUMBERS, &["p", "s"])?,
                            }
                        }
                    }
                }
            }
            "m" => {
                for (key, value) in value.map()? {
                    match &**key {
                        "g" => {
                            value.number()?;
                        }
                        key => known(key, value, &[], &["a"])?,
                    }
                }
            }
            "p" => {
                for (key, value) in value.map()? {
                    match &**key {
                        "m" => {
                            value.number()?;
                        }
                        key => known(key, value, &["f"], &[])?,
                    }
                }
            }
            _ => {}
        }
    }
    Some(())
}

fn fonts(fonts: &Json<'_>) -> Option<()> {
    for (key, value) in fonts.map()? {
        if key != "list" {
            continue;
        }
        for font in value.list()? {
            let map = font.map()?;
            for key in ["fName", "fFamily", "fStyle"] {
                one(map, key)??.text()?;
            }
            for (key, value) in map {
                match &**key {
                    "fPath" => {
                        value.text()?;
                    }
                    "ascent" | "origin" => {
                        value.number()?;
                    }
                    _ => {}
                }
            }
        }
    }
    Some(())
}

/// Whether the layers follow each other to an end: ThorVG places each by the
/// one it follows, up to the last.
fn parents(layers: &[Layer]) -> Option<()> {
    let mut follows: HashMap<i16, Vec<i16>> = HashMap::new();
    for layer in layers {
        if let Some(parent) = layer.parent {
            let index = layer.index.unwrap_or(-1);
            if index == parent
                && layers
                    .iter()
                    .filter(|other| other.index == Some(index))
                    .count()
                    < 2
            {
                // Itself, which ThorVG passes over.
                continue;
            }
            follows.entry(index).or_default().push(parent);
        }
    }
    let mut known = HashMap::new();
    follows
        .keys()
        .try_for_each(|index| chain(*index, &follows, &mut known).map(drop))
}

/// How many follow each other from `index` on; none if it's a circle.
fn chain(
    index: i16,
    follows: &HashMap<i16, Vec<i16>>,
    known: &mut HashMap<i16, usize>,
) -> Option<usize> {
    match known.get(&index) {
        // Still being counted, so it leads back here.
        Some(0) => return None,
        Some(length) => return Some(*length),
        None => {}
    }
    known.insert(index, 0);
    let mut longest = 0;
    // One longer than allowed ends here, before it is a call too deep.
    if known.values().filter(|length| **length == 0).count() > CHAIN {
        return None;
    }
    for parent in follows.get(&index).into_iter().flatten() {
        longest = longest.max(chain(*parent, follows, known)?);
    }
    known.insert(index, longest + 1);
    Some(longest + 1)
}

/// What the compositions come to when drawn, each inside the others.
struct Drawn<'a> {
    compositions: &'a [Vec<Layer>],
    assets: &'a [Asset],
    /// The points of each layer counted already.
    known: Vec<Vec<Option<f64>>>,
}

impl Drawn<'_> {
    /// None if it's too much, or inside itself.
    fn composition(&mut self, at: usize, deep: usize) -> Option<f64> {
        let mut points = 0.0;
        for layer in 0..self.compositions[at].len() {
            points += self.layer(at, layer, deep)?;
        }
        (points <= DRAWN).then_some(points)
    }

    fn layer(&mut self, at: usize, nth: usize, deep: usize) -> Option<f64> {
        // Counted layers can't lead back, so a circle ends here too.
        if deep > CHAIN {
            return None;
        }
        if let Some(points) = self.known[at][nth] {
            return Some(points);
        }
        let layers = &self.compositions[at];
        let layer = &layers[nth];
        let mut points = layer.points;
        if layer.matte {
            let masked_by = match layer.matte_index {
                Some(index) => layers.iter().position(|other| other.index == Some(index)),
                None => nth.checked_sub(1),
            };
            if let Some(mask) = masked_by {
                points += self.layer(at, mask, deep + 1)?;
            }
        }
        if let Some(id) = layer.shows.filter(|_| layer.kind == 0) {
            let assets = self.assets;
            for asset in assets.iter().filter(|asset| asset.id == id) {
                // A picture would be taken for layers.
                points += self.composition(asset.layers?, deep + 1)?;
            }
        }
        self.known[at][nth] = Some(points);
        (points <= DRAWN).then_some(points)
    }
}

/// `json` as ThorVG can read and draw it without trusting anything false.
pub(super) fn sound(json: &[u8]) -> Option<Cow<'_, [u8]>> {
    let whole: Json<'_> = serde_json::from_slice(json).ok()?;
    let check = Check {
        json: &whole,
        curves: OnceCell::new(),
        hidden_braces: json.windows(6).any(|text| {
            text.starts_with(b"\\u007") && matches!(text[5], b'b' | b'B' | b'd' | b'D')
        }),
        hidden: RefCell::default(),
    };
    let root = whole.map()?;
    let mut compositions = vec![check.layers(one(root, "layers")??)?];
    let mut assets = Vec::new();
    for (key, value) in root {
        match &**key {
            "v" | "nm" => {
                value.text()?;
            }
            "fr" | "ip" | "op" | "w" | "h" => {
                value.number()?;
            }
            "assets" => {
                for asset in few(value)? {
                    let asset = asset.map()?;
                    let id = match one(asset, "id")? {
                        Some(Json::Text(id)) => hash(id),
                        Some(id) => hash(&id.whole()?.to_string()),
                        None => 0,
                    };
                    for (key, value) in asset {
                        match &**key {
                            "u" | "sid" => {
                                value.text()?;
                            }
                            // Base64 has nothing else.
                            "p" if !value.text()?.is_ascii()
                                && value.text()?.starts_with("data:") =>
                            {
                                return None;
                            }
                            "w" | "h" | "e" => {
                                value.number()?;
                            }
                            _ => {}
                        }
                    }
                    let source = one(asset, "p")?.is_some();
                    let layers = match one(asset, "layers")? {
                        Some(layers) => {
                            compositions.push(check.layers(layers)?);
                            Some(compositions.len() - 1)
                        }
                        None => None,
                    };
                    if source || layers.is_some() {
                        assets.push(Asset {
                            id,
                            layers: layers.filter(|_| !source),
                        });
                    }
                }
            }
            "fonts" => fonts(value)?,
            "chars" => check.letters(value)?,
            "markers" => {
                for marker in value.list()? {
                    for (key, value) in marker.map()? {
                        match &**key {
                            "cm" => {
                                value.text()?;
                            }
                            "tm" | "dr" => {
                                value.number()?;
                            }
                            _ => {}
                        }
                    }
                }
            }
            // Read by counting braces past the file's end, and put in place of
            // values of another kind. By another name they're left alone, and
            // what they'd replace is drawn.
            "slots" => check.hidden.borrow_mut().push(key),
            _ => {}
        }
    }
    Drawn {
        known: compositions
            .iter()
            .map(|layers| vec![None; layers.len()])
            .collect(),
        compositions: &compositions,
        assets: &assets,
    }
    .composition(0, 0)?;
    let mut given = Cow::Borrowed(json);
    for name in check.hidden.into_inner() {
        // Its place in the file; one written with escapes was put together
        // elsewhere, and has none.
        let at = (name.as_ptr() as usize).checked_sub(json.as_ptr() as usize)?;
        if at + name.len() > json.len() {
            return None;
        }
        given.to_mut()[at..at + name.len()].fill(b'_');
    }
    Some(given)
}
