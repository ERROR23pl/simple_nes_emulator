pub mod mapper000;
pub mod mapper002;

use crate::{cartridge::Mirroring, mapper::mapper000::Mapper000};

pub trait Mapper {
    fn map_cpu_read(&self, address: u16) -> u32;
    fn map_cpu_write(&mut self, address: u16, data: u8) -> Option<u32>;
    fn map_ppu_read(&self, address: u16) -> u32;
    fn map_ppu_write(&mut self, address: u16, data: u8) -> Option<u32>;

    /// `None` means it's determined by the iNES file and doesn't change during the program runtime.
    fn mirroring(&self) -> Option<Mirroring>;
    fn reset(&mut self);
}

impl Default for Box<dyn Mapper> {
    fn default() -> Self {
        Box::new(Mapper000::default())
    }
}