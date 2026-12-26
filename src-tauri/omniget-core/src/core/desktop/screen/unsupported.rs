use super::{Cursor, Display, Pixels, Size};
use crate::core::desktop::types::DesktopError;

pub struct Grabber;

fn unsupported() -> DesktopError {
    DesktopError::UnsupportedPlatform("unsupported OS".into())
}

impl Grabber {
    pub fn new(_: &Display, _: (u32, u32)) -> Result<Self, DesktopError> {
        Err(unsupported())
    }

    pub fn grab(&mut self, _: &mut Pixels) -> Result<(), DesktopError> {
        Err(unsupported())
    }
}

pub fn displays() -> Result<Vec<Display>, DesktopError> {
    Err(unsupported())
}

pub fn cursor() -> Option<Cursor> {
    None
}

pub fn protected_desktop() -> bool {
    false
}

pub fn sizes(_: &Display) -> Result<Vec<Size>, DesktopError> {
    Err(unsupported())
}

pub struct Before;

impl Before {
    pub fn of(_: &Display) -> Result<Self, DesktopError> {
        Err(unsupported())
    }

    pub fn is_of(&self, _: &Display) -> bool {
        false
    }

    pub fn change(&self, _: Size) -> Result<(), DesktopError> {
        Err(unsupported())
    }

    pub fn restore(&self) {}
}
