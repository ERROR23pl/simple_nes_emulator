use log::error;

use crate::mapper::Mapper;

pub struct Mapper002 {
    number_of_prg_banks: u8,
    bank_selected: u8,
}

impl Mapper002 {
    pub fn new() {
        todo!()
    }
}

impl Mapper for Mapper002 {
    fn map_cpu_read(&self, address: u16) -> u32 {
        todo!()        
    }

    fn map_cpu_write(&mut self, address: u16, data: u8) -> Option<u32> {
        if matches!(address, 0x8000..) {
            self.bank_selected = data & 0x0F;
        }

        return None;
    }

    fn map_ppu_read(&self, address: u16) -> u32 {
        match address {
            0x0000..0x2000 => address as u32,
            0x2000.. => unreachable!("This is not meant to be called with these addresses."),
        }
    }

    fn map_ppu_write(&mut self, address: u16, data: u8) -> Option<u32> {
        error!("Attempted to write to address {:04X}, but mapper 002 does is not able to handle writes.", address);

        return None;
    }

    fn mirroring(&self) -> Option<crate::cartridge::Mirroring> {
        todo!()
    }

    fn reset(&mut self) {
        self.bank_selected = self.number_of_prg_banks - 1;
    }
}