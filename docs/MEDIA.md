# Camera, microphone and video (KZA 0.10)

A KZA program can show what a camera sees, take a picture, record sound and video, and play a
recording. Like windows, all of it works the same in `kzrunb run`, in a compiled program on
macOS, Windows and Linux, and in the playground. Tests never turn on a real camera or
microphone; they use stand-ins (`KZA_CAMERA_FAKE`, `KZA_MIC_FAKE`).

Status: implemented in 0.10.0 (December 2026). This page is the design (31.1); each section
says which subtask of `PLAN.md` built it. The Kazakh names may still change before 1.0.

## The language

Names are preliminary (`PLAN.md`).

| Function | Meaning |
|---|---|
| `камералар(): тізім<мәтін>` | The cameras' names (an empty list when there is none) |
| `камера_қос(нөмір = 0): мәтін` | Turns on camera `нөмір` (its place in `камералар()`) and gives its picture's name, `"камера:0"` |
| `камера_тоқтат(камера)` | Turns it off (the camera's light goes out) |
| `сурет_сал(камера, х, у, е?, б?)`, `сурет_ені(камера)`, `сурет_биіктігі(камера)` | The camera's newest frame is a picture like a PNG file; its size is 0 until the first frame comes |
| `суретке_түсір(камера, жол)` | Saves the newest frame as a PNG file |
| `терезе_суретін_сақта(жол)` | Saves the selected window's picture as a PNG file |
| `микрофон_жазу(жол)` | Records the microphone into a WAV file |
| `бейне_жазу(камера, жол)` | Records the camera, with the microphone's sound when there is a microphone, into a video file (`.mov`) |
| `жазуды_тоқтат()` | Stops the recording (sound or video) and finishes its file |
| `жазып_жатыр_ма(): логикалық` | Whether a recording runs |
| `дыбыс_деңгейі(): бүтін` | How loud the microphone is while recording, 0–100 (for a level meter); 0 otherwise |
| `дыбыс_ойнат(жол)` | Plays a WAV file (the program goes on; a new one replaces the one playing) |
| `дыбысты_тоқтат()` | Stops the sound playing |

- **A camera's picture is a picture.** The picture functions read `"камера:N"` as the newest
  frame instead of a file, so a preview is `сурет_сал(камера, 0, 0, 640, 480)` every frame.
- **One recording at a time.** Starting another while one runs is an error; `жазуды_тоқтат()`
  stops whichever runs. A program that ends while recording finishes the file.
- **Errors** (caught by `байқа`): `камера жоқ`, `3 нөмірлі камера жоқ`, `камераға рұқсат
  берілмеді`, `микрофон жоқ`, `микрофонға рұқсат берілмеді`, `жазу жүріп жатыр: алдымен
  жазуды_тоқтат()`, `камерада әлі кадр жоқ`, `'а.wav' — WAV емес …`, files as with `файл_жаз`.

**Done in 31.3 — cameras.** `камералар`, `камера_қос`, `камера_тоқтат`, `суретке_түсір`, and
`"камера:N"` in the picture functions, in `src/media/` and `runtime/kza_media.c`:

- macOS: AVFoundation by the Objective-C runtime — `devicesWithMediaType:` for the names; a
  session at 640×480 with the device's input and a video data output giving BGRA to a delegate
  class made at run time (`KzaCameraDelegate`) on a dispatch queue; a permission refused
  before (`authorizationStatusForMediaType:` 1 or 2) is `камераға рұқсат берілмеді`;
- Windows: Media Foundation by COM vtables — `MFEnumDeviceSources`, `ActivateObject` for the
  source, a source reader with video processing giving RGB32 (its default stride, which may be
  negative: bottom row first) read on a thread; `E_ACCESSDENIED` is the permission error;
- Linux: V4L2 — `/dev/video0…63` with `VIDEO_CAPTURE` and `STREAMING`, `VIDIOC_S_FMT` YUYV
  640×480, four `mmap` buffers, a thread that `poll`s and turns YUYV into RGB (BT.601 with
  integers); `EACCES` is the permission error;
- the newest frame is the system thread's (malloc'd, under a mutex); the program copies it
  when it draws or saves; a program that ends turns its cameras off;
- a compiled program with a camera includes the drawing runtime for pictures and PNG but is
  not a window program (Windows keeps its console); `kzrunb build --app` adds
  `NSCameraUsageDescription` to `Info.plist`.

**Done in 31.4 — the microphone and sound.** `микрофон_жазу`, `жазуды_тоқтат`,
`жазып_жатыр_ма`, `дыбыс_деңгейі`, `дыбыс_ойнат`, `дыбысты_тоқтат` in `src/media/sound.rs` and
`runtime/kza_media.c`:

- a recording is kept in memory (88 KB a second) and written when it stops — or when the
  program ends, even with an error; the file is made (an empty WAV) when it starts, so a missing
  folder is an error at once;
- macOS: AudioQueue (`AudioQueueNewInput` with three 100 ms buffers; `AudioQueueNewOutput` with
  one buffer of the whole sound), the permission and the devices through AVFoundation
  (`AVMediaTypeAudio`: a refusal given before is `микрофонға рұқсат берілмеді`, no device is
  `микрофон жоқ`);
- Windows: winmm — `waveIn` with four 100 ms buffers polled by a thread (a callback may not call
  winmm back), `waveOut` with one buffer; no device is `микрофон жоқ`;
- Linux: ALSA through `dlopen("libasound.so.2")` — `default`, `snd_pcm_set_params` (resampling
  allowed, 100 ms latency), `snd_pcm_readi` 50 ms at a time on a thread / `snd_pcm_writei` on
  another; `-ENOENT`/`-ENODEV` is `микрофон жоқ`, `-EACCES`/`-EPERM` the permission error;
- Linux without `libasound` — and the static `kzrunb` of the release archives and programs
  built with `--target linux` (musl, where `dlopen` loads nothing): alsa-utils' programs
  (`media/commands.rs`, the same in C). `arecord -q -t raw -f S16_LE -c 1 -r 44100` writes the
  samples to a pipe read on a thread; the start waits up to five seconds for the first ones,
  and an `arecord` that ends at once tells why (`Permission denied`, `No such file` …).
  `aplay -q -t raw` in the sound's own format reads it from a pipe; stopped early it is ended
  at once, at its end it plays what it still has. Neither installed:
  `дыбыс үшін alsa-utils (arecord, aplay) орнату керек`. They go through the default device,
  so PipeWire and PulseAudio too;
- the stand-in hears its file from the start for each recording; sound plays silently with it
  or without a window, `KZA_UI_TRACE` prints `дыбыс <жол> <мс>`;
- `kzrunb build --app` adds `NSMicrophoneUsageDescription` to a recording program's
  `Info.plist` (generated C marks it: `KZA_USES_MICROPHONE`; `KZA_USES_CAMERA` for the camera).

**Done in 31.5 — video.** `бейне_жазу(камера, жол)` in `src/media/video.rs`, `sound.rs` and
`runtime/kza_media.c`:

- a recording takes the camera's frame when it starts and at each of the program's frames
  (`кадр()`, `оқиға_күт`) when the camera has a new one; a frame of another size is left out;
  the microphone's sound comes with it when there is one (a video without sound otherwise);
- the file is written as it goes — `ftyp`, an `mdat` with a 64-bit size, each JPEG frame — and
  finished when the recording stops: the sound after the frames in one chunk, `moov`, then
  `mdat`'s size (the playground keeps it in memory and writes it whole);
- times are samples of sound (timescale 44 100): with the stand-in camera the program's own
  clock (735 a frame, 44.1 a millisecond of `күт`), with a real one the real clock; a frame lasts
  until the next one;
- `KZA_CAMERA_FAKE=<file.png>`: the stand-in shows that picture (tests feed the JPEG encoder
  random pictures this way);
- checked: `ffmpeg` decodes every frame without an error; AVFoundation opens it (two tracks, a
  frame decoded); Core Audio reads its sound; colour bars come back at 45 dB PSNR, noise at
  the level of `ffmpeg`'s own 4:2:0 Motion JPEG.

**Done in 31.6 — the playground.** `src/media` has a host for the page (`MediaHost`, like the
windows' `WindowHost`): `playground/src/lib.rs` passes requests (`cameras`, `camera_on N`,
`camera_off N`, `mic_on`, `mic_off`), the newest frame and the samples between the worker and
the page (`web/media.js`: a `SharedArrayBuffer` with the answer, the frame — its number odd
while the page writes it — and a ring of samples); the page uses `getUserMedia`, a `<video>`
drawn to a canvas, an `AudioWorklet` at 44 100 Hz and `AudioBuffer`s. One camera at a time.
Video is written whole into memory and saved when it stops (`/жүктеу/` downloads it).
Checked in Chrome with its fake devices (`--use-fake-device-for-media-stream`): the camera's
frames in a window, a snapshot, a recording and a video downloaded — the video's frames and
sound decode with `ffmpeg` and AVFoundation.

## Files

- **Pictures — PNG** (**done in 31.2**). KZA has read PNG since 0.8; it now writes it too:
  8-bit RGB (windows and cameras are opaque), one deflate block with the fixed Huffman codes and
  a greedy LZ77 (one candidate — where the same three bytes were last seen, by a 15-bit hash —
  within 32 KB, matches of 3 to 258 bytes), each row's filter the one with the smallest sum of
  absolute values (the first on a tie). `image::encode_png` and `kza_png_encode` give the same
  bytes; KZA's own decoder, Python's `zlib` and macOS `sips` read them.
- **Sound — WAV** (31.4): PCM, 16 bits, mono, 44 100 Hz. The header's sizes are written when the
  recording stops.
- **Video — QuickTime `.mov` with Motion JPEG and PCM sound** (**done in 31.5**). The decision of 31.1:
  - one writer of our own, in Rust and in C, the same bytes everywhere — on every system and
    in the playground, where the interpreter itself runs (WebAssembly);
  - video: baseline JPEG, 4:2:0 (AVFoundation, which QuickTime uses, decodes Motion JPEG only
    with 4:2:0 chroma — 4:4:4 is «Cannot Decode»), standard tables, quality 85, an integer DCT
    (the same numbers in Rust and C); sound: 16-bit PCM (`sowt`), 44 100 Hz, mono;
  - the `moov` box after the data, written when the recording stops; each frame lasts until
    the next (the camera's own pace), in milliseconds;
  - **checked here:** a Motion JPEG 4:2:0 + PCM `.mov` opens in AVFoundation (two tracks, a
    frame decoded) and Core Audio (1 channel, 44 100 Hz); VLC opens it everywhere;
  - **the price:** files are big (about 0.4 MB a second at 320×240, 1.5 MB at 640×480), and some
    players and messengers want H.264. `.mp4` with H.264 through the systems' encoders
    (AVAssetWriter, Media Foundation's Sink Writer, `MediaRecorder`; on Linux only `ffmpeg`)
    was the other way: three different paths, untestable byte for byte, and missing on
    Windows «N» editions and on Linux without `ffmpeg`. It may come later as an option.

## Threads

Frames and sound come on the system's threads (a dispatch queue, a source reader's thread, a
V4L2 reader, AudioQueue / `waveIn` / ALSA callbacks). They are kept in `malloc` buffers under a
mutex — never in memory the garbage collector moves or frees (the lesson of
`kza_dialog_answers`):

- a camera: the newest frame (BGRA, its size, a counter); the program's thread copies it into
  the picture when it draws or saves;
- a recording: the sound thread writes PCM to the file under the recording's mutex and keeps
  the level (the loudest sample of the last 50 ms) in an atomic; video frames are encoded on
  the program's thread at each of its frames, when the camera has a new one.

## Systems

Everything is loaded at run time (`dlopen` / `LoadLibrary`), like the windows: a program that
never touches a camera loads nothing.

| | Camera | Sound in and out |
|---|---|---|
| macOS | AVFoundation through the Objective-C runtime: `AVCaptureSession`, `AVCaptureDeviceInput`, `AVCaptureVideoDataOutput` (BGRA) with a delegate class made at run time; `AVCaptureDeviceDiscoverySession` for the names | AudioToolbox: `AudioQueueNewInput` / `AudioQueueNewOutput` |
| Windows | Media Foundation by COM vtables: `MFEnumDeviceSources`, `IMFSourceReader` giving RGB32 (`MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING`) on a thread of its own | winmm: `waveIn*` / `waveOut*` |
| Linux | V4L2: `ioctl` on `/dev/video*`, no library; YUYV 640×480 by `mmap` buffers, turned into BGRA | ALSA through `dlopen("libasound.so.2")`: `snd_pcm_open`, `snd_pcm_set_params`, `snd_pcm_readi` / `snd_pcm_writei` on a thread (ALSA reaches PipeWire and PulseAudio too); without it (static musl `kzrunb`, `--target linux`) `arecord` / `aplay` |
| Playground (**done in 31.6**) | `getUserMedia` in the page; the newest frame goes to the worker through a `SharedArrayBuffer` | an `AudioWorklet` sends samples the same way; the page plays sound with an `AudioContext` |

**Checked in 31.1 with short prototypes** (nothing turned on): on this Mac, AVFoundation's
classes, `AVMediaTypeVideo`/`Audio`, the authorization status (reading it asks nothing),
AudioQueue, CoreMedia and CoreVideo load through `dlopen` and the runtime; the Media
Foundation (cameras' names by `IMFAttributes` / `IMFActivate` vtables), V4L2 (`VIDIOC_QUERYCAP`,
`VIDIOC_TRY_FMT` with YUYV) and ALSA prototypes in C build with `zig cc -Wall -Wextra` for
Windows x64 and arm64 and Linux x64 and arm64. Running them is for 31.3–31.4 (CI) and the
user's own devices.

## Permission and privacy

- The user gives permission; KZA never goes round the system's question or the camera's light.
- macOS asks by itself the first time a camera or the microphone is turned on (the frames and
  the sound start after the answer). An application made with `kzrunb build --app` needs
  `NSCameraUsageDescription` and `NSMicrophoneUsageDescription` in its `Info.plist`: the build
  adds them when the program uses the camera or the microphone (31.3, 31.4).
- Windows: «Settings → Privacy → Camera / Microphone»; a refusal (`E_ACCESSDENIED`) is
  `камераға рұқсат берілмеді`.
- The browser asks in its own way; a refusal is the same error.

## Tests

- `KZA_CAMERA_FAKE=1`: one camera, «KZA сынақ камерасы», 320×240: colour bars and the frame's
  number, which grows by one at each of the program's frames (`кадр()`, `оқиға_күт`) — the same
  pixels in `kzrunb run` and the compiled program.
- `KZA_MIC_FAKE=<file.wav>`: the microphone plays that file (16-bit mono, again from the start
  when it ends): 735 samples (1/60 s) at each of the program's frames and 44.1 a millisecond of
  `күт(мс)` — so a recording is the same bytes both ways. With it, or without a window
  (`KZA_UI_HEADLESS`), `дыбыс_ойнат` plays nothing and only `KZA_UI_TRACE` tells.
- `KZA_SOUND_COMMANDS=1`: sound through `arecord` / `aplay` even where the system's library is
  there, on macOS too. The tests put stand-ins first on `PATH` (samples from a file, the bytes
  `aplay` gets kept, the errors `arecord` writes, none at all, a player that does not read).
- The files are compared byte for byte (interpreter = `.exe`); the PNG encoder is checked by
  reading back with KZA's own decoder, the JPEG and MOV writers by their structure, both
  fuzzed.
- Real devices only by hand: `KZA_CAMERA_REAL=1`, `KZA_MIC_REAL=1` (tests that ask the system
  for permission need a person, and tests must never record anything unknown to the user).
