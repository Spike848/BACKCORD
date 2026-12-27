# Where other people's media is decoded

What strangers send is read by decoders, and a decoder written in C can have a
fault that a crafted file or packet turns into code of its own. BACKCORD's main
process holds the login, so what matters is which decoders run there, and what
the processes beside it could do if one were taken over. This is the map as the
code has it, what was done, and what the rest would cost.

## What runs where

| Media | Read by | Where |
| --- | --- | --- |
| Pictures: PNG, JPEG, GIF, WebP | Rust (`image`, `png`, `gif`, `zune-jpeg`), with `decode_limits.rs` | Main |
| GIFs that are MP4 or WebM (Tenor, Giphy), and anything else that starts as a video does (`video::is_video`) | C: FFmpeg, libvpx or dav1d (`native/video.c`) | Main |
| Lottie stickers, from Discord's own sticker addresses alone (`ready::lottie_sticker`) | C++: ThorVG (`lottie.rs`) | Main |
| Voice messages and sound files | C: FFmpeg's sound decoders (`voice_message.rs`) | Main |
| Soundboard sounds | C: FFmpeg (`soundboard.rs`) | Main |
| People's voices | C: libopus (`backcord-discord/src/opus.rs`) | Main |
| People's cameras | C: FFmpeg H264, libvpx VP8; the graphics card (`decode.rs`) | Main |
| Streams watched | C: as cameras, with dav1d and HEVC, and FFmpeg's AV1 for the graphics card (`native/av1_card.c`) | `--stream-worker`, a process for each |
| A message's videos | C: FFmpeg, libvpx, dav1d; the graphics card (`video_player.rs`) | `--stream-worker` |
| PDF, Office, ZIP, SVG, BMP, ICO, TIFF previews | Rust (`hayro`, `zip`, `resvg`, `image`) | `--preview-worker`, a process for each file |
| Cards' YouTube, TikTok and Instagram videos | The system's web view | Its own processes |

What a worker may do (`confine.rs`), on Windows:

| Worker | Memory | Other programs | Writing to the person's files and registry |
| --- | --- | --- | --- |
| A file's preview | 2 GB | None | No (low integrity); it isn't read without its limits |
| A message's video | 4 GB | None | No (low integrity), once its shared frames are open |
| A stream watched | 4 GB | None | Yes: it saves clips where the person chose |
| Sharing | 12 GB | Yes | Yes: it saves clips |

Low integrity stops writing, not reading: such a worker can still read the
person's files and use the network. On Linux only the preview's memory is
limited.

## Stage 1: a message's videos with fewer rights (done)

A video's worker used to run with all of BACKCORD's rights but for memory and
starting programs. It now lowers itself (`confine::play`) after it has opened the
file its pictures go to, and before FFmpeg reads a byte. The one file it may
open to write later, the lanes that take its sound to a screen being shared, is
marked for it by the main process (`confine::let_low_write`), so a video still
sounds in a share started while it plays. Any other program at low integrity
could open those lanes too, while a share lasts.

- **Memory, copies, processes:** none added. The worker existed already.
- **Delay:** one call as the worker takes its job: 0.4 ms in a separate probe.
- **If it fails:** a worker that can't lower itself plays as before and logs it;
  one that doesn't start leaves the job to the main process
  (`Worker::inside`), as before. The main process never lowers itself.

## Stage 2: a tighter preview worker (small)

- Windows' process mitigations for `--preview-worker`: no code made at run time,
  no libraries from the network or low-integrity folders, no extension points.
  It runs only Rust that needs none of these. The video worker can take the last
  two alone: graphics drivers make code.
- On Linux, Landlock (no files) and seccomp (no sockets, no new programs) for
  both.

**Cost:** no memory, and less than a millisecond at the start. The gain is
smaller than stage 1's: these readers are Rust, and already run at low
integrity.

## Stage 3: GIFs that are videos, in one lasting worker

This is the largest gain left: they play by themselves as their message comes
into view, and FFmpeg reads them beside the login.

- One worker for all of them, not one each. It gives a GIF's first picture and
  its frames' times, then the frames of its first pass. Later passes come from
  the tapes (`pictures/tape.rs`), which need no decoder.
- Frames go through shared memory, two slots for each GIF playing.
- It starts with the first such GIF, ends after a minute with none, and starts
  again if it ends. If it can't start, GIFs decode as today.

**Cost, worked out rather than measured:**

- Memory: another process while GIFs show, its size to be measured first; plus
  two frames for each GIF, 1.5 MB at 500 by 375. The decoders' own memory only
  moves.
- Copies: one more for each frame of the first pass, 19 MB/s for a 500 by 375
  GIF at 25 frames a second.
- Delay: about 80 ms, what starting BACKCORD's file again took on Windows, on
  the first GIF alone.

It needs changes in `chat/pictures.rs`, `pictures/decoding.rs` and the tapes
together, and to be weighed against the memory goal.

## Stage 4: voice messages

The stream worker already plays files that are still downloading, so a job
without pictures would do. A worker kept ready while the pointer is on the play
button, as videos have, hides the start.

**Cost:** a process while one plays, and about 80 ms when none was ready.

Soundboard sounds stay in the main process: a new process for each would add
about 80 ms between the click and the sound, in a call.

## Not planned: voices and cameras

- **Voices** come 50 times a second for each person. Across processes each packet
  wakes two more threads, and a wait on either side is heard, or needs a longer
  buffer, which is delay. The process would stay for the whole call.
- **Cameras** at 720p and 30 frames a second are 41 MB/s each of decoded picture
  through shared memory, and one more hand-over for each frame. Streams
  have this already because each is a connection of its own; a camera comes over
  the call's.
- **Lottie stickers** come only from Discord's own addresses. Whole, one's frames
  take about 100 KB each at 160 by 160, where now one is drawn at a time.
  ThorVG takes a file's word, so `lottie/check.rs` reads it first and refuses
  what would crash it, never end or take all the memory. Two things are read
  over, as ThorVG goes wrong with them: slots (values put in place of others)
  and "offset paths" (an outline moved out or in).
- **Still pictures** are read by Rust. A process for them would add a copy and a
  wait to each picture for little.
