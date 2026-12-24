//! Password / passphrase generator and text/file hashing (checksums).
//!
//! Port of `toolbox/tools/passwords.py` (pure logic only).

use std::io::Read;

use blake2::Blake2b512;
use rand::rngs::OsRng;
use rand::seq::SliceRandom;
use rand::Rng;
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha512};
use sha3::Sha3_256;

/// Built-in passphrase word list (same words and order as the original).
pub const PASSPHRASE_WORDS: &[&str] = &[
    "amber", "anchor", "apple", "arrow", "atlas", "acorn", "bamboo", "beacon", "berry", "bison",
    "blossom", "breeze", "bronze", "cabin", "cactus", "camel", "candle", "canopy", "cedar",
    "cinder", "cobalt", "comet", "compass", "coral", "cotton", "crimson", "crystal", "daisy",
    "dolphin", "drift", "eagle", "ember", "falcon", "feather", "fjord", "flint", "forest",
    "fossil", "galaxy", "garden", "ginger", "glacier", "granite", "harbor", "hazel", "heron",
    "hickory", "honey", "island", "ivory", "jasmine", "jungle", "kestrel", "lagoon", "lantern",
    "laurel", "lemon", "lilac", "linden", "lotus", "lunar", "maple", "marble", "meadow",
    "meteor", "mosaic", "nectar", "nebula", "oasis", "ocean", "olive", "onyx", "orchid", "otter",
    "panther", "pebble", "pelican", "pepper", "petal", "pine", "planet", "plume", "prairie",
    "prism", "puffin", "quartz", "raven", "reef", "river", "saffron", "sage", "sequoia", "shadow",
    "silver", "sorrel", "sparrow", "spruce", "stellar", "summit", "sunset", "thistle", "thunder",
    "timber", "topaz", "tulip", "tundra", "umber", "velvet", "violet", "walnut", "willow",
    "zephyr",
];

const UPPER: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const LOWER: &str = "abcdefghijklmnopqrstuvwxyz";
const DIGITS: &str = "0123456789";
const SYMBOLS: &str = "!@#$%^&*()-_=+[]{};:,.?/";
const AMBIGUOUS: &str = "0OoIl1|";

/// Supported hash algorithm names, in the same order as the original UI.
pub fn hash_algorithms() -> Vec<&'static str> {
    vec!["sha256", "sha1", "md5", "sha512", "sha3_256", "blake2b"]
}

/// Generate a cryptographically secure random password.
///
/// At least one character from every enabled class is guaranteed when the
/// length allows it (i.e. `length >=` number of enabled classes).
pub fn generate_password(
    length: usize,
    upper: bool,
    lower: bool,
    digits: bool,
    symbols: bool,
    avoid_ambiguous: bool,
) -> crate::Result<String> {
    if length < 1 {
        return Err("Password length must be at least 1".into());
    }
    let mut pools: Vec<Vec<u8>> = Vec::new();
    if upper {
        pools.push(UPPER.as_bytes().to_vec());
    }
    if lower {
        pools.push(LOWER.as_bytes().to_vec());
    }
    if digits {
        pools.push(DIGITS.as_bytes().to_vec());
    }
    if symbols {
        pools.push(SYMBOLS.as_bytes().to_vec());
    }
    if pools.is_empty() {
        return Err("Enable at least one character type".into());
    }
    if avoid_ambiguous {
        for pool in &mut pools {
            pool.retain(|b| !AMBIGUOUS.as_bytes().contains(b));
        }
    }
    let everything: Vec<u8> = pools.iter().flatten().copied().collect();
    if everything.is_empty() {
        return Err("Enable at least one character type".into());
    }
    if length < pools.len() {
        return Err(format!(
            "Length must be at least {} to include every selected character type",
            pools.len()
        )
        .into());
    }
    let mut rng = OsRng;
    let mut chars: Vec<u8> = Vec::with_capacity(length);
    for pool in &pools {
        let idx = rng.gen_range(0..pool.len());
        chars.push(pool[idx]);
    }
    while chars.len() < length {
        let idx = rng.gen_range(0..everything.len());
        chars.push(everything[idx]);
    }
    chars.shuffle(&mut rng);
    // All pools are pure ASCII, so this is always valid UTF-8.
    Ok(String::from_utf8(chars).expect("ASCII password"))
}

/// Rough entropy-based score: `(0-100, label)`.
pub fn password_strength(password: &str) -> (u8, String) {
    if password.is_empty() {
        return (0, "Empty".to_string());
    }
    let mut pool: u32 = 0;
    if password.chars().any(|c| c.is_lowercase()) {
        pool += 26;
    }
    if password.chars().any(|c| c.is_uppercase()) {
        pool += 26;
    }
    if password.chars().any(|c| c.is_numeric()) {
        pool += 10;
    }
    if password.chars().any(|c| !c.is_alphanumeric()) {
        pool += 30;
    }
    if pool == 0 {
        pool = 10;
    }
    let len = password.chars().count() as f64;
    let bits = len * (pool as f64).log2();
    let score = ((bits / 128.0 * 100.0).round().clamp(0.0, 100.0)) as u8;
    let label = if bits < 30.0 {
        "Weak"
    } else if bits < 55.0 {
        "Fair"
    } else if bits < 80.0 {
        "Good"
    } else if bits < 110.0 {
        "Strong"
    } else {
        "Very strong"
    };
    (score, label.to_string())
}

/// Pick `words` random words from the built-in list as a passphrase.
pub fn generate_passphrase(
    words: usize,
    separator: &str,
    capitalize: bool,
    add_number: bool,
) -> crate::Result<String> {
    if !(2..=20).contains(&words) {
        return Err("Number of words must be between 2 and 20".into());
    }
    let mut rng = OsRng;
    let picks: Vec<String> = (0..words)
        .map(|_| {
            let idx = rng.gen_range(0..PASSPHRASE_WORDS.len());
            let w = PASSPHRASE_WORDS[idx];
            if capitalize {
                let mut chars = w.chars();
                match chars.next() {
                    Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                    None => String::new(),
                }
            } else {
                w.to_string()
            }
        })
        .collect();
    let mut phrase = picks.join(separator);
    if add_number {
        let n: u32 = rng.gen_range(0..10000);
        phrase.push_str(separator);
        phrase.push_str(&format!("{n:04}"));
    }
    Ok(phrase)
}

enum Hasher {
    Sha256(Sha256),
    Sha1(Sha1),
    Md5(md5::Md5),
    Sha512(Sha512),
    Sha3_256(Sha3_256),
    Blake2b(Blake2b512),
}

impl Hasher {
    fn new(algorithm: &str) -> crate::Result<Self> {
        match algorithm.trim().to_ascii_lowercase().as_str() {
            "sha256" => Ok(Hasher::Sha256(Sha256::new())),
            "sha1" => Ok(Hasher::Sha1(Sha1::new())),
            "md5" => Ok(Hasher::Md5(md5::Md5::new())),
            "sha512" => Ok(Hasher::Sha512(Sha512::new())),
            "sha3_256" => Ok(Hasher::Sha3_256(Sha3_256::new())),
            "blake2b" => Ok(Hasher::Blake2b(Blake2b512::new())),
            other => Err(format!("Unsupported hash algorithm: {other}").into()),
        }
    }

    fn update(&mut self, data: &[u8]) {
        match self {
            Hasher::Sha256(h) => h.update(data),
            Hasher::Sha1(h) => h.update(data),
            Hasher::Md5(h) => h.update(data),
            Hasher::Sha512(h) => h.update(data),
            Hasher::Sha3_256(h) => h.update(data),
            Hasher::Blake2b(h) => h.update(data),
        }
    }

    fn finalize_hex(self) -> String {
        match self {
            Hasher::Sha256(h) => hex::encode(h.finalize()),
            Hasher::Sha1(h) => hex::encode(h.finalize()),
            Hasher::Md5(h) => hex::encode(h.finalize()),
            Hasher::Sha512(h) => hex::encode(h.finalize()),
            Hasher::Sha3_256(h) => hex::encode(h.finalize()),
            Hasher::Blake2b(h) => hex::encode(h.finalize()),
        }
    }
}

/// Hex digest of the UTF-8 bytes of `text`.
pub fn hash_text(text: &str, algorithm: &str) -> crate::Result<String> {
    let mut h = Hasher::new(algorithm)?;
    h.update(text.as_bytes());
    Ok(h.finalize_hex())
}

/// Hex digest of a file, read in 1 MiB chunks. `progress` receives a fraction
/// in `0.0..=1.0` and a short message.
pub fn hash_file(
    path: &str,
    algorithm: &str,
    mut progress: Option<&mut dyn FnMut(f64, &str)>,
) -> crate::Result<String> {
    let mut hasher = Hasher::new(algorithm)?;
    let mut file = std::fs::File::open(path)?;
    let total = file.metadata().map(|m| m.len()).unwrap_or(0);
    let name = std::path::Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut buf = vec![0u8; 1024 * 1024];
    let mut done: u64 = 0;
    let mut last_pct: i32 = -1;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        done += n as u64;
        if let Some(cb) = progress.as_deref_mut() {
            if total > 0 {
                let pct = ((done as u128 * 100) / total as u128) as i32;
                if pct != last_pct {
                    last_pct = pct;
                    let fraction = (done as f64 / total as f64).clamp(0.0, 1.0);
                    cb(fraction, &name);
                }
            }
        }
    }
    if let Some(cb) = progress.as_deref_mut() {
        cb(1.0, &name);
    }
    Ok(hasher.finalize_hex())
}

/// True when `path`'s digest equals `expected` (trimmed, case-insensitive;
/// only the first whitespace-delimited token is compared, like `sha256sum`
/// output).
pub fn verify_checksum(path: &str, expected: &str, algorithm: &str) -> crate::Result<bool> {
    let trimmed = expected.trim();
    let token = trimmed
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if token.is_empty() {
        return Ok(false);
    }
    let actual = hash_file(path, algorithm, None)?.to_ascii_lowercase();
    Ok(actual == token)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn algorithms_listed() {
        assert_eq!(
            hash_algorithms(),
            vec!["sha256", "sha1", "md5", "sha512", "sha3_256", "blake2b"]
        );
    }

    #[test]
    fn password_respects_options() {
        let pw = generate_password(20, true, true, true, true, false).unwrap();
        assert_eq!(pw.chars().count(), 20);
        assert!(pw.chars().any(|c| c.is_ascii_uppercase()));
        assert!(pw.chars().any(|c| c.is_ascii_lowercase()));
        assert!(pw.chars().any(|c| c.is_ascii_digit()));
        assert!(pw.chars().any(|c| SYMBOLS.contains(c)));

        let digits_only = generate_password(8, false, false, true, false, false).unwrap();
        assert_eq!(digits_only.len(), 8);
        assert!(digits_only.chars().all(|c| c.is_ascii_digit()));

        let no_ambig = generate_password(64, true, true, true, true, true).unwrap();
        assert!(!no_ambig.chars().any(|c| AMBIGUOUS.contains(c)));

        assert!(generate_password(0, true, true, true, true, false).is_err());
        assert!(generate_password(4, false, false, false, false, false).is_err());
        assert!(generate_password(3, true, true, true, true, false).is_err());
        assert!(generate_password(4, true, true, true, true, false).is_ok());
    }

    #[test]
    fn password_entropy_scores() {
        assert_eq!(password_strength(""), (0, "Empty".to_string()));
        let (score, label) = password_strength("abc");
        assert!(score < 50);
        assert_eq!(label, "Weak");
        let (score, label) = password_strength("correct horse battery staple");
        assert_eq!(label, "Very strong");
        assert_eq!(score, 100);
        let (_, label) = password_strength("aB3!");
        assert_eq!(label, "Weak");
        // 8 chars all classes: pool 92, bits ~52.1 -> Fair
        let (score, label) = password_strength("aB3!xY7@");
        assert_eq!(label, "Fair");
        assert_eq!(score, 41);
    }

    #[test]
    fn passphrase_shapes() {
        let p = generate_passphrase(4, "-", false, false).unwrap();
        let parts: Vec<_> = p.split('-').collect();
        assert_eq!(parts.len(), 4);
        assert!(parts.iter().all(|w| PASSPHRASE_WORDS.contains(w)));

        let p = generate_passphrase(3, " ", true, true).unwrap();
        let parts: Vec<_> = p.split(' ').collect();
        assert_eq!(parts.len(), 4);
        for w in &parts[..3] {
            let mut chars = w.chars();
            assert!(chars.next().unwrap().is_uppercase());
            assert!(chars.all(|c| c.is_lowercase()));
        }
        assert_eq!(parts[3].len(), 4);
        assert!(parts[3].chars().all(|c| c.is_ascii_digit()));

        assert!(generate_passphrase(1, "-", false, false).is_err());
        assert!(generate_passphrase(21, "-", false, false).is_err());
    }

    #[test]
    fn known_hash_vectors() {
        assert_eq!(
            hash_text("abc", "sha256").unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hash_text("abc", "sha1").unwrap(),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        assert_eq!(
            hash_text("abc", "md5").unwrap(),
            "900150983cd24fb0d6963f7d28e17f72"
        );
        assert_eq!(
            hash_text("abc", "sha512").unwrap(),
            "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
        );
        assert_eq!(
            hash_text("abc", "sha3_256").unwrap(),
            "3a985da74fe225b2045c172d6bd390bd855f086e3e9d525b46bfe24511431532"
        );
        assert_eq!(
            hash_text("abc", "blake2b").unwrap(),
            "ba80a53f981c4d0d6a2797b69f12f6e94c212f14685ac4b74b12bb6fdbffa2d17d87c5392aab792dc252d5de4533cc9518d38aa8dbf1925ab92386edd4009923"
        );
        assert_eq!(hash_text("", "sha256").unwrap().len(), 64);
        assert!(hash_text("abc", "crc32").is_err());
    }

    #[test]
    fn file_hash_progress_and_verify() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data.bin");
        let mut f = std::fs::File::create(&path).unwrap();
        f.write_all(b"abc").unwrap();
        drop(f);
        let p = path.to_string_lossy().to_string();
        assert_eq!(hash_text("abc", "sha256").unwrap(), hash_file(&p, "sha256", None).unwrap());

        let mut fractions = Vec::new();
        let mut cb = |frac: f64, msg: &str| {
            assert!(!msg.is_empty());
            fractions.push(frac);
        };
        let digest = hash_file(&p, "sha256", Some(&mut cb)).unwrap();
        assert_eq!(
            digest,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(!fractions.is_empty());
        assert!(fractions.iter().all(|f| (0.0..=1.0).contains(f)));
        assert_eq!(*fractions.last().unwrap(), 1.0);

        let upper = "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD";
        assert!(verify_checksum(&p, &format!("  {upper}  data.bin\n"), "sha256").unwrap());
        assert!(!verify_checksum(&p, "deadbeef", "sha256").unwrap());
        assert!(!verify_checksum(&p, "   ", "sha256").unwrap());
        assert!(hash_file(&dir.path().join("missing").to_string_lossy(), "sha256", None).is_err());
    }
}
