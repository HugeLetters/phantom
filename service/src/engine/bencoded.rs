//! A look into a .torrent's bencode, for what librqbit's parse error can't say.

/// Whether `bytes` is a BEP 52 v2-only torrent: its info dict has `meta version` 2 and no `pieces`.
/// Anything that isn't well-formed bencode is not.
pub fn v2_only(bytes: &[u8]) -> bool {
    let (mut version, mut pieces) = (None, false);
    let found = Cursor { bytes, at: 0 }.entries(0, &mut |c, key| match key {
        b"info" => c.entries(1, &mut |c, key| match key {
            b"meta version" => {
                version = c.int();
                version.map(drop)
            }
            b"pieces" => {
                pieces = true;
                c.skip(2)
            }
            _ => c.skip(2),
        }),
        _ => c.skip(1),
    });
    found.is_some() && version == Some(2) && !pieces
}

struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

/// Deeper than any torrent is, so a hostile file can't overflow the stack.
const DEEPEST: usize = 64;

impl<'a> Cursor<'a> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    /// `i<number>e`.
    fn int(&mut self) -> Option<i64> {
        (self.peek()? == b'i').then_some(())?;
        let end = self.at + self.bytes[self.at..].iter().position(|&b| b == b'e')?;
        let n = std::str::from_utf8(&self.bytes[self.at + 1..end]).ok()?.parse().ok()?;
        self.at = end + 1;
        Some(n)
    }

    /// `<length>:<bytes>`.
    fn string(&mut self) -> Option<&'a [u8]> {
        let colon = self.at + self.bytes[self.at..].iter().position(|&b| b == b':')?;
        let len: usize = std::str::from_utf8(&self.bytes[self.at..colon]).ok()?.parse().ok()?;
        let end = (colon + 1).checked_add(len).filter(|end| *end <= self.bytes.len())?;
        let s = &self.bytes[colon + 1..end];
        self.at = end;
        Some(s)
    }

    /// The dict here: `each` takes the cursor at each key's value and reads it whole.
    fn entries(&mut self, depth: usize, each: &mut dyn FnMut(&mut Self, &'a [u8]) -> Option<()>) -> Option<()> {
        (depth < DEEPEST && self.peek()? == b'd').then_some(())?;
        self.at += 1;
        while self.peek()? != b'e' {
            let key = self.string()?;
            each(self, key)?;
        }
        self.at += 1;
        Some(())
    }

    /// Past the value here, whatever it is.
    fn skip(&mut self, depth: usize) -> Option<()> {
        match self.peek()? {
            _ if depth >= DEEPEST => None,
            b'i' => self.int().map(drop),
            b'l' => {
                self.at += 1;
                while self.peek()? != b'e' {
                    self.skip(depth + 1)?;
                }
                self.at += 1;
                Some(())
            }
            b'd' => self.entries(depth, &mut |c, _| c.skip(depth + 1)),
            b'0'..=b'9' => self.string().map(drop),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::v2_only;

    #[test]
    fn only_a_v2_info_without_pieces_is_v2_only() {
        assert!(v2_only(b"d4:infod9:file treed1:ad0:d6:lengthi1eeee12:meta versioni2e4:name1:aee"));
        assert!(
            !v2_only(b"d4:infod6:lengthi1e12:meta versioni2e4:name1:a12:piece lengthi16384e6:pieces20:aaaaaaaaaaaaaaaaaaaaee"),
            "a hybrid"
        );
        assert!(!v2_only(b"d4:infod6:lengthi1e4:name1:a12:piece lengthi16384e6:pieces20:aaaaaaaaaaaaaaaaaaaaee"), "v1");
        assert!(!v2_only(b"d4:infod12:meta versioni1e4:name1:aee"), "version 1");
        assert!(!v2_only(b"d4:infod12:meta versioni2e"), "cut short");
        assert!(!v2_only(b"not bencode"));
    }
}
