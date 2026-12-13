//! Turns raw shell output into UTF-8 strings without cutting a multi-byte character in two.
//! A read can end in the middle of a character; the incomplete tail is kept for the next push.

#[derive(Default)]
pub struct Utf8Splitter {
    tail: Vec<u8>,
}

impl Utf8Splitter {
    /// Appends `bytes` and returns all the text that is complete. Bytes that can never be valid
    /// UTF-8 become U+FFFD; an incomplete sequence at the very end waits for the next push.
    pub fn push(&mut self, bytes: &[u8]) -> String {
        let mut buf = std::mem::take(&mut self.tail);
        buf.extend_from_slice(bytes);
        let mut out = String::with_capacity(buf.len());
        let mut rest: &[u8] = &buf;
        loop {
            match std::str::from_utf8(rest) {
                Ok(s) => {
                    out.push_str(s);
                    break;
                }
                Err(e) => {
                    let (good, bad) = rest.split_at(e.valid_up_to());
                    // `good` was validated by from_utf8 just above.
                    out.push_str(&String::from_utf8_lossy(good));
                    match e.error_len() {
                        Some(n) => {
                            out.push('\u{FFFD}');
                            rest = &bad[n..];
                        }
                        None => {
                            self.tail = bad.to_vec();
                            break;
                        }
                    }
                }
            }
        }
        out
    }

    /// The text of whatever is left when the stream ends (an incomplete sequence is lossy).
    pub fn finish(&mut self) -> String {
        let tail = std::mem::take(&mut self.tail);
        if tail.is_empty() {
            String::new()
        } else {
            String::from_utf8_lossy(&tail).into_owned()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_ascii_passes_through() {
        let mut s = Utf8Splitter::default();
        assert_eq!(s.push(b"hello"), "hello");
        assert_eq!(s.finish(), "");
    }

    #[test]
    fn a_character_split_across_reads_is_joined() {
        let bytes = "a\u{20AC}b".as_bytes(); // the euro sign is 3 bytes
        let mut s = Utf8Splitter::default();
        assert_eq!(s.push(&bytes[..2]), "a");
        assert_eq!(s.push(&bytes[2..3]), "");
        assert_eq!(s.push(&bytes[3..]), "\u{20AC}b");
    }

    #[test]
    fn a_four_byte_character_one_byte_at_a_time() {
        let bytes = "\u{1F600}".as_bytes();
        let mut s = Utf8Splitter::default();
        let mut out = String::new();
        for b in bytes {
            out.push_str(&s.push(&[*b]));
        }
        assert_eq!(out, "\u{1F600}");
    }

    #[test]
    fn invalid_bytes_become_replacement_characters() {
        let mut s = Utf8Splitter::default();
        assert_eq!(s.push(&[b'a', 0xFF, b'b']), "a\u{FFFD}b");
    }

    #[test]
    fn an_incomplete_tail_is_lossy_at_the_end() {
        let mut s = Utf8Splitter::default();
        assert_eq!(s.push(&"\u{20AC}".as_bytes()[..2]), "");
        assert_eq!(s.finish(), "\u{FFFD}");
        assert_eq!(s.finish(), "");
    }
}
