#![no_std]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![doc = include_str!("../README.md")]

mod driver;
mod types;

pub use driver::Ov2640;
pub use types::{
    BANK_SELECT, Bank, Clock, Config, Error, FrameSize, INIT, Level, MANUFACTURER_ID,
    PRODUCT_ID_HIGH, PixelFormat, RegWrite, Result, SensorId, SensorMode, WhiteBalance, Window,
    sensor_mode_writes, window_writes,
};

#[cfg(test)]
mod tests;
