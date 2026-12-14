mod io;

use crate::types::{ADDRESS, Bank, Clock, Config, FrameSize, PixelFormat};

/// OmniVision OV2640 embedded-hal-async 1.0 SCCB driver.
///
/// SCCB is I2C-compatible for single-register access: a write is
/// `[register, value]`, a read is a `[register]` write followed by a
/// separate one-byte read (the OV2640 does not honour a repeated start).
///
/// Start with [`Self::init`], which checks the sensor ID, soft-resets the
/// sensor and applies a [`Config`]. The driver remembers the format, size and
/// clock so [`Self::set_frame_size`] and [`Self::set_pixel_format`] can be
/// called on their own. It also caches the selected register bank, so
/// consecutive writes to one bank cost one bus transaction each.
///
/// The parallel pixel bus (D0-D7, PCLK, HREF, VSYNC) and the XVCLK input are
/// not this driver's job: they belong to the capture peripheral.
#[derive(Debug)]
pub struct Ov2640<I2C> {
    i2c: I2C,
    bank: Option<Bank>,
    format: PixelFormat,
    size: FrameSize,
    clock: Option<Clock>,
    /// SDE enable bits written at `BPADDR` 0 (AN 11.2-11.4).
    sde: u8,
}

impl<I2C> Ov2640<I2C> {
    /// Creates a driver at the fixed `0x30` address. No bus traffic.
    #[must_use]
    pub const fn new(i2c: I2C) -> Self {
        let config = Config::DEFAULT;
        Self {
            i2c,
            bank: None,
            format: config.format,
            size: config.size,
            clock: config.clock,
            sde: 0,
        }
    }

    /// The 7-bit SCCB address, `0x30`.
    #[must_use]
    pub const fn address(&self) -> u8 {
        ADDRESS
    }

    /// The output format last applied.
    #[must_use]
    pub const fn pixel_format(&self) -> PixelFormat {
        self.format
    }

    /// The output size last applied.
    #[must_use]
    pub const fn frame_size(&self) -> FrameSize {
        self.size
    }

    /// The clocks last applied.
    #[must_use]
    pub const fn clock(&self) -> Clock {
        match self.clock {
            Some(clock) => clock,
            None => Clock::default_for(self.format, self.size.sensor_mode()),
        }
    }

    /// Releases the underlying bus.
    #[must_use]
    pub fn release(self) -> I2C {
        self.i2c
    }
}
