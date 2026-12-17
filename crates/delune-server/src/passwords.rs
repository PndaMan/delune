//! Passwords delune makes up for people: three words, like `maple-orbit-velvet`, easy
//! to read out or type on a phone.
//!
//! The words are the EFF's long list for dice passwords (CC BY 3.0,
//! <https://www.eff.org/dice>), without the four that have hyphens: 7,772 words, so
//! about 38.7 bits for three. Navidrome slows down repeated wrong passwords, and the
//! person can change it once they're in.

const WORDS: &str = include_str!("words.txt");

fn words() -> Vec<&'static str> {
    WORDS.lines().filter(|w| !w.is_empty()).collect()
}

/// A random number below `n`, without bias.
fn below(n: u32) -> u32 {
    // Throw away the top slice that would make some answers likelier than others.
    let zone = u32::MAX - u32::MAX % n;
    loop {
        let mut bytes = [0u8; 4];
        getrandom::fill(&mut bytes).expect("the operating system's random number generator is unavailable");
        let value = u32::from_le_bytes(bytes);
        if value < zone {
            return value % n;
        }
    }
}

/// Three random words joined by hyphens.
#[must_use]
pub fn three_words() -> String {
    let words = words();
    let n = u32::try_from(words.len()).unwrap_or(u32::MAX);
    (0..3).map(|_| words[below(n) as usize]).collect::<Vec<_>>().join("-")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_plain_words_from_the_whole_list() {
        assert_eq!(words().len(), 7772);
        assert!(words().iter().all(|w| w.chars().all(|c| c.is_ascii_lowercase())));
        let password = three_words();
        let parts: Vec<&str> = password.split('-').collect();
        assert_eq!(parts.len(), 3);
        assert!(parts.iter().all(|p| words().contains(p)));
        assert!(password.len() >= 8, "long enough for Navidrome and for delune's own rule");
        assert_ne!(three_words(), three_words());
    }

    #[test]
    fn below_stays_below() {
        assert!((0..1000).all(|_| below(7) < 7));
    }
}
