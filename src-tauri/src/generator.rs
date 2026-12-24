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
