# ull-gc9a01

`no_std` Rust driver for the GalaxyCore GC9A01 controller on 1.28 inch
240x240 round IPS TFT modules (written for the lcdwiki MSP1281 V1.0 module),
using `embedded-hal-async` 1.0, with optional `embedded-graphics-core`
support.

## Transport

4-wire SPI, write only, 8-bit, D/C on a separate pin (datasheet 4.5.2,
p.48). The datasheet's minimum write clock cycle is 10 ns (Table 48, p.190).
The driver takes:

- an `embedded_hal_async::spi::SpiDevice` (chip select is the `SpiDevice`'s job)
- `OutputPin` for D/C and RST
- `DelayNs`
- optionally an `OutputPin` for the backlight (BLK, high = on), added with
  `with_backlight`; without it the type is `NoBacklight`

The driver has no MCU or HAL code. The same code runs on any chip whose HAL
provides these traits; only the platform crate that builds the SPI device and
pins differs. For a blocking HAL bus, wrap it in
`embassy_embedded_hal::adapter::BlockingAsync` and drive calls with
`embassy_futures::block_on`.

## Installation

```toml
[dependencies]
ull-gc9a01 = "0.1.0"
```

## Usage

```rust,no_run
use ull_gc9a01::{Area, Gc9a01, rgb565};

async fn show<SPI, DC, RST, DELAY, BL>(
    spi: SPI,
    dc: DC,
    rst: RST,
    delay: DELAY,
    backlight: BL,
) -> Result<(), ull_gc9a01::Error<SPI::Error>>
where
    SPI: embedded_hal_async::spi::SpiDevice,
    DC: embedded_hal::digital::OutputPin,
    RST: embedded_hal::digital::OutputPin,
    DELAY: embedded_hal_async::delay::DelayNs,
    BL: embedded_hal::digital::OutputPin,
{
    let mut display = Gc9a01::new(spi, dc, rst, delay).with_backlight(backlight);
    display.init().await?;
    display.clear(0x0000).await?;
    display.set_backlight(true)?;

    let square = Area::new(90, 90, 60, 60).unwrap();
    display.fill_rect(square, rgb565(255, 128, 0)).await?;
    Ok(())
}
```

`examples/clock_face.rs` draws a clock face with `embedded-graphics` into a
full-frame `Framebuffer` and flushes it.

## API

- `init`: hardware reset, the module maker's init sequence, Sleep Out, Display ON
- `set_address_window`, `write_pixels`, `write_pixel_bytes`, `draw_pixels`,
  `fill_rect`, `clear`, `set_pixel`, `flush`
- `set_orientation` (MADCTL), `set_inversion`, `display_on` / `display_off`,
  `sleep_in` / `sleep_out`, `set_backlight`, `hardware_reset`
- `write_command`: raw command escape hatch
- `Config`: rotation, colour order and inversion applied by `init`; the
  default sends the vendor bytes unchanged
- `Area`, `madctl`, `rgb565`, `is_visible`, `visible_span`: pure helpers

## Pixel format

RGB565, two bytes per pixel, high byte first (`RRRRRGGG GGGBBBBB`,
datasheet Figure 45, p.49). `write_pixels` packs pixels into 512-byte chunks
and sends one SPI write per chunk; `write_pixel_bytes` and `flush` send the
whole buffer as one write. Chip select may go high between chunks: the
controller continues a memory write after a CS pause and only a new command
ends it (4.1.12, p.35; 6.2.13, p.115).

## Round panel

The frame memory is 240x240 but the glass is a circle of diameter 240: the
corners are never visible. `is_visible(x, y)` returns whether a pixel's
centre lies inside that circle, and `visible_span(y)` gives the first and
last visible column of a row, for drawing only what can be seen. Both use
integer arithmetic.

## Framebuffer and embedded-graphics

`Framebuffer` wraps a caller-owned `&mut [u8]` for one `Area`, in display
coordinates. A full frame is 115 200 bytes (`FRAME_LEN`); on smaller targets,
draw the frame as strips with one buffer and `set_area`. Drawing never
touches the bus; `flush` sends it.

Enable the `graphics` feature to implement `DrawTarget<Color = Rgb565>` on
`Framebuffer`:

```toml
ull-gc9a01 = { version = "0.1.0", features = ["graphics"] }
```

`Framebuffer` implements `Dimensions` with its area as the bounding box, not
`OriginDimensions`, because a strip does not start at the origin.
`DrawTarget` is synchronous and the bus is async, and a full 240x240 RGB565
frame is 115 200 bytes (unlike `ull-ssd1306`, whose 1 KB OLED buffer lives
inside `BufferedGraphicsMode`), so `Gc9a01` keeps the buffer external in
`Framebuffer`: drawing goes to memory and `flush` performs the SPI write.

## Features

- `graphics`: `embedded-graphics-core` `DrawTarget` for `Framebuffer`
- `defmt`: `defmt::Format` for the public types

## Sources and timing

Command and timing doc comments cite the GC9A01 Datasheet V1.0 Preliminary
(LCD-DST-3014, REV 1.0), by section and page footer. The init sequence is the
module maker's (lcdwiki MSP1281 V1.0 sample code, `lcd.c`, `LCD_Init`); most
of its registers are not described in the datasheet.

| Step | Wait | Source |
|---|---|---|
| RST low | 20 ms | module maker's `LCD_RESET`; datasheet only asks for more than 10 us (Figure 20, p.33) |
| after RST high | 20 ms | module maker's `LCD_RESET`; the datasheet gives no value |
| after Sleep Out (`0x11`) | 120 ms | 5 ms before the next command, 120 ms before Sleep In (p.103) |
| after Sleep In (`0x10`) | 120 ms | entering sleep takes 120 ms (p.102) |
| after Display ON (`0x29`) | none | module maker's init has none |

Rotation directions follow the module maker's `LCD_direction` (clockwise
0/90/180/270 as MADCTL `0x08`, `0x68`, `0xC8`, `0xA8`); they are not yet
checked on hardware.

## Cancellation

The methods are async, so a caller can drop one partway, for example in a
`select` with a timeout. A dropped call does not stop work the controller
already started.

| Method | Dropped after the work started |
|---|---|
| `hardware_reset` | between low and high, RST stays low; drive it high or call again |
| `init` | as `hardware_reset`, or the controller is waking from sleep; call `init` again |
| `sleep_out` | controller waking; wait 5 ms before the next command, 120 ms before `sleep_in` |
| `sleep_in` | controller entering sleep; wait 120 ms before `sleep_out` |

The pixel methods (`write_pixels`, `fill_rect`, `clear`, `flush`, ...) start
no controller work beyond the transfer: a dropped call leaves part of the
window written, and the next command ends the memory write. Call it again.
