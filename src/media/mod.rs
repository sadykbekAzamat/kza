//! Cameras (0.10, docs/MEDIA.md): `камералар()`, `камера_қос(нөмір)`, `камера_тоқтат(камера)`,
//! a camera's newest frame as a picture (`"камера:0"` for `сурет_сал`, `сурет_ені`, …) and
//! `суретке_түсір(камера, жол)`.
//!
//! A system's camera fills its newest frame on its own thread ([`Shared`]); the program's
//! thread copies it into a picture when it draws or saves. `KZA_CAMERA_FAKE` gives one
//! stand-in camera whose frame grows with the program's frames; without it and without a
//! window (`KZA_UI_HEADLESS`) there is no camera at all, so tests never turn on a real one.
//! `runtime/kza_media.c` does the same in compiled programs.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use crate::ui::image::Image;

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod commands;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
pub mod sound;
pub mod video;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(windows)]
use windows as platform;

/// The microphone and speakers: the system's, or (Linux without `libasound`,
/// `KZA_SOUND_COMMANDS`) `arecord` and `aplay` (`commands.rs`).
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod audio {
    use super::sound::{Recorded, Sound};
    use super::{commands, platform};
    use std::sync::Arc;

    pub enum Recorder {
        System(platform::Recorder),
        Commands(commands::Recorder),
    }

    impl Recorder {
        pub fn pull(&self) {
            match self {
                Recorder::System(recorder) => recorder.pull(),
                Recorder::Commands(recorder) => recorder.pull(),
            }
        }
    }

    pub fn record(recorded: Arc<Recorded>) -> Result<Recorder, String> {
        if commands::wanted() {
            commands::record(recorded).map(Recorder::Commands)
        } else {
            platform::record(recorded).map(Recorder::System)
        }
    }

    // Kept only to be dropped: that stops the sound.
    #[allow(dead_code)]
    pub enum Player {
        System(platform::Player),
        Commands(commands::Player),
    }

    pub fn play(sound: Sound) -> Result<Player, String> {
        if commands::wanted() {
            commands::play(sound).map(Player::Commands)
        } else {
            platform::play(sound).map(Player::System)
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
use platform as audio;

/// The playground's page (31.6): its cameras, microphone and speakers, which the worker
/// reaches ([`set_media_host`]); elsewhere none.
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod platform {
    use super::sound::{Recorded, Sound, NO_MICROPHONE, PLAY_FAILED};
    use super::{media_host, Shared, NO_CAMERA};
    use std::sync::Arc;

    pub struct Device {
        index: usize,
        shared: Shared,
    }

    impl Device {
        pub fn shared(&self) -> &Shared {
            &self.shared
        }

        /// The page's newest frame, when it has one the program has not seen.
        pub fn refresh(&self) {
            let Some(host) = media_host() else { return };
            let seen = self.shared.lock().map(|f| f.number).unwrap_or(0);
            if let Some(newest) = (host.camera_frame)(self.index, seen) {
                if let Ok(mut frame) = self.shared.lock() {
                    *frame = newest;
                }
            }
        }
    }

    impl Drop for Device {
        fn drop(&mut self) {
            if let Some(host) = media_host() {
                (host.camera_off)(self.index);
            }
        }
    }

    pub fn names() -> Vec<String> {
        media_host().map_or_else(Vec::new, |host| (host.cameras)())
    }

    pub fn open(index: usize) -> Result<Device, String> {
        let host = media_host().ok_or(NO_CAMERA)?;
        (host.camera_on)(index)?;
        Ok(Device {
            index,
            shared: Shared::default(),
        })
    }

    pub struct Recorder {
        recorded: Arc<Recorded>,
    }

    impl Recorder {
        /// What the page heard since the last time.
        pub fn pull(&self) {
            if let Some(host) = media_host() {
                let samples = (host.mic_take)();
                if !samples.is_empty() {
                    self.recorded.push(&samples);
                }
            }
        }
    }

    impl Drop for Recorder {
        fn drop(&mut self) {
            self.pull();
            if let Some(host) = media_host() {
                (host.mic_off)();
            }
        }
    }

    pub fn record(recorded: Arc<Recorded>) -> Result<Recorder, String> {
        let host = media_host().ok_or(NO_MICROPHONE)?;
        (host.mic_on)()?;
        Ok(Recorder { recorded })
    }

    pub struct Player;

    impl Drop for Player {
        fn drop(&mut self) {
            if let Some(host) = media_host() {
                (host.stop)();
            }
        }
    }

    pub fn play(sound: Sound) -> Result<Player, String> {
        let host = media_host().ok_or(PLAY_FAILED)?;
        (host.play)(sound.channels, sound.rate, sound.bits, &sound.data)?;
        Ok(Player)
    }
}

/// Cameras, the microphone and speakers that something other than `kzrunb` has: the
/// playground's page, through its worker. Set once, before the program runs.
#[derive(Clone, Copy)]
pub struct MediaHost {
    /// The cameras' names.
    pub cameras: fn() -> Vec<String>,
    /// Turns camera `index` on (the page asks the user); the error is the program's message.
    pub camera_on: fn(usize) -> Result<(), String>,
    pub camera_off: fn(usize),
    /// Camera `index`'s newest frame when its number is not the one given.
    pub camera_frame: fn(usize, u64) -> Option<Frame>,
    pub mic_on: fn() -> Result<(), String>,
    /// The samples (16-bit, mono, 44 100 Hz) heard since the last call.
    pub mic_take: fn() -> Vec<i16>,
    pub mic_off: fn(),
    /// Plays PCM (channels, samples a second, bits, the bytes as in a WAV file).
    pub play: fn(u16, u32, u16, &[u8]) -> Result<(), String>,
    pub stop: fn(),
}

static MEDIA_HOST: std::sync::OnceLock<MediaHost> = std::sync::OnceLock::new();

/// Where cameras and sound are when this is not `kzrunb` (the playground). The first call
/// counts.
pub fn set_media_host(host: MediaHost) {
    let _ = MEDIA_HOST.set(host);
}

#[cfg_attr(
    any(target_os = "linux", target_os = "macos", windows),
    allow(dead_code)
)]
fn media_host() -> Option<&'static MediaHost> {
    MEDIA_HOST.get()
}

/// A camera's picture is named `"камера:0"`.
pub const PREFIX: &str = "камера:";
pub const NO_CAMERA: &str = "камера жоқ";
/// After a number.
pub const NO_SUCH_CAMERA: &str = " нөмірлі камера жоқ";
/// After `"камера:0`.
pub const NOT_ON: &str = "\" — камера қосылмаған";
/// After `"<text>`.
pub const NOT_A_CAMERA: &str = "\" — камера емес: камера_қос(...) берген атау керек";
pub const NO_FRAME: &str = "камерада әлі кадр жоқ";
pub const NO_PERMISSION: &str = "камераға рұқсат берілмеді";
pub const FAILED: &str = "камера қосылмады";
/// `KZA_CAMERA_FAKE`: the stand-in camera.
pub const FAKE_NAME: &str = "KZA сынақ камерасы";
pub const FAKE_WIDTH: usize = 320;
pub const FAKE_HEIGHT: usize = 240;

/// The newest frame a system's camera gave, filled on its thread.
#[derive(Default)]
pub struct Frame {
    pub width: usize,
    pub height: usize,
    /// `0xFFRRGGBB`, the top row first.
    pub pixels: Vec<u32>,
    /// Frames that came so far: 0 before the first.
    pub number: u64,
}

pub type Shared = Arc<Mutex<Frame>>;

enum Source {
    /// `KZA_CAMERA_FAKE`: the program's frame when it was turned on, and the picture it shows
    /// when the variable names a PNG file (else the colour bars).
    Fake(u64, Option<Rc<Image>>),
    Real(platform::Device),
}

struct Camera {
    source: Source,
    picture: Rc<Image>,
    /// The frame in `picture`.
    shown: Option<u64>,
}

thread_local! {
    /// The cameras turned on, by their place in `камералар()`.
    static CAMERAS: RefCell<Vec<Option<Camera>>> = const { RefCell::new(Vec::new()) };
}

fn env_set(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|v| !v.is_empty())
}

/// `KZA_CAMERA_FAKE`: one stand-in camera instead of the system's.
pub fn fake() -> bool {
    env_set("KZA_CAMERA_FAKE")
}

/// `камералар()`: the stand-in, none without a window (tests), or the system's cameras.
pub fn names() -> Vec<String> {
    if fake() {
        vec![FAKE_NAME.to_string()]
    } else if env_set("KZA_UI_HEADLESS") {
        Vec::new()
    } else {
        platform::names()
    }
}

/// The stand-in camera's frame `n`: eight colour bars moving one place a frame, and `n` in
/// sixteen squares (white a 1, the highest bit first) below them. `kza_cam_fake_frame` is the
/// same.
pub fn fake_frame(n: u64) -> Vec<u32> {
    const BARS: [u32; 8] = [
        0xffffff, 0xffff00, 0x00ffff, 0x00ff00, 0xff00ff, 0xff0000, 0x0000ff, 0x000000,
    ];
    let mut pixels = Vec::with_capacity(FAKE_WIDTH * FAKE_HEIGHT);
    for y in 0..FAKE_HEIGHT {
        for x in 0..FAKE_WIDTH {
            let rgb = if y < 180 {
                BARS[((x / 40) as u64).wrapping_add(n) as usize % 8]
            } else if (196..212).contains(&y) && x >= 8 && (x - 8) % 19 < 16 && (x - 8) / 19 < 16 {
                let bit = 15 - (x - 8) / 19;
                if (n >> bit) & 1 == 1 {
                    0xffffff
                } else {
                    0x505050
                }
            } else {
                0x202020
            };
            pixels.push(0xff00_0000 | rgb);
        }
    }
    pixels
}

/// The camera a name like `"камера:0"` stands for.
fn parse(name: &str) -> Result<usize, String> {
    name.strip_prefix(PREFIX)
        .filter(|n| !n.is_empty() && n.len() <= 9 && n.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|n| n.parse().ok())
        .filter(|n: &usize| format!("{PREFIX}{n}") == name)
        .ok_or_else(|| format!("\"{name}{NOT_A_CAMERA}"))
}

/// `камера_қос(нөмір)`: turns the camera on (once) and gives its picture's name.
pub fn open(number: i64) -> Result<String, String> {
    let names = names();
    if names.is_empty() {
        return Err(NO_CAMERA.into());
    }
    if number < 0 || number as usize >= names.len() {
        return Err(format!("{number}{NO_SUCH_CAMERA}"));
    }
    let index = number as usize;
    CAMERAS.with(|cameras| {
        let mut cameras = cameras.borrow_mut();
        if cameras.len() <= index {
            cameras.resize_with(index + 1, || None);
        }
        if cameras[index].is_none() {
            let source = if fake() {
                let file = std::env::var("KZA_CAMERA_FAKE").unwrap_or_default();
                let shown = std::fs::read(&file)
                    .ok()
                    .and_then(|b| crate::ui::image::decode(&b).ok())
                    .map(Rc::new);
                Source::Fake(crate::ui::session::frames(), shown)
            } else {
                Source::Real(platform::open(index)?)
            };
            cameras[index] = Some(Camera {
                source,
                picture: Rc::new(empty()),
                shown: None,
            });
        }
        Ok(format!("{PREFIX}{index}"))
    })
}

fn empty() -> Image {
    Image {
        width: 0,
        height: 0,
        pixels: Vec::new(),
    }
}

/// `камера_тоқтат(камера)`: turns it off (nothing if it is off).
pub fn close(name: &str) -> Result<(), String> {
    let index = parse(name)?;
    let camera = CAMERAS.with(|cameras| cameras.borrow_mut().get_mut(index).and_then(Option::take));
    drop(camera);
    Ok(())
}

/// The program ends: a recording is written, a sound plays to its end, the cameras go off.
pub fn finish() {
    sound::finish();
    close_all();
}

/// Turns every camera off (the program ends).
pub fn close_all() {
    let cameras = CAMERAS.with(|cameras| std::mem::take(&mut *cameras.borrow_mut()));
    drop(cameras);
}

/// A camera's newest frame as a picture: 0 × 0 until the first comes.
pub fn picture(name: &str) -> Result<Rc<Image>, String> {
    numbered(name).map(|(picture, _)| picture)
}

/// A camera's newest frame and its number (none before the first).
pub(crate) fn numbered(name: &str) -> Result<(Rc<Image>, Option<u64>), String> {
    let index = parse(name)?;
    CAMERAS.with(|cameras| {
        let mut cameras = cameras.borrow_mut();
        let camera = cameras
            .get_mut(index)
            .and_then(Option::as_mut)
            .ok_or_else(|| format!("\"{name}{NOT_ON}"))?;
        match &camera.source {
            Source::Fake(from, shown) => {
                let n = crate::ui::session::frames().saturating_sub(*from);
                if camera.shown != Some(n) {
                    camera.picture = match shown {
                        Some(picture) => picture.clone(),
                        None => Rc::new(Image {
                            width: FAKE_WIDTH,
                            height: FAKE_HEIGHT,
                            pixels: fake_frame(n),
                        }),
                    };
                    camera.shown = Some(n);
                }
            }
            Source::Real(device) => {
                device.refresh();
                if let Ok(frame) = device.shared().lock() {
                    if frame.number > 0 && camera.shown != Some(frame.number) {
                        camera.picture = Rc::new(Image {
                            width: frame.width,
                            height: frame.height,
                            pixels: frame.pixels.clone(),
                        });
                        camera.shown = Some(frame.number);
                    }
                }
            }
        }
        Ok((camera.picture.clone(), camera.shown))
    })
}

/// `суретке_түсір(камера, жол)`: the newest frame as a PNG file.
pub fn snapshot(name: &str, path: &str) -> Result<(), String> {
    let picture = picture(name)?;
    if picture.width == 0 {
        return Err(NO_FRAME.into());
    }
    let png = crate::ui::image::encode_png(picture.width, picture.height, &picture.pixels);
    crate::files::write_bytes(path, &png)
}

/// BGRA bytes (a row `stride` bytes long; below 0: the bottom row first) into a frame's
/// pixels: what macOS and Windows give.
#[allow(dead_code)] // not on Linux and in the playground
pub(crate) fn bgra_into(
    frame: &mut Frame,
    bytes: &[u8],
    width: usize,
    height: usize,
    stride: isize,
) {
    frame.pixels.resize(width * height, 0);
    for y in 0..height {
        let row = if stride >= 0 {
            y * stride as usize
        } else {
            (height - 1 - y) * (-stride) as usize
        };
        for x in 0..width {
            let at = row + x * 4;
            if at + 3 > bytes.len() {
                return;
            }
            frame.pixels[y * width + x] = 0xff00_0000
                | (bytes[at + 2] as u32) << 16
                | (bytes[at + 1] as u32) << 8
                | bytes[at] as u32;
        }
    }
    frame.width = width;
    frame.height = height;
    frame.number += 1;
}

#[cfg(test)]
mod tests {
    #[test]
    fn camera_names_parse() {
        assert_eq!(super::parse("камера:0"), Ok(0));
        assert_eq!(super::parse("камера:12"), Ok(12));
        for bad in [
            "камера:",
            "камера:01",
            "камера:-1",
            "камера:1 ",
            "сурет.png",
            "камера:x",
        ] {
            assert!(super::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_stand_in_shows_its_frame_number() {
        let five = super::fake_frame(5);
        assert_eq!(five.len(), super::FAKE_WIDTH * super::FAKE_HEIGHT);
        // Bars moved five places: the first is the sixth colour.
        assert_eq!(five[0], 0xffff_0000);
        // 5 = 0b101: the last square and the third from the end are white.
        let square = |i: usize| five[200 * super::FAKE_WIDTH + 8 + i * 19 + 4];
        assert_eq!(square(15), 0xffff_ffff);
        assert_eq!(square(14), 0xff50_5050);
        assert_eq!(square(13), 0xffff_ffff);
        assert_eq!(square(0), 0xff50_5050);
    }
}
