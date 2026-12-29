use crate::core::{self, Size};
use crate::graphics::Shell;
use crate::image::atlas;
use crate::image::atlas::pages::Pages;

#[cfg(all(feature = "image", not(target_arch = "wasm32")))]
use worker::Worker;

#[cfg(feature = "image")]
use std::collections::HashMap;

use std::sync::Arc;

/// BACKCORD port: the size of the staging chunks pictures are uploaded
/// through. The frame's own, for vertices, are 100 KB: one held a single
/// moving avatar of 128 by 128, so each avatar on screen took, mapped and
/// gave back a GPU buffer of its own every frame. One of these holds ten.
const CHUNK_SIZE: u64 = 1024 * 1024;

pub struct Cache {
    /// BACKCORD port: the textures small pictures share.
    pages: Pages,
    /// BACKCORD port: what the frame's pictures are uploaded through.
    belt: crate::belt::StagingBelt,
    #[cfg(feature = "image")]
    raster: Raster,
    /// BACKCORD port: large pictures' own textures, a video's frames.
    #[cfg(feature = "image")]
    frames: crate::image::frames::Frames,
    /// BACKCORD port: a video's texture went since it was last asked.
    #[cfg(feature = "image")]
    video_ended: bool,
    #[cfg(feature = "svg")]
    vector: crate::image::vector::Cache,
    #[cfg(all(feature = "image", not(target_arch = "wasm32")))]
    worker: Worker,
}

impl Cache {
    pub fn new(
        _device: &wgpu::Device,
        _queue: &wgpu::Queue,
        backend: wgpu::Backend,
        layout: wgpu::BindGroupLayout,
        _shell: &Shell,
    ) -> Self {
        #[cfg(all(feature = "image", not(target_arch = "wasm32")))]
        let worker =
            Worker::new(_device, _queue, backend, layout.clone(), _shell);

        Self {
            #[cfg(feature = "image")]
            frames: crate::image::frames::Frames::new(backend, layout.clone()),
            #[cfg(feature = "image")]
            video_ended: false,
            pages: Pages::new(backend, layout),
            belt: crate::belt::StagingBelt::new(CHUNK_SIZE),
            #[cfg(feature = "image")]
            raster: Raster {
                cache: crate::image::raster::Cache::default(),
                pending: HashMap::new(),
            },
            #[cfg(feature = "svg")]
            vector: crate::image::vector::Cache::default(),
            #[cfg(all(feature = "image", not(target_arch = "wasm32")))]
            worker,
        }
    }

    #[cfg(feature = "image")]
    pub fn allocate_image(
        &mut self,
        handle: &core::image::Handle,
        callback: impl FnOnce(Result<core::image::Allocation, core::image::Error>)
        + Send
        + 'static,
    ) {
        use crate::image::raster::Memory;

        let callback = Box::new(callback);

        if let Some(callbacks) = self.raster.pending.get_mut(&handle.id()) {
            callbacks.push(callback);
            return;
        }

        if let Some(Memory::Device {
            allocation, entry, ..
        }) = self.raster.cache.get_mut(handle)
        {
            if let Some(allocation) = allocation
                .as_ref()
                .and_then(core::image::Allocation::upgrade)
            {
                callback(Ok(allocation));
                return;
            }

            #[allow(unsafe_code)]
            let new = unsafe { core::image::allocate(handle, entry.size()) };
            *allocation = Some(new.downgrade());
            callback(Ok(new));

            return;
        }

        let _ = self.raster.pending.insert(handle.id(), vec![callback]);

        #[cfg(not(target_arch = "wasm32"))]
        self.worker.load(handle);
    }

    #[cfg(feature = "image")]
    pub fn load_image(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        handle: &core::image::Handle,
    ) -> Result<core::image::Allocation, core::image::Error> {
        use crate::image::raster::Memory;

        if !self.raster.cache.contains(handle) {
            self.raster.cache.insert(handle, Memory::load(handle));
        }

        match self.raster.cache.get_mut(handle).unwrap() {
            Memory::Host(image) => {
                let mut encoder = device.create_command_encoder(
                    &wgpu::CommandEncoderDescriptor {
                        label: Some("raster image upload"),
                    },
                );

                let place = self.pages.upload(
                    device,
                    &mut encoder,
                    &mut self.belt,
                    image.width(),
                    image.height(),
                    image,
                );

                self.belt.finish();
                let submission = queue.submit([encoder.finish()]);
                self.belt.recall();

                let Some(place) = place else {
                    return Err(core::image::Error::OutOfMemory);
                };

                let _ = device.poll(wgpu::PollType::Wait {
                    submission_index: Some(submission),
                    timeout: None,
                });

                #[allow(unsafe_code)]
                let allocation = unsafe {
                    core::image::allocate(
                        handle,
                        Size::new(image.width(), image.height()),
                    )
                };

                self.raster.cache.insert(
                    handle,
                    Memory::Device {
                        entry: place.entry,
                        page: Some(place.page),
                        bind_group: place.bind_group,
                        allocation: Some(allocation.downgrade()),
                    },
                );

                Ok(allocation)
            }
            Memory::Device {
                entry, allocation, ..
            } => {
                if let Some(allocation) = allocation
                    .as_ref()
                    .and_then(core::image::Allocation::upgrade)
                {
                    return Ok(allocation);
                }

                #[allow(unsafe_code)]
                let new =
                    unsafe { core::image::allocate(handle, entry.size()) };

                *allocation = Some(new.downgrade());

                Ok(new)
            }
            Memory::Error(error) => Err(error.clone()),
        }
    }

    #[cfg(feature = "image")]
    pub fn measure_image(
        &mut self,
        handle: &core::image::Handle,
    ) -> Option<Size<u32>> {
        self.receive();

        // BACKCORD port: told without its pixels, which only a frame that
        // draws it wants.
        if !self.raster.cache.contains(handle)
            && let Some(size) = crate::image::raster::packed_size(handle)
        {
            return Some(size);
        }

        let image = load_image(
            &mut self.raster.cache,
            &mut self.raster.pending,
            #[cfg(not(target_arch = "wasm32"))]
            &self.worker,
            handle,
            None,
        )?;

        Some(image.dimensions())
    }

    #[cfg(feature = "svg")]
    pub fn measure_svg(&mut self, handle: &core::svg::Handle) -> Size<u32> {
        // TODO: Concurrency
        self.vector.load(handle).viewport_dimensions()
    }

    #[cfg(feature = "image")]
    pub fn upload_raster(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        handle: &core::image::Handle,
    ) -> Option<(&atlas::Entry, &Arc<wgpu::BindGroup>)> {
        use crate::image::raster::Memory;

        self.receive();
        self.forget_written_over();

        let memory = load_image(
            &mut self.raster.cache,
            &mut self.raster.pending,
            #[cfg(not(target_arch = "wasm32"))]
            &self.worker,
            handle,
            None,
        )?;

        if let Memory::Device {
            entry,
            page,
            bind_group,
            ..
        } = memory
        {
            if page.is_none() {
                self.frames.draws(handle.id());
            }
            return Some((entry, bind_group));
        }

        let image = memory.host()?;

        // BACKCORD port: a 1080p video frame (8 MiB) comes as a new handle
        // every frame. Uploaded on the worker, it is never ready before the
        // next one replaces it, and the stream never shows; upload frames up
        // to 4K in the frame itself.
        const MAX_SYNC_SIZE: usize = 3840 * 2160 * 4 + 1;

        // TODO: Concurrent Wasm support
        if image.len() < MAX_SYNC_SIZE || cfg!(target_arch = "wasm32") {
            // BACKCORD port: a large one in a texture of its own, which the
            // next frame of its size writes over.
            let own = self.frames.upload(
                device,
                encoder,
                &mut self.belt,
                handle.id(),
                image.dimensions(),
                &image,
            );

            let (entry, page, bind_group) = match own {
                Some((entry, bind_group)) => (entry, None, bind_group),
                None => {
                    let place = self.pages.upload(
                        device,
                        encoder,
                        &mut self.belt,
                        image.width(),
                        image.height(),
                        &image,
                    )?;
                    (place.entry, Some(place.page), place.bind_group)
                }
            };

            *memory = Memory::Device {
                entry,
                page,
                bind_group,
                allocation: None,
            };

            if let Memory::Device {
                entry, bind_group, ..
            } = memory
            {
                return Some((entry, bind_group));
            }
        }

        if !self.raster.pending.contains_key(&handle.id()) {
            let _ = self.raster.pending.insert(handle.id(), Vec::new());

            #[cfg(not(target_arch = "wasm32"))]
            self.worker.upload(handle, image);
        }

        None
    }

    #[cfg(feature = "svg")]
    pub fn upload_vector(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        handle: &core::svg::Handle,
        color: Option<core::Color>,
        size: Size,
        scale: f32,
    ) -> Option<(&atlas::Entry, &Arc<wgpu::BindGroup>)> {
        // TODO: Concurrency
        self.vector
            .upload(
                device,
                encoder,
                &mut self.belt,
                handle,
                color,
                size,
                scale,
                &mut self.pages,
            )
            .map(|place| (&place.entry, &place.bind_group))
    }

    /// BACKCORD port: closes what the frame's pictures were written to,
    /// before its commands are submitted.
    pub fn finish(&mut self) {
        self.belt.finish();
    }

    /// BACKCORD port: takes it back once they are.
    pub fn recall(&mut self) {
        self.belt.recall();
    }

    pub fn trim(&mut self) {
        let now = std::time::Instant::now();

        #[cfg(feature = "image")]
        {
            self.receive();
            self.video_ended |= self.frames.ended();
            self.forget_written_over();
            self.raster.cache.trim(now, |id, page, entry, _bind_group| {
                if let Some(page) = page {
                    self.pages.remove(page, entry, now);
                    return;
                }
                if self.frames.give_back(id, now) {
                    return;
                }
                #[cfg(not(target_arch = "wasm32"))]
                self.worker.drop(_bind_group.clone());
            });
            self.frames.trim(now);

            if let Some(sparse) = self.pages.sparse(now) {
                self.raster.cache.leave(sparse, |entry| {
                    self.pages.remove(sparse, entry, now);
                });
            }
        }

        #[cfg(feature = "svg")]
        self.vector.trim(&mut self.pages, now); // TODO: Concurrency

        self.pages.trim(now);
    }

    /// BACKCORD port: until when the last of what no frame draws any more is
    /// kept, if a frame ends by then ([`crate::settle`]); none when nothing
    /// worth one is. Asked once the frame's uploads are recalled.
    pub fn waits(&self) -> Option<std::time::Instant> {
        let waits = self.pages.waits().max(self.belt.waits());
        #[cfg(feature = "image")]
        let waits =
            waits.max(self.raster.cache.waits()).max(self.frames.waits());
        waits
    }

    /// BACKCORD port: whether a video's texture went, as it was drawn no more,
    /// since this was last asked.
    #[cfg(feature = "image")]
    pub fn video_ended(&mut self) -> bool {
        std::mem::take(&mut self.video_ended)
    }

    /// BACKCORD port: a video's last frame, whose texture its next one took,
    /// is uploaded again if it's ever drawn again.
    #[cfg(feature = "image")]
    fn forget_written_over(&mut self) {
        while let Some(id) = self.frames.written_over() {
            self.raster.cache.forget(id);
        }
    }

    #[cfg(feature = "image")]
    fn receive(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        while let Ok(work) = self.worker.try_recv() {
            use crate::image::raster::Memory;

            match work {
                worker::Work::Upload {
                    handle,
                    entry,
                    bind_group,
                } => {
                    let callbacks = self.raster.pending.remove(&handle.id());

                    let allocation = if let Some(callbacks) = callbacks {
                        #[allow(unsafe_code)]
                        let allocation = unsafe {
                            core::image::allocate(&handle, entry.size())
                        };

                        let reference = allocation.downgrade();

                        for callback in callbacks {
                            callback(Ok(allocation.clone()));
                        }

                        Some(reference)
                    } else {
                        None
                    };

                    self.raster.cache.insert(
                        &handle,
                        Memory::Device {
                            entry,
                            page: None,
                            bind_group,
                            allocation,
                        },
                    );
                }
                worker::Work::Error { handle, error } => {
                    let callbacks = self.raster.pending.remove(&handle.id());

                    if let Some(callbacks) = callbacks {
                        for callback in callbacks {
                            callback(Err(error.clone()));
                        }
                    }

                    self.raster.cache.insert(&handle, Memory::Error(error));
                }
            }
        }
    }
}

#[cfg(all(feature = "image", not(target_arch = "wasm32")))]
impl Drop for Cache {
    fn drop(&mut self) {
        self.worker.quit();
    }
}

#[cfg(feature = "image")]
struct Raster {
    cache: crate::image::raster::Cache,
    pending: HashMap<core::image::Id, Vec<Callback>>,
}

#[cfg(feature = "image")]
type Callback =
    Box<dyn FnOnce(Result<core::image::Allocation, core::image::Error>) + Send>;

#[cfg(feature = "image")]
fn load_image<'a>(
    cache: &'a mut crate::image::raster::Cache,
    pending: &mut HashMap<core::image::Id, Vec<Callback>>,
    #[cfg(not(target_arch = "wasm32"))] worker: &Worker,
    handle: &core::image::Handle,
    callback: Option<Callback>,
) -> Option<&'a mut crate::image::raster::Memory> {
    use crate::image::raster::Memory;

    if !cache.contains(handle) {
        if cfg!(target_arch = "wasm32") {
            // TODO: Concurrent support for Wasm
            cache.insert(handle, Memory::load(handle));
        } else if matches!(handle, core::image::Handle::Rgba { .. })
            || crate::image::raster::packed_size(handle).is_some()
        {
            // Load RGBA handles synchronously, since it's very cheap
            // BACKCORD port: and those the app keeps packed, so none is
            // missing from the frame that draws it.
            cache.insert(handle, Memory::load(handle));
        } else if !pending.contains_key(&handle.id()) {
            let _ = pending.insert(handle.id(), Vec::from_iter(callback));

            #[cfg(not(target_arch = "wasm32"))]
            worker.load(handle);
        }
    }

    cache.get_mut(handle)
}

#[cfg(all(feature = "image", not(target_arch = "wasm32")))]
mod worker {
    use crate::core::Bytes;
    use crate::core::image;
    use crate::graphics::Shell;
    use crate::image::atlas::{self, Atlas};
    use crate::image::raster;

    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    /// BACKCORD port: how often the worker looks whether the GPU has its
    /// picture.
    const LOOK: Duration = Duration::from_millis(1);

    pub struct Worker {
        jobs: mpsc::SyncSender<Job>,
        quit: mpsc::SyncSender<()>,
        work: mpsc::Receiver<Work>,
        handle: Option<std::thread::JoinHandle<()>>,
    }

    impl Worker {
        pub fn new(
            device: &wgpu::Device,
            queue: &wgpu::Queue,
            backend: wgpu::Backend,
            texture_layout: wgpu::BindGroupLayout,
            shell: &Shell,
        ) -> Self {
            let (jobs_sender, jobs_receiver) = mpsc::sync_channel(1_000);
            let (quit_sender, quit_receiver) = mpsc::sync_channel(1);
            let (work_sender, work_receiver) = mpsc::sync_channel(1_000);

            let instance = Instance {
                device: device.clone(),
                queue: queue.clone(),
                backend,
                texture_layout,
                shell: shell.clone(),
                // BACKCORD port: 4 MiB stock, one of which stayed mapped once
                // it had been used. A larger picture gets a chunk its size.
                belt: crate::belt::StagingBelt::new(super::CHUNK_SIZE),
                jobs: jobs_receiver,
                output: work_sender,
                quit: quit_receiver,
            };

            // BACKCORD port: named, so Windows' tools tell which thread it is.
            let handle = thread::Builder::new()
                .name("backcord-gpu-images".to_owned())
                .spawn(move || instance.run())
                .expect("start the image worker");

            Self {
                jobs: jobs_sender,
                quit: quit_sender,
                work: work_receiver,
                handle: Some(handle),
            }
        }

        pub fn load(&self, handle: &image::Handle) {
            let _ = self.jobs.send(Job::Load(handle.clone()));
        }

        pub fn upload(&self, handle: &image::Handle, image: raster::Image) {
            let _ = self.jobs.send(Job::Upload {
                handle: handle.clone(),
                width: image.width(),
                height: image.height(),
                rgba: image.into_raw(),
            });
        }

        pub fn drop(&self, bind_group: Arc<wgpu::BindGroup>) {
            let _ = self.jobs.send(Job::Drop(bind_group));
        }

        pub fn try_recv(&self) -> Result<Work, mpsc::TryRecvError> {
            self.work.try_recv()
        }

        pub fn quit(&mut self) {
            let _ = self.quit.try_send(());
            let _ = self.jobs.send(Job::Quit);
            let _ = self.handle.take().map(thread::JoinHandle::join);
        }
    }

    pub struct Instance {
        device: wgpu::Device,
        queue: wgpu::Queue,
        backend: wgpu::Backend,
        texture_layout: wgpu::BindGroupLayout,
        shell: Shell,
        belt: crate::belt::StagingBelt,
        jobs: mpsc::Receiver<Job>,
        output: mpsc::SyncSender<Work>,
        quit: mpsc::Receiver<()>,
    }

    #[derive(Debug)]
    enum Job {
        Load(image::Handle),
        Upload {
            handle: image::Handle,
            rgba: Bytes,
            width: u32,
            height: u32,
        },
        Drop(Arc<wgpu::BindGroup>),
        Quit,
    }

    pub enum Work {
        Upload {
            handle: image::Handle,
            entry: atlas::Entry,
            bind_group: Arc<wgpu::BindGroup>,
        },
        Error {
            handle: image::Handle,
            error: image::Error,
        },
    }

    impl Instance {
        fn run(mut self) {
            loop {
                if self.quit.try_recv().is_ok() {
                    return;
                }

                let Ok(job) = self.jobs.recv() else {
                    return;
                };

                match job {
                    Job::Load(handle) => {
                        match crate::graphics::image::load(&handle) {
                            Ok(image) => self.upload(
                                handle,
                                image.width(),
                                image.height(),
                                image.into_raw(),
                                Shell::invalidate_layout,
                            ),
                            Err(error) => {
                                let _ = self
                                    .output
                                    .send(Work::Error { handle, error });
                            }
                        }
                    }
                    Job::Upload {
                        handle,
                        rgba,
                        width,
                        height,
                    } => {
                        self.upload(
                            handle,
                            width,
                            height,
                            rgba,
                            Shell::request_redraw,
                        );
                    }
                    Job::Drop(bind_group) => {
                        drop(bind_group);
                    }
                    Job::Quit => return,
                }
            }
        }

        fn upload(
            &mut self,
            handle: image::Handle,
            width: u32,
            height: u32,
            rgba: Bytes,
            callback: fn(&Shell),
        ) {
            let mut encoder = self.device.create_command_encoder(
                &wgpu::CommandEncoderDescriptor {
                    label: Some("raster image upload"),
                },
            );

            // BACKCORD port: the picture's own shape; stock made a square
            // of its longer side, nearly twice the memory for a 16:9 one.
            let mut atlas = Atlas::with_size(
                &self.device,
                self.backend,
                self.texture_layout.clone(),
                width,
                height,
            );

            let Some(entry) = atlas.upload(
                &self.device,
                &mut encoder,
                &mut self.belt,
                width,
                height,
                &rgba,
            ) else {
                return;
            };

            let output = self.output.clone();
            let shell = self.shell.clone();

            self.belt.finish();
            let _ = self.queue.submit([encoder.finish()]);
            self.belt.recall();

            let bind_group = atlas.bind_group().clone();

            let done = Arc::new(AtomicBool::new(false));
            let told = done.clone();

            self.queue.on_submitted_work_done(move || {
                let _ = output.send(Work::Upload {
                    handle,
                    entry,
                    bind_group,
                });

                callback(&shell);
                told.store(true, Ordering::Release);
            });

            // BACKCORD port: looked at, not waited for. wgpu waits holding
            // the locks a window's frame needs to be submitted and shown,
            // so the window stood still until the GPU had the picture.
            while !done.load(Ordering::Acquire) && !crate::errors::device_lost()
            {
                match self.device.poll(wgpu::PollType::Poll) {
                    Ok(status) if !status.is_queue_empty() => {
                        thread::sleep(LOOK);
                    }
                    Ok(_) | Err(_) => break,
                }
            }

            // BACKCORD port: a picture larger than the belt's chunks had
            // one of its own, given back now rather than kept mapped.
            self.belt.drop_large();
        }
    }
}
