use embedded_hal_async::delay::DelayNs;
use ull_bmp580::{Bmp580, Config, FixedPointMeasurement};

#[allow(dead_code)]
async fn read_forced<I2C, D>(
    i2c: I2C,
    delay: &mut D,
) -> Result<FixedPointMeasurement, ull_bmp580::Error<I2C::Error>>
where
    I2C: embedded_hal_async::i2c::I2c,
    D: DelayNs,
{
    let mut sensor = Bmp580::new(i2c);
    sensor.init(delay).await?;
    sensor.configure(delay, &Config::default()).await?;
    Ok(sensor.measure_forced(delay).await?.to_fixed_point())
}

fn main() {}
