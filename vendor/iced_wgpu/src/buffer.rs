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

fn next_copy_size<T>(amount: usize) -> u64 {
    let align_mask = wgpu::COPY_BUFFER_ALIGNMENT - 1;

    (((std::mem::size_of::<T>() * amount).next_power_of_two() as u64
        + align_mask)
        & !align_mask)
        .max(wgpu::COPY_BUFFER_ALIGNMENT)
}

#[cfg(test)]
mod tests {
    use super::Kept;

    /// A hundred layers, one of them with something moving: the others are
    /// written once, not once a frame.
    #[test]
    fn only_the_layer_that_moved_is_written_again() {
        let mut layers: Vec<Kept> =
            (0..100).map(|_| Kept::default()).collect();
        let mut writes = 0;
        for frame in 0..60u8 {
            for (at, layer) in layers.iter_mut().enumerate() {
                let moved = if at == 7 { frame } else { 0 };
                if layer.changed(&[&[1, 2], &[moved]], 0) {
                    writes += 1;
                }
            }
        }
        assert_eq!(writes, 100 + 59);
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
