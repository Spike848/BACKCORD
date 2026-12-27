//! Microphone VST Plugins (the "call_tools" plug-ins): VST 2.4 effects, the
//! `.dll` files most free effects still come as, hosted on the call
//! microphone's chain (`discord_audio.rs`, after the pitch, before the gate
//! and the volume). Each runs in BACKCORD's process on the microphone's
//! thread at 48 kHz, 10 ms (480 samples) at a time, mono: the voice goes
//! to every input the effect has and its first output is what goes on.
//!
//! The chain is set from the window (`set_chain`) and the microphone's
//! thread picks it up at its next block; a plug-in skipped (bypassed) keeps
//! its state. Each plug-in's settings, its chunk when it keeps one or else
//! its parameters, are saved in the data folder when its editor closes and
//! when it's unloaded, and given back when it's loaded again. On Windows
//! its own editor opens in a window of its own, on a thread of its own.
//!
//! A plug-in may give its sound back much later, as a pitch shifter or an
//! echo does, and it outlives a mute. So a call's microphone has it to
//! itself from the first block to the mute, and it's run on silence between
//! what others gave it and a call: nothing from before an unmute goes out.

use std::{
    ffi::{CStr, c_char, c_void},
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

/// The sample rate and largest block the chain is given.
pub const RATE: f32 = 48_000.0;
pub const MAX_BLOCK: usize = 480;

/// 'VstP', the first field of every effect.
const MAGIC: i32 = i32::from_be_bytes(*b"VstP");

// The dispatcher's opcodes BACKCORD sends (VST 2.4's aeffectx.h).
const EFF_OPEN: i32 = 0;
const EFF_CLOSE: i32 = 1;
const EFF_SET_SAMPLE_RATE: i32 = 10;
const EFF_SET_BLOCK_SIZE: i32 = 11;
const EFF_MAINS_CHANGED: i32 = 12;
#[cfg(windows)]
const EFF_EDIT_GET_RECT: i32 = 13;
#[cfg(windows)]
const EFF_EDIT_OPEN: i32 = 14;
#[cfg(windows)]
const EFF_EDIT_CLOSE: i32 = 15;
#[cfg(windows)]
const EFF_EDIT_IDLE: i32 = 19;
const EFF_GET_CHUNK: i32 = 23;
const EFF_SET_CHUNK: i32 = 24;
const EFF_GET_EFFECT_NAME: i32 = 45;
const EFF_GET_PRODUCT_STRING: i32 = 48;
const EFF_GET_TAIL_SIZE: i32 = 52;
const EFF_START_PROCESS: i32 = 71;
const EFF_STOP_PROCESS: i32 = 72;

// Its flags.
const FLAG_HAS_EDITOR: i32 = 1;
const FLAG_CAN_REPLACING: i32 = 1 << 4;
const FLAG_PROGRAM_CHUNKS: i32 = 1 << 5;
const FLAG_IS_SYNTH: i32 = 1 << 8;

// What an effect asks of the host that BACKCORD answers.
const MASTER_VERSION: i32 = 1;
const MASTER_SIZE_WINDOW: i32 = 15;
const MASTER_GET_SAMPLE_RATE: i32 = 16;
const MASTER_GET_BLOCK_SIZE: i32 = 17;
const MASTER_GET_VENDOR_STRING: i32 = 32;
const MASTER_GET_PRODUCT_STRING: i32 = 33;
const MASTER_GET_VENDOR_VERSION: i32 = 34;
const MASTER_CAN_DO: i32 = 37;
const MASTER_GET_LANGUAGE: i32 = 38;

type Dispatcher = unsafe extern "C" fn(*mut AEffect, i32, i32, isize, *mut c_void, f32) -> isize;
type Process = unsafe extern "C" fn(*mut AEffect, *const *const f32, *mut *mut f32, i32);
type SetParameter = unsafe extern "C" fn(*mut AEffect, i32, f32);
type GetParameter = unsafe extern "C" fn(*mut AEffect, i32) -> f32;
type HostCallback = unsafe extern "C" fn(*mut AEffect, i32, i32, isize, *mut c_void, f32) -> isize;
/// `VSTPluginMain`, or the older `main`.
type Entry = unsafe extern "C" fn(HostCallback) -> *mut AEffect;

/// VST 2.4's `AEffect`, as the effect lays it out.
#[repr(C)]
pub struct AEffect {
    magic: i32,
    dispatcher: Option<Dispatcher>,
    process: Option<Process>,
    set_parameter: Option<SetParameter>,
    get_parameter: Option<GetParameter>,
    num_programs: i32,
    num_params: i32,
    num_inputs: i32,
    num_outputs: i32,
    flags: i32,
    reserved1: isize,
    reserved2: isize,
    initial_delay: i32,
    real_qualities: i32,
    off_qualities: i32,
    io_ratio: f32,
    object: *mut c_void,
    user: *mut c_void,
    unique_id: i32,
    version: i32,
    process_replacing: Option<Process>,
    process_double_replacing: *mut c_void,
    future: [u8; 56],
}

/// An editor's size, as `effEditGetRect` gives it.
#[cfg(windows)]
#[repr(C)]
struct ERect {
    top: i16,
    left: i16,
    bottom: i16,
    right: i16,
}

/// One plug-in as the window lists it: its file, whether it's in the
/// chain, and whether it's skipped there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub path: String,
    pub on: bool,
    pub bypass: bool,
}

/// The most inputs, or outputs, an effect may have.
const MOST_CHANNELS: i32 = 64;

/// The most samples of lag, and of tail, a plug-in is believed to have: 5 s.
/// One that rings for ever says it has billions.
const MOST_LAG: i64 = 5 * RATE as i64;
/// Silence run through a plug-in beyond the lag and the tail it says it
/// has, in samples: a second, as some say less than they have.
const LAG_MARGIN: i64 = RATE as i64;
/// How long a microphone may take to silence its plug-ins as it's muted,
/// and one of them at each block as it starts, if that wasn't enough.
const SILENCED_AT_MUTE: Duration = Duration::from_secs(1);
const SILENCED_AT_START: Duration = Duration::from_millis(100);
/// The most blocks a call's microphone is silent while another has the
/// plug-in: 2 s, twice what a mute takes to let go of it.
const MOST_WAITED: u32 = 200;

/// A loaded effect. Its dispatcher is called from the window's thread
/// (loading, saving) and its editor's, its processing from the
/// microphone's, as VST 2 hosts do.
pub struct Plugin {
    effect: *mut AEffect,
    path: String,
    name: String,
    bypass: AtomicBool,
    /// Processing now, so two microphones (a call's and the input test's)
    /// never run it at once: the second passes its sound through.
    busy: AtomicBool,
    /// The call's microphone that has it ([`Chain::for_call`]), 0 for none:
    /// the input test passes it over meanwhile, so their sounds don't mix.
    owner: AtomicU64,
    /// A microphone went through it since it was last silenced.
    heard: AtomicBool,
    /// Samples of silence still to run before a call may hear it.
    owed: AtomicU64,
    /// Its tail in samples, as it said when loaded and as its editor last
    /// closed: asked on those threads, as the microphone's isn't one a
    /// plug-in expects to be called on for more than its processing.
    tail: AtomicU64,
    editor: AtomicBool,
    /// Its saved settings were given back to it: until then its own aren't
    /// saved over them.
    restored: bool,
    /// Kept loaded while the effect lives; dropped after it's closed.
    _library: Option<libloading::Library>,
}

// SAFETY: a VST 2 effect is made to be called from a host's interface
// thread and its audio thread; `busy` keeps processing to one thread at a
// time, and the effect is closed only once nothing holds it.
unsafe impl Send for Plugin {}
// SAFETY: as above.
unsafe impl Sync for Plugin {}

impl Plugin {
    /// Loads the effect in `path`.
    fn load(path: &str) -> Result<Self, String> {
        if !on_this_computer(path) {
            return Err(
                "only a file on this computer, by its whole path, can be loaded".to_owned(),
            );
        }
        // SAFETY: loading a plug-in runs its code, which is what the user
        // asked for by adding it.
        let library = unsafe { libloading::Library::new(path) }
            .map_err(|error| format!("couldn't load it: {error}"))?;
        // SAFETY: VST 2's entry point has this signature.
        let entry: Entry = unsafe {
            library
                .get::<Entry>(b"VSTPluginMain\0")
                .or_else(|_| library.get::<Entry>(b"main\0"))
                .map(|symbol| *symbol)
                .map_err(|_| "it isn't a VST 2 plug-in (no VSTPluginMain)".to_owned())?
        };
        Self::start(entry, Some(library), path)
    }

    /// Makes and opens the effect `entry` gives.
    fn start(
        entry: Entry,
        library: Option<libloading::Library>,
        path: &str,
    ) -> Result<Self, String> {
        // SAFETY: the entry point is called once, with the host's callback.
        let effect = unsafe { entry(host) };
        // SAFETY: checked for null; the effect lays its header out as VST 2's.
        let Some(header) = (unsafe { effect.as_ref() }) else {
            return Err("the plug-in didn't start".into());
        };
        if header.magic != MAGIC || header.dispatcher.is_none() {
            return Err("it isn't a VST 2 effect".into());
        }
        let mut plugin = Self {
            effect,
            path: path.to_owned(),
            name: String::new(),
            bypass: AtomicBool::new(false),
            busy: AtomicBool::new(false),
            owner: AtomicU64::new(0),
            heard: AtomicBool::new(false),
            owed: AtomicU64::new(0),
            tail: AtomicU64::new(0),
            editor: AtomicBool::new(false),
            restored: false,
            _library: library,
        };
        plugin.dispatch(EFF_OPEN, 0, 0, std::ptr::null_mut(), 0.0);
        // SAFETY: the effect lives until `plugin` drops.
        let header = unsafe { &*effect };
        if header.flags & FLAG_IS_SYNTH != 0 || header.num_inputs < 1 {
            return Err("it's an instrument, not an effect".into());
        }
        if header.num_outputs < 1 {
            return Err("it has no output".into());
        }
        // The effect reads and writes as many buffers as it says it has.
        if header.num_inputs > MOST_CHANNELS || header.num_outputs > MOST_CHANNELS {
            return Err("it has too many inputs or outputs".into());
        }
        if header.process_replacing.is_none() || header.flags & FLAG_CAN_REPLACING == 0 {
            return Err("it's too old a plug-in (no processReplacing)".into());
        }
        plugin.name = plugin
            .text(EFF_GET_EFFECT_NAME)
            .or_else(|| plugin.text(EFF_GET_PRODUCT_STRING))
            .unwrap_or_else(|| {
                Path::new(path).file_stem().map_or_else(
                    || path.to_owned(),
                    |stem| stem.to_string_lossy().into_owned(),
                )
            });
        plugin.dispatch(EFF_SET_SAMPLE_RATE, 0, 0, std::ptr::null_mut(), RATE);
        plugin.dispatch(
            EFF_SET_BLOCK_SIZE,
            0,
            MAX_BLOCK as isize,
            std::ptr::null_mut(),
            0.0,
        );
        plugin.restore();
        plugin.restored = true;
        plugin.dispatch(EFF_MAINS_CHANGED, 0, 1, std::ptr::null_mut(), 0.0);
        plugin.dispatch(EFF_START_PROCESS, 0, 0, std::ptr::null_mut(), 0.0);
        plugin.note_tail();
        Ok(plugin)
    }

    /// Asks how long it goes on after its sound ends.
    fn note_tail(&self) {
        let tail = self.dispatch(EFF_GET_TAIL_SIZE, 0, 0, std::ptr::null_mut(), 0.0) as i64;
        self.tail
            .store(tail.clamp(0, MOST_LAG) as u64, Ordering::Relaxed);
    }

    /// How late it gives its sound, in samples, as it says.
    fn lag(&self) -> u64 {
        i64::from(self.header().initial_delay).clamp(0, MOST_LAG) as u64
    }

    fn header(&self) -> &AEffect {
        // SAFETY: the effect lives as long as `self`.
        unsafe { &*self.effect }
    }

    fn dispatch(&self, opcode: i32, index: i32, value: isize, ptr: *mut c_void, opt: f32) -> isize {
        match self.header().dispatcher {
            // SAFETY: the effect's own dispatcher, with VST 2's arguments.
            Some(dispatcher) => unsafe { dispatcher(self.effect, opcode, index, value, ptr, opt) },
            None => 0,
        }
    }

    /// A string the effect writes, up to VST 2's 64 bytes.
    fn text(&self, opcode: i32) -> Option<String> {
        let mut buffer = [0u8; 256];
        self.dispatch(opcode, 0, 0, buffer.as_mut_ptr().cast(), 0.0);
        let text = CStr::from_bytes_until_nul(&buffer).ok()?.to_string_lossy();
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_owned())
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn has_editor(&self) -> bool {
        self.header().flags & FLAG_HAS_EDITOR != 0
    }

    pub fn editor_open(&self) -> bool {
        self.editor.load(Ordering::Relaxed)
    }

    /// Its settings: `C` and its chunk, or `P` and each parameter.
    fn state(&self) -> Vec<u8> {
        let header = self.header();
        if header.flags & FLAG_PROGRAM_CHUNKS != 0 {
            let mut chunk: *mut c_void = std::ptr::null_mut();
            let length = self.dispatch(
                EFF_GET_CHUNK,
                0,
                0,
                std::ptr::from_mut(&mut chunk).cast(),
                0.0,
            );
            if length > 0 && !chunk.is_null() {
                // SAFETY: the effect hands `length` bytes at `chunk`, valid
                // until its next call.
                let bytes =
                    unsafe { std::slice::from_raw_parts(chunk.cast::<u8>(), length as usize) };
                let mut state = Vec::with_capacity(bytes.len() + 1);
                state.push(b'C');
                state.extend_from_slice(bytes);
                return state;
            }
        }
        let Some(get) = header.get_parameter else {
            return Vec::new();
        };
        let count = header.num_params.clamp(0, 10_000);
        let mut state = Vec::with_capacity(1 + 4 * count as usize);
        state.push(b'P');
        for index in 0..count {
            // SAFETY: an index under the effect's count.
            let value = unsafe { get(self.effect, index) };
            state.extend_from_slice(&value.to_le_bytes());
        }
        state
    }

    /// Gives back settings `state` made.
    fn set_state(&self, state: &[u8]) {
        let header = self.header();
        match state.split_first() {
            Some((b'C', chunk)) if header.flags & FLAG_PROGRAM_CHUNKS != 0 => {
                let mut chunk = chunk.to_vec();
                self.dispatch(
                    EFF_SET_CHUNK,
                    0,
                    chunk.len() as isize,
                    chunk.as_mut_ptr().cast(),
                    0.0,
                );
            }
            Some((b'P', values)) => {
                let Some(set) = header.set_parameter else {
                    return;
                };
                let count = header.num_params.max(0) as usize;
                for (index, value) in values.chunks_exact(4).take(count).enumerate() {
                    let value = f32::from_le_bytes([value[0], value[1], value[2], value[3]]);
                    // SAFETY: an index under the effect's count.
                    unsafe { set(self.effect, index as i32, value) };
                }
            }
            _ => {}
        }
    }

    /// Saves its settings in the data folder, unless the same file was
    /// loaded again since: that one's are the ones to keep.
    fn save(&self) {
        if find(&self.path).is_some_and(|loaded| !std::ptr::eq(Arc::as_ptr(&loaded), self)) {
            return;
        }
        let Some(file) = state_file(&self.path) else {
            return;
        };
        let state = self.state();
        if state.len() > 1 {
            if let Some(folder) = file.parent() {
                let _ = std::fs::create_dir_all(folder);
            }
            if let Err(error) = backcord_discord::kept_file::write(&file, state) {
                tracing::warn!(%error, "couldn't save a VST plug-in's settings");
            }
        }
    }

    /// Gives back the settings saved last.
    fn restore(&self) {
        let Some(file) = state_file(&self.path) else {
            return;
        };
        match backcord_discord::kept_file::bytes(&file) {
            Ok(Some(state)) => self.set_state(&state),
            Ok(None) => {}
            // They stay as they are: `save` doesn't write over them.
            Err(error) => tracing::warn!(%error, "couldn't read a VST plug-in's settings"),
        }
    }

    /// Runs `samples` through the effect, in place, with `buffers` for its
    /// inputs and outputs. `call` is the call's microphone asking, 0 for the
    /// input test's, which passes as it is when another microphone has it: a
    /// call's is silent meanwhile, as the call before may still be letting go
    /// of it. True for silence made here, not the effect's own.
    fn process(&self, samples: &mut [f32], buffers: &mut Buffers, call: u64) -> bool {
        if call == 0 && self.owner.load(Ordering::Acquire) != 0 {
            return false;
        }
        while self
            .busy
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            // Whoever holds one this call has only finds that out.
            if call == 0 || self.owner.load(Ordering::Acquire) != call {
                return buffers.waits(samples, call);
            }
            std::hint::spin_loop();
        }
        let owner = self.owner.load(Ordering::Acquire);
        if owner != 0 && owner != call {
            self.busy.store(false, Ordering::Release);
            return buffers.waits(samples, call);
        }
        buffers.waited = 0;
        if call != 0 && owner == 0 {
            self.owner.store(call, Ordering::Release);
        }
        // A call taking it silences it first, and sends silence until then.
        let taking = owner != call || self.owed.load(Ordering::Relaxed) > 0;
        if call != 0 && taking && !self.silence(buffers, Instant::now() + SILENCED_AT_START) {
            samples.fill(0.0);
            self.busy.store(false, Ordering::Release);
            return true;
        }
        self.heard.store(true, Ordering::Relaxed);
        let length = samples.len().min(MAX_BLOCK);
        for input in &mut buffers.inputs {
            input[..length].copy_from_slice(&samples[..length]);
        }
        self.run(length, buffers);
        if let Some(first) = buffers.outputs.first() {
            for (sample, out) in samples.iter_mut().zip(first.iter()) {
                *sample = if out.is_finite() { *out } else { 0.0 };
            }
        }
        self.busy.store(false, Ordering::Release);
        false
    }

    /// Empties it of what it heard: run on silence for the lag and the tail
    /// it says it has and [`LAG_MARGIN`]. It isn't stopped and started,
    /// which plug-ins expect on their editor's thread, not beside it. False
    /// if `until` came first: the next call goes on. Only for the
    /// microphone that has it.
    fn silence(&self, buffers: &mut Buffers, until: Instant) -> bool {
        if self.heard.swap(false, Ordering::Relaxed) {
            let owed = self.lag() + self.tail.load(Ordering::Relaxed) + LAG_MARGIN as u64;
            self.owed.store(owed, Ordering::Relaxed);
        }
        let mut owed = self.owed.load(Ordering::Relaxed);
        while owed > 0 {
            for input in &mut buffers.inputs {
                input.fill(0.0);
            }
            self.run(MAX_BLOCK, buffers);
            owed = owed.saturating_sub(MAX_BLOCK as u64);
            self.owed.store(owed, Ordering::Relaxed);
            if owed > 0 && Instant::now() >= until {
                return false;
            }
        }
        true
    }

    /// Runs the first `length` samples of its inputs into its outputs.
    fn run(&self, length: usize, buffers: &mut Buffers) {
        for output in &mut buffers.outputs {
            output[..length].fill(0.0);
        }
        buffers.input_at.clear();
        buffers
            .input_at
            .extend(buffers.inputs.iter().map(|input| input.as_ptr()));
        buffers.output_at.clear();
        buffers
            .output_at
            .extend(buffers.outputs.iter_mut().map(|output| output.as_mut_ptr()));
        if let Some(process) = self.header().process_replacing {
            // SAFETY: as many buffers as the effect has inputs and outputs,
            // each MAX_BLOCK long, for `length` samples.
            unsafe {
                process(
                    self.effect,
                    buffers.input_at.as_ptr(),
                    buffers.output_at.as_mut_ptr(),
                    length as i32,
                );
            }
        }
    }

    /// Its inputs' and outputs' buffers, for one microphone.
    fn buffers(&self) -> Buffers {
        let header = self.header();
        let (inputs, outputs) = (
            header.num_inputs.clamp(1, MOST_CHANNELS) as usize,
            header.num_outputs.clamp(1, MOST_CHANNELS) as usize,
        );
        Buffers {
            inputs: vec![vec![0.0; MAX_BLOCK]; inputs],
            outputs: vec![vec![0.0; MAX_BLOCK]; outputs],
            input_at: Vec::with_capacity(inputs),
            output_at: Vec::with_capacity(outputs),
            waited: 0,
        }
    }
}

impl Drop for Plugin {
    fn drop(&mut self) {
        if self.restored {
            self.save();
        }
        self.dispatch(EFF_STOP_PROCESS, 0, 0, std::ptr::null_mut(), 0.0);
        self.dispatch(EFF_MAINS_CHANGED, 0, 0, std::ptr::null_mut(), 0.0);
        self.dispatch(EFF_CLOSE, 0, 0, std::ptr::null_mut(), 0.0);
        tracing::info!(name = self.name, "a microphone VST plug-in was unloaded");
    }
}

/// One microphone's buffers for one effect.
struct Buffers {
    inputs: Vec<Vec<f32>>,
    outputs: Vec<Vec<f32>>,
    input_at: Vec<*const f32>,
    output_at: Vec<*mut f32>,
    /// Blocks in a row another microphone had the effect.
    waited: u32,
}

impl Buffers {
    /// Another microphone has the effect: the voice without it isn't sent
    /// in a call, for [`MOST_WAITED`] blocks. False when it passes as it is.
    fn waits(&mut self, samples: &mut [f32], call: u64) -> bool {
        self.waited = self.waited.saturating_add(1);
        let waits = call != 0 && self.waited <= MOST_WAITED;
        if waits {
            samples.fill(0.0);
        }
        waits
    }
}

/// The effect BACKCORD hosts, as the effects ask it.
unsafe extern "C" fn host(
    effect: *mut AEffect,
    opcode: i32,
    index: i32,
    value: isize,
    ptr: *mut c_void,
    _opt: f32,
) -> isize {
    let write = |text: &[u8]| {
        if !ptr.is_null() {
            // SAFETY: VST 2 gives a buffer of at least 64 bytes for these.
            unsafe {
                std::ptr::copy_nonoverlapping(text.as_ptr(), ptr.cast::<u8>(), text.len());
            }
        }
        1
    };
    match opcode {
        MASTER_VERSION => 2400,
        MASTER_GET_SAMPLE_RATE => RATE as isize,
        MASTER_GET_BLOCK_SIZE => MAX_BLOCK as isize,
        MASTER_GET_VENDOR_STRING => write(b"BACKCORD\0"),
        MASTER_GET_PRODUCT_STRING => write(b"BACKCORD\0"),
        MASTER_GET_VENDOR_VERSION => 1,
        // English.
        MASTER_GET_LANGUAGE => 1,
        MASTER_CAN_DO if !ptr.is_null() => {
            // SAFETY: a C string, as VST 2 passes it.
            let asked = unsafe { CStr::from_ptr(ptr.cast::<c_char>()) };
            isize::from(cfg!(windows) && asked.to_bytes() == b"sizeWindow")
        }
        MASTER_SIZE_WINDOW => editor::resize(effect, index, value),
        _ => 0,
    }
}

/// Where the settings of the plug-in in `path` are kept.
fn state_file(path: &str) -> Option<PathBuf> {
    let folder = FOLDER
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut hasher);
    let stem = Path::new(path)
        .file_stem()
        .map(|stem| {
            stem.to_string_lossy()
                .chars()
                .filter(char::is_ascii_alphanumeric)
                .take(32)
                .collect::<String>()
        })
        .unwrap_or_default();
    Some(folder.join(format!("{stem}-{:016x}.state", hasher.finish())))
}

/// The folder plug-ins' settings are kept in.
static FOLDER: Mutex<Option<PathBuf>> = Mutex::new(None);
/// The chain, in order, and its changes' count, which the microphones
/// compare with theirs at each block.
static CHAIN: Mutex<Vec<Arc<Plugin>>> = Mutex::new(Vec::new());
static GENERATION: AtomicU64 = AtomicU64::new(0);
/// The number the next call's microphone has as a plug-in's owner.
static NEXT_CALL: AtomicU64 = AtomicU64::new(1);

fn chain() -> std::sync::MutexGuard<'static, Vec<Arc<Plugin>>> {
    CHAIN
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Where the plug-ins' settings go: `folder` in the data folder.
pub fn set_folder(folder: PathBuf) {
    *FOLDER
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(folder);
}

/// Whether `path` is a whole path on this computer. One without its folder
/// is looked for in places another program can write to, and one on the
/// network is a library, run as this person, that someone else can change.
fn on_this_computer(path: &str) -> bool {
    let written = path.replace('/', "\\");
    let written = written.strip_prefix("\\\\?\\").unwrap_or(&written);
    let network = written.starts_with("\\\\") || written.to_ascii_uppercase().starts_with("UNC\\");
    !network && std::path::Path::new(path).is_absolute()
}

/// Sets the chain to the plug-ins `listed` that are on, in order: those
/// loaded already stay as they are, new ones load, and the rest unload once
/// the microphone lets go. Each listed one's outcome: its name, or why it
/// didn't load.
pub fn set_chain(listed: &[Listed]) -> Vec<(String, Result<String, String>)> {
    let old: Vec<Arc<Plugin>> = chain().clone();
    let mut new = Vec::new();
    let mut outcomes = Vec::new();
    for item in listed {
        if !item.on {
            continue;
        }
        let found = old
            .iter()
            .find(|plugin| plugin.path == item.path)
            .cloned()
            .map(Ok)
            .unwrap_or_else(|| {
                Plugin::load(&item.path).map(Arc::new).inspect(|plugin| {
                    tracing::info!(name = plugin.name, "a microphone VST plug-in was loaded");
                })
            });
        match found {
            Ok(plugin) => {
                plugin.bypass.store(item.bypass, Ordering::Relaxed);
                outcomes.push((item.path.clone(), Ok(plugin.name.clone())));
                new.push(plugin);
            }
            Err(error) => {
                tracing::warn!(error, "a microphone VST plug-in didn't load");
                outcomes.push((item.path.clone(), Err(error)));
            }
        }
    }
    install(new);
    outcomes
}

/// Puts `plugins` in the chain, in order.
fn install(plugins: Vec<Arc<Plugin>>) {
    let old = std::mem::replace(&mut *chain(), plugins);
    GENERATION.fetch_add(1, Ordering::Release);
    // An open editor keeps its plug-in loaded: what was set there is saved
    // now, for the plug-in to have if it's turned on again.
    for plugin in &old {
        let stays = chain().iter().any(|kept| Arc::ptr_eq(kept, plugin));
        if !stays && plugin.editor_open() {
            plugin.save();
        }
    }
    // What left the chain unloads here, or on the microphone's thread once
    // it lets go.
    drop(old);
}

/// As BACKCORD ends: saves the plug-ins whose editors are open.
pub fn save_edited() {
    for plugin in loaded() {
        if plugin.editor_open() {
            plugin.save();
        }
    }
}

/// The chain as loaded: each plug-in, in order.
pub fn loaded() -> Vec<Arc<Plugin>> {
    chain().clone()
}

/// The plug-in from `path` in the chain.
pub fn find(path: &str) -> Option<Arc<Plugin>> {
    chain().iter().find(|plugin| plugin.path == path).cloned()
}

/// One microphone's run through the chain, made on its thread: the input
/// test's by default.
#[derive(Default)]
pub struct Chain {
    seen: u64,
    slots: Vec<(Arc<Plugin>, Buffers)>,
    samples: Vec<f32>,
    /// Its number as a plug-in's owner, 0 for the input test's.
    call: u64,
    /// Keeps the plug-ins a test gave it.
    #[cfg(test)]
    fixed: bool,
}

/// Muted: its plug-ins are silenced at once, so the unmute needn't wait,
/// and left to the others.
impl Drop for Chain {
    fn drop(&mut self) {
        if self.call == 0 {
            return;
        }
        let until = Instant::now() + SILENCED_AT_MUTE;
        for (plugin, buffers) in &mut self.slots {
            if plugin.owner.load(Ordering::Acquire) == self.call {
                plugin.silence(buffers, until);
                plugin.owner.store(0, Ordering::Release);
            }
        }
    }
}

impl Chain {
    /// A call's microphone's, from an unmute to the mute, when it's dropped.
    pub fn for_call() -> Self {
        Self {
            seen: 0,
            slots: Vec::new(),
            samples: Vec::new(),
            call: NEXT_CALL.fetch_add(1, Ordering::Relaxed),
            #[cfg(test)]
            fixed: false,
        }
    }

    /// Takes up the chain as it's set now, if it changed.
    fn refresh(&mut self) {
        #[cfg(test)]
        if self.fixed {
            return;
        }
        let generation = GENERATION.load(Ordering::Acquire);
        if generation == self.seen {
            return;
        }
        self.seen = generation;
        let plugins = chain().clone();
        let slots = plugins
            .into_iter()
            .map(|plugin| {
                let buffers = plugin.buffers();
                (plugin, buffers)
            })
            .collect();
        for (plugin, _) in std::mem::replace(&mut self.slots, slots) {
            let stays = self
                .slots
                .iter()
                .any(|(kept, _)| Arc::ptr_eq(kept, &plugin));
            if self.call != 0 && !stays && plugin.owner.load(Ordering::Acquire) == self.call {
                plugin.owner.store(0, Ordering::Release);
            }
        }
    }

    /// How late its plug-ins that aren't skipped give the voice, in whole
    /// blocks, as they say.
    pub(crate) fn lag(&self) -> u32 {
        let running = self.slots.iter().map(|(plugin, _)| plugin);
        let samples: u64 = running
            .filter(|plugin| !plugin.bypass.load(Ordering::Relaxed))
            .map(|plugin| plugin.lag())
            .sum();
        samples.div_ceil(MAX_BLOCK as u64) as u32
    }

    /// Runs a block of the microphone through each plug-in in the chain
    /// that isn't skipped, in place. With none, it costs a load. True if it
    /// made silence of it, for a plug-in the call hasn't got yet.
    pub fn process(&mut self, block: &mut [i16]) -> bool {
        self.refresh();
        if self.slots.is_empty() {
            return false;
        }
        let mut silenced = false;
        self.samples.clear();
        self.samples
            .extend(block.iter().map(|sample| f32::from(*sample) / 32768.0));
        for chunk in self.samples.chunks_mut(MAX_BLOCK) {
            for (plugin, buffers) in &mut self.slots {
                if !plugin.bypass.load(Ordering::Relaxed) {
                    silenced |= plugin.process(chunk, buffers, self.call);
                }
            }
        }
        for (sample, value) in block.iter_mut().zip(&self.samples) {
            *sample = (value * 32768.0).clamp(-32768.0, 32767.0) as i16;
        }
        silenced
    }
}

/// Opens the editor of the plug-in from `path`, in a window of its own.
pub fn open_editor(path: &str) -> Result<(), String> {
    let plugin = find(path).ok_or("it isn't loaded: turn it on first")?;
    if !plugin.has_editor() {
        return Err("it has no editor of its own".into());
    }
    if plugin.editor.swap(true, Ordering::AcqRel) {
        return Err("its editor is open already".into());
    }
    editor::open(plugin)
}

#[cfg(windows)]
mod editor {
    //! The editor's window, on a thread of its own with its own message
    //! loop, idled every 30 ms as VST 2 editors expect.

    use std::{
        ffi::c_void,
        sync::{Arc, Mutex, atomic::Ordering},
    };

    use windows_sys::{
        Win32::{
            Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
            System::LibraryLoader::GetModuleHandleW,
            UI::WindowsAndMessaging::{
                CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
                GetClientRect, GetMessageW, GetWindowRect, MSG, PostQuitMessage, RegisterClassExW,
                SW_SHOW, SWP_NOMOVE, SWP_NOZORDER, SetForegroundWindow, SetTimer, SetWindowPos,
                ShowWindow, TranslateMessage, WM_CLOSE, WM_DESTROY, WM_TIMER, WNDCLASSEXW,
                WS_CAPTION, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU,
            },
        },
        w,
    };

    use super::{
        AEffect, EFF_EDIT_CLOSE, EFF_EDIT_GET_RECT, EFF_EDIT_IDLE, EFF_EDIT_OPEN, ERect, Plugin,
    };

    /// The open editors' windows, by their effect.
    static WINDOWS: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());

    fn windows() -> std::sync::MutexGuard<'static, Vec<(usize, usize)>> {
        WINDOWS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub(super) fn open(plugin: Arc<Plugin>) -> Result<(), String> {
        let unopened = plugin.clone();
        std::thread::Builder::new()
            .name("vst editor".into())
            .spawn(move || {
                run(&plugin);
                plugin.editor.store(false, Ordering::Release);
                plugin.note_tail();
                plugin.save();
            })
            .map(drop)
            .map_err(|error| {
                unopened.editor.store(false, Ordering::Release);
                error.to_string()
            })
    }

    /// The editor's size, when it gives one.
    fn size(plugin: &Plugin) -> Option<(i32, i32)> {
        let mut rect: *mut ERect = std::ptr::null_mut();
        plugin.dispatch(
            EFF_EDIT_GET_RECT,
            0,
            0,
            std::ptr::from_mut(&mut rect).cast(),
            0.0,
        );
        // SAFETY: the effect points at its own rectangle, or at nothing.
        let rect = unsafe { rect.as_ref() }?;
        let (width, height) = (
            i32::from(rect.right) - i32::from(rect.left),
            i32::from(rect.bottom) - i32::from(rect.top),
        );
        (width > 0 && height > 0).then_some((width, height))
    }

    /// Sizes `window` so its inside is `width` by `height`.
    fn fit(window: HWND, width: i32, height: i32) {
        let mut outside = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let mut inside = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        // SAFETY: a live window, read and sized.
        unsafe {
            if GetWindowRect(window, &mut outside) == 0 || GetClientRect(window, &mut inside) == 0 {
                return;
            }
            let extra_width = (outside.right - outside.left) - (inside.right - inside.left);
            let extra_height = (outside.bottom - outside.top) - (inside.bottom - inside.top);
            SetWindowPos(
                window,
                std::ptr::null_mut(),
                0,
                0,
                width + extra_width,
                height + extra_height,
                SWP_NOMOVE | SWP_NOZORDER,
            );
        }
    }

    fn run(plugin: &Plugin) {
        static CLASS: std::sync::Once = std::sync::Once::new();
        let class_name = w!("BACKCORD_VST_EDITOR");
        let title: Vec<u16> = format!("{} — BACKCORD", plugin.name())
            .encode_utf16()
            .chain([0])
            .collect();
        // SAFETY: the class names this module's procedure and no other data;
        // the window lives on this thread until its loop ends.
        unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            CLASS.call_once(|| {
                let class = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(procedure),
                    hInstance: instance,
                    lpszClassName: class_name,
                    // SAFETY: an all-zero WNDCLASSEXW is "nothing" for each
                    // of the other fields.
                    ..std::mem::zeroed()
                };
                RegisterClassExW(&class);
            });
            let (width, height) = size(plugin).unwrap_or((400, 300));
            let window = CreateWindowExW(
                0,
                class_name,
                title.as_ptr(),
                WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                width,
                height,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                instance,
                std::ptr::null(),
            );
            if window.is_null() {
                tracing::warn!("couldn't open a VST plug-in's editor window");
                return;
            }
            fit(window, width, height);
            windows().push((plugin.effect as usize, window as usize));
            plugin.dispatch(EFF_EDIT_OPEN, 0, 0, window.cast::<c_void>(), 0.0);
            // Some editors know their size only once open.
            if let Some((width, height)) = size(plugin) {
                fit(window, width, height);
            }
            ShowWindow(window, SW_SHOW);
            SetForegroundWindow(window);
            SetTimer(window, 1, 30, None);
            let mut message: MSG = std::mem::zeroed();
            while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                if message.message == WM_TIMER && message.hwnd == window {
                    plugin.dispatch(EFF_EDIT_IDLE, 0, 0, std::ptr::null_mut(), 0.0);
                    continue;
                }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            plugin.dispatch(EFF_EDIT_CLOSE, 0, 0, std::ptr::null_mut(), 0.0);
            windows().retain(|(effect, _)| *effect != plugin.effect as usize);
        }
    }

    /// The editor asks for another size.
    pub(super) fn resize(effect: *mut AEffect, width: i32, height: isize) -> isize {
        let window = windows()
            .iter()
            .find(|(open, _)| *open == effect as usize)
            .map(|(_, window)| *window);
        match window {
            Some(window) => {
                fit(window as HWND, width, height as i32);
                1
            }
            None => 0,
        }
    }

    unsafe extern "system" fn procedure(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match message {
            WM_CLOSE => {
                // SAFETY: this thread's own window.
                unsafe { DestroyWindow(window) };
                0
            }
            WM_DESTROY => {
                // SAFETY: ends this thread's loop, whose window this was.
                unsafe { PostQuitMessage(0) };
                0
            }
            // SAFETY: the system's own handling of the rest.
            _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
        }
    }
}

#[cfg(not(windows))]
mod editor {
    //! Editors open on Windows only: elsewhere a VST 2 editor wants an X11
    //! window, which BACKCORD's window doesn't give.

    use std::sync::{Arc, atomic::Ordering};

    use super::{AEffect, Plugin};

    pub(super) fn open(plugin: Arc<Plugin>) -> Result<(), String> {
        plugin.editor.store(false, Ordering::Release);
        Err("editors open on Windows only".into())
    }

    pub(super) fn resize(_effect: *mut AEffect, _width: i32, _height: isize) -> isize {
        0
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A test effect: halves what it's given, with one parameter, the gain.
    #[repr(C)]
    struct Halver {
        effect: AEffect,
        gain: f32,
    }

    unsafe extern "C" fn halver_dispatch(
        _effect: *mut AEffect,
        opcode: i32,
        _index: i32,
        _value: isize,
        ptr: *mut c_void,
        _opt: f32,
    ) -> isize {
        if opcode == EFF_GET_EFFECT_NAME {
            // SAFETY: the host gives room for a name.
            unsafe {
                std::ptr::copy_nonoverlapping(c"Halver".as_ptr().cast::<u8>(), ptr.cast::<u8>(), 7);
            }
        }
        0
    }

    unsafe extern "C" fn halver_process(
        effect: *mut AEffect,
        inputs: *const *const f32,
        outputs: *mut *mut f32,
        frames: i32,
    ) {
        // SAFETY: the test's effect is the first field of a Halver.
        let gain = unsafe { (*effect.cast::<Halver>()).gain };
        for index in 0..frames as usize {
            // SAFETY: the host gives each buffer `frames` long.
            unsafe {
                let input = *(*inputs).add(index);
                *(*outputs).add(index) = input * gain;
                *(*outputs.add(1)).add(index) = 1.0;
            }
        }
    }

    unsafe extern "C" fn halver_get(effect: *mut AEffect, _index: i32) -> f32 {
        // SAFETY: as above.
        unsafe { (*effect.cast::<Halver>()).gain }
    }

    unsafe extern "C" fn halver_set(effect: *mut AEffect, _index: i32, value: f32) {
        // SAFETY: as above.
        unsafe { (*effect.cast::<Halver>()).gain = value };
    }

    unsafe extern "C" fn halver_main(host_callback: HostCallback) -> *mut AEffect {
        assert_eq!(
            // SAFETY: the host answers its version.
            unsafe {
                host_callback(
                    std::ptr::null_mut(),
                    MASTER_VERSION,
                    0,
                    0,
                    std::ptr::null_mut(),
                    0.0,
                )
            },
            2400
        );
        let halver = Box::new(Halver {
            effect: AEffect {
                magic: MAGIC,
                dispatcher: Some(halver_dispatch),
                process: None,
                set_parameter: Some(halver_set),
                get_parameter: Some(halver_get),
                num_programs: 0,
                num_params: 1,
                num_inputs: 1,
                num_outputs: 2,
                flags: FLAG_CAN_REPLACING,
                reserved1: 0,
                reserved2: 0,
                initial_delay: 0,
                real_qualities: 0,
                off_qualities: 0,
                io_ratio: 1.0,
                object: std::ptr::null_mut(),
                user: std::ptr::null_mut(),
                unique_id: 0,
                version: 1,
                process_replacing: Some(halver_process),
                process_double_replacing: std::ptr::null_mut(),
                future: [0; 56],
            },
            gain: 0.5,
        });
        // Leaked: a test's effect lives as long as the test.
        Box::leak(halver).cast_effect()
    }

    impl Halver {
        fn cast_effect(&mut self) -> *mut AEffect {
            std::ptr::from_mut(self).cast()
        }
    }

    #[test]
    fn hosts_an_effect_on_the_microphone_and_skips_it_when_bypassed() {
        let plugin = Arc::new(Plugin::start(halver_main, None, "/test/Halver.dll").unwrap());
        assert_eq!(plugin.name(), "Halver");
        assert!(!plugin.has_editor());
        install(vec![plugin.clone()]);
        let mut microphone = Chain::default();
        let mut block = [1000i16; 480];
        microphone.process(&mut block);
        assert!(
            block.iter().all(|sample| (*sample - 500).abs() <= 1),
            "halved, first output"
        );
        plugin.bypass.store(true, Ordering::Relaxed);
        let mut block = [1000i16; 480];
        microphone.process(&mut block);
        assert_eq!(block[0], 1000, "skipped");
        plugin.bypass.store(false, Ordering::Relaxed);
        // Its settings, as kept: the parameter.
        let state = plugin.state();
        assert_eq!(state[0], b'P');
        plugin.set_state(&[b'P', 0, 0, 0x80, 0x3e]);
        let mut block = [1000i16; 480];
        microphone.process(&mut block);
        assert!(
            (block[0] - 250).abs() <= 1,
            "a quarter after the gain changed"
        );
        plugin.set_state(&state);
        install(Vec::new());
        let mut block = [1000i16; 480];
        microphone.process(&mut block);
        assert_eq!(block[0], 1000, "an empty chain leaves the voice alone");
    }

    /// What the Laggard's lag is, in samples: 300 ms.
    const LAG: usize = 14_400;

    /// A test effect that gives its sound back 300 ms later.
    #[repr(C)]
    struct Laggard {
        effect: AEffect,
        held: Vec<f32>,
        at: usize,
    }

    unsafe extern "C" fn laggard_process(
        effect: *mut AEffect,
        inputs: *const *const f32,
        outputs: *mut *mut f32,
        frames: i32,
    ) {
        // SAFETY: the test's effect is the first field of a Laggard, run by
        // one microphone at a time.
        let laggard = unsafe { &mut *effect.cast::<Laggard>() };
        for index in 0..frames as usize {
            // SAFETY: the host gives each buffer `frames` long.
            unsafe {
                *(*outputs).add(index) = laggard.held[laggard.at];
                laggard.held[laggard.at] = *(*inputs).add(index);
            }
            laggard.at = (laggard.at + 1) % LAG;
        }
    }

    /// One that says its lag.
    unsafe extern "C" fn laggard_main(host_callback: HostCallback) -> *mut AEffect {
        // SAFETY: called as the host calls it; the Halver it gives is leaked,
        // and its header, plain values, is copied.
        let mut effect = unsafe { std::ptr::read(halver_main(host_callback)) };
        effect.num_params = 0;
        effect.initial_delay = LAG as i32;
        effect.process_replacing = Some(laggard_process);
        std::ptr::from_mut(Box::leak(Box::new(Laggard {
            effect,
            held: vec![0.0; LAG],
            at: 0,
        })))
        .cast()
    }

    /// One that says it has none.
    unsafe extern "C" fn lying_laggard_main(host_callback: HostCallback) -> *mut AEffect {
        // SAFETY: as above.
        unsafe {
            let effect = laggard_main(host_callback);
            (*effect).initial_delay = 0;
            effect
        }
    }

    /// A microphone through `plugin` alone, whatever the other tests set.
    fn through(plugin: &Arc<Plugin>, mut chain: Chain) -> Chain {
        chain.slots = vec![(plugin.clone(), plugin.buffers())];
        chain.fixed = true;
        chain
    }

    /// A plug-in 300 ms late, for the microphone's own tests.
    pub(crate) fn laggard() -> Arc<Plugin> {
        Arc::new(Plugin::start(laggard_main, None, "/test/Laggard.dll").unwrap())
    }

    /// A call's microphone through `plugin` alone.
    pub(crate) fn call_through(plugin: &Arc<Plugin>) -> Chain {
        through(plugin, Chain::for_call())
    }

    /// The loudest of what `blocks` blocks at `level` come out as.
    fn loudest(chain: &mut Chain, level: i16, blocks: usize) -> i16 {
        (0..blocks)
            .map(|_| {
                let mut block = [level; MAX_BLOCK];
                chain.process(&mut block);
                block.into_iter().max().unwrap()
            })
            .max()
            .unwrap()
    }

    #[test]
    fn nothing_from_before_an_unmute_comes_out_of_a_slow_plugin() {
        for main in [laggard_main as Entry, lying_laggard_main] {
            let plugin = Arc::new(Plugin::start(main, None, "/test/Laggard.dll").unwrap());
            let mut call = through(&plugin, Chain::for_call());
            assert_eq!(loudest(&mut call, 10_000, 30), 0, "300 ms late");
            assert_eq!(loudest(&mut call, 10_000, 30), 10_000);
            // Muted, and unmuted at once.
            drop(call);
            let mut call = through(&plugin, Chain::for_call());
            assert_eq!(loudest(&mut call, 5_000, 30), 0, "nothing from before");
            assert_eq!(loudest(&mut call, 5_000, 30), 5_000, "then the voice");
            // Skipped as it's muted, and back for the next call.
            plugin.bypass.store(true, Ordering::Relaxed);
            assert_eq!(loudest(&mut call, 5_000, 1), 5_000);
            drop(call);
            plugin.bypass.store(false, Ordering::Relaxed);
            let mut call = through(&plugin, Chain::for_call());
            assert_eq!(loudest(&mut call, 1_000, 30), 0);
        }
    }

    /// The call before still has the plug-in, as while it silences it: the
    /// next is silent, not heard without its effects.
    #[test]
    fn a_call_waits_in_silence_for_a_plugin_another_has() {
        let plugin = laggard();
        let mut before = call_through(&plugin);
        loudest(&mut before, 10_000, 31);
        let mut next = call_through(&plugin);
        assert_eq!(loudest(&mut next, 5_000, 20), 0);
        drop(before);
        assert_eq!(loudest(&mut next, 5_000, 30), 0);
        assert_eq!(loudest(&mut next, 5_000, 1), 5_000);
        // One that's never let go of doesn't silence a call for ever.
        let mut other = call_through(&plugin);
        assert_eq!(loudest(&mut other, 5_000, MOST_WAITED as usize), 0);
        assert_eq!(loudest(&mut other, 5_000, 1), 5_000);
    }

    #[test]
    fn the_input_test_never_gets_into_a_call() {
        let plugin = Arc::new(Plugin::start(laggard_main, None, "/test/Laggard.dll").unwrap());
        // The test runs while muted, and goes on after the unmute.
        let mut test = through(&plugin, Chain::default());
        assert_eq!(loudest(&mut test, 10_000, 31), 10_000);
        let mut call = through(&plugin, Chain::for_call());
        for index in 0..60 {
            let heard = loudest(&mut call, 5_000, 1);
            assert_eq!(heard, if index < 30 { 0 } else { 5_000 }, "{index}");
            assert_eq!(loudest(&mut test, 9_000, 1), 9_000, "passed over");
        }
        // Muted again, the test has it back, emptied.
        drop(call);
        assert_eq!(loudest(&mut test, 9_000, 30), 0);
        assert_eq!(loudest(&mut test, 9_000, 1), 9_000);
    }

    #[test]
    fn a_plugin_too_slow_to_silence_at_once_is_silenced_in_turns() {
        let plugin = Arc::new(Plugin::start(laggard_main, None, "/test/Laggard.dll").unwrap());
        let mut test = through(&plugin, Chain::default());
        loudest(&mut test, 10_000, 30);
        let mut buffers = plugin.buffers();
        // Out of time after each block.
        let turns = (1..)
            .find(|_| plugin.silence(&mut buffers, Instant::now()))
            .unwrap();
        assert_eq!(turns, (LAG + LAG_MARGIN as usize).div_ceil(MAX_BLOCK));
        assert_eq!(loudest(&mut test, 0, 30), 0);
    }

    /// As the Halver, but an instrument, which isn't hosted.
    unsafe extern "C" fn instrument_main(host_callback: HostCallback) -> *mut AEffect {
        // SAFETY: called as the host calls it; the effect it gives is leaked.
        unsafe {
            let effect = halver_main(host_callback);
            (*effect).flags |= FLAG_IS_SYNTH;
            effect
        }
    }

    #[test]
    fn a_plugin_that_doesnt_load_leaves_its_saved_settings() {
        let folder = tempfile::tempdir().unwrap();
        set_folder(folder.path().to_owned());
        let path = "/test/Saved.dll";
        let file = state_file(path).unwrap();
        // A gain of a quarter, then of a half.
        let (saved, changed) = ([b'P', 0, 0, 0x80, 0x3e], [b'P', 0, 0, 0, 0x3f]);
        std::fs::write(&file, saved).unwrap();
        assert!(Plugin::start(instrument_main, None, path).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), saved);
        // One that loads has them back, and saves its own as it unloads.
        let plugin = Plugin::start(halver_main, None, path).unwrap();
        assert_eq!(plugin.state(), saved);
        plugin.set_state(&changed);
        drop(plugin);
        assert_eq!(std::fs::read(&file).unwrap(), changed);
        *FOLDER.lock().unwrap() = None;
    }

    #[test]
    fn a_file_that_isnt_a_plugin_is_refused() {
        assert!(Plugin::load("/nowhere/missing.dll").is_err());
        for refused in [
            "missing.dll",
            "folder/missing.dll",
            "\\\\host\\share\\a.dll",
            "//host/share/a.dll",
            "\\\\?\\UNC\\host\\share\\a.dll",
        ] {
            assert!(!on_this_computer(refused), "{refused}");
        }
        #[cfg(windows)]
        assert!(on_this_computer("C:\\VST\\a.dll") && on_this_computer("\\\\?\\C:\\VST\\a.dll"));
        #[cfg(not(windows))]
        assert!(on_this_computer("/usr/lib/vst/a.so"));
    }
}
