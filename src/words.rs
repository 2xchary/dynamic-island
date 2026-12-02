// Claude's funny working words, shown in the open island's footer and on Create's Claude reed
// while Claude is working. Our own list, not a copy of any other. A new word every eight
// seconds, picked from the clock, so nothing extra runs or is random.

pub const WORDS: [&str; 60] = [
    "Moseying", "Noodling", "Percolating", "Schlepping", "Pondering", "Tinkering", "Mulling", "Fiddling",
    "Ruminating", "Doodling", "Simmering", "Brewing", "Untangling", "Wrangling", "Whittling", "Puttering",
    "Hatching", "Conjuring", "Marinating", "Spelunking", "Cogitating", "Meandering", "Rummaging", "Stewing",
    "Sleuthing", "Weaving", "Juggling", "Polishing", "Kneading", "Tumbling", "Scheming", "Hunting",
    "Spinning", "Pottering", "Foraging", "Dabbling", "Mapping", "Sifting", "Stitching", "Chiselling",
    "Plotting", "Cooking", "Gardening", "Wandering", "Bubbling", "Sketching", "Gathering", "Threading",
    "Shuffling", "Daydreaming", "Brainstorming", "Fermenting", "Trundling", "Pecking", "Scribbling", "Orbiting",
    "Churning", "Rewiring", "Combing", "Stargazing",
];

/// How long one word stays.
const EACH: u64 = 8;

/// The word for this moment, given the clock in seconds.
pub fn word(seconds: u64) -> &'static str {
    WORDS[(seconds / EACH % WORDS.len() as u64) as usize]
}

pub fn now() -> &'static str {
    word(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_fits_the_footer_and_none_repeats() {
        for (i, w) in WORDS.iter().enumerate() {
            assert!(w.chars().count() <= 14, "{w} is too long for the footer");
            assert!(w.chars().all(|c| c.is_ascii_alphabetic()), "{w} has an odd letter");
            assert!(!WORDS[..i].contains(w), "{w} is listed twice");
        }
    }

    #[test]
    fn the_word_changes_only_every_eight_seconds() {
        assert_eq!(word(0), word(7));
        assert_ne!(word(7), word(8));
    }
}
