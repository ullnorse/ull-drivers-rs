# ull-ov2640

`no_std` Rust driver for the OmniVision OV2640 2-megapixel camera sensor,
configured over SCCB with the `embedded-hal-async` 1.0 I2C traits.

The driver sets the sensor up; it does not move pixels. The parallel bus
(D0-D7, PCLK, HREF, VSYNC) and the XVCLK input belong to the MCU's capture
peripheral (for example ESP32 I2S camera mode or an STM32 DCMI).

## Features

- Sensor ID check, soft reset, OmniVision reference initialisation
- JPEG, RGB565 and YUV422 output
- Frame sizes from QQVGA (160×120) to UXGA (1600×1200); up to SVGA the DSP
  scales the 800×600 read-out, above it the 1600×1200 read-out
- JPEG quality, brightness, contrast, saturation, white balance, mirror,
  flip, colour bar test pattern, soft standby
- Clock prescalers (`CLKRC` and the DVP pixel clock divider)
- Raw register access by bank and a register-table writer
- `no_std`, async, optional `defmt`

## Installation

```toml
[dependencies]
ull-ov2640 = "0.1.0"
```

## Usage

```rust,no_run
use embedded_hal_async::{delay::DelayNs, i2c::I2c};
use ull_ov2640::{Config, FrameSize, Ov2640, PixelFormat};

async fn start_camera<I2C, D>(i2c: I2C, delay: &mut D) -> ull_ov2640::Result<Ov2640<I2C>, I2C::Error>
where
    I2C: I2c,
    D: DelayNs,
{
    // XVCLK must already run, and PWDN must be low.
    let mut camera = Ov2640::new(i2c);
    let config = Config { format: PixelFormat::Jpeg, size: FrameSize::Svga, quality: 10, ..Config::DEFAULT };
    camera.init(delay, &config).await?;
    Ok(camera)
}
```

## Sources

Every register table cites one of:

- **DS**: OV2640 datasheet v1.6 (2006-02-28). Table 12 is the DSP bank,
  Table 13 the sensor bank, Table 7 the timing.
- **AN**: OV2640 Camera Module Software Application Notes rev 1.04
  (2008-01-11). §11 covers the functions, §13 the reference settings.

Most writes in OmniVision's reference tables go to registers that both
documents call reserved. They are copied unchanged. Values found in neither
document carry an `UNVERIFIED` note in the source:

- the JPEG register set (AN has no JPEG table; the values come from
  espressif/esp32-camera)
- the default clocks for a 20 MHz XVCLK
- the `REG04[4]` companion bit for flip
- `CTRL2 = 0x3D` in the UXGA read-out
- the 0..=63 quality range
- combining the SDE enable bits

The CIF read-out is not used, because DS gives `COM7[6:4] = 001` for it and
reference code uses `010`. Sizes up to SVGA come from the SVGA read-out
instead.

## Timing And Hardware Notes

- SCCB runs at up to 400 kHz (DS Table 9). XVCLK must be 6 to 24 MHz
  (DS Table 8).
- After a soft reset the driver waits 1 ms (DS Table 7). After a read-out or
  format change it waits 10 ms, as esp32-camera does; DS gives under 1 ms.
- Register reads are a register write followed by a separate read. The OV2640
  does not take a repeated start.
- The driver caches the selected bank (`0xFF`). Anything else that writes
  `0xFF` behind its back must go through `write_table`, which keeps the cache
  in step.

## Optional Features

- `defmt`: derives `defmt::Format` for public data and error types.

## Cancellation

Dropping a call partway leaves the sensor in a state somewhere between the
old and new settings. No background work runs.

| Method | Dropped partway |
|---|---|
| `init`, `set_pixel_format`, `set_frame_size`, `set_clock` | DSP may stay bypassed or half configured; call again |
| `set_brightness`, `set_contrast`, `set_saturation`, `set_white_balance`, `write_table` | some values written; call again |
| `read_id`, `read_reg`, `write_reg`, `set_quality`, `set_mirror`, `set_flip`, `set_color_bar`, `set_standby` | single access, nothing to clean up |
