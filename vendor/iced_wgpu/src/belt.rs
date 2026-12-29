//! BACKCORD port: wgpu 27's `StagingBelt`, which keeps every chunk it
//! ever made. A chunk made for one large write, a picture or a stream's
//! frame bigger than the belt's chunks, stays mapped in the process's
//! memory until the window closes: on Windows each is write-combined
//! memory the driver gives back only when the buffer is dropped. This belt
//! drops the chunks nothing has written to for a while, keeping one of its
//! own size, so a belt holds what the last few seconds' frames needed.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use wgpu::util::align_to;
use wgpu::{
    Buffer, BufferAddress, BufferDescriptor, BufferSize, BufferSlice,
    BufferUsages, BufferViewMut, CommandEncoder, Device, MapMode,
};

/// How long a chunk nothing wrote to is kept for the next frame.
const KEPT_FOR: Duration = Duration::from_secs(5);

/// Uploads data to the GPU through chunks of mapped memory, reused once
/// the GPU has copied from them, as wgpu's own belt does.
pub struct StagingBelt {
    chunk_size: BufferAddress,
    active_chunks: Vec<Chunk>,
    closed_chunks: Vec<Chunk>,
    free_chunks: Vec<Chunk>,
    /// The size of each chunk larger than the belt's own that the GPU still
    /// has, and when its commands were submitted.
    away: Vec<(BufferAddress, Instant)>,
    sender: Exclusive<mpsc::Sender<Chunk>>,
    receiver: Exclusive<mpsc::Receiver<Chunk>>,
}

impl StagingBelt {
    /// A belt whose chunks are `chunk_size` bytes, or as large as a write
    /// that needs more.
    pub fn new(chunk_size: BufferAddress) -> Self {
        let (sender, receiver) = mpsc::channel();
        StagingBelt {
            chunk_size,
            active_chunks: Vec::new(),
            closed_chunks: Vec::new(),
            free_chunks: Vec::new(),
            away: Vec::new(),
            sender: Exclusive::new(sender),
            receiver: Exclusive::new(receiver),
        }
    }

    /// Writes `size` bytes to `target` at `offset` through the belt: the
    /// view returned is where they go.
    pub fn write_buffer(
        &mut self,
        encoder: &mut CommandEncoder,
        target: &Buffer,
        offset: BufferAddress,
        size: BufferSize,
        device: &Device,
    ) -> BufferViewMut {
        let slice_of_belt = self.allocate(
            size,
            const { BufferSize::new(wgpu::COPY_BUFFER_ALIGNMENT).unwrap() },
            device,
        );
        encoder.copy_buffer_to_buffer(
            slice_of_belt.buffer(),
            slice_of_belt.offset(),
            target,
            offset,
            size.get(),
        );
        slice_of_belt.get_mapped_range_mut()
    }

    /// A mapped slice of `size` bytes at `alignment`, to copy from once
    /// written.
    pub fn allocate(
        &mut self,
        size: BufferSize,
        alignment: BufferSize,
        device: &Device,
    ) -> BufferSlice<'_> {
        assert!(
            alignment.get().is_power_of_two(),
            "alignment must be a power of two, not {alignment}"
        );
        let alignment = alignment.get().max(wgpu::MAP_ALIGNMENT);
        crate::tally::uploads(size.get());

        let mut chunk = if let Some(index) = self
            .active_chunks
            .iter()
            .position(|chunk| chunk.can_allocate(size, alignment))
        {
            self.active_chunks.swap_remove(index)
        } else {
            self.receive_chunks();

            // The smallest free chunk the write fits in, so a picture's
            // large chunk isn't taken for a few vertices.
            if let Some(index) = self
                .free_chunks
                .iter()
                .enumerate()
                .filter(|(_, chunk)| chunk.can_allocate(size, alignment))
                .min_by_key(|(_, chunk)| chunk.buffer.size())
                .map(|(index, _)| index)
            {
                self.free_chunks.swap_remove(index)
            } else {
                Chunk {
                    buffer: device.create_buffer(&BufferDescriptor {
                        label: Some("iced_wgpu staging belt"),
                        size: self.chunk_size.max(size.get()),
                        usage: BufferUsages::MAP_WRITE | BufferUsages::COPY_SRC,
                        mapped_at_creation: true,
                    }),
                    offset: 0,
                    freed: Instant::now(),
                }
            }
        };

        let allocation_offset = chunk.allocate(size, alignment);

        self.active_chunks.push(chunk);
        let chunk = self.active_chunks.last().unwrap();

        chunk
            .buffer
            .slice(allocation_offset..allocation_offset + size.get())
    }

    /// Closes the chunks written to, before their commands are submitted.
    pub fn finish(&mut self) {
        for chunk in self.active_chunks.drain(..) {
            chunk.buffer.unmap();
            self.closed_chunks.push(chunk);
        }
    }

    /// Takes back the closed chunks once the GPU has copied from them, after
    /// their commands are submitted, and drops the free ones unused for
    /// [`KEPT_FOR`].
    pub fn recall(&mut self) {
        self.receive_chunks();
        let now = Instant::now();
        self.drop_unused(now);

        for mut chunk in self.closed_chunks.drain(..) {
            chunk.freed = now;
            if chunk.buffer.size() > self.chunk_size {
                self.away.push((chunk.buffer.size(), now));
            }
            let sender = self.sender.get_mut().clone();
            chunk
                .buffer
                .clone()
                .slice(..)
                .map_async(MapMode::Write, move |_| {
                    let _ = sender.send(chunk);
                });
        }
    }

    fn receive_chunks(&mut self) {
        let now = Instant::now();
        while let Ok(mut chunk) = self.receiver.get_mut().try_recv() {
            chunk.offset = 0;
            // A large one counts from its last use: in a still window it
            // comes back only with the frame that is to let it go.
            let size = chunk.buffer.size();
            if size > self.chunk_size {
                let sent = (size, chunk.freed);
                if let Some(at) = self.away.iter().position(|one| *one == sent)
                {
                    let _ = self.away.swap_remove(at);
                }
            } else {
                chunk.freed = now;
            }
            self.free_chunks.push(chunk);
        }
    }

    /// Drops at once the free chunks larger than the belt's own, made for
    /// one large write, once the GPU has given them back: for a belt that
    /// waits for its uploads, as the image worker's does, and may then
    /// stay unused for long.
    pub fn drop_large(&mut self) {
        self.receive_chunks();
        let chunk_size = self.chunk_size;
        self.free_chunks
            .retain(|chunk| chunk.buffer.size() <= chunk_size);
    }

    /// When the chunks made for one large write go, if a frame ends by then;
    /// none when there are none worth one. Asked after [`Self::recall`].
    pub fn waits(&self) -> Option<Instant> {
        let free = self
            .free_chunks
            .iter()
            .map(|chunk| (chunk.buffer.size(), chunk.freed))
            .filter(|(size, _)| *size > self.chunk_size);
        crate::settle::until(free.chain(self.away.iter().copied()), KEPT_FOR)
    }

    /// Drops the free chunks unused for [`KEPT_FOR`] but one of the belt's
    /// own size, which the next frame would make again.
    fn drop_unused(&mut self, now: Instant) {
        let chunk_size = self.chunk_size;
        let mut kept_one = false;
        self.free_chunks.sort_by_key(|chunk| std::cmp::Reverse(chunk.freed));
        self.free_chunks.retain(|chunk| {
            if now.saturating_duration_since(chunk.freed) < KEPT_FOR {
                kept_one |= chunk.buffer.size() == chunk_size;
                return true;
            }
            if !kept_one && chunk.buffer.size() == chunk_size {
                kept_one = true;
                return true;
            }
            false
        });
    }
}

impl std::fmt::Debug for StagingBelt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StagingBelt")
            .field("chunk_size", &self.chunk_size)
            .field("active_chunks", &self.active_chunks.len())
            .field("closed_chunks", &self.closed_chunks.len())
            .field("free_chunks", &self.free_chunks.len())
            .finish_non_exhaustive()
    }
}

struct Chunk {
    buffer: Buffer,
    offset: BufferAddress,
    /// When the GPU last gave it back, or was given it for one larger than
    /// the belt's own.
    freed: Instant,
}

impl Chunk {
    fn can_allocate(&self, size: BufferSize, alignment: BufferAddress) -> bool {
        let alloc_start = align_to(self.offset, alignment);
        let alloc_end = alloc_start + size.get();

        alloc_end <= self.buffer.size()
    }

    fn allocate(
        &mut self,
        size: BufferSize,
        alignment: BufferAddress,
    ) -> BufferAddress {
        let alloc_start = align_to(self.offset, alignment);
        let alloc_end = alloc_start + size.get();

        assert!(alloc_end <= self.buffer.size());
        self.offset = alloc_end;
        alloc_start
    }
}

use exclusive::Exclusive;
mod exclusive {
    /// Sync because only `&mut` reaches it, as wgpu's own belt does.
    pub(super) struct Exclusive<T>(T);

    #[allow(unsafe_code)]
    unsafe impl<T> Sync for Exclusive<T> {}

    impl<T> Exclusive<T> {
        pub fn new(value: T) -> Self {
            Self(value)
        }

        pub fn get_mut(&mut self) -> &mut T {
            &mut self.0
        }
    }
}
