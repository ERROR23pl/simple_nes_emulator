mod ppu_controls;
mod ppu_clock;
mod oam;
mod debug;
mod pallette;

pub use oam::*;
pub use pallette::*;
pub use ppu_controls::*;
use ppu_controls::PPUControlRegisters;

use crate::cartridge::{Cartridge, Mirroring};
use crate::rendering::{NesColor, PatternTable, PixelBuffer};

use itertools::iproduct;
use log::error;

pub struct PPU {
    name_table: [[u8; 1024]; 2], // NES stores two 1KB name tables (vram)
    palette: PalletteMemory,
    pub ppu_controls: PPUControlRegisters,
    
    // Object Attribute Memory (OAM, used for sprites AKA foreground graphics)
    pub oam: OAM,
    pub oam_address: u8,
    scanline_sprites_queue: OamCandidates,

    // helper variables for rendering
    helpers: RenderingHelpers,    
}

impl Default for PPU {
    fn default() -> Self {
        Self {
            name_table: [[0; 1024]; 2],
            palette: PalletteMemory::default(),
            ppu_controls: PPUControlRegisters::default(),

            oam: OAM::default(),
            oam_address: 0,
            scanline_sprites_queue: OamCandidates::default(),

            helpers: RenderingHelpers::default(),
        }
    }
}

// * -------------------- bus IO --------------------
impl PPU {
    pub fn read(&self, address: u16, cartridge: &Cartridge) -> u8 {
        match address {
            // pattern memory is located on the cardridge
            // conceptually it can be accessed with addresses $0000..=$1FFF
            // meaning that logically there's 8KB of memory there.
            // mappers can of course change this behaviour, but as far as
            // PPU is concerned, there are 8KB of pattern memory
            // These are split in two 4KB chunks sometimes called "left" and "right"
            // Pattern memory is usually ROM, though it can be RAM
            0x0000..0x2000 => { cartridge.ppu_read(address) },

            // todo: nametables can be also mapped by a cartridge
            0x2000..0x3000 => match cartridge.mirroring() {
                // the mirroring is done by a brute force method even though there are more clever solutions.
                Mirroring::Vertical => match address & 0x0FFF {
                    0x0000..0x0400 | 0x0800..0x0C00 => self.name_table[0][(address & 0x03FF) as usize],
                    0x0400..0x0800 | 0x0C00..0x1000 => self.name_table[1][(address & 0x03FF) as usize],
                    0x1000.. => unreachable!("after masking the address with 0x0FFF it can't be >= 0x1000."),
                },
                Mirroring::Horizontal => match address & 0x0FFF {
                    0x0000..0x0800 => self.name_table[0][(address & 0x03FF) as usize],
                    0x0800..0x1000 => self.name_table[1][(address & 0x03FF) as usize],
                    0x1000.. => unreachable!("after masking the address with 0x0FFF it can't be >= 0x1000."),
                },
            },

            0x3000..0x3F00 => {
                error!("memory 0x3000..0x3F00 on PPU bus is unused, but a read on {:04X} was attempted. Dummy 0 returned.", address);
                0
            },
            
            // pallette memory
            0x3F00..0x4000 => {
                let raw_value = self.palette.read(address);
                
                // A special flag in the MASK ppu control register can change the look of colors on the screen.
                // In an NES every color is represented by 6-bit number, which are often represented as a 16 wide array
                // with 4 rows. It's arranged in such a way that the first two bits represents the row and the latter 4 bits
                // represtents the column. The first column of this array (so all colors with the latter 4 bits equal to zero)
                // are the grayscale colors (grays, white, but curiously missing black).

                // If the `grayscale` flag is 0, then nothing happens and PPU draws the color normally
                // If however, `grayscale` flag is 1, then the color id is logically ANDed with value
                // 0x30 = 0b11_0000, which, using the array represantation, "shifts" the color id
                // to the first column of its row, effectively turning screen black and white

                if self.ppu_controls.mask.grayscale() {
                    raw_value & 0x30
                } else {
                    raw_value
                }
            },

            0x4000.. => unreachable!("PPU bus only goes from has address range 0x0000..0x4000"),
        }
    }

    pub fn write(&mut self, address: u16, data: u8, cartridge: &mut Cartridge) {
        match address {
            // pattern memory
            0x0000..0x2000 => { cartridge.ppu_write(address, data); },
            
            // nametables
            0x2000..0x3000 => match cartridge.mirroring() {
                // the mirroring is done by a brute force method even thoug there are more clever solutions.
                Mirroring::Vertical => match address & 0x0FFF {
                    0x0000..0x0400 | 0x0800..0x0C00 => { self.name_table[0][(address & 0x03FF) as usize] = data },
                    0x0400..0x0800 | 0x0C00..0x1000 => { self.name_table[1][(address & 0x03FF) as usize] = data },
                    0x1000.. => unreachable!("after masking the address with 0x0FFF it can't be >= 0x1000."),
                },
                Mirroring::Horizontal => match address & 0x0FFF {
                    0x0000..0x0800 => { self.name_table[0][(address & 0x03FF) as usize] = data },
                    0x0800..0x1000 => { self.name_table[1][(address & 0x03FF) as usize] = data },
                    0x1000.. => unreachable!("after masking the address with 0x0FFF it can't be >= 0x1000."),
                },
            },

            0x3000..0x3F00 => {
                error!("memory 0x3000..0x3F00 on PPU bus is unused, write of value {:02X} in address {:04X} was attempted.", data, address);
            },

            // pallette memory
            0x3F00..0x4000 => {
                self.palette.write(address, data);
            },

            0x4000.. => unreachable!("PPU bus only goes from has address range 0x0000..0x4000"),
        }
    }

    pub fn get_color_value_from_pallet_ram(&self, pallette_id: u8, pixel_id: u8) -> NesColor {
        let pallette_ram_address = (pallette_id * 4) + pixel_id;

        self.palette.read(pallette_ram_address as u16) & (if self.ppu_controls.mask.grayscale() { 0x30 } else { 0x3F })
    }
}

// * -------------------- other functions --------------------
impl PPU {
    pub fn nmi(&self) -> &bool {
        &self.helpers.nmi
    }

    pub fn set_nmi(&mut self, value: bool) {
        self.helpers.nmi = value;
    }

    pub fn check_frame_complete_and_toggle(&mut self) -> bool {
        if self.helpers.frame_complete {
            self.helpers.frame_complete = false;
            true
        } else {
            false
        }
    }
}

#[derive(Default)]
pub struct RenderingHelpers {
    // overall rendering state
    cycle: u16,
    scanline: i16,
    pub frame_complete: bool,
    pub nmi: bool,

    // background rendering
    bg_next_tile_id: u8,
	bg_next_tile_attrib: u8,
	bg_next_tile_lsb: u8,
	bg_next_tile_msb: u8,

	bg_shifter_pattern_lo: u16,
	bg_shifter_pattern_hi: u16,
	bg_shifter_attrib_lo: u16,
	bg_shifter_attrib_hi: u16,

    // foreground rendering
    sprite_shifter_lo: [u8; 8],
    sprite_shifter_hi: [u8; 8],
    // sprite_zero_hit_possible: bool,
    sprite_zero_being_rendered: bool,
}