/// Contiguous byte buffer for storing raw byte strings.
///
/// Strings are appended sequentially. The caller tracks offsets and lengths
/// externally (e.g. in an `Entry` struct).
#[derive(Clone, Default)]
pub struct Arena {
    buf: Vec<u8>,
}

impl Arena {
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            buf: Vec::with_capacity(capacity),
        }
    }

    /// Appends raw bytes to the buffer. Returns the offset where they were written.
    pub fn write_bytes(&mut self, data: &[u8]) -> u32 {
        let offset = self.buf.len() as u32;
        self.buf.extend_from_slice(data);
        offset
    }

    /// Reads `len` bytes starting at `offset`.
    #[inline]
    pub fn read_bytes(&self, offset: u32, len: u32) -> &[u8] {
        &self.buf[offset as usize..(offset + len) as usize]
    }

    pub fn len(&self) -> usize {
        self.buf.len()
    }

    pub fn shrink_to_fit(&mut self) {
        self.buf.shrink_to_fit();
    }

    /// Takes ownership of the internal buffer, leaving self empty.
    pub fn take(&mut self) -> Self {
        Self {
            buf: std::mem::take(&mut self.buf),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_write_read() {
        let mut arena = Arena::with_capacity(64);
        let off = arena.write_bytes(b"hello");
        assert_eq!(arena.read_bytes(off, 5), b"hello");
    }

    #[test]
    fn test_write_read_empty() {
        let mut arena = Arena::with_capacity(64);
        let off = arena.write_bytes(b"");
        assert_eq!(arena.read_bytes(off, 0), b"");
    }

    #[test]
    fn test_write_read_multiple() {
        let mut arena = Arena::with_capacity(64);
        let o1 = arena.write_bytes(b"abc");
        let o2 = arena.write_bytes(b"defgh");
        let o3 = arena.write_bytes(b"x");
        assert_eq!(arena.read_bytes(o1, 3), b"abc");
        assert_eq!(arena.read_bytes(o2, 5), b"defgh");
        assert_eq!(arena.read_bytes(o3, 1), b"x");
    }
}
