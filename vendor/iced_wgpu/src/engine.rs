use crate::graphics::{Antialiasing, Shell};
use crate::primitive;
use crate::quad;
use crate::text;
use crate::triangle;

use std::sync::{Arc, RwLock};

/// BACKCORD port: what `thread` made; one that panicked panics here.
fn made<T>(thread: std::thread::ScopedJoinHandle<'_, T>) -> T {
    thread
        .join()
        .unwrap_or_else(|panicked| std::panic::resume_unwind(panicked))
}

#[derive(Clone)]
pub struct Engine {
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    pub(crate) format: wgpu::TextureFormat,

    pub(crate) quad_pipeline: quad::Pipeline,
    pub(crate) text_pipeline: text::Pipeline,
    pub(crate) triangle_pipeline: triangle::Pipeline,
    #[cfg(any(feature = "image", feature = "svg"))]
    pub(crate) image_pipeline: crate::image::Pipeline,
    pub(crate) primitive_storage: Arc<RwLock<primitive::Storage>>,
    _shell: Shell,
}

impl Engine {
    pub fn new(
        _adapter: &wgpu::Adapter,
        device: wgpu::Device,
        queue: wgpu::Queue,
        format: wgpu::TextureFormat,
        antialiasing: Option<Antialiasing>, // TODO: Initialize AA pipelines lazily
        shell: Shell,
    ) -> Self {
        // BACKCORD port: the shaders compiled at once, each kind of pipeline
        // on a thread of its own, while the window waits for all of them.
        #[cfg(any(feature = "image", feature = "svg"))]
        let backend = _adapter.get_info().backend;
        let (quad_pipeline, triangle_pipeline, _image) =
            std::thread::scope(|threads| {
                let quad =
                    threads.spawn(|| quad::Pipeline::new(&device, format));
                let triangle = threads.spawn(|| {
                    triangle::Pipeline::new(&device, format, antialiasing)
                });
                #[cfg(any(feature = "image", feature = "svg"))]
                let image =
                    crate::image::Pipeline::new(&device, format, backend);
                #[cfg(not(any(feature = "image", feature = "svg")))]
                let image = ();
                (made(quad), made(triangle), image)
            });

        Self {
            format,

            quad_pipeline,
            text_pipeline: text::Pipeline::new(&device, &queue, format),
            triangle_pipeline,
            #[cfg(any(feature = "image", feature = "svg"))]
            image_pipeline: _image,

            primitive_storage: Arc::new(RwLock::new(
                primitive::Storage::default(),
            )),

            device,
            queue,
            _shell: shell,
        }
    }

    /// BACKCORD port: this engine, made before there was a window, telling
    /// `shell` from now on.
    pub(crate) fn with_shell(mut self, shell: Shell) -> Self {
        self._shell = shell;
        self
    }

    #[cfg(any(feature = "image", feature = "svg"))]
    pub fn create_image_cache(&self) -> crate::image::Cache {
        self.image_pipeline.create_cache(
            &self.device,
            &self.queue,
            &self._shell,
        )
    }

    pub fn trim(&mut self) {
        self.text_pipeline.trim();

        self.primitive_storage
            .write()
            .expect("primitive storage should be writable")
            .trim();
    }
}
