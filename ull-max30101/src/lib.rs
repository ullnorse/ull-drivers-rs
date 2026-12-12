#![no_std]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![doc = include_str!("../README.md")]

mod driver;
mod types;

pub use driver::Max30101;
pub use types::{
    AdcRange, AdcResolution, Address, AlmostFull, Config, DieTemperature, Error, FifoConfig,
    FifoRead, FifoStatus, InterruptEnable, InterruptStatus, Led, LedAmplitudes, Mode, PulseWidth,
    Result, Sample, SampleAveraging, SampleRate, Slots, Spo2Config,
};

#[cfg(test)]
mod tests;
