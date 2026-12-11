use std::{fmt::Display, ops::{Index, IndexMut}};


/// OamEntry represents a single sprite in OAM memory.
/// It stores it's position, id that indexes into NameTable memory,
/// and attribute which determines how it looks
#[derive(Debug, Clone, Copy, Default)]
pub struct OamEntry {
    pub y: u8,
    pub id: u8,
    pub attribute: u8, // todo: change into `SpriteAttribute` type
    pub x: u8,
}

impl OamEntry {
    pub fn invisible() -> Self {
        OamEntry {
            y: 0xFF,
            id: 0xFF,
            attribute: 0xFF,
            x: 0xFF,
        }
    }
}

// for debuging
impl Display for OamEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "({:03}, {:03}) | id: {:02X} | attribute: {:02X}", self.x, self.y, self.id, self.attribute)
    }
}

/// OAM represents the OAM memory as a whole.
/// It contains 64 of 4-byte entries that represents sprites.
/// This makes it a 256-byte memory that's connected to the PPU bus.
#[derive(Debug, Clone)]
pub struct OAM {
    entries: [OamEntry; 64],
}

impl Default for OAM {
    fn default() -> Self {
        Self {
            entries: [OamEntry::default(); 64]
        }
    }
}

impl OAM {
    /// Index into entries directly in a logical way
    pub fn get_entry(&self, index: usize) -> &OamEntry {
        &self.entries[index]
    }

    /// Index into entries directly in a logical way
    pub fn get_entries(&self) -> &[OamEntry] {
        &self.entries
    }
}

/// Used when populating OAM byte by byte the same way real hardware would do it.
/// `Index<u8>` trait allows to safely index into this memory as a 256 consecutive bytes 
/// instead of doing unsafe casts like for example `unsafe { OAM as [u8; 256] }` (not actual Rust code.)
impl Index<u8> for OAM {
    type Output = u8;

    fn index(&self, index: u8) -> &Self::Output {
        let (entry, field) = (index / 4, index % 4);

        match field {
            0 => &self.entries[entry as usize].y,
            1 => &self.entries[entry as usize].id,
            2 => &self.entries[entry as usize].attribute,
            3 => &self.entries[entry as usize].x,

            4.. => unreachable!("`index % 4` always matches `0..=3`"),
        }
    }
}

/// Used when populating OAM byte by byte the same way real hardware would do it.
/// `Index<u8>` trait allows to safely index into this memory as a 256 consecutive bytes 
/// instead of doing unsafe casts like for example `unsafe { OAM as [u8; 256] }` (not actual Rust code.)
impl IndexMut<u8> for OAM {
    fn index_mut(&mut self, index: u8) -> &mut Self::Output {
        let (entry, field) = (index / 4, index % 4);

        match field {
            0 => &mut self.entries[entry as usize].y,
            1 => &mut self.entries[entry as usize].id,
            2 => &mut self.entries[entry as usize].attribute,
            3 => &mut self.entries[entry as usize].x,

            4.. => unreachable!("`index % 4` always matches `0..=3`"),
        }
    }
}


// * -------------------- rendering part --------------------

/// I am not sure if this represents actual memory on the PPU or NES.
/// However, on each scanline the PPU is only able to draw 8 sprites.
/// This memory structure helps keep track of how many are drawn and
/// when a sprite overflow happens
#[derive(Default, derive_getters::Getters)]
pub struct OamCandidates {
    list: [OamEntry; 8],
    length: u8,
}

impl OamCandidates {
    pub fn reset(&mut self) {
        self.list = [OamEntry::invisible(); 8];
        self.length = 0;
    }

    pub fn push(&mut self, value: OamEntry) -> Result<(), OamCandidatesFull> {
        match self.length {
            0..=7 => {
                self.list[self.length as usize] = value;
                self.length += 1;
                Ok(())
            },
            8.. => { Err(OamCandidatesFull) },
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error("There are already 8 candidates for drawing on this scanline.")]
pub struct OamCandidatesFull;

/// For easier iteration
impl AsRef<[OamEntry]> for OamCandidates {
    fn as_ref(&self) -> &[OamEntry] {
        &self.list
    }
}

impl Index<u8> for OamCandidates {
    type Output = OamEntry;

    fn index(&self, index: u8) -> &Self::Output {
        &self.list[index as usize]
    }
}

impl IndexMut<u8> for OamCandidates {
    fn index_mut(&mut self, index: u8) -> &mut Self::Output {
        &mut self.list[index as usize]
    }
}