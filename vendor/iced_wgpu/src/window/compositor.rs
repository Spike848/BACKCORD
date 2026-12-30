//! Connect a window with a renderer.
use crate::core::Color;
use crate::graphics::color;
use crate::graphics::compositor;
use crate::graphics::error;
use crate::graphics::{self, Antialiasing, Shell, Viewport};
use crate::settings::{self, Settings};
use crate::{Engine, Renderer};

/// A window graphics backend for iced powered by `wgpu`.
pub struct Compositor {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    format: wgpu::TextureFormat,
    alpha_mode: wgpu::CompositeAlphaMode,
    engine: Engine,
    settings: Settings,
    /// BACKCORD port: held for `primitive::ready`.
    _windows: std::sync::Arc<crate::primitive::Windows>,
}

/// BACKCORD port: how many frames may wait to be shown. With stock's one,
/// two buffers, each frame had to be drawn by the processor and then the
/// card within one refresh, 4 ms at 240 Hz: one a little late missed it, and
/// an animation ran at half the screen's rate while it did. With two, three
/// buffers, the card draws one frame while the next is prepared, and one
/// late frame is made up for before the screen has none.
const FRAMES_AHEAD: u32 = 2;

/// BACKCORD port: how much of the card's memory is asked for at once, for
/// buffers and small textures to share: the least the allocator takes, and
/// one of the pages small pictures are on. Nothing of it is given back while
/// anything in it is used, and on NVIDIA's driver each byte is a byte of the
/// process's own memory too. wgpu's own least, `MemoryUsage`, is 8 MiB.
const MEMORY_BLOCK: u64 = 4 * 1024 * 1024;

/// A compositor error.
#[derive(Debug, Clone, thiserror::Error)]
pub enum Error {
    /// The surface creation failed.
    #[error("the surface creation failed: {0}")]
    SurfaceCreationFailed(#[from] wgpu::CreateSurfaceError),
    /// The surface is not compatible.
    #[error("the surface is not compatible")]
    IncompatibleSurface,
    /// No adapter was found for the options requested.
    #[error("no adapter was found for the options requested: {0:?}")]
    NoAdapterFound(String),
    /// No device request succeeded.
    #[error("no device request succeeded: {0:?}")]
    RequestDeviceFailed(Vec<(wgpu::Limits, wgpu::RequestDeviceError)>),
}

impl From<Error> for graphics::Error {
    fn from(error: Error) -> Self {
        Self::GraphicsAdapterNotFound {
            backend: "wgpu",
            reason: error::Reason::RequestFailed(error.to_string()),
        }
    }
}

/// BACKCORD port: a device and its pipelines, made before the window.
pub(crate) struct Made {
    adapter: wgpu::Adapter,
    engine: Engine,
    antialiasing: Option<Antialiasing>,
}

/// BACKCORD port: what [`make`] guesses the window draws with: iced's
/// default, which the app keeps. Guessed wrong, only the pipelines are made
/// again.
const ANTIALIASING: Option<Antialiasing> = Some(Antialiasing::MSAAx4);

/// BACKCORD port: the device and pipelines of the card among `adapters` the
/// window most likely draws with, by the rank it chooses by; none without a
/// card, or when its device can't be made, which the window then finds out
/// for itself. `tell` hears of the device.
pub(crate) fn make(
    adapters: &[wgpu::Adapter],
    tell: fn(crate::Step),
) -> Option<Made> {
    let low_power = power_preference() == wgpu::PowerPreference::LowPower;
    let adapter = adapters
        .iter()
        .filter(|adapter| {
            adapter.get_info().device_type != wgpu::DeviceType::Cpu
        })
        .min_by_key(|adapter| rank(adapter.get_info().device_type, low_power))?;
    let (device, queue) = at_once(request_device(adapter))?.ok()?;
    tell(crate::Step::Device);
    // The first of Direct3D 12's formats the window takes.
    let format = if color::GAMMA_CORRECTION {
        wgpu::TextureFormat::Bgra8UnormSrgb
    } else {
        wgpu::TextureFormat::Bgra8Unorm
    };
    let engine = Engine::new(
        adapter,
        device,
        queue,
        format,
        ANTIALIASING,
        Shell::headless(),
    );
    Some(Made {
        adapter: adapter.clone(),
        engine,
        antialiasing: ANTIALIASING,
    })
}

/// BACKCORD port: what `future` comes to without waiting, as wgpu's own
/// implementation always does; none when it would wait.
fn at_once<T>(future: impl Future<Output = T>) -> Option<T> {
    let mut context =
        std::task::Context::from_waker(std::task::Waker::noop());
    match std::pin::pin!(future).poll(&mut context) {
        std::task::Poll::Ready(value) => Some(value),
        std::task::Poll::Pending => None,
    }
}

/// BACKCORD port: the integrated GPU when Settings asks for it.
fn power_preference() -> wgpu::PowerPreference {
    if crate::LOW_POWER.load(std::sync::atomic::Ordering::Relaxed) {
        wgpu::PowerPreference::LowPower
    } else {
        wgpu::PowerPreference::from_env()
            .unwrap_or(wgpu::PowerPreference::HighPerformance)
    }
}

/// BACKCORD port: how early an adapter of this `kind` is chosen, as wgpu
/// ranks them.
fn rank(kind: wgpu::DeviceType, low_power: bool) -> u8 {
    match kind {
        wgpu::DeviceType::DiscreteGpu => u8::from(low_power),
        wgpu::DeviceType::IntegratedGpu => u8::from(!low_power),
        wgpu::DeviceType::VirtualGpu => 2,
        wgpu::DeviceType::Other => 3,
        wgpu::DeviceType::Cpu => 4,
    }
}

/// BACKCORD port: `adapter`'s device, for the windows, asked first with
/// wgpu's usual limits, then with lower ones. Its errors are logged from
/// then on, not a panic.
async fn request_device(
    adapter: &wgpu::Adapter,
) -> Result<(wgpu::Device, wgpu::Queue), Error> {
    #[cfg(target_arch = "wasm32")]
    let limits = [wgpu::Limits::downlevel_webgl2_defaults()
        .using_resolution(adapter.limits())];

    #[cfg(not(target_arch = "wasm32"))]
    let limits = [wgpu::Limits::default(), wgpu::Limits::downlevel_defaults()];

    let limits = limits.into_iter().map(|limits| wgpu::Limits {
        max_bind_groups: 2,
        max_non_sampler_bindings: 2048,
        ..limits
    });

    let mut errors = Vec::new();

    for required_limits in limits {
        let result = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("iced_wgpu::window::compositor device descriptor"),
                required_features: wgpu::Features::empty(),
                required_limits: required_limits.clone(),
                memory_hints: wgpu::MemoryHints::Manual {
                    suballocated_device_memory_block_size: MEMORY_BLOCK
                        ..MEMORY_BLOCK + 1,
                },
                trace: wgpu::Trace::Off,
                experimental_features: wgpu::ExperimentalFeatures::disabled(),
            })
            .await;

        match result {
            Ok((device, queue)) => {
                crate::errors::watch_window(&device);
                return Ok((device, queue));
            }
            Err(error) => {
                errors.push((required_limits, error));
            }
        }
    }

    Err(Error::RequestDeviceFailed(errors))
}

impl Compositor {
    /// Requests a new [`Compositor`] with the given [`Settings`].
    ///
    /// Returns `None` if no compatible graphics adapter could be found.
    pub async fn request<W: compositor::Window>(
        settings: Settings,
        compatible_window: Option<W>,
        shell: Shell,
    ) -> Result<Self, Error> {
        Self::request_from(settings, compatible_window, shell, None).await
    }

    /// BACKCORD port: [`Self::request`], with the instance and adapters
    /// `ready` holds when they were found before.
    async fn request_from<W: compositor::Window>(
        settings: Settings,
        compatible_window: Option<W>,
        shell: Shell,
        ready: Option<crate::ahead::Ready>,
    ) -> Result<Self, Error> {
        let (instance, adapters, made) = match ready {
            Some(ready) => (ready.instance, ready.adapters, ready.made),
            None => (
                wgpu::util::new_instance_with_webgpu_detection(&instance(
                    settings.backends,
                ))
                .await,
                Vec::new(),
                None,
            ),
        };

        log::info!("{settings:#?}");

        #[cfg(not(target_arch = "wasm32"))]
        if log::max_level() >= log::LevelFilter::Info {
            let available_adapters: Vec<_> = instance
                .enumerate_adapters(settings.backends)
                .iter()
                .map(wgpu::Adapter::get_info)
                .collect();
            log::info!("Available adapters: {available_adapters:#?}");
        }

        #[allow(unsafe_code)]
        let compatible_surface = compatible_window
            .and_then(|window| instance.create_surface(window).ok());

        let adapter_options = wgpu::RequestAdapterOptions {
            power_preference: power_preference(),
            compatible_surface: compatible_surface.as_ref(),
            force_fallback_adapter: false,
        };

        // BACKCORD port: on Windows, DX12 before Vulkan, which wgpu would
        // otherwise pick first: Vulkan's swap chains there are opaque.
        #[cfg(windows)]
        let preferred = compatible_surface
            .as_ref()
            .and_then(|surface| {
                let adapters = if adapters.is_empty() {
                    instance.enumerate_adapters(wgpu::Backends::DX12)
                } else {
                    adapters
                };
                dx12_adapter(adapters, surface, &adapter_options)
            });
        #[cfg(not(windows))]
        let preferred = {
            drop(adapters);
            None
        };

        let adapter = match preferred {
            Some(adapter) => adapter,
            None => instance.request_adapter(&adapter_options).await.map_err(
                |_error| Error::NoAdapterFound(format!("{adapter_options:?}")),
            )?,
        };

        log::info!("Selected: {:#?}", adapter.get_info());

        // BACKCORD port: Windows' WARP, a GPU played by the processor, is
        // slower than tiny-skia: better no adapter, and the app draws with
        // that. Chosen with `WGPU_BACKEND`, it's taken.
        if cfg!(windows)
            && adapter.get_info().device_type == wgpu::DeviceType::Cpu
            && wgpu::Backends::from_env().is_none()
        {
            return Err(Error::NoAdapterFound(format!(
                "only {}, which draws on the processor",
                adapter.get_info().name
            )));
        }

        let (format, alpha_mode) = compatible_surface
            .as_ref()
            .and_then(|surface| {
                let capabilities = surface.get_capabilities(&adapter);

                let formats = capabilities.formats.iter().copied();

                log::info!("Available formats: {formats:#?}");

                let mut formats = formats.filter(|format| {
                    format.required_features() == wgpu::Features::empty()
                });

                let format = if color::GAMMA_CORRECTION {
                    formats.find(wgpu::TextureFormat::is_srgb)
                } else {
                    formats.find(|format| !wgpu::TextureFormat::is_srgb(format))
                };

                let format = format.or_else(|| {
                    log::warn!("No format found!");

                    capabilities.formats.first().copied()
                });

                let alpha_modes = capabilities.alpha_modes;

                log::info!("Available alpha modes: {alpha_modes:#?}");

                // BACKCORD port: premultiplied first on Windows, the one
                // DirectComposition takes; it has no straight alpha.
                let preferred_alpha = if cfg!(windows)
                    && alpha_modes
                        .contains(&wgpu::CompositeAlphaMode::PreMultiplied)
                {
                    wgpu::CompositeAlphaMode::PreMultiplied
                } else if alpha_modes
                    .contains(&wgpu::CompositeAlphaMode::PostMultiplied)
                {
                    wgpu::CompositeAlphaMode::PostMultiplied
                } else if alpha_modes
                    .contains(&wgpu::CompositeAlphaMode::PreMultiplied)
                {
                    wgpu::CompositeAlphaMode::PreMultiplied
                } else {
                    wgpu::CompositeAlphaMode::Auto
                };

                format.zip(Some(preferred_alpha))
            })
            .ok_or(Error::IncompatibleSurface)?;

        log::info!(
            "Selected format: {format:?} with alpha mode: {alpha_mode:?}"
        );
        // BACKCORD port: kept for the window's log, which hears none of
        // wgpu's own.
        *crate::PRESENTS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = format!(
            "{:?} {format:?} {alpha_mode:?}",
            adapter.get_info().backend
        );
        *crate::ADAPTER
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            adapter.get_info().name;

        // BACKCORD port: the device and pipelines made ahead, when they're
        // for this adapter; the pipelines again if the window takes another
        // format or antialiasing than guessed.
        let ours = shell.clone();
        let engine = match made.filter(|made| made.adapter == adapter) {
            Some(made)
                if made.engine.format == format
                    && made.antialiasing == settings.antialiasing =>
            {
                made.engine.with_shell(shell)
            }
            made => {
                let (device, queue) = match made {
                    Some(made) => (made.engine.device, made.engine.queue),
                    None => request_device(&adapter).await?,
                };
                Engine::new(
                    &adapter,
                    device,
                    queue,
                    format,
                    settings.antialiasing,
                    shell,
                )
            }
        };

        let windows = crate::primitive::Windows {
            device: engine.device.clone(),
            queue: engine.queue.clone(),
            format,
            storage: engine.primitive_storage.clone(),
            shell: ours,
            asked: std::sync::Mutex::default(),
        }
        .shown();

        Ok(Compositor {
            instance,
            adapter,
            format,
            alpha_mode,
            engine,
            settings,
            _windows: windows,
        })
    }
}

/// BACKCORD port: how every instance for a window is made, for `backends`.
pub(crate) fn instance(backends: wgpu::Backends) -> wgpu::InstanceDescriptor {
    // On Windows, DX12 presents through DirectComposition, whose swap
    // chains carry their alpha to the desktop, so a transparent window (the
    // game overlay) shows what's under it. A swap chain made on the
    // window's handle, as stock does, is opaque.
    #[cfg(windows)]
    let backend_options = wgpu::BackendOptions {
        dx12: wgpu::Dx12BackendOptions {
            presentation_system: wgpu::wgt::Dx12SwapchainKind::DxgiFromVisual
                .with_env(),
            ..wgpu::Dx12BackendOptions::default()
        },
        ..wgpu::BackendOptions::default()
    };
    #[cfg(not(windows))]
    let backend_options = wgpu::BackendOptions::default();

    wgpu::InstanceDescriptor {
        backends,
        flags: if cfg!(feature = "strict-assertions") {
            wgpu::InstanceFlags::debugging()
        } else {
            wgpu::InstanceFlags::empty()
        },
        backend_options,
        ..Default::default()
    }
}

/// BACKCORD port: the DX12 adapter that can draw on `surface`, of the kind
/// the power preference asks for first, as wgpu ranks them; never WARP,
/// which draws on the processor.
#[cfg(windows)]
fn dx12_adapter(
    adapters: Vec<wgpu::Adapter>,
    surface: &wgpu::Surface<'_>,
    options: &wgpu::RequestAdapterOptions<'_, '_>,
) -> Option<wgpu::Adapter> {
    let low_power = options.power_preference == wgpu::PowerPreference::LowPower;
    adapters
        .into_iter()
        .filter(|adapter| {
            adapter.get_info().device_type != wgpu::DeviceType::Cpu
        })
        .filter(|adapter| adapter.is_surface_supported(surface))
        .min_by_key(|adapter| rank(adapter.get_info().device_type, low_power))
}

/// Creates a [`Compositor`] with the given [`Settings`] and window.
pub async fn new<W: compositor::Window>(
    settings: Settings,
    compatible_window: W,
    shell: Shell,
) -> Result<Compositor, Error> {
    Compositor::request(settings, Some(compatible_window), shell).await
}

/// Presents the given primitives with the given [`Compositor`].
pub fn present(
    renderer: &mut Renderer,
    surface: &mut wgpu::Surface<'static>,
    viewport: &Viewport,
    background_color: Color,
    on_pre_present: impl FnOnce(),
) -> Result<(), compositor::SurfaceError> {
    let asked = std::time::Instant::now();
    match surface.get_current_texture() {
        Ok(frame) => {
            crate::timing::add("waiting for the GPU", asked);
            let view = &frame
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default());

            let _submission = renderer.present(
                Some(background_color),
                frame.texture.format(),
                view,
                viewport,
            );

            // BACKCORD port: found lost as the frame was drawn, the device
            // presents nothing, and wgpu panics if asked to, or as the
            // frame is let go. Let go it must be: it holds the device, and
            // Direct3D 12 makes no new one on that card while it's held.
            if crate::errors::device_lost() {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                    move || drop(frame),
                ));
                return Ok(());
            }

            // Present the frame
            on_pre_present();
            let drawn = std::time::Instant::now();
            frame.present();
            renderer.showed();
            crate::timing::add("showing", drawn);

            Ok(())
        }
        Err(error) => match error {
            wgpu::SurfaceError::Timeout => {
                Err(compositor::SurfaceError::Timeout)
            }
            wgpu::SurfaceError::Outdated => {
                Err(compositor::SurfaceError::Outdated)
            }
            wgpu::SurfaceError::Lost => Err(compositor::SurfaceError::Lost),
            wgpu::SurfaceError::OutOfMemory => {
                Err(compositor::SurfaceError::OutOfMemory)
            }
            wgpu::SurfaceError::Other => Err(compositor::SurfaceError::Other),
        },
    }
}

impl graphics::Compositor for Compositor {
    type Renderer = Renderer;
    type Surface = wgpu::Surface<'static>;

    async fn with_backend(
        settings: graphics::Settings,
        _display: impl compositor::Display,
        compatible_window: impl compositor::Window,
        shell: Shell,
        backend: Option<&str>,
    ) -> Result<Self, graphics::Error> {
        // BACKCORD port: off unless the app draws with the GPU.
        if !crate::enabled::enabled() {
            return Err(graphics::Error::GraphicsAdapterNotFound {
                backend: "wgpu",
                reason: error::Reason::DidNotMatch {
                    preferred_backend: "tiny-skia".to_owned(),
                },
            });
        }
        match backend {
            None | Some("wgpu") => {
                let mut settings = Settings::from(settings);

                if let Some(backends) = wgpu::Backends::from_env() {
                    settings.backends = backends;
                }
                // BACKCORD port: Direct3D 12 alone, which Windows draws
                // with (`dx12_adapter`): an instance of every backend
                // also starts Vulkan's and OpenGL's drivers, about 40 MB
                // and a second of the start's work for nothing.
                let ready = crate::ahead::take();
                if ready.is_some() {
                    settings.backends = wgpu::Backends::DX12;
                }

                if let Some(present_mode) = settings::present_mode_from_env() {
                    settings.present_mode = present_mode;
                }

                Ok(Compositor::request_from(
                    settings,
                    Some(compatible_window),
                    shell,
                    ready,
                )
                .await?)
            }
            Some(backend) => Err(graphics::Error::GraphicsAdapterNotFound {
                backend: "wgpu",
                reason: error::Reason::DidNotMatch {
                    preferred_backend: backend.to_owned(),
                },
            }),
        }
    }

    fn create_renderer(&self) -> Self::Renderer {
        Renderer::new(
            self.engine.clone(),
            self.settings.default_font,
            self.settings.default_text_size,
        )
    }

    fn create_surface<W: compositor::Window>(
        &mut self,
        window: W,
        width: u32,
        height: u32,
    ) -> Self::Surface {
        let mut surface = self
            .instance
            .create_surface(window)
            .expect("Create surface");

        if width > 0 && height > 0 {
            self.configure_surface(&mut surface, width, height);
        }

        surface
    }

    fn configure_surface(
        &mut self,
        surface: &mut Self::Surface,
        width: u32,
        height: u32,
    ) {
        // BACKCORD port: a lost device shows nothing more.
        if crate::errors::device_lost() {
            return;
        }
        // BACKCORD port: a canvas is copied to it.
        let copied = if crate::canvas::wanted() {
            surface.get_capabilities(&self.adapter).usages
                & wgpu::TextureUsages::COPY_DST
        } else {
            wgpu::TextureUsages::empty()
        };
        surface.configure(
            &self.engine.device,
            &wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | copied,
                format: self.format,
                present_mode: self.settings.present_mode,
                width,
                height,
                alpha_mode: self.alpha_mode,
                view_formats: vec![],
                desired_maximum_frame_latency: FRAMES_AHEAD,
            },
        );
    }

    fn information(&self) -> compositor::Information {
        let information = self.adapter.get_info();

        compositor::Information {
            adapter: information.name,
            backend: format!("{:?}", information.backend),
        }
    }

    fn present(
        &mut self,
        renderer: &mut Self::Renderer,
        surface: &mut Self::Surface,
        viewport: &Viewport,
        background_color: Color,
        on_pre_present: impl FnOnce(),
    ) -> Result<(), compositor::SurfaceError> {
        // BACKCORD port: a lost device draws nothing: the window keeps what
        // it showed until the app makes it again. Told of an error, iced
        // would ask for another frame at once, over and over.
        if crate::errors::device_lost() {
            crate::swap::forget();
            return Ok(());
        }

        // BACKCORD port: what moved on is all under a solid card: the screen
        // shows this frame already. Only Windows always keeps what a window
        // presented. `on_pre_present` isn't called, which tells the caller.
        if cfg!(windows) && renderer.rests(viewport, background_color) {
            return Ok(());
        }

        // BACKCORD port: a device lost, or out of memory, in the middle of
        // a frame isn't BACKCORD's end.
        let drawn = crate::errors::guarded(|| {
            // BACKCORD port: what the renderer holds, once asked for.
            crate::memory::read(&self.engine.device);

            present(
                renderer,
                surface,
                viewport,
                background_color,
                on_pre_present,
            )
        });
        // BACKCORD port: a frame that wasn't drawn leaves none of its
        // pictures to another window's.
        crate::swap::forget();
        match drawn {
            // Told of this one, iced would panic.
            Some(Err(compositor::SurfaceError::OutOfMemory)) => {
                crate::errors::lose_for_memory();
                Ok(())
            }
            Some(drawn) => drawn,
            None => Ok(()),
        }
    }

    fn screenshot(
        &mut self,
        renderer: &mut Self::Renderer,
        viewport: &Viewport,
        background_color: Color,
    ) -> Vec<u8> {
        // BACKCORD port: nothing is drawn with a lost device; the picture
        // comes back empty.
        if crate::errors::device_lost() {
            return Vec::new();
        }
        // BACKCORD port: a minimized window has no pixels. Its picture is
        // asked for once it has been minimized a while: what the renderer
        // holds is given back.
        let size = viewport.physical_size();
        if size.width == 0 || size.height == 0 {
            renderer.release();
            return Vec::new();
        }
        crate::errors::guarded(|| {
            renderer.screenshot(viewport, background_color)
        })
        .unwrap_or_default()
    }
}
