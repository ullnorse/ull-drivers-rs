//! HAL-agnostic compile-checked raw and fixed-point SHT3x conversion example.

use embedded_hal_async::delay::DelayNs;
use embedded_hal_async::i2c::I2c;
use ull_sht3x::{FixedPointMeasurement, RawMeasurement, Repeatability, Sht3x};

#[allow(dead_code)]
async fn read_fixed_point_measurement<I2C, D>(
    sensor: &mut Sht3x<I2C>,
    delay: &mut D,
) -> ull_sht3x::Result<FixedPointMeasurement, I2C::Error>
where
    I2C: I2c,
    D: DelayNs,
{
    let raw = sensor.measure_raw(delay, Repeatability::High).await?;
    Ok(raw.to_fixed_point())
}

#[allow(dead_code)]
fn convert_saved_raw_sample(raw: RawMeasurement) -> FixedPointMeasurement {
    raw.to_fixed_point()
}

fn main() {}
