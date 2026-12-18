use super::*;


impl PPU {
    pub fn establish_possible_sprites(&mut self) {
        self.scanline_sprites_queue.reset();

        for (i, sprite) in self.oam.get_entries().iter().enumerate() {
            let difference = self.helpers.scanline as i16 - sprite.y as i16;
            
            let sprite_height = self.ppu_controls.control.sprite_size().height() as i16; 
            
            if difference >= 0 && difference < sprite_height {
                match self.scanline_sprites_queue.push(*sprite) {
                    Ok(()) => if i == 0 { self.scanline_sprites_queue.sprite_zero_possible = true; },
                    Err(OamCandidatesFull) => {
                        self.ppu_controls.status.set_sprite_overflow(true);
                        break;
                    }
                }
            }
        }
    }

    pub fn foreground_pixel(&mut self, cartridge: &mut Cartridge) {
        for (i, sprite) in self.scanline_sprites_queue.as_ref().iter().enumerate() {
            let sprite_size = self.ppu_controls.control.sprite_size();
            let vertical_flip = sprite.attribute.vertical_flip();
            
            use crate::ppu::ppu_controls::SpriteSize as S;

            let sprite_pattern_addr_lo: u16 = match (sprite_size, vertical_flip) {
                (S::Normal, _) => {
                    // As in background, the sprites can technically read from both sides of the pattern table memory.
                    // However since it requires 9 bits, the first bit (which decides if we read from left or right
                    // side of the memory) is decided in the PPUCTRL regitser. If we read from the right pattern table
                    // we offset by the size of one side of the pattern table memory which is 4KB.
                    let pattern_table_offset = self.ppu_controls.control.sprite_pattern_table() as u16 * 4 * 1024;
                    
                    // Sprite id is an index to the pattern table side.
                    // Each tile is 16 bytes long so we multiply accordingly.
                    let sprite_offset = sprite.id as u16 * 16;

                    // Finally we have to know which row of the tile we're rendering.
                    // Tiles are stored row by row where each row is 1 byte.
                    // So we see the difference between the *top* of the sprite which is `sprite.y` number
                    // and the current scanline we're on.
                    let mut row_offset = self.helpers.scanline as u16 - sprite.y as u16;

                    // If we're supposed to flip the tile vertically, the way to do it is
                    // to actually read the tile from the bottom to the top.
                    // In order to do that we calculate the difference as usual, BUT
                    // we subtract the result from 7 (since there are 8 rows in a tile).
                    if vertical_flip {
                        row_offset = 7 - row_offset;
                    }

                    // Finally we combine all the offsets to get the proper address
                    pattern_table_offset + sprite_offset + row_offset
                },
                
                (S::Large, false) => {
                    // In the 8 x 16 mode, things work a bit differently.
                    // We still have to chose the tile from pattern memory, but this time,
                    // it's the lowest significant bit of the id that chooses that.
                    // This is because in this mode, we have effectively half the amount of sprites
                    // and so we only need 8 bits to address the *whole* pattern memory.
                    let pattern_table_offset = sprite.id.nth_bit::<u16>(0) * 4 * 1024;
                    
                    // It is important now that we know that we know if we're rendering top or bottom of the
                    // 8 x 16 sprite, because depending on that we have to modify the next offset.
                    let reading_top_offset = if (self.helpers.scanline as u16) - (sprite.y as u16)  < 8 { 0 } else { 1 };
                    
                    // As explained previously, but this time we mask the last bit of the id
                    // with 0, effectively ignoring it. From the previous line, we know this bit is
                    // actually used to pick the pattern table, so we can't be using it to offset the actual sprite.
                    // Finally we use the previous `reading_top_offset` to determine if we should shift by one in tiles.
                    let sprite_offset = (sprite.id & 0xFE + reading_top_offset) as u16 * 16;

                    // again, very similar to the 8x8 case, except we add `% 8` so that if we're reading the bottom
                    // part, we only care about the offset from the start of that bottom tile and not the top one.
                    // ! It was originally `<< 3` instead of `% 8`. I think it should work the same
                    // todo: test some games like "Super Mario Bros. 2" to check if big sprites actually work.
                    let row_offset = (self.helpers.scanline as u16 - sprite.y as u16) % 8;

                    pattern_table_offset + sprite_offset + row_offset
                },

                (S::Large, true) => {
                    // the same as above
                    let pattern_table_offset = sprite.id.nth_bit::<u16>(0) * 4 * 1024;

                    // except, because we're flipping vertically, we have to first read the bottome tile
                    // so I flipped the condition.
                    let reading_top_offset = if (self.helpers.scanline as u16) - (sprite.y as u16)  >= 8 { 0 } else { 1 };

                    // this is the same
                    let sprite_offset = (sprite.id & 0xFE + reading_top_offset) as u16 * 16;
                    let row_offset = (self.helpers.scanline as u16 - sprite.y as u16) % 8;
                    
                    // and here, just like in the 8 x 8 case, we have to subtract this offset from seven
                    // to flip individual rows vertically.
                    let row_offset = 7 - row_offset;

                    pattern_table_offset + sprite_offset + row_offset
                },
            };

            // The MSB, as always, is just 8 bytes further down the pattern memory.
            let sprite_pattern_addr_hi = sprite_pattern_addr_lo + 8;

            let mut sprite_pattern_bits_lo = self.read(sprite_pattern_addr_lo, cartridge);
            let mut sprite_pattern_bits_hi = self.read(sprite_pattern_addr_hi, cartridge);

            if sprite.attribute.horizontal_flip() {
                sprite_pattern_bits_lo = flip_byte(sprite_pattern_bits_lo);
                sprite_pattern_bits_hi = flip_byte(sprite_pattern_bits_hi);
            }
            
            self.helpers.sprite_shifter_lo[i as usize] = sprite_pattern_bits_lo;
            self.helpers.sprite_shifter_hi[i as usize] = sprite_pattern_bits_hi;
        }
    }
}