# ull-ssd1681

`no_std` Rust driver for the SSD1681 e-paper controller on the Good Display
GDEY0154D67 panel (200x200, black/white), using `embedded-hal-async` 1.0, with
a standalone 1-bit `Framebuffer` and optional `embedded-graphics-core` support.

## Transport

4-wire SPI, write only (the panel's SPI mode 0, at most 20 MHz write clock per
the SSD1681 datasheet p.37). The driver takes:

- an `embedded_hal_async::spi::SpiDevice` (chip select is the `SpiDevice`'s job)
- `OutputPin` for D/C and RST
- `InputPin` for BUSY (high while busy)
- `DelayNs`

For a blocking HAL bus, wrap it in `embassy_embedded_hal::adapter::BlockingAsync`
and drive calls with `embassy_futures::block_on`.

## Installation

```toml
[dependencies]
ull-ssd1681 = "0.1.0"
```

## Usage

```rust,no_run
use ull_ssd1681::{Color, DeepSleepMode, FRAME_LEN, Framebuffer, Orientation, Ssd1681};

async fn show<SPI, DC, RST, BUSY, DELAY>(
    spi: SPI,
    dc: DC,
    rst: RST,
    busy: BUSY,
    delay: DELAY,
) -> Result<(), ull_ssd1681::Error<SPI::Error>>
where
    SPI: embedded_hal_async::spi::SpiDevice,
    DC: embedded_hal::digital::OutputPin,
    RST: embedded_hal::digital::OutputPin,
    BUSY: embedded_hal::digital::InputPin,
    DELAY: embedded_hal_async::delay::DelayNs,
{
    let mut epd = Ssd1681::new(spi, dc, rst, busy, delay);
    epd.init().await?;

    let mut storage = [0u8; FRAME_LEN];
    let mut fb = Framebuffer::new(&mut storage).with_orientation(Orientation::Rotate0);
    fb.clear(Color::White);
    fb.set_pixel(0, 0, Color::Black);
    epd.display_full(fb.as_bytes()).await?;

    fb.set_pixel(8, 0, Color::Black);
    epd.display_partial(fb.as_bytes()).await?;

    epd.deep_sleep(DeepSleepMode::Mode1).await?;
    Ok(())
}
```

## Frame format, `Framebuffer`, and `embedded-graphics`

`FRAME_LEN` = 5,000 bytes: 200 rows top to bottom, 25 bytes per row, leftmost
pixel in bit 7. A set bit (`1`) is white paper (`Color::White`), and a clear
bit (`0`) is black ink (`Color::Black`). This matches the SSD1681 RAM layout
with data entry mode `0x03`, so `Framebuffer::as_bytes()` goes to the panel
unchanged.

`Framebuffer<'a>` wraps a caller-owned `&'a mut [u8; FRAME_LEN]` (without
clearing existing bytes on `Framebuffer::new`), supports clockwise rotations
(`Orientation::Rotate0`, `Rotate90`, `Rotate180`, `Rotate270`), and is always
available even without optional Cargo features.

Enable the `graphics` feature to implement `OriginDimensions` and
`DrawTarget<Color = BinaryColor>` on `Framebuffer`:

```toml
ull-ssd1681 = { version = "0.1.0", features = ["graphics"] }
```

**`BinaryColor` polarity on e-paper:**
- `BinaryColor::On` = `Color::Black` (RAM bit `0`, dark ink on paper)
- `BinaryColor::Off` = `Color::White` (RAM bit `1`, light paper background)

This is the natural ink-on-paper convention for reflective e-paper, and has the
opposite underlying bit polarity of an emissive OLED such as `ull-ssd1306`
(where `BinaryColor::On` sets a `1` bit to light an OLED pixel).

## Optional Cargo Features

All optional features are disabled by default:

- `graphics`: implements `embedded-graphics-core` `OriginDimensions` and
  `DrawTarget<Color = BinaryColor>` on `Framebuffer`
- `defmt`: derives `defmt::Format` on public value and error types

## Refresh

- `full_refresh`: about 2 s, flickers. Panel waveform from the OTP, display
  mode 1.
- `partial_refresh`: about 0.26 s, no flicker, display mode 2. The new image
  must be in RAM `0x24` and the image on the panel in RAM `0x26`.
  `display_partial` does the whole sequence.
- Do a full refresh after 5 consecutive partial refreshes (panel datasheet
  p.22, `PARTIALS_BEFORE_FULL`).
- Fast refresh (1.5 s, panel datasheet p.21) is not implemented: the panel
  datasheet gives no sequence for it. `write_command` is the escape hatch.

## Deep sleep

- Mode 1 keeps RAM but it is not accessible; mode 2 does not keep RAM.
- Leaving deep sleep needs a hardware reset followed by waiting for BUSY to go
  low before software reset. `wake` runs reset plus configuration without
  touching RAM; `init` also fills both RAMs white.
- BUSY stays high in deep sleep.

## BUSY timeouts

Every wait polls BUSY once per millisecond and returns `Error::BusyTimeout`
when the limit in `Config` is exceeded. Defaults: 1 s for short commands, 6 s
for a full refresh (typical 2 s), 1.5 s for a partial refresh (typical
0.26 s).

## Traits

SPI and delays use `embedded-hal-async` 1.0 (`SpiDevice`, `DelayNs`). The DC
and RST lines use `embedded-hal` `OutputPin`, and BUSY is polled through
`embedded-hal` `InputPin`, since neither has an async trait.

## Datasheet notes

Command and timing doc comments cite page numbers of the SSD1681 datasheet
(Rev 0.13) and the GDEY0154D67 datasheet. The panel datasheet gives the init
flow (p.31) but not every parameter value; the values chosen for those are
documented next to the constants and need checking on hardware.

## Cancellation

The methods are async, so a caller can drop one partway, for example in a
`select` with a timeout. A dropped call does not stop work the controller
already started. Wait for BUSY to go low before the next command; the limits
are the `Config` timeouts.

| Method | Dropped after the work started |
|---|---|
| `full_refresh` | refresh runs on; wait for BUSY low, at most `full_refresh_timeout_ms` (typical 2 s) |
| `partial_refresh` | refresh runs on; wait at most `partial_refresh_timeout_ms` (typical 0.26 s); previous-image RAM not updated |
| `display_full` | RAM partly written, or refresh running; wait as `full_refresh`, call again |
| `display_partial` | as `partial_refresh`; if dropped before the last write, `0x26` is stale: `write_previous_frame` |
| `clear` | RAM fill or refresh running; wait for BUSY low (`command_timeout_ms` for a fill, `full_refresh_timeout_ms` for the refresh), call again |
| `init` | reset, software reset, RAM fill or LUT load running; wait for BUSY low (`command_timeout_ms`), call again |
| `wake` | reset, software reset or LUT load running; wait for BUSY low (`command_timeout_ms`), call again |
| `hardware_reset` | between low and high, RST stays low; drive it high or call again |

`write_frame`, `write_previous_frame`, `deep_sleep` and `write_command` start
no controller work; a dropped RAM write leaves the RAM partly written, so
call it again (each call resets the RAM cursor). Whether a reset aborts a
running operation is not stated in the datasheets.
