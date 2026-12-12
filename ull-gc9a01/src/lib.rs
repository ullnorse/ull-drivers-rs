#![no_std]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![doc = include_str!("../README.md")]

mod driver;
mod framebuffer;
mod types;

pub use crate::driver::Gc9a01;
pub use crate::framebuffer::Framebuffer;
pub use crate::types::{
    Area, ColorOrder, Config, Error, FRAME_LEN, HEIGHT, NoBacklight, Orientation, PIXEL_COUNT, Pin,
    Result, WIDTH, is_visible, madctl, rgb565, visible_span,
};

#[cfg(test)]
mod tests;
