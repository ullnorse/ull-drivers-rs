//! Bring an OV2640 up for SVGA JPEG with a lower quantization scale.
//!
//! The capture side (XVCLK, the parallel bus, DMA) is the MCU's; this only
//! configures the sensor.

use embedded_hal_async::{delay::DelayNs, i2c::I2c};
use ull_ov2640::{Config, FrameSize, Level, Ov2640, PixelFormat};

#[allow(dead_code)]
async fn start<I2C: I2c, D: DelayNs>(
    i2c: I2C,
    delay: &mut D,
) -> ull_ov2640::Result<Ov2640<I2C>, I2C::Error> {
    let mut camera = Ov2640::new(i2c);
    let id = camera.read_id().await?;
    let _version = id.product_low;
    let config = Config {
        format: PixelFormat::Jpeg,
        size: FrameSize::Svga,
        quality: 10,
        ..Config::DEFAULT
    };
    camera.init(delay, &config).await?;
    camera.set_saturation(Level::Plus1).await?;
    Ok(camera)
}

fn main() {}
