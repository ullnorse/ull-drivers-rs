#![no_std]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![doc = include_str!("../README.md")]

mod driver;
mod framebuffer;
mod types;

pub use crate::driver::Ssd1681;
pub use crate::framebuffer::Framebuffer;
pub use crate::types::{
    BYTES_PER_ROW, Color, Config, DeepSleepMode, Error, FRAME_LEN, FULL_REFRESH_TYPICAL_MS, HEIGHT,
    Orientation, PARTIAL_REFRESH_TYPICAL_MS, PARTIALS_BEFORE_FULL, Pin, Result, WIDTH,
};

#[cfg(test)]
mod tests;
