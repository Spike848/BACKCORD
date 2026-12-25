use std::marker::PhantomData;
use std::num::NonZeroU64;
use std::ops::RangeBounds;

pub const MAX_WRITE_SIZE: usize = 100 * 1024;

const MAX_WRITE_SIZE_U64: NonZeroU64 = NonZeroU64::new(MAX_WRITE_SIZE as u64)
    .expect("MAX_WRITE_SIZE must be non-zero");

#[derive(Debug)]
pub struct Buffer<T> {
    label: &'static str,
    size: u64,
    usage: wgpu::BufferUsages,
    pub(crate) raw: wgpu::Buffer,
    type_: PhantomData<T>,
}

impl<T: bytemuck::Pod> Buffer<T> {
    pub fn new(
        device: &wgpu::Device,
        label: &'static str,
        amount: usize,
        usage: wgpu::BufferUsages,
    ) -> Self {
        let size = next_copy_size::<T>(amount);

        let raw = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size,
            usage,
            mapped_at_creation: false,
        });

        Self {
            label,
            size,
            usage,
            raw,
            type_: PhantomData,
        }
    }

    pub fn resize(&mut self, device: &wgpu::Device, new_count: usize) -> bool {
        let new_size = next_copy_size::<T>(new_count);

        if self.size < new_size {
            self.raw = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(self.label),
                size: new_size,
                usage: self.usage,
                mapped_at_creation: false,
            });

            self.size = new_size;

            true
        } else {
            false
        }
    }

    /// Returns the size of the written bytes.
    pub fn write(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        belt: &mut crate::belt::StagingBelt,
        offset: usize,
        contents: &[T],
    ) -> usize {
        let bytes: &[u8] = bytemuck::cast_slice(contents);
        let mut bytes_written = 0;

        // Split write into multiple chunks if necessary
        while bytes_written + MAX_WRITE_SIZE < bytes.len() {
            belt.write_buffer(
                encoder,
                &self.raw,
                (offset + bytes_written) as u64,
                MAX_WRITE_SIZE_U64,
                device,
            )
            .copy_from_slice(
                &bytes[bytes_written..bytes_written + MAX_WRITE_SIZE],
            );

            bytes_written += MAX_WRITE_SIZE;
        }

        // There will always be some bytes left, since the previous
        // loop guarantees `bytes_written < bytes.len()`
        let bytes_left = ((bytes.len() - bytes_written) as u64)
            .try_into()
            .expect("non-empty write");

        // Write them
        belt.write_buffer(
            encoder,
            &self.raw,
            (offset + bytes_written) as u64,
            bytes_left,
            device,
        )
        .copy_from_slice(&bytes[bytes_written..]);

        bytes.len()
    }

    pub fn slice(
        &self,
        bounds: impl RangeBounds<wgpu::BufferAddress>,
    ) -> wgpu::BufferSlice<'_> {
        self.raw.slice(bounds)
    }

    pub fn range(&self, start: usize, end: usize) -> wgpu::BufferSlice<'_> {
        self.slice(
            start as u64 * std::mem::size_of::<T>() as u64
                ..end as u64 * std::mem::size_of::<T>() as u64,
        )
    }
}

/// BACKCORD port: what a GPU buffer was last written with, so that a layer
/// where nothing moved isn't written again each frame for one that did.
#[derive(Debug, Default)]
pub struct Kept {
    bytes: Vec<u8>,
    /// The device's errors by then: one since may have spoiled the write.
    errors: u32,
}

impl Kept {
    /// Whether the buffer has to be written with `parts`, one after the
    /// other, which it's then taken to hold. `errors` are the device's so
    /// far (`errors.rs` `count`).
    pub fn changed(&mut self, parts: &[&[u8]], errors: u32) -> bool {
        let length: usize = parts.iter().map(|part| part.len()).sum();
        let mut rest = self.bytes.as_slice();
        let same = self.errors == errors
            && rest.len() == length
            && parts.iter().all(|part| {
                let (own, after) = rest.split_at(part.len());
                rest = after;
                own == *part
            });

        if same {
            return false;
        }

        self.bytes.clear();
        for part in parts {
            self.bytes.extend_from_slice(part);
        }
        self.errors = errors;
        true
    }
}

/// BACKCORD port: two changes with no more than so many unchanged between them
/// are written as one: a few kilobytes more cost less than another copy.
const NEAR: usize = 32;

/// BACKCORD port: one GPU buffer for what every layer of a frame draws of a
/// kind, one layer after another. Stock had one for each layer, and Direct3D
/// 12 gives none less than 64 KiB: a hundred layers of a few boxes each took
/// megabytes. Only what differs from the last frame is written.
#[derive(Debug)]
pub struct Gathered<T> {
    label: &'static str,
    /// How many it has room for at first.
    least: usize,
    /// Made with the first there is to draw.
    buffer: Option<Buffer<T>>,
    /// What the buffer holds.
    held: Vec<T>,
    /// What the frame being prepared draws.
    next: Vec<T>,
    /// The device's errors by the last write: one since may have spoiled it.
    errors: u32,
}

impl<T: bytemuck::Pod> Gathered<T> {
    pub fn new(label: &'static str, least: usize) -> Self {
        Self {
            label,
            least,
            buffer: None,
            held: Vec::new(),
            next: Vec::new(),
            errors: 0,
        }
    }

    /// Adds what the next layer draws; the place of its first.
    pub fn push(&mut self, items: &[T]) -> usize {
        let start = self.next.len();
        self.next.extend_from_slice(items);
        start
    }

    /// Writes the layers added since the last time, once all are.
    pub fn upload(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        belt: &mut crate::belt::StagingBelt,
    ) {
        if self.next.is_empty() {
            return;
        }
        // By doubling, for a few more not to take another each frame.
        let room = self.next.len().next_power_of_two().max(self.least);
        let buffer = self.buffer.get_or_insert_with(|| {
            Buffer::new(
                device,
                self.label,
                room,
                wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            )
        });
        // A larger one holds nothing yet.
        if buffer.resize(device, room) {
            self.held.clear();
        }

        for changed in self.settle(crate::errors::count()) {
            if let Some(buffer) = &mut self.buffer {
                let _ = buffer.write(
                    device,
                    encoder,
                    belt,
                    changed.start * std::mem::size_of::<T>(),
                    &self.held[changed],
                );
            }
        }
    }

    /// Takes what was added for what the buffer holds, and tells which parts
    /// of it have to be written for that to be so. `errors` are the device's
    /// so far (`errors.rs` `count`).
    fn settle(&mut self, errors: u32) -> Vec<std::ops::Range<usize>> {
        if std::mem::replace(&mut self.errors, errors) != errors {
            self.held.clear();
        }

        let mut parts: Vec<std::ops::Range<usize>> = Vec::new();
        for (at, new) in self.next.iter().enumerate() {
            let same = self.held.get(at).is_some_and(|old| {
                bytemuck::bytes_of(old) == bytemuck::bytes_of(new)
            });
            if same {
                continue;
            }
            match parts.last_mut() {
                Some(part) if at - part.end <= NEAR => part.end = at + 1,
                _ => parts.push(at..at + 1),
            }
        }

        std::mem::swap(&mut self.held, &mut self.next);
        self.next.clear();
        parts
    }

    /// The buffer, once something was written.
    pub fn slice(&self) -> Option<wgpu::BufferSlice<'_>> {
        self.buffer.as_ref().map(|buffer| buffer.slice(..))
    }
}

fn next_copy_size<T>(amount: usize) -> u64 {
    let align_mask = wgpu::COPY_BUFFER_ALIGNMENT - 1;

    (((std::mem::size_of::<T>() * amount).next_power_of_two() as u64
        + align_mask)
        & !align_mask)
        .max(wgpu::COPY_BUFFER_ALIGNMENT)
}

#[cfg(test)]
mod tests {
    use super::{Gathered, Kept};
    use std::ops::Range;

    /// Where each part starts and ends.
    fn places(parts: &[Range<usize>]) -> Vec<(usize, usize)> {
        parts.iter().map(|part| (part.start, part.end)).collect()
    }

    /// A hundred layers in one buffer, one of them with something moving:
    /// only that is written again, and nothing when nothing moves.
    #[test]
    fn only_what_moved_is_written_again() {
        let mut layers = Gathered::<[u32; 2]>::new("test", 500);
        let mut frame = |moved: u32, count: u32, errors: u32| {
            for at in 0..count {
                let start = layers.push(&[
                    [at, 0],
                    [at, if at == 7 { moved } else { 0 }],
                ]);
                assert_eq!(start, at as usize * 2);
            }
            places(&layers.settle(errors))
        };
        assert_eq!(frame(0, 100, 0), vec![(0, 200)]);
        for moved in 1..60 {
            assert_eq!(frame(moved, 100, 0), vec![(15, 16)]);
            assert_eq!(frame(moved, 100, 0), vec![]);
        }
        // Layers that go leave the others where they were; those that come
        // are written, even as they were before.
        assert_eq!(frame(59, 60, 0), vec![]);
        assert_eq!(frame(59, 100, 0), vec![(120, 200)]);
        // After an error of the device's, all of it.
        assert_eq!(frame(59, 100, 1), vec![(0, 200)]);
        assert_eq!(frame(59, 100, 1), vec![]);
    }

    /// Two things that move far apart don't have all between them written.
    #[test]
    fn what_lies_between_two_changes_is_not_written() {
        let mut boxes = Gathered::<u32>::new("test", 500);
        let mut frame = |moved: &[usize]| {
            let mut all = [0; 1000];
            for &at in moved {
                all[at] = 1;
            }
            let _ = boxes.push(&all);
            places(&boxes.settle(0))
        };
        assert_eq!(frame(&[]), vec![(0, 1000)]);
        assert_eq!(frame(&[3, 6, 990]), vec![(3, 7), (990, 991)]);
        assert_eq!(frame(&[3, 6, 990]), vec![]);
    }

    #[test]
    fn an_error_of_the_device_has_it_written_again() {
        let mut kept = Kept::default();
        assert!(kept.changed(&[&[1, 2, 3]], 0));
        assert!(!kept.changed(&[&[1], &[2, 3]], 0), "the same bytes");
        assert!(kept.changed(&[&[1, 2, 3]], 1));
        assert!(!kept.changed(&[&[1, 2, 3]], 1));
        assert!(kept.changed(&[&[1, 2]], 1));
        assert!(kept.changed(&[&[1, 2, 3]], 1));
    }
}
