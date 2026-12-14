#![no_std]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![doc = include_str!("../README.md")]

mod driver;
mod types;

pub use driver::Ov3660;
pub use types::{
    ADDRESS, CHIP_ID, Config, Error, FrameSize, INIT, PixelFormat, Pll, RegWrite, Result,
};

#[cfg(test)]
mod tests;
