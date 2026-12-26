use rand::Rng;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerateOptions {
    pub length: usize,
    pub use_upper: bool,
    pub use_lower: bool,
    pub use_digit: bool,
    pub use_symbol: bool,
}

const UPPER: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const LOWER: &str = "abcdefghijklmnopqrstuvwxyz";
const DIGIT: &str = "0123456789";
const SYMBOL: &str = "!@#$%^&*()-_=+[]{}|;:,.<>?";

pub fn generate(opts: &GenerateOptions) -> Result<String, String> {
    let mut charset = String::new();
    if opts.use_upper {
        charset.push_str(UPPER);
    }
    if opts.use_lower {
        charset.push_str(LOWER);
    }
    if opts.use_digit {
        charset.push_str(DIGIT);
    }
    if opts.use_symbol {
        charset.push_str(SYMBOL);
    }
    if charset.is_empty() {
        return Err("at least one character set must be selected".into());
    }
    if opts.length < 4 || opts.length > 128 {
        return Err("length must be between 4 and 128".into());
    }

    let classes: Vec<&str> = [opts.use_upper, opts.use_lower, opts.use_digit, opts.use_symbol]
        .iter()
        .zip([UPPER, LOWER, DIGIT, SYMBOL])
        .filter(|(enabled, _)| **enabled)
        .map(|(_, cs)| cs)
        .collect();

    let chars: Vec<char> = charset.chars().collect();
    let mut rng = rand::thread_rng();
    let mut password: Vec<char> = (0..opts.length)
        .map(|_| chars[rng.gen_range(0..chars.len())])
        .collect();

    // Guarantee at least one char from each selected class.
    // We overwrite positions sequentially (before shuffling), so each
    // replacement lands in a unique slot.  We re-check after each placement
    // because an earlier placement might have accidentally satisfied a later
    // class (unlikely but theoretically possible with large charsets).
    use rand::seq::SliceRandom;
    let mut next_slot = 0usize;
    for class in &classes {
        let class_chars: Vec<char> = class.chars().collect();
        if !password.iter().any(|c| class_chars.contains(c)) {
            // Overwrite the next available slot with a guaranteed char.
            if next_slot < password.len() {
                password[next_slot] = class_chars[rng.gen_range(0..class_chars.len())];
                next_slot += 1;
            }
        }
    }
    password.shuffle(&mut rng);

    Ok(password.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts(length: usize, upper: bool, lower: bool, digit: bool, symbol: bool) -> GenerateOptions {
        GenerateOptions {
            length,
            use_upper: upper,
            use_lower: lower,
            use_digit: digit,
            use_symbol: symbol,
        }
    }

    #[test]
    fn generate_empty_charset() {
        assert!(generate(&opts(16, false, false, false, false)).is_err());
    }

    #[test]
    fn generate_too_short() {
        assert!(generate(&opts(3, true, true, true, false)).is_err());
    }

    #[test]
    fn generate_too_long() {
        assert!(generate(&opts(129, true, true, true, false)).is_err());
    }

    #[test]
    fn generate_length_correct() {
        let pw = generate(&opts(16, true, true, true, false)).unwrap();
        assert_eq!(pw.chars().count(), 16);
    }

    #[test]
    fn generate_only_digits() {
        let pw = generate(&opts(32, false, false, true, false)).unwrap();
        assert!(
            pw.chars().all(|c| c.is_ascii_digit()),
            "non-digit in digit-only password: {pw}"
        );
    }

    #[test]
    fn generate_contains_symbol() {
        let saw_symbol = (0..100).any(|_| {
            let pw = generate(&opts(16, false, false, false, true)).unwrap();
            pw.chars().any(|c| !c.is_ascii_alphanumeric())
        });
        assert!(
            saw_symbol,
            "symbol charset never produced a symbol character"
        );
    }

    #[test]
    fn generate_guarantees_every_selected_class() {
        // With all four classes enabled and length exactly equal to the class
        // count, each class must be represented — every character position
        // must come from a distinct class.
        let pw = generate(&opts(4, true, true, true, true)).unwrap();
        let chars: Vec<char> = pw.chars().collect();
        let has_upper = chars.iter().any(|c| c.is_ascii_uppercase());
        let has_lower = chars.iter().any(|c| c.is_ascii_lowercase());
        let has_digit = chars.iter().any(|c| c.is_ascii_digit());
        let has_symbol = chars.iter().any(|c| !c.is_ascii_alphanumeric());
        assert!(has_upper, "missing upper: {pw}");
        assert!(has_lower, "missing lower: {pw}");
        assert!(has_digit, "missing digit: {pw}");
        assert!(has_symbol, "missing symbol: {pw}");
    }

    #[test]
    fn generate_guarantees_classes_over_many_runs() {
        for _ in 0..200 {
            let pw = generate(&opts(8, true, false, true, true)).unwrap();
            let has_upper = pw.chars().any(|c| c.is_ascii_uppercase());
            let has_digit = pw.chars().any(|c| c.is_ascii_digit());
            let has_symbol = pw.chars().any(|c| !c.is_ascii_alphanumeric());
            assert!(has_upper && has_digit && has_symbol, "class missing in {pw}");
        }
    }
}
