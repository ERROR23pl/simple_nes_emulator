use std::{io, path::PathBuf};

use crate::App;
use nes_backend::{cartridge::{Cartridge, UnimplementedMapperError}, file_loading::{FileDecodingError, INesFile}, nes::NES};
use rfd::FileDialog;
use thiserror::Error;

impl App {
    pub fn load_file_button(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("File", |ui| {
            let mut selected_rom_path = None;
            if ui.button("load ROM").clicked() {
                selected_rom_path = FileDialog::new()
                    .add_filter("text", &["ines", "nes"])
                    .set_directory("/")
                    .pick_file();
            }
            
            ui.menu_button("recent ROMs", |ui| {
                for (i, rom_path) in self.recent_roms.0.iter().enumerate() {
                    let title = rom_path.file_name().unwrap().to_str().unwrap();
                    ui.set_min_width(300.0);
                    if ui.button(format!("{}. {}", i+1, title)).clicked() {
                        selected_rom_path = Some(rom_path.clone());
                    }
                    ui.set_min_width(0.0);
                }
            });

            let Some(rom) = selected_rom_path else { return; };

            match self.load_rom(&rom) {
                Ok(nes) => {
                    self.nes = Some(nes);
                    let _ = self.recent_roms.push_without_duplicates(rom);
                },
                Err(error) => {
                    self.events.file_loading_error_modal = Some(error);
                },
            }
        });

        if let Some(error) = self.events.file_loading_error_modal.take() {
            egui::Modal::new(egui::Id::new("file_loading_error_modal")).show(ui.ctx(), |ui| {
                ui.label(format!("{}", error));
                if ui.button("Ok").clicked() {
                    self.events.file_loading_error_modal = None;
                }
            });
        }
    }

    
    pub fn load_rom(&mut self, path: &PathBuf) -> Result<NES, ROMLoadError> {
        let file = INesFile::try_new_from_path(path)?;
        let cart = Cartridge::try_from(&file)?;

        // todo: this is not meant to be done here.
        // todo: remove this and change the parameter to be &self instead of &mut self
        self.instructions = Some(cart.disassemble());

        let nes = nes_backend::nes::NES::new(cart);
        Ok(nes)
    }
}

#[derive(Debug, Error)]
pub enum ROMLoadError {
    #[error(transparent)]
    IO(#[from] io::Error),

    #[error(transparent)]
    FileDecoding(#[from] FileDecodingError),

    #[error(transparent)]
    UnimplementedMapper(#[from] UnimplementedMapperError),
}
