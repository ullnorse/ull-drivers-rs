//! HAL-agnostic compile-checked alert configuration and clear-before-sleep example.

use embedded_hal_async::i2c::I2c;
use ull_max17048::{Max17048, VoltageAlert};

#[allow(dead_code)]
async fn configure_and_clear<I2C>(i2c: I2C) -> ull_max17048::Result<(), I2C::Error>
where
    I2C: I2c,
{
    let mut gauge = Max17048::new(i2c);
    gauge.set_low_soc_threshold(10).await?;
    gauge
        .set_voltage_alert(VoltageAlert {
            min_mv: 3300,
            max_mv: 4300,
        })
        .await?;
    let _pending = gauge.clear_alert().await?;
    Ok(())
}

fn main() {}
