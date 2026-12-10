//! Sound through programs: `arecord` and `aplay` of alsa-utils, when the system's library
//! cannot be reached — Linux without `libasound`, and the static Linux `kzrunb` (musl: no
//! `dlopen`). `KZA_SOUND_COMMANDS=1` takes this way on macOS and Linux anyway: tests do, with
//! stand-in `arecord` and `aplay` first on `PATH`. The same as the part of
//! `runtime/kza_media.c` after the systems' sound.
//!
//! Recording: `arecord -q -t raw -f S16_LE -c 1 -r 44100` writes samples to a pipe that a
//! thread reads; the start waits up to five seconds for the first ones, so that a program that
//! ends at once (no microphone, no permission) is an error then, told from what it wrote.
//! Playing: `aplay -q -t raw` in the sound's own format reads it from a pipe a thread writes.

use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use super::sound::{
    Recorded, Sound, MIC_FAILED, MIC_NO_PERMISSION, NO_MICROPHONE, NO_SOUND_TOOLS, PLAY_FAILED,
    RATE,
};

/// This way: asked for, or Linux without `libasound`.
pub fn wanted() -> bool {
    std::env::var_os("KZA_SOUND_COMMANDS").is_some_and(|v| !v.is_empty()) || no_library()
}

#[cfg(target_os = "linux")]
fn no_library() -> bool {
    !super::linux::has_alsa()
}

#[cfg(not(target_os = "linux"))]
fn no_library() -> bool {
    false
}

/// The program exists not (`NO_SOUND_TOOLS`), or did not start.
fn spawn(command: &mut Command, failed: &'static str) -> Result<Child, String> {
    command.spawn().map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            NO_SOUND_TOOLS.into()
        } else {
            failed.into()
        }
    })
}

/// Bytes from a pipe: how many, none at its end.
fn read_some(from: &mut impl Read, buffer: &mut [u8]) -> Option<usize> {
    loop {
        match from.read(buffer) {
            Ok(0) => return None,
            Ok(got) => return Some(got),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
}

/// Why `arecord` ended at once, from what it wrote.
fn mic_error(said: &str) -> &'static str {
    if said.contains("Permission denied") || said.contains("Operation not permitted") {
        MIC_NO_PERMISSION
    } else if [
        "No such file",
        "No such device",
        "no soundcards",
        "Unknown PCM",
    ]
    .iter()
    .any(|s| said.contains(s))
    {
        NO_MICROPHONE
    } else {
        MIC_FAILED
    }
}

/// The microphone recording until this is dropped.
pub struct Recorder {
    child: Child,
    threads: Vec<JoinHandle<()>>,
}

impl Recorder {
    /// Samples come by themselves here.
    pub fn pull(&self) {}
}

/// `микрофон_жазу`: `arecord` on the default capture device, 16-bit mono at 44 100 Hz.
pub fn record(recorded: Arc<Recorded>) -> Result<Recorder, String> {
    let rate = RATE.to_string();
    let mut child = spawn(
        Command::new("arecord")
            .args(["-q", "-t", "raw", "-f", "S16_LE", "-c", "1", "-r", &rate])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
        MIC_FAILED,
    )?;
    let mut out = child.stdout.take().expect("piped");
    let mut err = child.stderr.take().expect("piped");
    let (began, first) = mpsc::channel();
    let listen = std::thread::spawn(move || {
        let mut bytes = [0u8; 4410];
        let mut odd: Option<u8> = None;
        let mut came = false;
        while let Some(got) = read_some(&mut out, &mut bytes) {
            if !came {
                came = true;
                let _ = began.send(true);
            }
            let mut data = &bytes[..got];
            let mut samples = Vec::with_capacity(got / 2 + 1);
            if let Some(low) = odd.take() {
                samples.push(i16::from_le_bytes([low, data[0]]));
                data = &data[1..];
            }
            let pairs = data.chunks_exact(2);
            odd = pairs.remainder().first().copied();
            samples.extend(pairs.map(|pair| i16::from_le_bytes([pair[0], pair[1]])));
            if !samples.is_empty() {
                recorded.push(&samples);
            }
        }
        if !came {
            let _ = began.send(false);
        }
    });
    // What it writes as errors: kept (the first 512 bytes), so that the pipe never fills.
    let said = Arc::new(Mutex::new(Vec::new()));
    let keep = said.clone();
    let errors = std::thread::spawn(move || {
        let mut buffer = [0u8; 256];
        while let Some(got) = read_some(&mut err, &mut buffer) {
            if let Ok(mut said) = keep.lock() {
                if said.len() + got < 512 {
                    said.extend_from_slice(&buffer[..got]);
                }
            }
        }
    });
    if let Ok(false) = first.recv_timeout(Duration::from_secs(5)) {
        let status = child.wait().ok();
        let _ = listen.join();
        let _ = errors.join();
        if status.and_then(|s| s.code()) == Some(127) {
            return Err(NO_SOUND_TOOLS.into());
        }
        let said = said.lock().map(|s| s.clone()).unwrap_or_default();
        return Err(mic_error(&String::from_utf8_lossy(&said)).into());
    }
    Ok(Recorder {
        child,
        threads: vec![listen, errors],
    })
}

impl Drop for Recorder {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        // The pipes end: the threads read what is left (the last samples are in) and stop.
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

/// A sound playing through `aplay` until it ends or this is dropped.
pub struct Player {
    child: Child,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    /// When it ends (ms, as `уақыт()`).
    ends: i64,
}

/// `дыбыс_ойнат`: `aplay` in the sound's own format.
pub fn play(sound: Sound) -> Result<Player, String> {
    // Before aplay starts (that can take a while): no later than the program's own end.
    let ends = crate::stdlib::now_millis() + sound.millis() as i64;
    let format = if sound.bits == 16 { "S16_LE" } else { "U8" };
    let (channels, rate) = (sound.channels.to_string(), sound.rate.to_string());
    let mut child = spawn(
        Command::new("aplay")
            .args([
                "-q", "-t", "raw", "-f", format, "-c", &channels, "-r", &rate,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null()),
        PLAY_FAILED,
    )?;
    let mut input = child.stdin.take().expect("piped");
    let stop = Arc::new(AtomicBool::new(false));
    let stopping = stop.clone();
    let thread = std::thread::spawn(move || {
        for chunk in sound.data.chunks(4410) {
            // A program that ended: an error (Rust ignores SIGPIPE), not a signal.
            if stopping.load(Ordering::Relaxed) || input.write_all(chunk).is_err() {
                return;
            }
        }
        // `input` goes: aplay plays what it still has and ends.
    });
    Ok(Player {
        child,
        stop,
        thread: Some(thread),
        ends,
    })
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Stopped early: at once. At its end (the program waited for it, give or take a
        // moment): what aplay still has plays.
        if crate::stdlib::now_millis() + 100 < self.ends {
            let _ = self.child.kill();
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        // Up to five seconds (aplay ends in a moment; a slow start under load takes longer).
        for _ in 0..500 {
            if !matches!(self.child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
