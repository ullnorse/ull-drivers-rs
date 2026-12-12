//! HAL-agnostic compile-checked clock-face framebuffer example.
#![allow(dead_code)]

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Circle, Line, PrimitiveStyle};
use embedded_hal::digital::OutputPin;
use embedded_hal_async::delay::DelayNs;
use embedded_hal_async::spi::SpiDevice;
use ull_gc9a01::{FRAME_LEN, Framebuffer, Gc9a01, Result};

/// Brings the display up and shows a clock face at 10:08.
///
/// Only embedded-hal traits: the platform crate builds the SPI device and
/// pins for its chip and passes them in. `frame` is a 115 200-byte buffer,
/// usually a `static`.
async fn show_clock<SPI, DC, RST, DELAY, BL>(
    spi: SPI,
    dc: DC,
    rst: RST,
    delay: DELAY,
    backlight: BL,
    frame: &mut [u8; FRAME_LEN],
) -> Result<(), SPI::Error>
where
    SPI: SpiDevice,
    DC: OutputPin,
    RST: OutputPin,
    DELAY: DelayNs,
    BL: OutputPin,
{
    let mut display = Gc9a01::new(spi, dc, rst, delay).with_backlight(backlight);
    display.init().await?;

    let mut framebuffer = Framebuffer::full(frame);
    let Ok(()) = draw_clock_face(&mut framebuffer, 10, 8);
    display.flush(&framebuffer).await?;

    // Backlight on only once the frame memory holds the picture.
    display.set_backlight(true)
}

/// Draws a clock face on any RGB565 target: this crate's framebuffer, a
/// simulator window, or another display.
fn draw_clock_face<D>(target: &mut D, hours: u8, minutes: u8) -> core::result::Result<(), D::Error>
where
    D: DrawTarget<Color = Rgb565>,
{
    let center = Point::new(120, 120);
    target.clear(Rgb565::BLACK)?;

    Circle::with_center(center, 236)
        .into_styled(PrimitiveStyle::with_stroke(Rgb565::WHITE, 2))
        .draw(target)?;

    for hour in 0..12 {
        let step = hour * 5;
        Line::new(hand_point(center, step, 100), hand_point(center, step, 112))
            .into_styled(PrimitiveStyle::with_stroke(Rgb565::WHITE, 3))
            .draw(target)?;
    }

    let hour_step = u32::from(hours % 12) * 5 + u32::from(minutes) / 12;
    Line::new(center, hand_point(center, hour_step, 60))
        .into_styled(PrimitiveStyle::with_stroke(Rgb565::WHITE, 5))
        .draw(target)?;
    Line::new(center, hand_point(center, u32::from(minutes), 95))
        .into_styled(PrimitiveStyle::with_stroke(Rgb565::CSS_ORANGE, 3))
        .draw(target)?;
    Circle::with_center(center, 9)
        .into_styled(PrimitiveStyle::with_fill(Rgb565::CSS_ORANGE))
        .draw(target)
}

/// sin(n * 6 degrees) * 1000 for n = 0..=15, so no floating point or libm
/// is needed.
const SIN_MILLI: [i32; 16] = [
    0, 105, 208, 309, 407, 500, 588, 669, 743, 809, 866, 914, 951, 978, 995, 1000,
];

/// sin of `step` minute marks (6 degrees each), times 1000.
fn sin_milli(step: u32) -> i32 {
    let step = (step % 60) as usize;
    match step {
        0..=15 => SIN_MILLI[step],
        16..=30 => SIN_MILLI[30 - step],
        31..=45 => -SIN_MILLI[step - 30],
        _ => -SIN_MILLI[60 - step],
    }
}

/// Point `radius` pixels from `center` at minute mark `step`, 0 at the top,
/// clockwise.
fn hand_point(center: Point, step: u32, radius: i32) -> Point {
    let x = radius * sin_milli(step) / 1000;
    let y = radius * sin_milli(step + 15) / 1000;
    Point::new(center.x + x, center.y - y)
}

fn main() {}
