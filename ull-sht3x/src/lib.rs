#![no_std]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![doc = include_str!("../README.md")]

mod driver;
mod types;

pub use driver::{ArtMode, PeriodicMode, Sht3x, SingleShotMode, StateChangeError};
pub use types::{
    Address, DataWord, Error, FixedPointMeasurement, Measurement, PeriodicRate, RawMeasurement,
    Repeatability, Result, Status, crc8,
};

#[cfg(test)]
mod tests;
