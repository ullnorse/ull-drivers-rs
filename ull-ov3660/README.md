# ull-ov3660

`no_std` [embedded-hal-async] 1.0 SCCB driver for the OmniVision OV3660 3 MP
camera sensor, as fitted to many AI-Thinker ESP32-CAM boards.

- Chip ID check (`0x3660` at SCCB address `0x3C`), software reset, reference
  initialisation.
- JPEG, YUV422, RGB565 and greyscale output.
- QQVGA to QXGA (2048 x 1536) frame sizes, with 2x2 binning and the ISP scaler
  chosen per size.
- JPEG quality, brightness, contrast, saturation, AE target level, sharpness,
  de-noise, mirror, flip, colour bar and the PLL / pixel clock.
- Bus-agnostic: any `embedded_hal_async::i2c::I2c`. Host tests run on a mock bus.

The pixel bus (D0-D7, PCLK, HREF, VSYNC) and XVCLK belong to the capture
peripheral, not this driver.

## Usage

```rust,ignore
use ull_ov3660::{Config, FrameSize, Ov3660};

// XVCLK running and PWDN low for 20 ms (DS §2.4).
let mut camera = Ov3660::new(i2c);
camera.init(&mut delay, &Config { size: FrameSize::Svga, ..Config::DEFAULT }).await?;
camera.set_quality(10).await?;
```

## Sources

- OmniVision OV3660 datasheet, preliminary specification v1.3, 2011-05-13
  ("DS"): SCCB format (§6.2), power-up timing (§2.4), reset (§2.5), PLL
  (figure 2-7, table 2-9), register tables (chapter 7).
- [espressif/esp32-camera] `sensors/ov3660.c` and `ov3660_settings.h`
  (Apache-2.0; the driver itself is MIT, from `OpenMV`) for every value the DS
  does not document.

## UNVERIFIED

These come from esp32-camera and are not in the DS:

- `INIT`: the analog, AEC, AWB, CMX, gamma, lens-correction and DSP tuning
  table. Most `0x36xx`/`0x37xx` registers are reserved in the DS.
- The 4:3, 16:9 and 5:4 array windows and total sizes.
- `0x4514` and `0x4520` (undocumented timing registers).
- The JPEG writes to `0x3002`, `0x3006`, `0x471C`, and their non-JPEG
  restore values.
- The saturation colour matrices and the brightness step `0x10`.
- The raw-format PLL settings, tuned for a 16 MHz XVCLK. At 20 MHz their
  REFIN and VCO fall outside the DS ranges. The JPEG PLL is computed from
  `Config::xclk_hz` and stays inside them from 10 to 24 MHz (checked by a
  test).
- The 100 ms wait after a software reset (the DS asks for ~2 ms).

Seen on hardware, not in the DS: on an AI-Thinker ESP32-CAM, SCCB writes
NACK while the sensor streams at its reset-default PLL. The driver therefore
writes every mode change in software standby (`0x3008[6]`, DS §2.6.2) and
wakes the sensor last. `INIT` drops esp32-camera's mid-table wake. On the
same board 20 MHz XVCLK with the pixel pads at 4x drive drops the Wi-Fi link;
10 MHz with `set_output_drive(1)` keeps it.

The DS root-divider bit is `0x303D[2]`, but esp32-camera writes `0x40`. This
driver never sets either bit.

## Cancellation

| Method | Cancel-safe |
| --- | --- |
| `read_id`, `read_reg` | yes |
| `write_reg`, `set_quality`, `set_contrast`, `set_color_bar`, `set_output_drive` | yes |
| `init`, `set_pixel_format`, `set_frame_size`, `set_pll`, `set_brightness`, `set_saturation`, `set_ae_level`, `set_sharpness`, `set_denoise`, `set_mirror`, `set_flip`, `write_table` | no: call again after a drop |

[embedded-hal-async]: https://docs.rs/embedded-hal-async
[espressif/esp32-camera]: https://github.com/espressif/esp32-camera
