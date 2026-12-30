//! Draw custom primitives.
use crate::core::{self, Rectangle};
use crate::graphics::{Shell, Viewport};
use crate::graphics::futures::{MaybeSend, MaybeSync};

use rustc_hash::{FxHashMap, FxHashSet};
use std::any::{Any, TypeId};
use std::cell::Cell;
use std::fmt::Debug;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock, Weak};

/// A batch of primitives.
pub type Batch = Vec<Instance>;

/// A set of methods which allows a [`Primitive`] to be rendered.
pub trait Primitive: Debug + MaybeSend + MaybeSync + 'static {
    /// The shared renderer of this [`Primitive`].
    ///
    /// Normally, this will contain a bunch of [`wgpu`] state; like
    /// a rendering pipeline, buffers, and textures.
    ///
    /// All instances of this [`Primitive`] type will share the same
    /// [`Renderer`].
    type Pipeline: Pipeline + MaybeSend + MaybeSync;

    /// BACKCORD port: whether nothing is drawn in its place until its
    /// pipeline is made on a thread, the first time. Else the window stands
    /// still while the shaders are compiled, unless [`ready`] was asked
    /// first.
    fn can_wait(&self) -> bool {
        false
    }

    /// Processes the [`Primitive`], allowing for GPU buffer allocation.
    fn prepare(
        &self,
        pipeline: &mut Self::Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        viewport: &Viewport,
    );

    /// BACKCORD port: which picture it draws, as it was last prepared: while
    /// this stays the same, so does every pixel it draws in the same place,
    /// and a frame that changes elsewhere leaves it as it is
    /// (`crate::canvas`). By default none: it may draw another each time.
    fn drawn(&self, _pipeline: &Self::Pipeline) -> Option<u64> {
        None
    }

    /// Draws the [`Primitive`] in the given [`wgpu::RenderPass`].
    ///
    /// When possible, this should be implemented over [`render`](Self::render)
    /// since reusing the existing render pass should be considerably more
    /// efficient than issuing a new one.
    ///
    /// The viewport and scissor rect of the render pass provided is set
    /// to the bounds and clip bounds of the [`Primitive`], respectively.
    ///
    /// If you have complex composition needs, then you can leverage
    /// [`render`](Self::render) by returning `false` here.
    ///
    /// By default, it does nothing and returns `false`.
    fn draw(
        &self,
        _pipeline: &Self::Pipeline,
        _render_pass: &mut wgpu::RenderPass<'_>,
    ) -> bool {
        false
    }

    /// Renders the [`Primitive`], using the given [`wgpu::CommandEncoder`].
    ///
    /// This will only be called if [`draw`](Self::draw) returns `false`.
    ///
    /// By default, it does nothing.
    fn render(
        &self,
        _pipeline: &Self::Pipeline,
        _encoder: &mut wgpu::CommandEncoder,
        _target: &wgpu::TextureView,
        _clip_bounds: &Rectangle<u32>,
    ) {
    }
}

/// The pipeline of a graphics [`Primitive`].
pub trait Pipeline: Any + MaybeSend + MaybeSync {
    /// Creates the [`Pipeline`] of a [`Primitive`].
    ///
    /// This will only be called once, when the first [`Primitive`] with this kind
    /// of [`Pipeline`] is encountered.
    fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> Self
    where
        Self: Sized;

    /// Trims any cached data in the [`Pipeline`].
    ///
    /// This will normally be called at the end of a frame.
    fn trim(&mut self) {}

    /// BACKCORD port: a window that may have drawn with it shows no more,
    /// and maybe none draws the frames after which [`Self::trim`] is
    /// called: lets go of what nothing drew lately. Whether it holds more
    /// that goes only later: it's asked again then, each second for a while.
    /// Other windows may be drawing with it between two of their steps.
    fn rest(&mut self) -> bool {
        false
    }
}

pub(crate) trait Stored:
    Debug + MaybeSend + MaybeSync + 'static
{
    fn prepare(
        &self,
        storage: &mut Storage,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        bounds: &Rectangle,
        viewport: &Viewport,
    );

    /// [`Primitive::drawn`]; none too while it isn't prepared.
    fn drawn(&self, storage: &Storage) -> Option<u64>;

    fn draw(
        &self,
        storage: &Storage,
        render_pass: &mut wgpu::RenderPass<'_>,
    ) -> bool;

    fn render(
        &self,
        storage: &Storage,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        clip_bounds: &Rectangle<u32>,
    );
}

#[derive(Debug)]
struct BlackBox<P: Primitive> {
    primitive: P,
    /// BACKCORD port: it was prepared, so it can be drawn: its pipeline may
    /// come from its thread between the two.
    prepared: AtomicBool,
}

impl<P: Primitive> Stored for BlackBox<P> {
    fn prepare(
        &self,
        storage: &mut Storage,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        bounds: &Rectangle,
        viewport: &Viewport,
    ) {
        // BACKCORD port: kept by the pipeline's type, not the primitive's:
        // two kinds of primitive that share one had it compiled twice, and
        // what one of them told its own, the other's never heard.
        if !storage.has::<P::Pipeline>() {
            if self.primitive.can_wait()
                && let Some(windows) = windows()
            {
                windows.make::<P>();
                return;
            }
            storage.store::<P::Pipeline, _>(P::Pipeline::new(
                device, queue, format,
            ));
        }

        let renderer = storage
            .get_mut::<P::Pipeline>()
            .expect("renderer should be initialized")
            .downcast_mut::<P::Pipeline>()
            .expect("renderer should have the proper type");

        self.primitive
            .prepare(renderer, device, queue, bounds, viewport);
        self.prepared.store(true, Ordering::Relaxed);
    }

    fn drawn(&self, storage: &Storage) -> Option<u64> {
        let pipeline = storage
            .get::<P::Pipeline>()
            .filter(|_| self.prepared.load(Ordering::Relaxed))?
            .downcast_ref::<P::Pipeline>()?;

        self.primitive.drawn(pipeline)
    }

    fn draw(
        &self,
        storage: &Storage,
        render_pass: &mut wgpu::RenderPass<'_>,
    ) -> bool {
        // BACKCORD port: still being made, nothing is drawn.
        let Some(renderer) = storage
            .get::<P::Pipeline>()
            .filter(|_| self.prepared.load(Ordering::Relaxed))
        else {
            return true;
        };
        let renderer = renderer
            .downcast_ref::<P::Pipeline>()
            .expect("renderer should have the proper type");

        self.primitive.draw(renderer, render_pass)
    }

    fn render(
        &self,
        storage: &Storage,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        clip_bounds: &Rectangle<u32>,
    ) {
        let Some(renderer) = storage.get::<P::Pipeline>() else {
            return;
        };
        let renderer = renderer
            .downcast_ref::<P::Pipeline>()
            .expect("renderer should have the proper type");

        self.primitive
            .render(renderer, encoder, target, clip_bounds);
    }
}

#[derive(Debug)]
/// An instance of a specific [`Primitive`].
pub struct Instance {
    /// The bounds of the [`Instance`].
    pub(crate) bounds: Rectangle,

    /// The [`Primitive`] to render.
    pub(crate) primitive: Box<dyn Stored>,

    /// BACKCORD port: which picture it drew in its window's last frame.
    shown: Cell<Option<u64>>,
}

impl Instance {
    /// Creates a new [`Instance`] with the given [`Primitive`].
    pub fn new(bounds: Rectangle, primitive: impl Primitive) -> Self {
        Instance {
            bounds,
            primitive: Box::new(BlackBox {
                primitive,
                prepared: AtomicBool::new(false),
            }),
            shown: Cell::new(None),
        }
    }

    /// BACKCORD port: whether it may draw another picture than in the last
    /// frame this was asked for, once prepared. To be asked at each frame.
    pub(crate) fn changed(&self, storage: &Storage) -> bool {
        let now = self.primitive.drawn(storage);
        let last = self.shown.replace(now);
        now.is_none() || last != now
    }
}

/// A renderer than can draw custom primitives.
pub trait Renderer: core::Renderer {
    /// Draws a custom primitive.
    fn draw_primitive(&mut self, bounds: Rectangle, primitive: impl Primitive);
}

/// BACKCORD port: what the windows draw with, to make a pipeline on a
/// thread beside them. The compositor holds it: it goes with the windows,
/// and the device with it.
pub(crate) struct Windows {
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    pub(crate) format: wgpu::TextureFormat,
    pub(crate) storage: Arc<RwLock<Storage>>,
    pub(crate) shell: Shell,
    /// The pipelines asked for, by type, made or not.
    pub(crate) asked: Mutex<FxHashSet<TypeId>>,
}

static WINDOWS: Mutex<Weak<Windows>> = Mutex::new(Weak::new());

fn windows() -> Option<Arc<Windows>> {
    WINDOWS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .upgrade()
}

/// BACKCORD port: whether the pipeline of `P` is made, so that drawing one
/// doesn't stop the window to compile its shaders. If not, it's made on a
/// thread from now on, and the windows are drawn again once it is: until
/// then the app draws something else. True with no window on the GPU, where
/// there is nothing to wait for. Not to be asked while a frame is prepared.
pub fn ready<P: Primitive>() -> bool {
    let Some(windows) = windows() else {
        return true;
    };
    let made = windows
        .storage
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .has::<P::Pipeline>();
    if !made {
        windows.make::<P>();
    }
    made
}

impl Windows {
    /// The windows opened from now on draw with `self`.
    pub(crate) fn shown(self) -> Arc<Self> {
        let windows = Arc::new(self);
        *WINDOWS.lock().unwrap_or_else(PoisonError::into_inner) =
            Arc::downgrade(&windows);
        windows
    }

    /// Makes the pipeline of `P` on a thread, once.
    fn make<P: Primitive>(self: Arc<Self>) {
        let first = self
            .asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(TypeId::of::<P::Pipeline>());
        if !first {
            return;
        }
        let making = std::thread::Builder::new()
            .name("backcord-gpu-shaders".to_owned())
            .spawn(move || {
                let Some(pipeline) = crate::errors::beside(|| {
                    P::Pipeline::new(&self.device, &self.queue, self.format)
                }) else {
                    return;
                };
                {
                    let mut storage = self
                        .storage
                        .write()
                        .unwrap_or_else(PoisonError::into_inner);
                    // Drawn meanwhile by something that couldn't wait.
                    if !storage.has::<P::Pipeline>() {
                        storage.store::<P::Pipeline, _>(pipeline);
                    }
                }
                self.shell.request_redraw();
            });
        if let Err(error) = making {
            log::warn!("no thread to make a pipeline on: {error}");
        }
    }
}

/// Stores custom, user-provided types.
#[derive(Default)]
pub struct Storage {
    pipelines: FxHashMap<TypeId, Box<dyn Pipeline>>,
}

impl Storage {
    /// Returns `true` if `Storage` contains a type `T`.
    pub fn has<T: 'static>(&self) -> bool {
        self.pipelines.contains_key(&TypeId::of::<T>())
    }

    /// Inserts the data `T` in to [`Storage`].
    pub fn store<T: 'static, P: Pipeline>(&mut self, pipeline: P) {
        let _ = self.pipelines.insert(TypeId::of::<T>(), Box::new(pipeline));
    }

    /// Returns a reference to the data with type `T` if it exists in [`Storage`].
    pub fn get<T: 'static>(&self) -> Option<&dyn Any> {
        self.pipelines
            .get(&TypeId::of::<T>())
            .map(|pipeline| pipeline.as_ref() as &dyn Any)
    }

    /// Returns a mutable reference to the data with type `T` if it exists in [`Storage`].
    pub fn get_mut<T: 'static>(&mut self) -> Option<&mut dyn Any> {
        self.pipelines
            .get_mut(&TypeId::of::<T>())
            .map(|pipeline| pipeline.as_mut() as &mut dyn Any)
    }

    /// Trims the cache of all the pipelines in the [`Storage`].
    pub fn trim(&mut self) {
        for pipeline in self.pipelines.values_mut() {
            pipeline.trim();
        }
    }

    /// BACKCORD port: has every pipeline [`Pipeline::rest`]; whether any
    /// holds something that goes later.
    pub(crate) fn rest(&mut self) -> bool {
        self.pipelines
            .values_mut()
            .fold(false, |waits, pipeline| pipeline.rest() || waits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Shared(u32);

    impl Pipeline for Shared {
        fn new(
            _device: &wgpu::Device,
            _queue: &wgpu::Queue,
            _format: wgpu::TextureFormat,
        ) -> Self {
            Self(0)
        }
    }

    /// Two kinds of primitive that share a pipeline find the same one.
    #[test]
    fn a_pipeline_is_kept_by_its_own_type() {
        #[derive(Debug)]
        struct One;
        #[derive(Debug)]
        struct Other;

        macro_rules! draws_with_shared {
            ($primitive:ty) => {
                impl Primitive for $primitive {
                    type Pipeline = Shared;

                    fn prepare(
                        &self,
                        _pipeline: &mut Shared,
                        _device: &wgpu::Device,
                        _queue: &wgpu::Queue,
                        _bounds: &Rectangle,
                        _viewport: &Viewport,
                    ) {
                    }
                }
            };
        }
        draws_with_shared!(One);
        draws_with_shared!(Other);

        let mut storage = Storage::default();
        assert!(!storage.has::<<One as Primitive>::Pipeline>());
        storage.store::<<One as Primitive>::Pipeline, _>(Shared(7));
        let found = storage
            .get::<<Other as Primitive>::Pipeline>()
            .and_then(|pipeline| pipeline.downcast_ref::<Shared>());
        assert_eq!(found.map(|shared| shared.0), Some(7));
    }

    /// A shader's box is drawn again only when it says its picture is
    /// another, or can't say.
    #[test]
    fn a_shader_changed_unless_it_says_it_did_not() {
        #[derive(Debug)]
        struct Tells(bool);

        impl Primitive for Tells {
            type Pipeline = Shared;

            fn prepare(
                &self,
                _pipeline: &mut Shared,
                _device: &wgpu::Device,
                _queue: &wgpu::Queue,
                _bounds: &Rectangle,
                _viewport: &Viewport,
            ) {
            }

            fn drawn(&self, pipeline: &Shared) -> Option<u64> {
                self.0.then_some(u64::from(pipeline.0))
            }
        }

        let instance = |tells, prepared| Instance {
            bounds: Rectangle::default(),
            primitive: Box::new(BlackBox {
                primitive: Tells(tells),
                prepared: AtomicBool::new(prepared),
            }),
            shown: Cell::new(None),
        };
        let mut storage = Storage::default();
        let told = instance(true, true);
        assert!(told.changed(&storage), "no pipeline yet");
        storage.store::<Shared, _>(Shared(7));
        assert!(told.changed(&storage), "it's there");
        assert!(!told.changed(&storage));
        storage.store::<Shared, _>(Shared(8));
        assert!(told.changed(&storage), "another picture");
        assert!(!told.changed(&storage));
        assert!(instance(true, true).changed(&storage), "drawn anew");

        for unsure in [instance(false, true), instance(true, false)] {
            assert!(unsure.changed(&storage));
            assert!(unsure.changed(&storage));
        }
    }

    /// Every pipeline lets go of what it can at each asking, though one
    /// before it still waits, until none does.
    #[test]
    fn pipelines_rest_until_none_waits() {
        struct Waits(Arc<Mutex<u32>>);
        struct Other(Arc<Mutex<u32>>);

        macro_rules! rests {
            ($pipeline:ident) => {
                impl Pipeline for $pipeline {
                    fn new(
                        _device: &wgpu::Device,
                        _queue: &wgpu::Queue,
                        _format: wgpu::TextureFormat,
                    ) -> Self {
                        unreachable!("stored by the test")
                    }

                    fn rest(&mut self) -> bool {
                        let mut left = self.0.lock().unwrap();
                        *left = left.saturating_sub(1);
                        *left > 0
                    }
                }
            };
        }
        rests!(Waits);
        rests!(Other);

        let (one, other) =
            (Arc::new(Mutex::new(3)), Arc::new(Mutex::new(2)));
        let mut storage = Storage::default();
        storage.store::<Shared, _>(Shared(0));
        assert!(!storage.rest(), "nothing to wait for by default");
        storage.store::<Waits, _>(Waits(one.clone()));
        storage.store::<Other, _>(Other(other.clone()));
        assert!(storage.rest());
        assert_eq!((*one.lock().unwrap(), *other.lock().unwrap()), (2, 1));
        assert!(storage.rest());
        assert!(!storage.rest());
        assert_eq!((*one.lock().unwrap(), *other.lock().unwrap()), (0, 0));
    }

    /// With no window on the GPU nothing has to be waited for.
    #[test]
    fn nothing_waits_without_a_window() {
        #[derive(Debug)]
        struct Alone;

        impl Primitive for Alone {
            type Pipeline = Shared;

            fn prepare(
                &self,
                _pipeline: &mut Shared,
                _device: &wgpu::Device,
                _queue: &wgpu::Queue,
                _bounds: &Rectangle,
                _viewport: &Viewport,
            ) {
            }
        }

        assert!(ready::<Alone>());
        assert!(!Alone.can_wait());
    }
}
