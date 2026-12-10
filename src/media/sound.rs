//! Sound (0.10, docs/MEDIA.md): `микрофон_жазу(жол)` records the microphone into a WAV file
//! (16-bit PCM, mono, 44 100 Hz) until `жазуды_тоқтат()`; `жазып_жатыр_ма()`,
//! `дыбыс_деңгейі()` (0–100 while recording); `дыбыс_ойнат(жол)` plays a WAV file while the
//! program goes on, `дыбысты_тоқтат()` stops it.
//!
//! The system's microphone gives samples on its own thread ([`Recorded`]); the recording is
//! kept in memory and written when it stops (the file is made, empty, when it starts — so a
//! missing folder is an error at once). `KZA_MIC_FAKE=<wav>` is a stand-in microphone that
//! hears that file from its start (again when it ends) by the program's own clock: 735 samples
//! a frame (`кадр()`, `оқиға_күт`) and 44.1 a millisecond of `күт` — so a recording is the
//! same bytes in `kzrunb run` and the compiled program. With it, or without a window
//! (`KZA_UI_HEADLESS`), sound plays silently; without it there, there is no microphone at
//! all. `runtime/kza_media.c` does the same.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use super::audio;

pub const NO_MICROPHONE: &str = "микрофон жоқ";
pub const MIC_NO_PERMISSION: &str = "микрофонға рұқсат берілмеді";
pub const MIC_FAILED: &str = "микрофон қосылмады";
pub const BUSY: &str = "жазу жүріп жатыр: алдымен жазуды_тоқтат()";
/// After `"<path>`.
pub const NOT_WAV: &str = "\" — WAV емес";
/// After `"<path>`.
pub const WAV_KIND: &str = "\" — бұл WAV ойнатылмайды: тек PCM, 8 не 16 бит, 1 не 2 арна";
pub const PLAY_FAILED: &str = "дыбыс ойнатылмады";
/// Linux without `libasound` (`media/commands.rs`): neither `arecord` nor `aplay` is there.
pub const NO_SOUND_TOOLS: &str = "дыбыс үшін alsa-utils (arecord, aplay) орнату керек";
pub const FAKE_BAD: &str = "KZA_MIC_FAKE: 16 биттік бір арналы WAV файлы керек";
/// Samples a second.
pub const RATE: u32 = 44_100;
/// The level is the loudest sample of the last 50 ms.
const LEVEL_SPAN: usize = 2205;

/// What a system's microphone gives, on its thread.
#[derive(Default)]
pub struct Recorded {
    samples: Mutex<Vec<i16>>,
    level: AtomicU32,
}

impl Recorded {
    /// Samples that came: kept, and the level from the last 50 ms of them.
    pub fn push(&self, data: &[i16]) {
        if let Ok(mut samples) = self.samples.lock() {
            samples.extend_from_slice(data);
        }
        let tail = &data[data.len().saturating_sub(LEVEL_SPAN)..];
        self.level.store(level_of(tail), Ordering::Relaxed);
    }
}

/// 0–100: the loudest sample.
fn level_of(samples: &[i16]) -> u32 {
    let peak = samples
        .iter()
        .map(|&s| (s as i32).unsigned_abs())
        .max()
        .unwrap_or(0);
    peak.min(32767) * 100 / 32767
}

/// A WAV file's sound, as its bytes are.
pub struct Sound {
    pub channels: u16,
    pub rate: u32,
    pub bits: u16,
    pub data: Vec<u8>,
}

impl Sound {
    /// How long it plays.
    pub fn millis(&self) -> u64 {
        let frame = (self.channels as u64 * self.bits as u64 / 8).max(1);
        self.data.len() as u64 / frame * 1000 / self.rate.max(1) as u64
    }
}

/// A WAV file: `Err(false)` when it is not one, `Err(true)` when it is but of a kind that
/// does not play (not PCM, not 8 or 16 bits, not 1 or 2 channels).
pub fn parse_wav(bytes: &[u8]) -> Result<Sound, bool> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(false);
    }
    let u16_at = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
    let u32_at = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    let mut format = None;
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let (kind, size) = (&bytes[at..at + 4], u32_at(at + 4) as usize);
        let body = at + 8;
        if kind == b"fmt " && body + 16 <= bytes.len() {
            format = Some((
                u16_at(body),
                u16_at(body + 2),
                u32_at(body + 4),
                u16_at(body + 14),
            ));
        } else if kind == b"data" {
            let (tag, channels, rate, bits) = format.ok_or(false)?;
            if tag != 1 || !(1..=2).contains(&channels) || !(bits == 8 || bits == 16) || rate == 0 {
                return Err(true);
            }
            let end = body.saturating_add(size).min(bytes.len());
            return Ok(Sound {
                channels,
                rate,
                bits,
                data: bytes[body..end].to_vec(),
            });
        }
        at = body.saturating_add(size).saturating_add(size & 1);
    }
    Err(false)
}

/// A WAV file of 16-bit mono samples at 44 100 Hz.
pub fn wav_bytes(samples: &[i16]) -> Vec<u8> {
    let data = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data as usize);
    out.extend(b"RIFF");
    out.extend((36 + data).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes()); // PCM
    out.extend(1u16.to_le_bytes()); // mono
    out.extend(RATE.to_le_bytes());
    out.extend((RATE * 2).to_le_bytes());
    out.extend(2u16.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend(data.to_le_bytes());
    for s in samples {
        out.extend(s.to_le_bytes());
    }
    out
}

/// Milliseconds the program spent in `күт`.
static SLEPT: AtomicU64 = AtomicU64::new(0);

/// `күт(мс)` happened (the stand-in microphone's clock).
pub fn slept(ms: i64) {
    if ms > 0 {
        SLEPT.fetch_add(ms as u64, Ordering::Relaxed);
    }
}

/// The program's own clock in samples: 735 a frame, 44.1 a millisecond of `күт`.
fn clock() -> u64 {
    crate::ui::session::frames() * 735 + SLEPT.load(Ordering::Relaxed) * 441 / 10
}

/// The microphone of a recording.
enum Source {
    /// `KZA_MIC_FAKE`: the file's samples, and the clock when the recording began.
    Fake {
        sound: Rc<Vec<i16>>,
        from: u64,
    },
    Real(audio::Recorder, Arc<Recorded>),
}

/// A recording: sound (none: a video without a microphone), and a video.
struct Recording {
    path: String,
    audio: Option<Source>,
    video: Option<Video>,
}

/// Where a video's bytes go: the file, written as they come; in the playground, memory
/// written whole when it stops.
enum Sink {
    #[cfg(not(target_family = "wasm"))]
    File(std::fs::File),
    #[allow(dead_code)] // the playground
    Memory(Vec<u8>),
}

impl Sink {
    fn write(&mut self, bytes: &[u8]) -> bool {
        match self {
            #[cfg(not(target_family = "wasm"))]
            Sink::File(file) => std::io::Write::write_all(file, bytes).is_ok(),
            Sink::Memory(memory) => {
                memory.extend_from_slice(bytes);
                true
            }
        }
    }
}

/// `бейне_жазу`: the camera's frames, as JPEG, in `.mov` (`video`).
struct Video {
    camera: String,
    sink: Sink,
    /// Each frame's size and when it came (samples of sound since the start).
    frames: Vec<(u32, u64)>,
    shown: Option<u64>,
    size: (usize, usize),
    /// The stand-in camera: the program's clock (the same both ways), else the real one.
    program_clock: bool,
    /// The program's clock and the real one (ms) when it started.
    started: (u64, i64),
    written: bool,
}

impl Video {
    fn now(&self) -> u64 {
        if self.program_clock {
            clock() - self.started.0
        } else {
            (crate::stdlib::now_millis() - self.started.1).max(0) as u64 * 441 / 10
        }
    }

    /// The camera's frame, when it is a new one.
    fn take(&mut self) {
        let Ok((picture, number)) = super::numbered(&self.camera) else {
            return;
        };
        if number.is_none() || number == self.shown || picture.width == 0 {
            return;
        }
        if self.frames.is_empty() {
            self.size = (picture.width, picture.height);
        } else if self.size != (picture.width, picture.height) {
            return; // a frame of another size would not show
        }
        self.shown = number;
        let jpeg = super::video::encode_jpeg(picture.width, picture.height, &picture.pixels);
        let time = self.now();
        self.written &= self.sink.write(&jpeg);
        self.frames.push((jpeg.len() as u32, time));
    }
}

/// A sound that plays, and when it ends.
struct Playing {
    _player: Option<audio::Player>,
    /// When it ends (ms, as `уақыт()`).
    ends: i64,
}

thread_local! {
    static RECORDING: RefCell<Option<Recording>> = const { RefCell::new(None) };
    static PLAYING: RefCell<Option<Playing>> = const { RefCell::new(None) };
}

fn env_set(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|v| !v.is_empty())
}

/// Sound is not heard: the stand-in microphone or no window (tests).
fn silent() -> bool {
    env_set("KZA_MIC_FAKE") || env_set("KZA_UI_HEADLESS")
}

/// The stand-in's samples from `from` to `to` on the clock (the file again when it ends).
fn fake_samples(sound: &[i16], from: u64, to: u64) -> Vec<i16> {
    if sound.is_empty() {
        return vec![0; to.saturating_sub(from) as usize];
    }
    (0..to.saturating_sub(from))
        .map(|i| sound[(i % sound.len() as u64) as usize])
        .collect()
}

/// The microphone: the stand-in, none without a window, or the system's.
fn microphone() -> Result<Source, String> {
    Ok(
        match std::env::var("KZA_MIC_FAKE").ok().filter(|v| !v.is_empty()) {
            Some(file) => {
                let sound = std::fs::read(&file)
                    .ok()
                    .and_then(|b| parse_wav(&b).ok())
                    .filter(|s| s.channels == 1 && s.bits == 16)
                    .ok_or(FAKE_BAD)?;
                let samples = sound
                    .data
                    .chunks_exact(2)
                    .map(|b| i16::from_le_bytes([b[0], b[1]]))
                    .collect();
                Source::Fake {
                    sound: Rc::new(samples),
                    from: clock(),
                }
            }
            None if env_set("KZA_UI_HEADLESS") => return Err(NO_MICROPHONE.into()),
            None => {
                let recorded = Arc::new(Recorded::default());
                Source::Real(audio::record(recorded.clone())?, recorded)
            }
        },
    )
}

/// `микрофон_жазу(жол)`.
pub fn record(path: &str) -> Result<(), String> {
    if recording() {
        return Err(BUSY.into());
    }
    let source = microphone()?;
    // The file now: a folder that is not there is an error before anything is recorded.
    crate::files::write_bytes(path, &wav_bytes(&[]))?;
    RECORDING.with(|r| {
        *r.borrow_mut() = Some(Recording {
            path: path.to_string(),
            audio: Some(source),
            video: None,
        })
    });
    Ok(())
}

/// `бейне_жазу(камера, жол)`: the camera's frames from now on, with the microphone's sound
/// when there is one (a video without sound when there is not).
pub fn record_video(camera: &str, path: &str) -> Result<(), String> {
    if recording() {
        return Err(BUSY.into());
    }
    super::numbered(camera)?; // a camera that is on
    #[cfg(not(target_family = "wasm"))]
    let mut sink = Sink::File(crate::files::create(path)?);
    #[cfg(target_family = "wasm")]
    let mut sink = {
        crate::files::write_bytes(path, &[])?;
        Sink::Memory(Vec::new())
    };
    if !sink.write(&super::video::header()) {
        return Err(crate::files::write_error(path));
    }
    let audio = microphone().ok();
    let mut video = Video {
        camera: camera.to_string(),
        sink,
        frames: Vec::new(),
        shown: None,
        size: (0, 0),
        program_clock: super::fake(),
        started: (clock(), crate::stdlib::now_millis()),
        written: true,
    };
    video.take();
    RECORDING.with(|r| {
        *r.borrow_mut() = Some(Recording {
            path: path.to_string(),
            audio,
            video: Some(video),
        })
    });
    Ok(())
}

/// A frame of the program (`кадр()`, `оқиға_күт`): a video takes the camera's new frame; the
/// playground's samples are taken in.
pub fn frame_shown() {
    RECORDING.with(|r| {
        if let Ok(mut r) = r.try_borrow_mut() {
            if let Some(Source::Real(recorder, _)) = r.as_ref().and_then(|r| r.audio.as_ref()) {
                recorder.pull();
            }
            if let Some(video) = r.as_mut().and_then(|r| r.video.as_mut()) {
                video.take();
            }
        }
    })
}

/// `жазып_жатыр_ма()`.
pub fn recording() -> bool {
    RECORDING.with(|r| r.borrow().is_some())
}

/// `дыбыс_деңгейі()`: 0–100 while recording.
pub fn level() -> i64 {
    RECORDING.with(
        |r| match r.borrow().as_ref().and_then(|r| r.audio.as_ref()) {
            None => 0,
            Some(Source::Fake { sound, from }) => {
                let now = clock();
                let start = now.saturating_sub(LEVEL_SPAN as u64).max(*from);
                let tail = fake_samples(sound, *from, now);
                let skip = (start - from) as usize;
                level_of(&tail[skip.min(tail.len())..]) as i64
            }
            Some(Source::Real(recorder, recorded)) => {
                recorder.pull();
                recorded.level.load(Ordering::Relaxed) as i64
            }
        },
    )
}

/// The samples a microphone gave, stopping it.
fn samples_of(source: Source) -> Vec<i16> {
    match source {
        Source::Fake { sound, from } => fake_samples(&sound, from, clock()),
        Source::Real(recorder, recorded) => {
            drop(recorder); // the microphone stops; its last samples are in
            let samples = recorded
                .samples
                .lock()
                .map(|s| s.clone())
                .unwrap_or_default();
            samples
        }
    }
}

/// `жазуды_тоқтат()`: the file gets what was recorded (nothing records: nothing happens).
pub fn stop() -> Result<(), String> {
    let Some(recording) = RECORDING.with(|r| r.borrow_mut().take()) else {
        return Ok(());
    };
    let samples = recording.audio.map(samples_of).unwrap_or_default();
    match recording.video {
        None => crate::files::write_bytes(&recording.path, &wav_bytes(&samples)),
        Some(video) => finish_video(video, &samples, &recording.path),
    }
}

/// The video's sound after its frames, then `moov`, then `mdat`'s size.
fn finish_video(mut video: Video, samples: &[i16], path: &str) -> Result<(), String> {
    let end = video.now();
    let mut frames = Vec::with_capacity(video.frames.len());
    for (i, &(size, time)) in video.frames.iter().enumerate() {
        let next = video.frames.get(i + 1).map_or(end, |f| f.1);
        frames.push((size, next.saturating_sub(time).max(1) as u32));
    }
    let sound: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    let data = video.frames.iter().map(|f| f.0 as u64).sum::<u64>() + sound.len() as u64;
    let (width, height) = (video.size.0 as u32, video.size.1 as u32);
    let moov = super::video::moov(width, height, &frames, samples.len() as u64);
    #[cfg_attr(target_family = "wasm", allow(unused_mut))]
    let mut ok = video.written && video.sink.write(&sound) && video.sink.write(&moov);
    let size = super::video::mdat_size(data);
    match video.sink {
        #[cfg(not(target_family = "wasm"))]
        Sink::File(mut file) => {
            use std::io::{Seek, SeekFrom, Write};
            ok = ok
                && file
                    .seek(SeekFrom::Start(super::video::MDAT_SIZE_AT))
                    .is_ok()
                && file.write_all(&size).is_ok()
                && file.flush().is_ok();
            if ok {
                Ok(())
            } else {
                Err(crate::files::write_error(path))
            }
        }
        Sink::Memory(mut memory) => {
            let at = super::video::MDAT_SIZE_AT as usize;
            memory[at..at + 8].copy_from_slice(&size);
            let _ = ok;
            crate::files::write_bytes(path, &memory)
        }
    }
}

/// `дыбыс_ойнат(жол)`: replaces the sound playing.
pub fn play(path: &str) -> Result<(), String> {
    let bytes = crate::files::read(path).map_err(|fail| crate::files::read_error(path, fail))?;
    let sound = parse_wav(&bytes)
        .map_err(|kind| format!("\"{path}{}", if kind { WAV_KIND } else { NOT_WAV }))?;
    if env_set("KZA_UI_TRACE") {
        eprintln!("дыбыс {path} {}", sound.millis());
    }
    stop_playing();
    let ends = crate::stdlib::now_millis() + sound.millis() as i64;
    let player = if silent() {
        None
    } else {
        Some(audio::play(sound)?)
    };
    PLAYING.with(|p| {
        *p.borrow_mut() = Some(Playing {
            _player: player,
            ends,
        })
    });
    Ok(())
}

/// `дыбысты_тоқтат()`.
pub fn stop_playing() {
    let playing = PLAYING.with(|p| p.borrow_mut().take());
    drop(playing);
}

/// The program ends: a recording is written, a sound plays to its end.
pub fn finish() {
    let _ = stop();
    let playing = PLAYING.with(|p| p.borrow_mut().take());
    if let Some(playing) = playing {
        // The playground's page plays on by itself.
        if playing._player.is_some() && cfg!(not(target_family = "wasm")) {
            crate::stdlib::sleep_millis(playing.ends - crate::stdlib::now_millis());
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn wav_files_read_back() {
        let samples: Vec<i16> = (0..1000).map(|i| ((i * 97) % 2000 - 1000) as i16).collect();
        let bytes = super::wav_bytes(&samples);
        assert_eq!(bytes.len(), 44 + 2000);
        let sound = super::parse_wav(&bytes).unwrap();
        assert_eq!((sound.channels, sound.rate, sound.bits), (1, 44_100, 16));
        assert_eq!(sound.data.len(), 2000);
        assert_eq!(sound.millis(), 22);
        assert!(matches!(
            super::parse_wav(b"RIFF\0\0\0\0WAVEfmt "),
            Err(false)
        ));
        assert!(matches!(super::parse_wav(b"not a wav at all"), Err(false)));
        let mut float = bytes.clone();
        float[20] = 3; // IEEE float
        assert!(matches!(super::parse_wav(&float), Err(true)));
    }

    #[test]
    fn the_level_is_the_loudest_sample() {
        assert_eq!(super::level_of(&[]), 0);
        assert_eq!(super::level_of(&[0, 100, -32768]), 100);
        assert_eq!(super::level_of(&[16384]), 50);
    }

    #[test]
    fn the_stand_in_repeats_its_file() {
        assert_eq!(
            super::fake_samples(&[1, 2, 3], 10, 17),
            [1, 2, 3, 1, 2, 3, 1]
        );
        assert_eq!(super::fake_samples(&[], 0, 2), [0, 0]);
    }
}
