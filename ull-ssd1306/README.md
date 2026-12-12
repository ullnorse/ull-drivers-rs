# ull-ssd1306

`no_std` Rust SSD1306 driver using `embedded-hal-async` 1.0, with optional
`embedded-graphics-core` support.

The driver is built around three ideas:

- take an `embedded-hal-async` I2C device directly
- buffered drawing is explicit and predictable
- `embedded-graphics` integration is optional and never performs implicit bus I/O

## Features

- `no_std`, async on `embedded-hal-async` 1.0 I2C
- typed I2C address selection (`0x3C` default, `0x3D` alternate)
- typed panel sizes (`DisplaySize128x64`, `DisplaySize128x32`, `DisplaySize96x16`)
  with size-specific initialization defaults and remapped column-offset handling
- size-aware `Page`, `DisplayLine`, `RowCount`, and `VerticalScrollArea` helpers
- optional hardware-reset initialization helper (`init_with_reset`)
- raw command/data mode and buffered graphics mode
- full-frame and partial flush using horizontal addressing mode
- typed hardware scroll, vertical scroll area, start-line, and display-offset controls
- scroll-state typestate preventing RAM writes while hardware scrolling is active
- hardware orientation control (`Rotation`, `Orientation`, `SegmentRemap`, `ComScanDirection`)
- optional `embedded-graphics-core` and `defmt` Cargo features

## Installation

```toml
[dependencies]
ull-ssd1306 = "0.1.0"
```

## Usage Sketch

```rust,no_run
use ull_ssd1306::{DisplaySize128x64, Rotation, Ssd1306};

async fn init_display<I2C>(i2c: I2C) -> Result<(), ull_ssd1306::Error<I2C::Error>>
where
    I2C: embedded_hal_async::i2c::I2c,
{
    let mut display = Ssd1306::new(i2c, DisplaySize128x64, Rotation::Rotate0)
        .into_buffered_graphics_mode();

    display.init().await?;
    display.clear();
    display.set_pixel(0, 0, true);
    display.flush().await?;
    Ok(())
}
```

For a blocking HAL bus, wrap it in `embassy_embedded_hal::adapter::BlockingAsync`
and drive calls with `embassy_futures::block_on`.

## Optional Cargo Features

All optional features are disabled by default:

```toml
ull-ssd1306 = { version = "0.1.0", features = ["graphics", "defmt"] }
```

- `graphics`: implements `embedded-graphics-core` `OriginDimensions` and
  `DrawTarget<Color = BinaryColor>` on `BufferedGraphicsMode` (`BinaryColor::On`
  lights the OLED pixel, `BinaryColor::Off` turns it off). Drawing only updates
  the local framebuffer; call `flush()` or `flush_area()` to send pixels over I2C.
- `defmt`: derives `defmt::Format` on public value, marker, and error types.

## Design And Hardware Notes

- The public API takes `embedded-hal-async` I2C implementations directly and applies
  SSD1306 command/data framing internally.
- Each command list or RAM write is one I2C transaction: the control byte and
  the payload are adjacent write operations, so a full-frame `flush()` is one
  zero-copy I2C write (`0x40` + framebuffer bytes: **1,025 bytes** on `128x64`,
  513 bytes on `128x32`, 193 bytes on `96x16`), preceded by one 8-byte
  addressing command write. If your MCU HAL or DMA imposes a smaller per-transfer
  limit, flush in page-aligned strips with `flush_area()`.
- On `DisplaySize96x16`, the SSD1306 controller still has 128 segment outputs,
  so `SegmentRemap::Remapped` (`Rotation::Rotate180`) shifts controller column
  addressing by 32 (`32..=127`) automatically.
- `init()` and `init_with_reset()` apply panel-specific multiplex/COM-pin defaults
  together with the driver's stored `Config` (initially `PowerSource::Internal`,
  contrast `0x7F`, and the constructor's orientation, updated by
  `init_with_config()`, `set_orientation()`, and `set_contrast()`).
- `init()` programs the vertical scroll area to the active panel height, so
  diagonal scrolling starts from an explicit geometry-matched `A3h` setup on
  `128x64`, `128x32`, and `96x16` panels.
- The framebuffer is owned by `BufferedGraphicsMode`. `RawMode` has no pixel
  storage and exposes `write_command`, `write_commands`, and `write_data`.
- `start_scroll()` transitions to `ScrollActive` and `stop_scroll()` transitions
  to `ScrollRestoreRequired`, matching the datasheet requirement to rewrite
  GDDRAM after stopping hardware scroll: `BufferedGraphicsMode` callers restore
  via `restore_display()`, while `RawMode` callers rewrite GDDRAM with
  `write_commands` / `write_data` and then call `finish_scroll_rewrite()`.

## Cancellation

The bus methods are async, so a caller can drop one partway, for example in a
`select` with a timeout. The display has no long-running work to wait out; the
risk is state left half-written. Each driver call sends one I2C transaction per
frame, so a drop falls between frames.

Note on scroll transitions (`start_scroll`, `stop_scroll`, `restore_display`):
these typestate methods consume `self` by value, so dropping their future
mid-flight drops `DI` as well. If you wrap scroll transitions in `select`/timeouts
and want to recover on the same bus, construct `Ssd1306` over `&mut I2C` or a
re-creatable shared-bus handle rather than moving an owned HAL peripheral into
`Ssd1306`.

| Method | Dropped part-way |
|---|---|
| `init`, `init_with_config` | display partly configured, stored config unchanged; call again |
| `init_with_reset`, `init_with_config_and_reset` | between `set_low` and `set_high`, RES# stays low: drive it high or call again; later, as `init` |
| `flush`, `flush_area` | part of the frame is in RAM; call again |
| `start_scroll` | driver (and owned `DI`) dropped, display keeps scrolling; if bus is borrowed/shared, build a new driver, send `0x2E`, rewrite RAM |
| `stop_scroll` | driver (and owned `DI`) dropped, scroll stopped; if bus is borrowed/shared, build a new driver, rewrite RAM |
| `restore_display` | driver (and owned `DI`) dropped, scroll stopped, RAM partly rewritten; if bus is borrowed/shared, build a new driver and flush |

The `configure_*_scroll`, `set_*` and raw write methods are single frames or
short command lists; call them again.
