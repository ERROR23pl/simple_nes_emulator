mod background_rendering;
mod foreground_rendering;

use background_rendering::*;
use foreground_rendering::*;
use crate::{
    bit_operations::*, cartridge::Cartridge, ppu::{OamCandidates, OamCandidatesFull, PPU, RenderingHelpers, ppu_controls::PPUControlRegisters}, rendering::PixelBuffer
};

use log::warn;

impl PPU {
    // A convenient diagram of everything happening here and which I used a lot
    // can be found on `https://www.nesdev.org/w/images/default/4/4f/Ppu.svg`
    pub fn clock<P: PixelBuffer>(&mut self, screen: &mut P, cartridge: &mut Cartridge) {
        const CYCLE_NUMBER: u16 = 341;
        const SCANLINE_NUMBER: u16 = 262;

        // "Odd Frame" cycle skip
        if self.helpers.scanline == 0 && self.helpers.cycle == 0 {
            self.helpers.cycle = 1;
        }
        
        // -------------------- background rendering --------------------
        match (self.helpers.scanline, self.helpers.cycle) {
            // Effectively start of new frame, so clear vertical blank flag
            (261, 1) => { 
                self.ppu_controls.status.set_vertical_blank(false);
                self.ppu_controls.status.set_sprite_zero_hit(false);
                self.ppu_controls.status.set_sprite_overflow(false);
                
                self.helpers.sprite_shifter_lo = [0; 8];
                self.helpers.sprite_shifter_hi = [0; 8];
            },

            // 2..258 are all the cycles that happen on the screen.
            // 321..338 are 16 cycles before the next row starts, so that the PPU gets 
            // pre-loaded with first two tiles and can immedietely start rendering.
            (0..240 | 261, 2..258 | 321..338) => self.background_loading_cycle(cartridge),

            // At the end of the scanline for some unknown to me reason, NES does two additional reads
            (0..240 | 261, 338 | 340) => {
                const NAMETABLES_ADDRESS: u16 = 0x2000;
                const REMOVE_FINE_X_VALUE: u16 = 0x0FFF;

                let address = self.ppu_controls.vram_address.as_u16() & REMOVE_FINE_X_VALUE;

                self.helpers.bg_next_tile_id = self.read(
                    NAMETABLES_ADDRESS + address,
                    cartridge
                );
            },

            (261, 280..305) => {
                // Apparently this is the end of vertical blank period so we have to do that.
                // However, I'm not sure why we have to do this so many times?
                self.ppu_controls.transfer_address_y();
            },
            
            (0..240 | 261, _) => { /* nothing happens on the rest of the cycles */ },

            (240, _) => { /* post-render scanline - curiosly, nothing happen. */ },

            (241, 1) => {
                // Vertical blank bit tells the CPU when the PPU stops rendering.
                // We do that right after the post-render scanline.
                // ? I do wonder, why we don't do it on the scanline 240.
                self.ppu_controls.status.set_vertical_blank(true);

                // The CPU may want the PPU to emmit a non-maskable interupt when it's done rendering.
                // It does so, like all communication between the two, by setting a flag,
                // this time, in the control register.
                if self.ppu_controls.control.enable_nmi() {
                    self.helpers.nmi = true;
                }
            },

            (241..262, _) => { /* nothing happens for the rest of the scanlines */ },
            
            (SCANLINE_NUMBER.., _) => unreachable!("scanlines are only between >= -1 and max"),
        }    
        

        // -------------------- foreground rendering --------------------
        match (self.helpers.scanline, self.helpers.cycle) {
            (0.., 257) => self.establish_possible_sprites(),

            (0.., 340) => self.foreground_pixel(cartridge),

            _ => { /* nothing else happens for foreground */ }
        }

        self.render_pixel(screen);

        // Advance renderer - it never stops, it's relentless
        self.helpers.cycle += 1;

        if self.helpers.cycle >= CYCLE_NUMBER {
            self.helpers.cycle = 0;
            self.helpers.scanline += 1;

            if self.helpers.scanline == SCANLINE_NUMBER - 1 {
                self.helpers.frame_complete = true;
            }

            if self.helpers.scanline == SCANLINE_NUMBER {
                self.helpers.scanline = 0;
            }
        }
    }

    fn render_pixel<P: PixelBuffer>(&mut self, screen: &mut P) {
        // We only set the pixels when we're in visible cycles and scanlines.
        if !matches!(self.helpers.cycle, 1..=256) || !matches!(self.helpers.scanline, 0..240) { return; }

        // A flag in PPUMASK register can be flipped to disable rendering background.
        // If that's the case wer return 0th color of 0th pallette which is transparency.
        let (bg_color, bg_palette) = if self.ppu_controls.mask.render_background() {
            // Here is the first time we're actually using `fine_x`.
            // Normally, we would take the last (most significant) bit of the bit plane shifters (bit #15).
            // However, to allow the background to scroll smoothly, we subtract the `fine_x`
            // to instead read a bit to the left, effectively implementing scrolling with pixel precision.
            let fine_x_bit_offset = 15 - self.ppu_controls.fine_x;

            let pixel_b0: u8 = self.helpers.bg_shifter_pattern_lo.nth_bit(fine_x_bit_offset);
            let pixel_b1: u8 = self.helpers.bg_shifter_pattern_hi.nth_bit(fine_x_bit_offset);

            let bg_color = (pixel_b1 << 1) | pixel_b0;

            let bg_pal0: u8 = self.helpers.bg_shifter_attrib_lo.nth_bit(fine_x_bit_offset);
            let bg_pal1: u8 = self.helpers.bg_shifter_attrib_hi.nth_bit(fine_x_bit_offset);
            
            let bg_palette = (bg_pal1 << 1) | bg_pal0;

            (bg_color, bg_palette)
        } else {
            (0x00, 0x00)
        };

        // Now we have to find the same values for the sprites.
        let mut fg_color: u8 = 0x00;
        let mut fg_palette: u8 = 0x00;

        // Additionally, we have to figure out, whether the sprite wants to render on top or below background.
        let mut fg_priority: bool = true;

        let mut sprite_zero_being_rendered = false;

        if self.ppu_controls.mask.render_sprites() {
            // sprite_zero_being_rendered = false;
            
            for (i, sprite) in self.scanline_sprites_queue.as_ref().iter().enumerate() {
                // since `sprite.x` is updated every cycle, we know we started to render the sprite
                // as soon as it's equal to zero. If it's not, we're skipping it.
                if sprite.x != 0 { continue; }
                
                let fg_pixel_lo: u8 = self.helpers.sprite_shifter_lo[i as usize].nth_bit(7);
                let fg_pixel_hi: u8 = self.helpers.sprite_shifter_hi[i as usize].nth_bit(7);
                
                fg_color = (fg_pixel_hi << 1) | fg_pixel_lo;

                // We're interested in the first sprite that's actually visible.
                // If it's not, we're continuing the search.
                if fg_color == 0b00 { continue; };

                // There are 8 palletes - first 4 are for backgrounds and last 4 are for sprites.
                // This is why we add `0x04` to the pallete id which is only 2 bits.
                fg_palette = sprite.attribute.pallette() + 0x04;
                
                fg_priority = !sprite.attribute.behind_background();

                // When loading sprites into the `scanline_sprites_queue` we start by checking the sprite 0
                // IF we loaded it, it will be at position 0. The following boolean tells us if the sprite 0
                // is being renderend ASSUMING the first one is the sprite 0. We will check later
                // whether the assumption is true.
                sprite_zero_being_rendered = i == 0;

                // Once we find the first sprite that's visible, we stop searching.
                // This is what gives sprites earlier in OAM memory the priority over sprites later in OAM memory.
                break;
            }
        } 

        let (pixel, palette): (u8, u8) = match (bg_color, fg_color) {
            (0, 0) => (0, 0),
            (0, _) => (fg_color, fg_palette),
            (_, 0) => (bg_color, bg_palette),
            (_, _) => {
                let mask = self.ppu_controls.mask;


                // The following is a sprite zero hit logic following instructions from
                // https://www.nesdev.org/wiki/PPU_OAM#Sprite_0_hits
                if self.scanline_sprites_queue.sprite_zero_possible && sprite_zero_being_rendered {
                    self.ppu_controls.status.set_sprite_zero_hit(true);
                }
                
                // Unless:
                // "At x=0 to x=7 if the left-side clipping window is enabled (if bit 2 or bit 1 of PPUMASK is 0)."
                if self.helpers.cycle <= 8 && (!mask.render_background_left() || !mask.render_sprites_left()) {
                    self.ppu_controls.status.set_sprite_zero_hit(false);
                }
                
                // "At x=255, for an obscure reason related to the pixel pipeline."
                if self.helpers.cycle == 256 {
                    self.ppu_controls.status.set_sprite_zero_hit(false);
                }

                // Finally, render the proper pixel based on priority of the sprite.
                if fg_priority {
                    (fg_color, fg_palette)
                } else {
                    (bg_color, bg_palette)
                }
            }
        };

        // function combines the palette and color index to get the final color **value**
        let color = self.get_color_value_from_pallet_ram(palette, pixel);
        
        // And finally, the color (which itself is an index to a NES 64-wide pallette of RGB values)
        // is pushed to the pixel buffer.
        screen.set_pixel((self.helpers.cycle - 1) as usize, self.helpers.scanline as usize, color);
    }

    
}

impl RenderingHelpers {
    fn load_background_shifters(&mut self) {	
        // These 16-bit shifters are source for PPU to draw the pixels.
        // It takes the bits from right side (most significant bits) and
        // everytime it does so, it shifts them right.
        // Ignoring scrolling, it would take the last (15th) bit, however
        // `fine_x` can shift that to take any bit from 15th to 8th one.
        // This visually looks like background elements being shifted to left.

        // The shifters are 16 bits wide, so that it's possible to load new values into the lower bits.
        self.bg_shifter_pattern_lo = (self.bg_shifter_pattern_lo & 0xFF00) | self.bg_next_tile_lsb as u16;
        self.bg_shifter_pattern_hi = (self.bg_shifter_pattern_hi & 0xFF00) | self.bg_next_tile_msb as u16;

        // Even though the attribute bits are the same for all 8 pixels of the tile, it's easier to
        // keep them in shifters too becuase it's then just a matter of reading the same bit
        // from all four shifters. We inflate bits to full bytes by a simple 0 => 0x00 and 1 => 0xFF mapping.
        self.bg_shifter_attrib_lo  = (self.bg_shifter_attrib_lo & 0xFF00) | (if self.bg_next_tile_attrib.nth_bit::<u8>(0) == 1 { 0xFF } else { 0x00 });
        self.bg_shifter_attrib_hi  = (self.bg_shifter_attrib_hi & 0xFF00) | (if self.bg_next_tile_attrib.nth_bit::<u8>(1) == 1 { 0xFF } else { 0x00 });
    }

    // function is called every time we raed from the shifters.
    fn update_shifters(&mut self, ppu_controls: &PPUControlRegisters, scanline_sprite_queue: &mut OamCandidates) {
        if ppu_controls.mask.render_background() {
            self.bg_shifter_pattern_lo <<= 1;
            self.bg_shifter_pattern_hi <<= 1;

            self.bg_shifter_attrib_lo <<= 1;
            self.bg_shifter_attrib_hi <<= 1;
        }

        if ppu_controls.mask.render_sprites() && matches!(self.cycle, 1..258) {
            for (i, sprite) in scanline_sprite_queue.as_mut().into_iter().enumerate() {
                // The way we deal with sprites in sprites queue is that there are only copies of actual sprite data there.
                // This means we can modify their data without any losses. To simplify calculations, every pixel
                // we decrement `sprites.x`. When it reaches 0, it means it's time to start rendering it, and so
                // we start to shit its registers.
                if sprite.x > 0 {
                    sprite.x -= 1;
                } else {
                    self.sprite_shifter_hi[i as usize] <<= 1;
                    self.sprite_shifter_lo[i as usize] <<= 1;
                }
            }
        }
    }
}

impl PPUControlRegisters {
    fn increment_scroll_x(&mut self) {
        if !self.mask.render_background() && !self.mask.render_sprites() {
            return;
        }
        
        // A single name table is 32x30 tiles. As we increment horizontally
        // we may cross into a neighbouring nametable, or wrap around to
        // a neighbouring nametable
        match self.vram_address.coarse_x() {
            0..31 => {
                self.vram_address.set_coarse_x(self.vram_address.coarse_x() + 1);
            },

            31 => {
                // `coarse_x` is a 5-bit value, so we wrap around to 0.
                self.vram_address.set_coarse_x(0);

                // and "carry" the value by flipping the bit of nametable X.
                self.vram_address.set_nametable_x(!self.vram_address.nametable_x());
            },

            32.. => unreachable!("`coarse_x` is a 5-bit value, so it can't go that high."),
        }
    }

    pub fn increment_scroll_y(&mut self) {
        if !self.mask.render_background() && !self.mask.render_sprites() { return; }

        // If possible, just increment the fine y offset
        if self.vram_address.fine_y() < 7 {
            self.vram_address.set_fine_y(self.vram_address.fine_y() + 1);

            // if we can only increment `fine_y` then there's nothing else to do.
            return;
        }

        // If we have gone beyond the height of a row, we need to
        // increment the row, potentially wrapping into neighbouring
        // vertical nametables. Dont forget however, the bottom two rows
        // do not contain tile information. The `coarse_y` offset is used
        // to identify which row of the nametable we want, and the fine
        // y offset is the specific "scanline"

        // Reset fine y offset
        self.vram_address.set_fine_y(0);

        // Check if we need to swap vertical nametable targets
        match self.vram_address.coarse_y() { 
            0..29 => {
                // We're not at the attribute boundry, so just increment as normal.
                self.vram_address.set_coarse_y(self.vram_address.coarse_y() + 1);
            },

            29 => {
                // This is the last row of tile data before we enter into attribute memory.
                // We have to reset `course_y`
                self.vram_address.set_coarse_y(0);
                
                // ...and "carry" by flipping the nametable bit
                self.vram_address.set_nametable_y(!self.vram_address.nametable_y());
            },
            
            cy @ 30..=31 => {
                // I am almost certain this never happens, but just in case it does,
                // I'm gonna set it to 0. This could perhaps stem from a bug
                // or something weird I don't know about.
                self.vram_address.set_coarse_y(0);

                warn!("Somehow `course_y == {cy} and this should never happen.");
            },
            
            32.. => unreachable!("The value from `self.vram_address.coarse_y()` is a `B5` converted to u8 so it can't be `>=32`.")
        }
    }

    // The CPU can write to PPU's vram address. However, in order not to mess with rendering,
    // this write is delayed, by storing it in so-called `tram_address`.
    // This funciton is used for transferint the x values of that address
    // Note that fine x scrolling is **NOT** part of the "pointer"
    fn transfer_address_x(&mut self) {
        if self.mask.render_background() || self.mask.render_sprites() {
            self.vram_address.set_nametable_x(self.tram_address.nametable_x());
            self.vram_address.set_coarse_x(self.tram_address.coarse_x());
        }
    }
    
    // Similar to the function above, however not that this time the `fine_y` part of
    // the address **IS** the part of the "pointer" 
    fn transfer_address_y(&mut self) {
        if self.mask.render_background() || self.mask.render_sprites() {
            self.vram_address.set_fine_y(self.tram_address.fine_y());
            self.vram_address.set_nametable_y(self.tram_address.nametable_y());
            self.vram_address.set_coarse_y(self.tram_address.coarse_y());
        }
    }
}


