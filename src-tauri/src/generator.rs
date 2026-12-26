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

pub fn generate(opts: &GenerateOptions) -> Result<String, String> {
    let mut charset = String::new();
    if opts.use_upper {
        charset.push_str("ABCDEFGHIJKLMNOPQRSTUVWXYZ");
    }
    if opts.use_lower {
        charset.push_str("abcdefghijklmnopqrstuvwxyz");
    }
    if opts.use_digit {
        charset.push_str("0123456789");
    }
    if opts.use_symbol {
        charset.push_str("!@#$%^&*()-_=+[]{}|;:,.<>?");
    }
    if charset.is_empty() {
        return Err("at least one character set must be selected".into());
    }
    if opts.length < 4 || opts.length > 128 {
        return Err("length must be between 4 and 128".into());
    }
    let chars: Vec<char> = charset.chars().collect();
    let mut rng = rand::thread_rng();
    let password: String = (0..opts.length)
        .map(|_| chars[rng.gen_range(0..chars.len())])
        .collect();
    Ok(password)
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
        // With symbols enabled, at least one of many draws must include a
        // non-alphanumeric character (probabilistically near-certain over 100 runs).
        let saw_symbol = (0..100).any(|_| {
            let pw = generate(&opts(16, false, false, false, true)).unwrap();
            pw.chars().any(|c| !c.is_ascii_alphanumeric())
        });
        assert!(
            saw_symbol,
            "symbol charset never produced a symbol character"
        );
    }
}
