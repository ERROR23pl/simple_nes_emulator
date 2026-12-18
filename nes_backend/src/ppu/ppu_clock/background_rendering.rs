use super::*;

const NAMETABLE_ADDRESS_OFFSET: u16 = 0x2000;

impl PPU {
    // this function is responsible for loading data for background rendering
    // It works in 8-cycle periods during the visible cycles, as well as at the end of the scanline
    pub fn background_loading_cycle(&mut self, cartridge: &mut Cartridge) {
        self.helpers.update_shifters(&self.ppu_controls, &mut self.scanline_sprites_queue);
        
        // We do `self.helpers.cycle - 1` because we have to skip the first 0th cycle because that's just how NES is.
        match (self.helpers.cycle - 1) % 8 {
            0 => {
                self.helpers.load_background_shifters();

                // For some god forsaken reason, the NES stores `fine_x` with this, which is completely unreleted
                // to the vram_address and I have no idea why it's done that way.
                const REMOVE_FINE_X_MASK: u16 = 0x0FFF;

                // The first thing we need to load is the tile id which conveniently just lives
                // in the address provided by PPU's internal `vram_address` register.
                let tile_id_address = self.ppu_controls.vram_address.as_u16() & REMOVE_FINE_X_MASK;

                self.helpers.bg_next_tile_id = self.read(
                    NAMETABLE_ADDRESS_OFFSET + tile_id_address,
                    cartridge
                );
            },

            2 => {
                // The next thing we have to do is fetch the next tile attribute.
                // Sprites have a number of attributes, but background tiles only have one - color pallette.
                // So we're basically loading up next tile's pallatte.

                const ATTRIBUTE_MEMORY_OFFSET: u16 = 32 * 30;
                const NAMETABLE_SIZE: u16 = 1024;

                let (_, nametable_y, nametable_x, coarse_y, coarse_x) = &self.ppu_controls.vram_address.dissolve_u16();

                // To read the attribute memory, we first have to know what nametable we're in.
                // We combine `nametable_x` and `nametable_y` in a simple x + y * width fashion, where width is just 2.
                // Then we're multiplying by `NAMETABLE_SIZE` to scale it properly.
                let nametable_offset = (nametable_x + 2 * nametable_y) * NAMETABLE_SIZE;
                
                // Next we need to calculate the correct attribute byte.
                // `(coarse_x, course_y)` is a coordinate of the tile we're working on in tile space.
                // However, we have to remember that each attribute byte is responsible for a aregion 4 times wider.
                // That's why we discard last two bytes (effectively dividing by 4, ignoring remainders) to get
                // proper attribute offset. Then we just have to multiply the Y component by the width of the row.
                // Nametable is 32 bytes long, so regions being 4 times smaller, it's made of 8 attribute regions.
                const REGION_WIDTH: u16 = 8;
                let attribute_offset = (coarse_x >> 2) + (coarse_y >> 2) * REGION_WIDTH;

                let attribute_byte = self.read(
                    NAMETABLE_ADDRESS_OFFSET +
                    ATTRIBUTE_MEMORY_OFFSET +
                    nametable_offset +
                    attribute_offset,
                    cartridge
                );

                // We have fetched a proper attribute byte, but we're still not done.
                // An index into pallette is just 2 bits, which means that a single attribute byte
                // can actually hold 4 indexes into pallettes. This means we can divide the region
                // of nametable which this attribute byte is responsible into 4 equal subregions.
                //
                // +----+----+
                // | TL | TR |
                // +----+----+ 
                // | BL | BR |
                // +----+----+
                //
                // Since the original region was 4x4, each subregion is 2x2 tiles big.
                //
                // The last thing we have to determine is which subregion we're in. This can be done
                // relatively simply, be checking the `course_x` and `coarse_y` coordinates.
                // Again, the whole nametable is divided into regions which are 4x4 tiles.
                // This means we can check the remainder of both coordinates after dividing by 4.
                // If it's 0 or 1, it's the top / left subregion.
                // If it's 2 or 3, it's a bottom / right subregion.
                //
                // The attribute byte itself is assembled thus: BR(76) BL(54) TR(32) TL(10)
                
                enum Horizontal { T, B }
                enum Vertical { L, R }
                use Horizontal::*;
                use Vertical::*;

                let vertical   = if coarse_y % 4 < 2 { T } else { B };
                let horizontal = if coarse_x % 4 < 2 { L } else { R };

                // To get to the bits we're interested in, we're gonna shift them to the start of the byte...
                let shifted_attribute_byte = attribute_byte >> match (vertical, horizontal) {
                    (T, L) => 0,
                    (T, R) => 2,
                    (B, L) => 4,
                    (B, R) => 6,
                };

                // ... and lastly, we will mask everything except the last two bits.
                self.helpers.bg_next_tile_attrib = shifted_attribute_byte & 0b0011;
            },

            c @ 4 | c @ 6 => {
                // In the first cycle, we loaded next tile id. Now, we're gonna use that tile id
                // to load the actual data from the pattern memory.
                let msb = c == 4;

                // Pattern memory contains 512 tiles, meaning it would theoretically need 9 bits to address.
                // That's why we use PPUCTRL register to control which side of the pattern memory (left or right)
                // the background rendering uses and it determines the first bit of the address. The second
                // pallette starts 4KB further than the first, that's where the offset comes from.
                let pattern_table_offset = if self.ppu_controls.control.pattern_background() { 4 * 1024 } else { 0 };

                // A single tile is 16 bytes in memory. The tile ID is the offset from the start of the memory
                // counting in tiles, so we multiply this by the 16 bytes to get the proper offset in the pattern memory.
                let tile_offset = self.helpers.bg_next_tile_id as u16 * 16;

                // Finally, the `fine_y` value in the `vram_address` tells us which row of the sprite we're currently drawing.
                // The tiled is stored row after row where 1 row is 1 byte long, so it's just a matter of offsetting by `fine_y`
                let scroll_offset = self.ppu_controls.vram_address.fine_y() as u16;

                // At cycle 4, we're reading least significant bit plane (LSB) which is precisely at the location
                // we have calculated, which needs no more offsets. However, at cycle 6 we're reading
                // most significant bit plane (MSB) which is located 8 bytes further along the pattern memory.
                let msb_offset = if msb { 8 } else { 0 };

                // Here, we're preparing the next 8 pixels in the `bg_next_tile_lsb`.
                // When the current 8-cycle long process finishes, it will be loaded into the shift registers.
                let bit_plane_row = self.read(
                    pattern_table_offset +
                    tile_offset +
                    scroll_offset +
                    msb_offset,
                    cartridge
                );

                if msb {
                    self.helpers.bg_next_tile_msb = bit_plane_row;
                } else {
                    self.helpers.bg_next_tile_lsb = bit_plane_row;
                }
            },
            
            7 => {
                // At this point, we're done for this period. We need to increment the pointer horizontally.
                self.ppu_controls.increment_scroll_x();
            },

            1 | 3 | 5 => { /* on these cycles we do nothing */ },

            8.. => unreachable!("Result of modulo 8 is always in `0..=7`"),
        }

        // At this point, we're done with rendering the scanline.
        // We'll still have to load some stuff for the next one, but we're going to increment scroll y now.
        if self.helpers.cycle == 256 {
            self.ppu_controls.increment_scroll_y();
        }

        if self.helpers.cycle == 257 {
            self.helpers.load_background_shifters();
            self.ppu_controls.transfer_address_x();
        }
    }
}