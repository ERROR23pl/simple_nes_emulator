#[derive(Default)]
pub struct PalletteMemory {
    memory: [u8; 32]
}

impl PalletteMemory {
    pub fn write(&mut self, address: u16, data: u8) {
        let mapped_address = self.map_address(address);
        self.memory[mapped_address] = data;
    }

    pub fn read(&self, address: u16) -> u8 {
        let mapped_address = self.map_address(address);
        self.memory[mapped_address]
    }

    fn map_address(&self, address: u16) -> usize {
        // We start with an address that's in 0x3F00..0x4000 range.

        // However there are only 8 pallettes with 4 colors each. Each color is 1 byte so
        // all in all there's only 32 actuall adresses. The rest are mirrors.
        // Conveniently, that's 2^5, which means we can just mask the lowest 5 bits
        // to get a number from 0..=31 to get an address withing the range.

        let mirrored_address = address as usize & 0b0001_1111;
        debug_assert!(matches!(mirrored_address, 0..=31));
        
        // There is however, additional mirroring inside this range.
        // First four pallettes are designated to background.
        // Last four pallettes are designated to foregrand.
        // And it just so happens that the 0th color of the n-th foreground pallette
        // is from software's perspective the same (AKA mirrored)
        // as the 0th color of the n-th backround pallette
        let is_color_zero = mirrored_address % 4 == 0;
        let is_background_pallette = mirrored_address >= 0x0010;
        
        if is_color_zero && is_background_pallette {
            // The mirroring is done via offsetting 16 bytes off the foreground
            // address to point it into the coressponding background pallette
            mirrored_address - 16
        } else {
            mirrored_address
        }
    }
}
