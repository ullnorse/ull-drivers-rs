mod io;

use core::marker::PhantomData;

use crate::types::{Address, DataWord, Error, Result, Status, check_crc};

const GENERAL_CALL_ADDRESS: u8 = 0x00;

const CMD_FETCH_DATA: u16 = 0xE000;
const CMD_ART: u16 = 0x2B32;
const CMD_BREAK: u16 = 0x3093;
const CMD_SOFT_RESET: u16 = 0x30A2;
const CMD_HEATER_ENABLE: u16 = 0x306D;
const CMD_HEATER_DISABLE: u16 = 0x3066;
const CMD_READ_STATUS: u16 = 0xF32D;
const CMD_CLEAR_STATUS: u16 = 0x3041;

const COMMAND_DELAY_MS: u32 = 1;

mod private {
    pub trait AcquisitionMode {}
}

/// Error returned when an acquisition mode transition fails, preserving the driver.
#[derive(Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct StateChangeError<DRIVER, BusError> {
    driver: DRIVER,
    error: Error<BusError>,
}

impl<DRIVER, BusError> StateChangeError<DRIVER, BusError> {
    fn new(driver: DRIVER, error: Error<BusError>) -> Self {
        Self { driver, error }
    }

    /// Returns the preserved driver instance.
    #[must_use]
    pub fn driver(&self) -> &DRIVER {
        &self.driver
    }

    /// Returns the underlying driver error.
    #[must_use]
    pub fn error(&self) -> &Error<BusError> {
        &self.error
    }

    /// Splits the error into the preserved driver and underlying error.
    #[must_use]
    pub fn into_parts(self) -> (DRIVER, Error<BusError>) {
        (self.driver, self.error)
    }
}

impl<DRIVER, BusError> core::fmt::Display for StateChangeError<DRIVER, BusError>
where
    BusError: core::fmt::Debug,
{
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "acquisition mode change failed: {}", self.error)
    }
}

impl<DRIVER, BusError> core::error::Error for StateChangeError<DRIVER, BusError>
where
    DRIVER: core::fmt::Debug,
    BusError: core::fmt::Debug,
    Error<BusError>: core::error::Error + 'static,
{
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        Some(&self.error)
    }
}

type StateChangeResult<NEXT, CURRENT, BusError> =
    core::result::Result<NEXT, StateChangeError<CURRENT, BusError>>;

/// Marker type for the default single-shot command mode.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct SingleShotMode;

/// Marker type for periodic acquisition mode.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct PeriodicMode;

impl private::AcquisitionMode for PeriodicMode {}

/// Marker type for ART acquisition mode.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct ArtMode;

impl private::AcquisitionMode for ArtMode {}

/// Sensirion SHT3x-DIS embedded-hal-async 1.0 I2C driver.
///
/// Most applications should start with [`Self::measure`] for one-shot readings
/// or [`Self::start_periodic_and_wait`] followed by `fetch` on the returned
/// periodic-mode driver.
///
/// Use the more specialized methods only when you need a specific tradeoff:
///
/// - [`Self::measure_raw`] if you want raw `u16` words or integer-only
///   conversion via [`crate::RawMeasurement::to_fixed_point`].
/// - [`Self::measure_temperature`] or [`Self::measure_temperature_millicelsius`]
///   if humidity is not needed and you want a shorter read transaction.
/// - `*_with_clock_stretching` variants only when the I2C controller supports
///   sensor-driven clock stretching.
/// - `_and_wait` configuration methods when you want the driver to enforce the
///   datasheet's required 1 ms command gap.
#[derive(Debug)]
pub struct Sht3x<I2C, MODE = SingleShotMode> {
    i2c: I2C,
    address: u8,
    _mode: PhantomData<MODE>,
}

impl<I2C> Sht3x<I2C> {
    /// Creates a driver using the default `0x44` address.
    #[must_use]
    pub const fn new(i2c: I2C) -> Self {
        Self::with_address(i2c, Address::DEFAULT)
    }

    /// Creates a driver using the selected 7-bit address.
    #[must_use]
    pub const fn with_address(i2c: I2C, address: Address) -> Self {
        Self {
            i2c,
            address: address.as_u8(),
            _mode: PhantomData,
        }
    }
}

impl<I2C, MODE> Sht3x<I2C, MODE> {
    fn into_mode<NEXT>(self) -> Sht3x<I2C, NEXT> {
        Sht3x {
            i2c: self.i2c,
            address: self.address,
            _mode: PhantomData,
        }
    }

    /// Returns the configured 7-bit I2C address.
    #[must_use]
    pub const fn address(&self) -> u8 {
        self.address
    }

    /// Releases the I2C bus.
    #[must_use]
    pub fn release(self) -> I2C {
        self.i2c
    }
}

impl<I2C> From<I2C> for Sht3x<I2C> {
    fn from(i2c: I2C) -> Self {
        Self::new(i2c)
    }
}

const fn heater_command(enabled: bool) -> u16 {
    if enabled {
        CMD_HEATER_ENABLE
    } else {
        CMD_HEATER_DISABLE
    }
}

fn parse_status<E>(data: [u8; 3]) -> Result<Status, E> {
    check_crc(DataWord::Status, data).map(Status)
}
