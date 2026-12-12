//! HAL-agnostic compile-checked wake-on-motion configuration example.

use embedded_hal_async::delay::DelayNs;
use embedded_hal_async::i2c::I2c;
use ull_lis2dw12::{
    Config, FullScale, InterruptMode, InterruptPinConfig, InterruptPolarity, Lis2dw12,
    OperatingMode, OutputDataRate, WakeUpConfig,
};

/// Configures wake-on-motion on INT1 for a board that needs an active-low pin.
#[allow(dead_code)]
async fn arm_wake_on_motion<I2C, D>(i2c: I2C, delay: &mut D) -> ull_lis2dw12::Result<(), I2C::Error>
where
    I2C: I2c,
    D: DelayNs,
{
    let mut sensor = Lis2dw12::new(i2c);
    sensor.init(delay).await?;
    sensor
        .configure(&Config {
            odr: OutputDataRate::Hz25,
            mode: OperatingMode::LowPower,
            full_scale: FullScale::G2,
            ..Config::default()
        })
        .await?;
    sensor
        .set_interrupt_pin_config(&InterruptPinConfig {
            polarity: InterruptPolarity::ActiveLow,
            mode: InterruptMode::Latched,
            ..InterruptPinConfig::default()
        })
        .await?;
    // About 500 mg, held for two samples.
    let wake = WakeUpConfig::from_milli_g(FullScale::G2, 500, 2)
        .ok_or(ull_lis2dw12::Error::InvalidConfig)?;
    sensor.enable_wake_up_interrupt(&wake).await
}

fn main() {}
