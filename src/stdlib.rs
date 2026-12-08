//! The standard library's semantics, as the interpreter runs them. The C runtime
//! (`runtime/kza_runtime.c`) implements the same rules; `tests/native.rs` compares the two.
//!
//! Where Rust's own string functions differ from what C can reasonably do (letter case for all
//! of Unicode, splitting on an empty separator), the rule is defined here, simply, and both
//! sides follow it.

use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

/// The clock and the pause, where the system has none of its own: in a web browser
/// (WebAssembly), the page supplies them. See [`set_host`].
#[derive(Clone, Copy)]
pub struct Host {
    pub now_millis: fn() -> i64,
    pub sleep_millis: fn(i64),
}

static HOST: OnceLock<Host> = OnceLock::new();

/// Makes `уақыт`, `күт` and the random seed use `host` instead of the operating system.
/// Only the first call counts.
pub fn set_host(host: Host) {
    let _ = HOST.set(host);
}

/// `"{a}..{b}{RANGE_OUT_OF_BOUNDS}{len})"`: a `кесінді` outside the string or list.
pub const RANGE_OUT_OF_BOUNDS: &str = " аралығы шектен тыс (ұзындығы ";
/// `"кездейсоқ({a}, {b}{RANDOM_EMPTY_RANGE}"`
pub const RANDOM_EMPTY_RANGE: &str = "): бірінші сан екіншісінен үлкен";
pub const NEGATIVE_EXPONENT: &str =
    "бүтін санның дәрежесі теріс болмауы керек (бөлшек сан қолданыңыз)";
/// `"{key}{DICT_NO_KEY}"`, the key as lists show it (`"алма" кілті жоқ`).
pub const DICT_NO_KEY: &str = " кілті жоқ";
/// `"\"{path}{FILE_CANNOT_READ}"`
pub const FILE_CANNOT_READ: &str = "\" файлын оқу мүмкін болмады";
/// `"\"{path}{FILE_NOT_UTF8}"`
pub const FILE_NOT_UTF8: &str = "\" файлы UTF-8 мәтін емес";
/// `"\"{path}{FILE_CANNOT_WRITE}"`
pub const FILE_CANNOT_WRITE: &str = "\" файлына жазу мүмкін болмады";

// ------------------------------------------------------------------ letters

/// `бас_әріп` of one character. Letters of the Latin (ASCII, Latin-1, Latin Extended-A) and
/// Cyrillic (with Kazakh) alphabets change; every other character stays as it is.
pub fn upper_char(c: char) -> char {
    let u = c as u32;
    let mapped = match u {
        0x61..=0x7A => u - 32,
        0xE0..=0xFE if u != 0xF7 => u - 32,
        0xFF => 0x178,
        0x131 => 0x49,
        0x17F => 0x53,
        0x101..=0x137 | 0x14B..=0x177 if u % 2 == 1 && u != 0x131 => u - 1,
        0x13A..=0x148 | 0x17A..=0x17E if u % 2 == 0 => u - 1,
        0x430..=0x44F => u - 32,
        0x450..=0x45F => u - 80,
        0x461..=0x481 | 0x48B..=0x4BF | 0x4D1..=0x52F if u % 2 == 1 => u - 1,
        0x4C2..=0x4CE if u % 2 == 0 => u - 1,
        0x4CF => 0x4C0,
        _ => u,
    };
    char::from_u32(mapped).unwrap_or(c)
}

/// `кіші_әріп` of one character: the reverse of [`upper_char`].
pub fn lower_char(c: char) -> char {
    let u = c as u32;
    let mapped = match u {
        0x41..=0x5A => u + 32,
        0xC0..=0xDE if u != 0xD7 => u + 32,
        0x178 => 0xFF,
        0x130 => 0x69,
        0x100..=0x136 | 0x14A..=0x176 if u % 2 == 0 && u != 0x130 => u + 1,
        0x139..=0x147 | 0x179..=0x17D if u % 2 == 1 => u + 1,
        0x410..=0x42F => u + 32,
        0x400..=0x40F => u + 80,
        0x460..=0x480 | 0x48A..=0x4BE | 0x4D0..=0x52E if u % 2 == 0 => u + 1,
        0x4C1..=0x4CD if u % 2 == 1 => u + 1,
        0x4C0 => 0x4CF,
        _ => u,
    };
    char::from_u32(mapped).unwrap_or(c)
}

pub fn upper(s: &str) -> String {
    s.chars().map(upper_char).collect()
}

pub fn lower(s: &str) -> String {
    s.chars().map(lower_char).collect()
}

// ------------------------------------------------------------------ strings

/// A string in quotes, as lists show their elements: `"` and `\` get a backslash, as do
/// line breaks, tabs and NUL (`\n`, `\r`, `\t`, `\0`); other control characters
/// (U+0000–U+001F, U+007F–U+009F) become `\u{1b}`. Every other character stays as it is.
pub fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\0' => out.push_str("\\0"),
            c if (c as u32) < 0x20 || (0x7F..=0x9F).contains(&(c as u32)) => {
                out.push_str(&format!("\\u{{{:x}}}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// `м.бөл(бөлгіш)`: the pieces between the separators, empty ones included. An empty
/// separator splits the string into its characters.
pub fn split(s: &str, separator: &str) -> Vec<String> {
    if separator.is_empty() {
        s.chars().map(String::from).collect()
    } else {
        s.split(separator).map(String::from).collect()
    }
}

/// `м.бөл()`: the words between whitespace (Unicode White_Space, as `тазала` uses).
pub fn split_whitespace(s: &str) -> Vec<String> {
    s.split_whitespace().map(String::from).collect()
}

/// `м.ауыстыр(ескі, жаңа)`: every `ескі`, left to right, becomes `жаңа`; an empty `ескі`
/// changes nothing.
pub fn replace(s: &str, old: &str, new: &str) -> String {
    if old.is_empty() {
        s.to_string()
    } else {
        s.replace(old, new)
    }
}

/// `м.орны(бөлік)`: the index (in characters) where `бөлік` first appears, or -1.
pub fn find(s: &str, part: &str) -> i64 {
    match s.find(part) {
        Some(byte) => s[..byte].chars().count() as i64,
        None => -1,
    }
}

/// Checks `start..end` against a length; `Err` holds the error message.
pub fn check_range(start: i64, end: i64, len: usize) -> Result<(usize, usize), String> {
    if start < 0 || end < start || end > len as i64 {
        Err(format!("{start}..{end}{RANGE_OUT_OF_BOUNDS}{len})"))
    } else {
        Ok((start as usize, end as usize))
    }
}

/// `м.кесінді(басы, соңы)`: the characters from `басы` up to `соңы` (not included).
pub fn slice(s: &str, start: i64, end: i64) -> Result<String, String> {
    let (start, end) = check_range(start, end, s.chars().count())?;
    Ok(s.chars().skip(start).take(end - start).collect())
}

/// Whether `бүтінге` accepts the text.
pub fn is_int(s: &str) -> bool {
    s.trim().parse::<i64>().is_ok()
}

/// Whether `бөлшекке` accepts the text.
pub fn is_float(s: &str) -> bool {
    s.trim().parse::<f64>().is_ok()
}

// ------------------------------------------------------------------ numbers

/// `дәреже` of integers; `Err` holds the error message (a negative exponent, or a result
/// that does not fit).
pub fn pow_int(base: i64, exponent: i64) -> Result<i64, &'static str> {
    if exponent < 0 {
        return Err(NEGATIVE_EXPONENT);
    }
    match base {
        0 => Ok(if exponent == 0 { 1 } else { 0 }),
        1 => Ok(1),
        -1 => Ok(if exponent % 2 == 0 { 1 } else { -1 }),
        // |base| >= 2 overflows within 64 steps, so the loop is short.
        _ => {
            let mut result: i64 = 1;
            for _ in 0..exponent {
                result = result
                    .checked_mul(base)
                    .ok_or(crate::interpreter::INTEGER_OVERFLOW)?;
            }
            Ok(result)
        }
    }
}

/// `ең_кіші` of floats: `б` when it is smaller or `а` is NaN, else `а`.
pub fn min_float(a: f64, b: f64) -> f64 {
    if b < a || a.is_nan() {
        b
    } else {
        a
    }
}

/// `ең_үлкен` of floats: `б` when it is larger or `а` is NaN, else `а`.
pub fn max_float(a: f64, b: f64) -> f64 {
    if b > a || a.is_nan() {
        b
    } else {
        a
    }
}

/// `дөңгелекте`: the nearest integer, halves away from zero; `None` when it does not fit
/// (the same limits as `бүтінге`).
pub fn round(x: f64) -> Option<i64> {
    let r = x.round();
    (r.is_finite() && r.abs() < 9.2e18).then_some(r as i64)
}

// ------------------------------------------------------------------ random

/// The random number generator (SplitMix64). `KZA_SEED=<number>` makes the numbers repeat
/// from run to run, the same in the interpreter and in a compiled program.
pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn from_env() -> Rng {
        let seed = std::env::var("KZA_SEED")
            .ok()
            .and_then(|s| parse_seed(&s))
            .unwrap_or_else(|| {
                let now = now_millis() as u64;
                #[cfg(not(target_arch = "wasm32"))]
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_nanos() as u64)
                    .unwrap_or(now)
                    ^ (u64::from(std::process::id()) << 32);
                now
            });
        Rng { state: seed }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// An integer from `a` to `b`, both included (`a <= b`).
    pub fn range(&mut self, a: i64, b: i64) -> i64 {
        let span = (b as u64).wrapping_sub(a as u64).wrapping_add(1);
        let r = self.next_u64();
        let offset = if span == 0 { r } else { r % span };
        (a as u64).wrapping_add(offset) as i64
    }
}

/// `KZA_SEED`: decimal digits only, at most `u64::MAX`.
fn parse_seed(s: &str) -> Option<u64> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

/// `уақыт()`: milliseconds since 1970-01-01 UTC.
pub fn now_millis() -> i64 {
    if let Some(host) = HOST.get() {
        return (host.now_millis)();
    }
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// `күт(мс)`; nothing for zero or less.
pub fn sleep_millis(ms: i64) {
    if ms <= 0 {
        return;
    }
    match HOST.get() {
        Some(host) => (host.sleep_millis)(ms),
        None => std::thread::sleep(std::time::Duration::from_millis(ms as u64)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_change_case_both_ways() {
        assert_eq!(upper("сәлем, әлем! ғұқңөүһі"), "СӘЛЕМ, ӘЛЕМ! ҒҰҚҢӨҮҺІ");
        assert_eq!(lower("ҚАЗАҚСТАН Ä Ğ Ş Ū"), "қазақстан ä ğ ş ū");
        assert_eq!(upper("ıiß"), "IIß");
        assert_eq!(lower("İI"), "ii");
        // Every letter that changes comes back.
        for u in 0..0x600u32 {
            let Some(c) = char::from_u32(u) else { continue };
            let up = upper_char(c);
            if up != c && !matches!(u, 0x131 | 0x17F) {
                assert_eq!(lower_char(up), c, "U+{u:04X}");
            }
        }
    }

    #[test]
    fn splitting_and_finding() {
        assert_eq!(split("а,,б", ","), ["а", "", "б"]);
        assert_eq!(split("", ","), [""]);
        assert_eq!(split("әб", ""), ["ә", "б"]);
        assert_eq!(split_whitespace("  бір \t екі\n"), ["бір", "екі"]);
        assert_eq!(replace("ааа", "а", "б"), "ббб");
        assert_eq!(replace("аб", "", "x"), "аб");
        assert_eq!(find("сәлем", "лем"), 2);
        assert_eq!(find("сәлем", "x"), -1);
        assert_eq!(slice("сәлем", 1, 3).unwrap(), "әл");
        assert!(slice("сәлем", 3, 9).is_err());
    }

    #[test]
    fn numbers() {
        assert_eq!(pow_int(2, 10), Ok(1024));
        assert!(pow_int(2, 63).is_err());
        assert_eq!(pow_int(-2, 63), Ok(i64::MIN));
        assert_eq!(pow_int(1, i64::MAX), Ok(1));
        assert_eq!(pow_int(3, -1), Err(NEGATIVE_EXPONENT));
        assert_eq!(round(2.5), Some(3));
        assert_eq!(round(-2.5), Some(-3));
        assert_eq!(round(f64::NAN), None);
        assert!(min_float(f64::NAN, 1.0) == 1.0 && max_float(1.0, f64::NAN) == 1.0);
    }

    #[test]
    fn random_numbers_stay_in_range_and_repeat_with_a_seed() {
        let mut a = Rng { state: 42 };
        let mut b = Rng { state: 42 };
        for _ in 0..1000 {
            let x = a.range(-3, 3);
            assert!((-3..=3).contains(&x));
            assert_eq!(x, b.range(-3, 3));
        }
        let mut full = Rng { state: 1 };
        full.range(i64::MIN, i64::MAX);
        assert_eq!(parse_seed("123"), Some(123));
        assert_eq!(parse_seed("+1"), None);
    }
}
