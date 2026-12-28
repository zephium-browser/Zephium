//! Many bytes which go back to the system at once. A freed block of the usual
//! memory stays counted on a Mac, and blocks of other sizes add up; a mapping
//! of its own is gone the moment it is dropped, and so it is on Windows.

use std::alloc::{handle_alloc_error, Layout};
use std::io::Read;
use std::ops::{Deref, DerefMut};

use memmap2::{MmapMut, MmapOptions};

#[derive(Default)]
pub struct Big {
    /// Nothing is mapped where there is no room.
    map: Option<MmapMut>,
    long: usize,
}

impl Big {
    pub fn of(bytes: &[u8]) -> Self {
        let mut big = Self::room(bytes.len());
        big.extend_from_slice(bytes);
        big
    }

    /// Empty, with room for this many. What isn't written takes no memory.
    pub fn room(room: usize) -> Self {
        let map = (room > 0).then(|| {
            let map = MmapOptions::new().len(room).map_anon();
            map.unwrap_or_else(|_| {
                handle_alloc_error(Layout::array::<u8>(room).unwrap_or(Layout::new::<u8>()))
            })
        });
        Self { map, long: 0 }
    }

    /// Adds these at the end, making more room if it has to.
    pub fn extend_from_slice(&mut self, bytes: &[u8]) {
        let long = self.long + bytes.len();
        let room = self.map.as_ref().map_or(0, |map| map.len());
        if long > room {
            let mut larger = Self::room(long.max(room * 2));
            larger.extend_from_slice(self);
            *self = larger;
        }
        if let Some(map) = &mut self.map {
            map[self.long..long].copy_from_slice(bytes);
            self.long = long;
        }
    }

    /// Cuts it to this length, if it is longer.
    pub fn truncate(&mut self, long: usize) {
        self.long = self.long.min(long);
    }

    /// So many zeros.
    pub(crate) fn zeros(long: usize) -> Self {
        let mut big = Self::room(long);
        // A new mapping is all zeros.
        big.long = long;
        big
    }

    /// Exactly so many bytes off a pipe or a file.
    pub fn read_from(from: &mut impl Read, long: usize) -> Option<Self> {
        let mut big = Self::zeros(long);
        from.read_exact(&mut big).ok()?;
        Some(big)
    }
}

impl Deref for Big {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match &self.map {
            Some(map) => &map[..self.long],
            None => &[],
        }
    }
}

impl DerefMut for Big {
    fn deref_mut(&mut self) -> &mut [u8] {
        match &mut self.map {
            Some(map) => &mut map[..self.long],
            None => &mut [],
        }
    }
}

impl From<Vec<u8>> for Big {
    fn from(bytes: Vec<u8>) -> Self {
        Self::of(&bytes)
    }
}

impl Clone for Big {
    fn clone(&self) -> Self {
        Self::of(self)
    }
}

impl PartialEq for Big {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl Eq for Big {}

impl std::fmt::Debug for Big {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Big({} bytes)", self.long)
    }
}

#[cfg(test)]
mod tests {
    use super::Big;

    #[test]
    fn it_is_bytes() {
        let mut big = Big::room(3);
        assert!(big.is_empty());
        big.extend_from_slice(b"ab");
        big.extend_from_slice(b"cdefgh");
        assert_eq!(&*big, b"abcdefgh");
        big.truncate(3);
        assert_eq!(big.clone(), Big::of(b"abc"));
        assert_eq!(format!("{big:?}"), "Big(3 bytes)");
        assert_eq!(Big::default(), Big::of(b""));
    }
}
