//! HAL-agnostic compile-checked single-shot SHT4x measurement example.

use embedded_hal_async::{delay::DelayNs, i2c::I2c};
use ull_sht4x::{FixedPointMeasurement, Repeatability, Sht4x};

#[allow(dead_code)]
async fn read_single_measurement<I2C, D>(
    i2c: I2C,
    delay: &mut D,
) -> ull_sht4x::Result<FixedPointMeasurement, I2C::Error>
where
    I2C: I2c,
    D: DelayNs,
{
    let mut sensor = Sht4x::new(i2c);
    sensor.soft_reset(delay).await?;
    Ok(sensor
        .measure_raw(delay, Repeatability::High)
        .await?
        .to_fixed_point())
}

fn main() {}
