//! What BACKCORD's memory is taken by, said by whoever holds it: rows of a
//! name, bytes and a count, which DevTools' memory table and the log's
//! `memory:` lines show. Nothing is worked out until it's asked for, but for
//! the [`Tally`]s, two additions as a large buffer is made and as it goes.
//! The rows name kinds of things, never a person, a place or an address.
//!
//! Sizes are of what BACKCORD keeps, not of what the allocator rounds them
//! up to; those of parsed state ([`weigh`]) are estimates.

use std::{
    borrow::Cow,
    fmt::Write as _,
    sync::atomic::{AtomicU64, Ordering::Relaxed},
};

use serde::ser::{self, Serialize};

/// One holder's line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Whose it is, such as "Discord", in English.
    pub area: &'static str,
    pub name: Cow<'static, str>,
    /// None where only how many there are is known.
    pub bytes: Option<u64>,
    pub count: Option<u64>,
    /// Another row holds these bytes too: they don't count twice.
    pub part: bool,
}

impl Row {
    pub fn new(
        area: &'static str,
        name: impl Into<Cow<'static, str>>,
        bytes: u64,
        count: usize,
    ) -> Self {
        Self {
            area,
            name: name.into(),
            bytes: Some(bytes),
            count: Some(count as u64),
            part: false,
        }
    }

    /// One whose count says nothing.
    pub fn sum(area: &'static str, name: &'static str, bytes: u64) -> Self {
        Self {
            count: None,
            ..Self::new(area, name, bytes, 0)
        }
    }

    /// The same bytes are in another row.
    #[must_use]
    pub fn part(self) -> Self {
        Self { part: true, ..self }
    }
}

/// The bytes the rows name in the heap, none twice.
pub fn named(rows: &[Row]) -> u64 {
    rows.iter()
        .filter(|row| !row.part)
        .filter_map(|row| row.bytes)
        .sum()
}

/// The buffers of a kind alive now, whichever thread holds them.
pub struct Tally {
    bytes: AtomicU64,
    count: AtomicU64,
}

impl Default for Tally {
    fn default() -> Self {
        Self::new()
    }
}

impl Tally {
    pub const fn new() -> Self {
        Self {
            bytes: AtomicU64::new(0),
            count: AtomicU64::new(0),
        }
    }

    /// Counts a buffer of `bytes` until what it gives drops.
    pub fn hold(&'static self, bytes: usize) -> Held {
        self.bytes.fetch_add(bytes as u64, Relaxed);
        self.count.fetch_add(1, Relaxed);
        Held {
            tally: self,
            bytes: bytes as u64,
        }
    }

    pub fn row(&self, area: &'static str, name: &'static str) -> Row {
        Row::new(
            area,
            name,
            self.bytes.load(Relaxed),
            self.count.load(Relaxed) as usize,
        )
    }
}

/// The voices a call plays, each with its decoder and the packets waiting in
/// it, weighed once a second.
pub static VOICES: Tally = Tally::new();
/// The packets of a call's cameras waiting for one before them, and the
/// frames being put together, one for each camera, weighed once a second.
pub static CAMERA_PACKETS: Tally = Tally::new();
/// The whole frames of a call's cameras, until they're decoded.
pub static CAMERA_FRAMES: Tally = Tally::new();

/// A buffer counted in a [`Tally`], kept beside it.
pub struct Held {
    tally: &'static Tally,
    bytes: u64,
}

impl Held {
    /// It holds `bytes` now.
    pub fn set(&mut self, bytes: usize) {
        self.tally.bytes.fetch_add(bytes as u64, Relaxed);
        self.tally.bytes.fetch_sub(self.bytes, Relaxed);
        self.bytes = bytes as u64;
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.tally.bytes.fetch_sub(self.bytes, Relaxed);
        self.tally.count.fetch_sub(1, Relaxed);
    }
}

/// A `String`'s, a `Vec`'s or a map's own fields.
const HEADER: u64 = 24;
/// What the allocator keeps with each allocation.
const ALLOCATION: u64 = 16;

/// The heap a text of these words takes.
pub fn text(words: &str) -> u64 {
    if words.is_empty() {
        0
    } else {
        words.len() as u64 + ALLOCATION
    }
}

/// The heap a hash map or set takes for entries of `T` with room for
/// `capacity` of them: a byte each besides, and an eighth left free.
pub fn table<T>(capacity: usize) -> u64 {
    (capacity + capacity / 7) as u64 * (size_of::<T>() as u64 + 1)
}

/// About what `value` takes in memory, from what it would save: its texts,
/// lists and numbers. What it doesn't save isn't in it, and what two parts
/// of it share counts for each. It allocates nothing.
pub fn weigh<T: Serialize + ?Sized>(value: &T) -> u64 {
    let mut weigher = Weigher { bytes: 0 };
    // A value that can't be saved weighs what it said until then.
    let _ = value.serialize(&mut weigher);
    weigher.bytes
}

struct Weigher {
    bytes: u64,
}

impl Weigher {
    fn add(&mut self, bytes: u64) -> Result<(), Unsaved> {
        self.bytes += bytes;
        Ok(())
    }
}

/// Counts what's written into it.
struct Length(u64);

impl std::fmt::Write for Length {
    fn write_str(&mut self, words: &str) -> std::fmt::Result {
        self.0 += words.len() as u64;
        Ok(())
    }
}

#[derive(Debug)]
struct Unsaved;

impl std::fmt::Display for Unsaved {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("can't be saved")
    }
}

impl std::error::Error for Unsaved {}

impl ser::Error for Unsaved {
    fn custom<T: std::fmt::Display>(_: T) -> Self {
        Self
    }
}

/// A number of each of these kinds takes its own size.
macro_rules! numbers {
    ($($name:ident: $kind:ty),* $(,)?) => {$(
        fn $name(self, _: $kind) -> Result<(), Unsaved> {
            self.add(size_of::<$kind>() as u64)
        }
    )*};
}

impl ser::Serializer for &mut Weigher {
    type Ok = ();
    type Error = Unsaved;
    type SerializeSeq = Self;
    type SerializeTuple = Self;
    type SerializeTupleStruct = Self;
    type SerializeTupleVariant = Self;
    type SerializeMap = Self;
    type SerializeStruct = Self;
    type SerializeStructVariant = Self;

    numbers! {
        serialize_bool: bool,
        serialize_i8: i8,
        serialize_i16: i16,
        serialize_i32: i32,
        serialize_i64: i64,
        serialize_u8: u8,
        serialize_u16: u16,
        serialize_u32: u32,
        serialize_u64: u64,
        serialize_f32: f32,
        serialize_f64: f64,
        serialize_char: char,
    }

    fn serialize_str(self, words: &str) -> Result<(), Unsaved> {
        self.add(HEADER + text(words))
    }

    fn serialize_bytes(self, bytes: &[u8]) -> Result<(), Unsaved> {
        self.add(HEADER + ALLOCATION + bytes.len() as u64)
    }

    fn collect_str<T: std::fmt::Display + ?Sized>(self, words: &T) -> Result<(), Unsaved> {
        let mut length = Length(0);
        let _ = write!(length, "{words}");
        self.add(HEADER + length.0)
    }

    /// Nothing, in the room of what isn't there: most often a text's.
    fn serialize_none(self) -> Result<(), Unsaved> {
        self.add(HEADER)
    }

    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Result<(), Unsaved> {
        value.serialize(self)
    }

    fn serialize_unit(self) -> Result<(), Unsaved> {
        Ok(())
    }

    fn serialize_unit_struct(self, _: &'static str) -> Result<(), Unsaved> {
        Ok(())
    }

    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
    ) -> Result<(), Unsaved> {
        self.add(1)
    }

    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        value: &T,
    ) -> Result<(), Unsaved> {
        value.serialize(self)
    }

    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        value: &T,
    ) -> Result<(), Unsaved> {
        self.add(8)?;
        value.serialize(self)
    }

    fn serialize_seq(self, _: Option<usize>) -> Result<Self, Unsaved> {
        self.add(HEADER)?;
        Ok(self)
    }

    fn serialize_tuple(self, _: usize) -> Result<Self, Unsaved> {
        Ok(self)
    }

    fn serialize_tuple_struct(self, _: &'static str, _: usize) -> Result<Self, Unsaved> {
        Ok(self)
    }

    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self, Unsaved> {
        self.add(8)?;
        Ok(self)
    }

    fn serialize_map(self, _: Option<usize>) -> Result<Self, Unsaved> {
        self.add(2 * HEADER)?;
        Ok(self)
    }

    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Self, Unsaved> {
        Ok(self)
    }

    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self, Unsaved> {
        self.add(8)?;
        Ok(self)
    }
}

impl ser::SerializeSeq for &mut Weigher {
    type Ok = ();
    type Error = Unsaved;

    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Unsaved> {
        value.serialize(&mut **self)
    }

    fn end(self) -> Result<(), Unsaved> {
        Ok(())
    }
}

impl ser::SerializeTuple for &mut Weigher {
    type Ok = ();
    type Error = Unsaved;

    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Unsaved> {
        value.serialize(&mut **self)
    }

    fn end(self) -> Result<(), Unsaved> {
        Ok(())
    }
}

impl ser::SerializeTupleStruct for &mut Weigher {
    type Ok = ();
    type Error = Unsaved;

    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Unsaved> {
        value.serialize(&mut **self)
    }

    fn end(self) -> Result<(), Unsaved> {
        Ok(())
    }
}

impl ser::SerializeTupleVariant for &mut Weigher {
    type Ok = ();
    type Error = Unsaved;

    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Unsaved> {
        value.serialize(&mut **self)
    }

    fn end(self) -> Result<(), Unsaved> {
        Ok(())
    }
}

impl ser::SerializeMap for &mut Weigher {
    type Ok = ();
    type Error = Unsaved;

    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Result<(), Unsaved> {
        key.serialize(&mut **self)
    }

    fn serialize_value<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Unsaved> {
        value.serialize(&mut **self)
    }

    fn end(self) -> Result<(), Unsaved> {
        Ok(())
    }
}

impl ser::SerializeStruct for &mut Weigher {
    type Ok = ();
    type Error = Unsaved;

    fn serialize_field<T: Serialize + ?Sized>(
        &mut self,
        _: &'static str,
        value: &T,
    ) -> Result<(), Unsaved> {
        value.serialize(&mut **self)
    }

    fn end(self) -> Result<(), Unsaved> {
        Ok(())
    }
}

impl ser::SerializeStructVariant for &mut Weigher {
    type Ok = ();
    type Error = Unsaved;

    fn serialize_field<T: Serialize + ?Sized>(
        &mut self,
        _: &'static str,
        value: &T,
    ) -> Result<(), Unsaved> {
        value.serialize(&mut **self)
    }

    fn end(self) -> Result<(), Unsaved> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tally_follows_its_buffers_as_they_come_grow_and_go() {
        static BUFFERS: Tally = Tally::new();
        let row = |bytes, count| Row::new("Test", "Buffers", bytes, count);
        let first = BUFFERS.hold(1000);
        let mut second = BUFFERS.hold(500);
        assert_eq!(BUFFERS.row("Test", "Buffers"), row(1500, 2));
        second.set(100);
        assert_eq!(BUFFERS.row("Test", "Buffers"), row(1100, 2));
        drop(first);
        assert_eq!(BUFFERS.row("Test", "Buffers"), row(100, 1));
        drop(second);
        assert_eq!(BUFFERS.row("Test", "Buffers"), row(0, 0));
    }

    #[test]
    fn a_value_weighs_its_texts_and_lists() {
        #[derive(serde::Serialize)]
        struct Kept {
            name: String,
            nick: Option<String>,
            ids: Vec<u64>,
            #[serde(skip)]
            unsaved: Vec<u8>,
        }
        let kept = Kept {
            name: "x".repeat(1000),
            nick: None,
            ids: vec![1; 100],
            unsaved: vec![0; 10],
        };
        assert_eq!(kept.unsaved.len(), 10);
        assert_eq!(weigh(&kept), (24 + 1000 + 16) + 24 + (24 + 800));
        assert_eq!(weigh(&vec![kept.name; 3]), 24 + 3 * 1040);
        let map = std::collections::BTreeMap::from([(1u64, "ab")]);
        assert_eq!(weigh(&map), 48 + 8 + 24 + 2 + 16);
    }

    #[test]
    fn bytes_another_row_has_too_count_once() {
        let rows = [
            Row::new("A", "All", 100, 2),
            Row::new("A", "Some", 60, 1).part(),
            Row::sum("B", "Else", 5),
            Row {
                bytes: None,
                ..Row::new("B", "Counted", 0, 3)
            },
        ];
        assert_eq!(named(&rows), 105);
    }
}
