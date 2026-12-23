//! A random password, made here and not in the window.
//!
//! The characters come from the operating system's random source. Each is
//! chosen uniformly by rejection sampling, so no character is likelier than
//! another, and every class that is switched on is guaranteed to appear.

use kssui_model::{GenerateOptions, Generated, Special};

/// Where the randomness comes from. A trait only so tests can feed a known
/// sequence.
pub trait Random {
    fn fill(&mut self, bytes: &mut [u8]);
}

/// The operating system's random source.
pub struct Os;

impl Random for Os {
    fn fill(&mut self, bytes: &mut [u8]) {
        getrandom::fill(bytes).expect("the operating system has no random source");
    }
}

pub const MIN_LENGTH: u32 = 8;
pub const MAX_LENGTH: u32 = 128;

const UPPER: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const LOWER: &str = "abcdefghijklmnopqrstuvwxyz";
const DIGITS: &str = "0123456789";
const SAFE: &str = "-_.~";
const ALL_SPECIAL: &str = "!@#$%^&*()-_=+[]{};:,.<>?/~";
const LOOKALIKES: &str = "0O1lI";

/// A number from 0 to `n - 1`, every one equally likely.
fn below(rng: &mut impl Random, n: usize) -> usize {
    assert!((1..=256).contains(&n));
    // Bytes at or above `zone` would favour the small numbers: throw them away.
    let zone = 256 - 256 % n;
    loop {
        let mut byte = [0u8];
        rng.fill(&mut byte);
        if usize::from(byte[0]) < zone {
            return usize::from(byte[0]) % n;
        }
    }
}

/// The groups of characters that are switched on, each as a list.
fn classes(options: &GenerateOptions) -> Vec<Vec<char>> {
    let keep = |set: &str| -> Vec<char> {
        set.chars()
            .filter(|c| !(options.no_lookalikes && LOOKALIKES.contains(*c)))
            .collect()
    };
    let mut classes = Vec::new();
    if options.letters {
        classes.push(keep(&format!("{UPPER}{LOWER}")));
    }
    if options.digits {
        classes.push(keep(DIGITS));
    }
    match options.special {
        Special::None => {}
        Special::Safe => classes.push(keep(SAFE)),
        Special::All => classes.push(keep(ALL_SPECIAL)),
    }
    classes
}

/// A password for `options`, or why there cannot be one.
pub fn generate_with(
    options: &GenerateOptions,
    rng: &mut impl Random,
) -> Result<Generated, String> {
    if !(MIN_LENGTH..=MAX_LENGTH).contains(&options.length) {
        return Err(format!(
            "the length must be from {MIN_LENGTH} to {MAX_LENGTH}"
        ));
    }
    let classes = classes(options);
    if classes.is_empty() {
        return Err("switch on letters, digits or special characters".to_string());
    }
    let length = options.length as usize;
    let mut pool: Vec<char> = classes.iter().flatten().copied().collect();
    pool.sort_unstable();
    pool.dedup();

    // One from every class, so each switched-on class really appears...
    let mut chars: Vec<char> = classes
        .iter()
        .map(|class| class[below(rng, class.len())])
        .collect();
    // ...then the rest from everything allowed...
    while chars.len() < length {
        chars.push(pool[below(rng, pool.len())]);
    }
    // ...and a uniform shuffle, so the guaranteed ones are not always first.
    for i in (1..chars.len()).rev() {
        chars.swap(i, below(rng, i + 1));
    }
    let bits = (length as f64 * (pool.len() as f64).log2()).floor() as u32;
    Ok(Generated {
        password: chars.into_iter().collect(),
        bits,
    })
}

/// A password from the operating system's random source.
pub fn generate(options: &GenerateOptions) -> Result<Generated, String> {
    generate_with(options, &mut Os)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// Deterministic bytes, so a failure can be repeated.
    struct Seq(u64);

    impl Random for Seq {
        fn fill(&mut self, bytes: &mut [u8]) {
            for b in bytes {
                self.0 ^= self.0 << 13;
                self.0 ^= self.0 >> 7;
                self.0 ^= self.0 << 17;
                *b = (self.0 >> 24) as u8;
            }
        }
    }

    fn options(
        length: u32,
        letters: bool,
        digits: bool,
        special: Special,
        no_lookalikes: bool,
    ) -> GenerateOptions {
        GenerateOptions {
            length,
            letters,
            digits,
            special,
            no_lookalikes,
        }
    }

    fn made(options: &GenerateOptions, seed: u64) -> String {
        generate_with(options, &mut Seq(seed)).unwrap().password
    }

    #[test]
    fn the_length_is_what_was_asked() {
        for length in [8, 9, 20, 64, 128] {
            let o = options(length, true, true, Special::All, false);
            assert_eq!(made(&o, 7).chars().count(), length as usize);
        }
        assert!(generate(&options(7, true, true, Special::None, false)).is_err());
        assert!(generate(&options(129, true, true, Special::None, false)).is_err());
    }

    #[test]
    fn nothing_switched_on_is_refused() {
        assert!(generate(&options(20, false, false, Special::None, false)).is_err());
    }

    #[test]
    fn every_class_switched_on_appears_every_time() {
        let o = options(8, true, true, Special::Safe, false);
        for seed in 1..2_000 {
            let p = made(&o, seed);
            assert!(
                p.chars()
                    .any(|c| c.is_ascii_uppercase() || c.is_ascii_lowercase())
            );
            assert!(p.chars().any(|c| c.is_ascii_digit()));
            assert!(p.chars().any(|c| SAFE.contains(c)), "{p}");
        }
    }

    #[test]
    fn only_the_switched_on_classes_are_used() {
        let digits_only = options(40, false, true, Special::None, false);
        assert!(made(&digits_only, 3).chars().all(|c| c.is_ascii_digit()));
        let letters = options(40, true, false, Special::None, false);
        assert!(made(&letters, 3).chars().all(|c| c.is_ascii_alphabetic()));
        let safe = options(60, true, true, Special::Safe, false);
        assert!(
            made(&safe, 3)
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || SAFE.contains(c))
        );
        let all = options(60, true, true, Special::All, false);
        assert!(
            made(&all, 3)
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || ALL_SPECIAL.contains(c))
        );
    }

    #[test]
    fn the_safe_set_never_needs_quoting() {
        // The reason it is the safe set: none of these means anything to a
        // shell, a URL or a form.
        for c in SAFE.chars() {
            assert!("-_.~".contains(c));
            assert!(!"!@#$%^&*()=+[]{};:,<>?/\\|'\"` ".contains(c));
        }
    }

    #[test]
    fn lookalikes_can_be_left_out() {
        let o = options(128, true, true, Special::All, true);
        for seed in 1..200 {
            assert!(made(&o, seed).chars().all(|c| !LOOKALIKES.contains(c)));
        }
    }

    #[test]
    fn below_is_not_biased() {
        // Feed every byte value once: a biased reduction (byte % n) would give
        // the small numbers one more than the others when n does not divide 256.
        struct Every(u16);
        impl Random for Every {
            fn fill(&mut self, bytes: &mut [u8]) {
                bytes[0] = (self.0 % 256) as u8;
                self.0 += 1;
            }
        }
        for n in [3usize, 10, 26, 52, 62, 90] {
            let mut rng = Every(0);
            let mut counts = vec![0usize; n];
            // 256 inputs: those at or above the zone are skipped, the rest are
            // an exact multiple of n, so every number appears equally often.
            // A call that had to read past the 256th byte is not counted.
            loop {
                let got = below(&mut rng, n);
                if rng.0 > 256 {
                    break;
                }
                counts[got] += 1;
            }
            let first = counts[0];
            assert!(counts.iter().all(|c| *c == first), "n = {n}: {counts:?}");
        }
    }

    #[test]
    fn characters_come_out_about_evenly() {
        let o = options(128, true, true, Special::None, false);
        let mut seen: HashMap<char, usize> = HashMap::new();
        for seed in 1..=4_000 {
            for c in made(&o, seed * 2_654_435_761).chars() {
                *seen.entry(c).or_default() += 1;
            }
        }
        // 62 characters; the guaranteed ones and the shuffle do not skew them
        // more than a little. Every one is used, none far from the mean.
        assert_eq!(seen.len(), 62);
        let mean = 4_000.0 * 128.0 / 62.0;
        for (c, n) in &seen {
            let off = (*n as f64 - mean).abs() / mean;
            assert!(off < 0.08, "{c}: {n} against a mean of {mean:.0}");
        }
    }

    #[test]
    fn the_strength_follows_the_length_and_the_set() {
        let g = generate_with(&options(20, true, true, Special::None, false), &mut Seq(1)).unwrap();
        // 62 characters: about 5.95 bits each.
        assert_eq!(g.bits, 119);
    }

    #[test]
    fn the_real_source_gives_different_passwords() {
        let o = GenerateOptions::default();
        assert_ne!(
            generate(&o).unwrap().password,
            generate(&o).unwrap().password
        );
    }
}
