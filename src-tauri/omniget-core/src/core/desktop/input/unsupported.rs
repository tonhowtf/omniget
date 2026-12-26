use super::{Button, Key, Place};
use crate::core::desktop::types::DesktopError;

pub struct Backend;

impl Backend {
    pub fn new() -> Result<Self, DesktopError> {
        Err(DesktopError::UnsupportedPlatform("unsupported OS".into()))
    }

    pub fn move_to(&mut self, _: f64, _: f64, _: Option<Button>) -> Result<(), DesktopError> {
        Ok(())
    }

    pub fn button(&mut self, _: Button, _: bool) -> Result<(), DesktopError> {
        Ok(())
    }

    pub fn wheel(&mut self, _: f64, _: f64) -> Result<(), DesktopError> {
        Ok(())
    }

    pub fn place_of(&self, _: char) -> Option<Place> {
        None
    }

    pub fn key(&mut self, _: Key, _: bool) -> Result<(), DesktopError> {
        Ok(())
    }

    pub fn text(&mut self, _: &str) -> Result<(), DesktopError> {
        Ok(())
    }
}
