//! Clipboard without a dependency: the OSC 52 escape sequence.
//!
//! Modern terminals (Windows Terminal, kitty, alacritty, tmux with
//! `set-clipboard on`) honor it; where it does not work, the copied text is
//! also left in the interface's log so nothing is silently lost.

/// Puts `text` on the system clipboard and returns it, for the log.
pub fn copy(text: &str) -> String {
    use std::io::Write;
    let encoded = base64(text.as_bytes());
    let mut stdout = std::io::stdout().lock();
    let _ = write!(stdout, "\x1b]52;c;{encoded}\x07");
    let _ = stdout.flush();
    text.to_string()
}

/// Standard base64, no padding, alphabet as in RFC 4648.
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk.first().copied().unwrap_or(0),
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(match chunk.len() {
            1 => '=',
            _ => ALPHABET[(n >> 6) as usize & 63] as char,
        });
        out.push(match chunk.len() {
            3 => ALPHABET[n as usize & 63] as char,
            _ => '=',
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard_vectors() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }
}
