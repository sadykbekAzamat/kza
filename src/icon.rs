//! Icons of programs (KZA 0.8): a PNG for `kzrunb build --icon`, made into a Windows `.ico` or a
//! macOS `.icns`, and the `.app` bundle of `kzrunb build --app`. No decoding: both formats can
//! hold PNG images as they are.

/// The `(width, height)` of a PNG, from its header; `None` if it is not one.
pub fn png_size(png: &[u8]) -> Option<(u32, u32)> {
    if png.len() < 24 || &png[..8] != b"\x89PNG\r\n\x1a\n" || &png[12..16] != b"IHDR" {
        return None;
    }
    let number = |at: usize| u32::from_be_bytes([png[at], png[at + 1], png[at + 2], png[at + 3]]);
    Some((number(16), number(20)))
}

/// A Windows `.ico` with this one PNG image (Windows Vista and later read PNG icons).
pub fn ico_from_png(png: &[u8]) -> Option<Vec<u8>> {
    let (w, h) = png_size(png)?;
    let side = |n: u32| if n >= 256 { 0 } else { n as u8 };
    let mut ico = vec![0, 0, 1, 0, 1, 0];
    ico.extend([side(w), side(h), 0, 0]);
    ico.extend(1u16.to_le_bytes()); // planes
    ico.extend(32u16.to_le_bytes()); // bits per pixel
    ico.extend((png.len() as u32).to_le_bytes());
    ico.extend(22u32.to_le_bytes()); // where the image starts
    ico.extend(png);
    Some(ico)
}

/// The PNG images of an `.ico`, with their sizes (only those stored as PNG).
pub fn pngs_in_ico(ico: &[u8]) -> Vec<(u32, &[u8])> {
    let mut out = Vec::new();
    if ico.len() < 6 {
        return out;
    }
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    for i in 0..count {
        let Some(entry) = ico.get(6 + 16 * i..22 + 16 * i) else {
            break;
        };
        let size = u32::from_le_bytes([entry[8], entry[9], entry[10], entry[11]]) as usize;
        let at = u32::from_le_bytes([entry[12], entry[13], entry[14], entry[15]]) as usize;
        if let Some(png) = ico.get(at..at + size) {
            if let Some((w, _)) = png_size(png) {
                out.push((w, png));
            }
        }
    }
    out
}

/// The KZA icon as PNG images (16 to 256 points).
pub fn kza_pngs() -> Vec<(u32, &'static [u8])> {
    pngs_in_ico(crate::native::KZA_ICON)
}

/// The largest KZA icon (256 × 256) as a PNG.
pub fn kza_png() -> &'static [u8] {
    kza_pngs()
        .into_iter()
        .max_by_key(|(size, _)| *size)
        .map(|(_, png)| png)
        .expect("the KZA icon has PNG images")
}

/// The sizes a macOS icon may hold, with their `.icns` types.
const ICNS_TYPES: [(u32, &[u8; 4]); 7] = [
    (16, b"icp4"),
    (32, b"icp5"),
    (64, b"icp6"),
    (128, b"ic07"),
    (256, b"ic08"),
    (512, b"ic09"),
    (1024, b"ic10"),
];

pub const BAD_ICON_SIZE: &str =
    "белгіше шаршы PNG болуы керек: 16, 32, 64, 128, 256, 512 не 1024 нүкте";

/// A macOS `.icns` of square PNG images of the sizes macOS knows.
pub fn icns_from_pngs(pngs: &[&[u8]]) -> Result<Vec<u8>, &'static str> {
    let mut body = Vec::new();
    for png in pngs {
        let (w, h) = png_size(png).ok_or(BAD_ICON_SIZE)?;
        let kind = ICNS_TYPES
            .iter()
            .find(|(size, _)| *size == w && w == h)
            .ok_or(BAD_ICON_SIZE)?
            .1;
        body.extend(kind);
        body.extend((png.len() as u32 + 8).to_be_bytes());
        body.extend(*png);
    }
    let mut icns = b"icns".to_vec();
    icns.extend((body.len() as u32 + 8).to_be_bytes());
    icns.extend(body);
    Ok(icns)
}

/// The `.icns` of the KZA icon (the sizes macOS knows).
pub fn kza_icns() -> Vec<u8> {
    let pngs: Vec<&[u8]> = kza_pngs()
        .into_iter()
        .filter(|(size, _)| ICNS_TYPES.iter().any(|(s, _)| s == size))
        .map(|(_, png)| png)
        .collect();
    icns_from_pngs(&pngs).expect("the KZA icon's sizes")
}

/// What a program asks of macOS's privacy (0.10): an application without the key for it is
/// stopped when it turns the camera or the microphone on.
#[derive(Clone, Copy, Default)]
pub struct Privacy {
    pub camera: bool,
    pub microphone: bool,
}

/// `Contents/Info.plist` of a macOS `.app`: `name` is shown, `executable` is the file in
/// `Contents/MacOS`, `id` (the source file's name) makes the bundle identifier, the icon is
/// `Contents/Resources/icon.icns`; `privacy`: the reasons macOS shows when it asks the user.
pub fn info_plist(name: &str, executable: &str, id: &str, privacy: Privacy) -> String {
    let xml = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    };
    // A bundle identifier: Latin letters, digits and '-' only.
    let mut id: String = id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if id.is_empty() {
        id = "program".into();
    }
    let mut asks = String::new();
    if privacy.camera {
        asks.push_str("    <key>NSCameraUsageDescription</key>\n    <string>Бағдарлама камераны пайдаланады.</string>\n");
    }
    if privacy.microphone {
        asks.push_str("    <key>NSMicrophoneUsageDescription</key>\n    <string>Бағдарлама микрофонды пайдаланады.</string>\n");
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>{name}</string>
    <key>CFBundleDisplayName</key>
    <string>{name}</string>
    <key>CFBundleExecutable</key>
    <string>{executable}</string>
    <key>CFBundleIdentifier</key>
    <string>kz.kza.app.{id}</string>
    <key>CFBundleIconFile</key>
    <string>icon</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>1.0</string>
    <key>CFBundleVersion</key>
    <string>1</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>LSMinimumSystemVersion</key>
    <string>11.0</string>
    <key>CFBundleGetInfoString</key>
    <string>KZA тілінде жазылған (kzrunb {version})</string>
{asks}</dict>
</plist>
"#,
        name = xml(name),
        executable = xml(executable),
        id = xml(&id),
        version = crate::VERSION,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_from_png() {
        let png = kza_png();
        assert_eq!(png_size(png), Some((256, 256)));
        assert_eq!(png_size(b"not a png at all, no header"), None);
        let ico = ico_from_png(png).unwrap();
        assert!(crate::native::is_icon(&ico));
        assert_eq!(pngs_in_ico(&ico), [(256, png)]);
        let icns = kza_icns();
        assert_eq!(&icns[..4], b"icns");
        assert_eq!(
            u32::from_be_bytes([icns[4], icns[5], icns[6], icns[7]]) as usize,
            icns.len()
        );
        // 16, 32, 64 and 256 of the KZA icon's six (24 and 48 are not macOS sizes).
        let mut kinds = Vec::new();
        let mut at = 8;
        while at + 8 <= icns.len() {
            kinds.push(String::from_utf8_lossy(&icns[at..at + 4]).into_owned());
            at += u32::from_be_bytes([icns[at + 4], icns[at + 5], icns[at + 6], icns[at + 7]])
                as usize;
        }
        assert_eq!(kinds, ["icp4", "icp5", "icp6", "ic08"]);
        let small: Vec<&[u8]> = kza_pngs()
            .into_iter()
            .filter(|(s, _)| *s == 24)
            .map(|(_, p)| p)
            .collect();
        assert_eq!(icns_from_pngs(&small), Err(BAD_ICON_SIZE));
        let plist = info_plist(
            "Калькулятор <1>",
            "Калькулятор",
            "kalkulyator-ui",
            Privacy::default(),
        );
        assert!(plist.contains("<string>Калькулятор &lt;1&gt;</string>"));
        assert!(plist.contains("<string>kz.kza.app.kalkulyator-ui</string>"));
        assert!(!plist.contains("UsageDescription"));
        let camera = Privacy {
            camera: true,
            microphone: false,
        };
        let plist = info_plist("а", "а", "сурет", camera);
        assert!(plist.contains("<string>kz.kza.app.program</string>"));
        assert!(plist.contains("<key>NSCameraUsageDescription</key>"));
        assert!(!plist.contains("NSMicrophoneUsageDescription"));
    }
}
