# ull-ssd1306

`no_std` Rust SSD1306 driver using `embedded-hal-async` 1.0, with optional
`embedded-graphics-core` support.

The driver is built around three ideas:

- take an `embedded-hal-async` I2C device directly
- buffered drawing is explicit and predictable
- `embedded-graphics` integration is optional and never performs implicit bus I/O

## Features

- `no_std`
- typed I2C address selection
- typed panel sizes with size-specific initialization defaults
- size-aware `Page`, `DisplayLine`, `RowCount`, and `VerticalScrollArea` helpers
- async API on `embedded-hal-async` I2C
- optional hardware-reset initialization helper
- raw command/data mode and buffered graphics mode
- full-frame and partial flush using horizontal addressing mode
- typed hardware scroll, vertical scroll area, start-line, and display-offset controls
- scroll-state typestate preventing RAM writes while hardware scrolling is active
- hardware orientation control without remapping framebuffer coordinates
- full segment-remap and COM-scan orientation control
- optional `embedded-graphics-core` integration
- optional `defmt` support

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

## Embedded Graphics

Enable the `graphics` feature to implement `DrawTarget<Color = BinaryColor>` on
buffered mode instances.

```toml
ull-ssd1306 = { version = "0.1.0", features = ["graphics"] }
```

Drawing only updates the local framebuffer. Call `flush()` to send pixels to
the display. Use `flush_area()` to update only a page-aligned sub-region when
you want to reduce I2C traffic.

## Design Notes

- The public API takes `embedded-hal-async` I2C implementations directly and applies
  SSD1306 command/data framing internally.
- Each command list or RAM write is one I2C transaction: the control byte and
  the payload are adjacent write operations, so a full-frame flush is one
  bus write with no copy. Flushing an area that spans the full width is also one
  write; narrower areas send one write per page.
- `init()` applies panel-specific multiplex/COM-pin defaults and uses the
  SSD1306 datasheet default contrast value `0x7F`.
- `init()` also programs the vertical scroll area to the active panel height,
  so diagonal scrolling starts from an explicit geometry-matched `A3h` setup on
  `128x64`, `128x32`, and `96x16` panels.
- `init_with_reset()` and `init_with_config_and_reset()` provide a datasheet-
  style `RES#` pulse for boards that expose the hardware reset pin.
- The framebuffer is owned by buffered mode. Raw mode has no pixel storage and
  exposes direct command and RAM-data operations.
- `DisplayLine<SIZE>` models active panel lines, while `DisplayOffset` models
  the raw SSD1306 `D3h` controller offset range `0..=63`.
- `Orientation` exposes the full hardware layout matrix, while `Rotation`
  remains available as the simple `0` and `180` degree convenience API.
- `start_scroll()` returns a scroll-active typestate and `stop_scroll()` returns
  a rewrite-required typestate, matching the datasheet requirement to rewrite
  GDDRAM before resuming normal RAM updates.
- `DiagonalScroll<SIZE>` pairs the vertical scroll area with its per-step
  offset and only accepts offsets smaller than the scrolling row count, so
  driver errors are bus errors only.

## Cancellation

The bus methods are async, so a caller can drop one partway, for example in a
`select` with a timeout. The display has no long-running work to wait out; the
risk is state left half-written. Each driver call sends one I2C transaction per
frame, so a drop falls between frames:

| Method | Dropped part-way |
|---|---|
| `init`, `init_with_config` | display partly configured, stored config unchanged; call again |
| `init_with_reset`, `init_with_config_and_reset` | between `set_low` and `set_high`, RES# stays low: drive it high or call again; later, as `init` |
| `flush`, `flush_area` | part of the frame is in RAM; call again |
| `start_scroll` | driver consumed, display keeps scrolling; new driver, send `0x2E`, rewrite RAM |
| `stop_scroll` | driver consumed, scroll stopped; new driver, rewrite RAM |
| `restore_display` | driver consumed, scroll stopped, RAM partly rewritten; new driver, flush |

The `configure_*_scroll`, `set_*` and raw write methods are single frames or
short command lists; call them again.
