extern crate std;

use super::*;
use embassy_futures::block_on;
use embedded_hal_async::spi::{ErrorKind, ErrorType};
use embedded_hal_mock::eh1::{
    MockError as PinError,
    delay::{CheckedDelay, Transaction as DelayTx},
    digital::{Mock as PinMock, State, Transaction as PinTx},
    spi::{Mock as SpiMock, Transaction as SpiTx},
};
use std::vec;
use std::vec::Vec;

/// Expected traffic of every mock, one list per peripheral.
#[derive(Clone, Default)]
struct Plan {
    spi: Vec<SpiTx<u8>>,
    dc: Vec<PinTx>,
    rst: Vec<PinTx>,
    bl: Vec<PinTx>,
    delay: Vec<DelayTx>,
}

fn join(parts: &[Plan]) -> Plan {
    let mut all = Plan::default();
    for part in parts {
        all.spi.extend(part.spi.iter().cloned());
        all.dc.extend(part.dc.iter().cloned());
        all.rst.extend(part.rst.iter().cloned());
        all.bl.extend(part.bl.iter().cloned());
        all.delay.extend(part.delay.iter().cloned());
    }
    all
}

fn spi_write(bytes: &[u8]) -> Vec<SpiTx<u8>> {
    vec![
        SpiTx::transaction_start(),
        SpiTx::write_vec(bytes.to_vec()),
        SpiTx::transaction_end(),
    ]
}

/// One command: D/C low and the command byte, then D/C high and the data if any.
fn cmd(command: u8, data: &[u8]) -> Plan {
    let mut plan = Plan {
        spi: spi_write(&[command]),
        dc: vec![PinTx::set(State::Low)],
        ..Plan::default()
    };
    if !data.is_empty() {
        plan.dc.push(PinTx::set(State::High));
        plan.spi.extend(spi_write(data));
    }
    plan
}

/// Memory Write: D/C low and `0x2C`, D/C high, then one SPI write per chunk.
fn ramwr(chunks: &[&[u8]]) -> Plan {
    let mut plan = Plan {
        spi: spi_write(&[0x2C]),
        dc: vec![PinTx::set(State::Low), PinTx::set(State::High)],
        ..Plan::default()
    };
    for chunk in chunks {
        plan.spi.extend(spi_write(chunk));
    }
    plan
}

fn window(caset: [u8; 4], raset: [u8; 4]) -> Plan {
    join(&[cmd(0x2A, &caset), cmd(0x2B, &raset)])
}

fn delay_ms(ms: u32) -> Plan {
    Plan {
        delay: vec![DelayTx::delay_ms(ms)],
        ..Plan::default()
    }
}

fn reset_events() -> Plan {
    join(&[
        Plan {
            rst: vec![PinTx::set(State::Low), PinTx::set(State::High)],
            ..Plan::default()
        },
        delay_ms(20),
        delay_ms(20),
    ])
}

/// The module maker's init sequence (lcdwiki MSP1281 V1.0 `lcd.c`), written
/// out here independently of the driver's table.
const VENDOR_SEQUENCE: &[(u8, &[u8])] = &[
    (0xEF, &[]),
    (0xEB, &[0x14]),
    (0xFE, &[]),
    (0xEF, &[]),
    (0xEB, &[0x14]),
    (0x84, &[0x40]),
    (0x85, &[0xFF]),
    (0x86, &[0xFF]),
    (0x87, &[0xFF]),
    (0x88, &[0x0A]),
    (0x89, &[0x21]),
    (0x8A, &[0x00]),
    (0x8B, &[0x80]),
    (0x8C, &[0x01]),
    (0x8D, &[0x01]),
    (0x8E, &[0xFF]),
    (0x8F, &[0xFF]),
    (0xB6, &[0x00, 0x20]),
    (0x36, &[0x08]),
    (0x3A, &[0x05]),
    (0x90, &[0x08, 0x08, 0x08, 0x08]),
    (0xBD, &[0x06]),
    (0xBC, &[0x00]),
    (0xFF, &[0x60, 0x01, 0x04]),
    (0xC3, &[0x13]),
    (0xC4, &[0x13]),
    (0xC9, &[0x22]),
    (0xBE, &[0x11]),
    (0xE1, &[0x10, 0x0E]),
    (0xDF, &[0x21, 0x0C, 0x02]),
    (0xF0, &[0x45, 0x09, 0x08, 0x08, 0x26, 0x2A]),
    (0xF1, &[0x43, 0x70, 0x72, 0x36, 0x37, 0x6F]),
    (0xF2, &[0x45, 0x09, 0x08, 0x08, 0x26, 0x2A]),
    (0xF3, &[0x43, 0x70, 0x72, 0x36, 0x37, 0x6F]),
    (0xED, &[0x1B, 0x0B]),
    (0xAE, &[0x77]),
    (0xCD, &[0x63]),
    (
        0x70,
        &[0x07, 0x07, 0x04, 0x0E, 0x0F, 0x09, 0x07, 0x08, 0x03],
    ),
    (0xE8, &[0x34]),
    (
        0x62,
        &[
            0x18, 0x0D, 0x71, 0xED, 0x70, 0x70, 0x18, 0x0F, 0x71, 0xEF, 0x70, 0x70,
        ],
    ),
    (
        0x63,
        &[
            0x18, 0x11, 0x71, 0xF1, 0x70, 0x70, 0x18, 0x13, 0x71, 0xF3, 0x70, 0x70,
        ],
    ),
    (0x64, &[0x28, 0x29, 0xF1, 0x01, 0xF1, 0x00, 0x07]),
    (
        0x66,
        &[0x3C, 0x00, 0xCD, 0x67, 0x45, 0x45, 0x10, 0x00, 0x00, 0x00],
    ),
    (
        0x67,
        &[0x00, 0x3C, 0x00, 0x00, 0x00, 0x01, 0x54, 0x10, 0x32, 0x98],
    ),
    (0x74, &[0x10, 0x85, 0x80, 0x00, 0x00, 0x4E, 0x00]),
    (0x98, &[0x3E, 0x07]),
    (0x35, &[]),
    (0x21, &[]),
];

fn init_traffic(madctl: u8, inversion: u8) -> Plan {
    let mut parts = vec![reset_events()];
    for &(command, data) in VENDOR_SEQUENCE {
        match command {
            0x36 => parts.push(cmd(0x36, &[madctl])),
            0x21 => parts.push(cmd(inversion, &[])),
            _ => parts.push(cmd(command, data)),
        }
    }
    parts.push(cmd(0x11, &[]));
    parts.push(delay_ms(120));
    parts.push(cmd(0x29, &[]));
    join(&parts)
}

type TestDriver = Gc9a01<SpiMock<u8>, PinMock, PinMock, CheckedDelay, PinMock>;

fn build(plan: &Plan, config: Config) -> TestDriver {
    Gc9a01::with_config(
        SpiMock::new(&plan.spi),
        PinMock::new(&plan.dc),
        PinMock::new(&plan.rst),
        CheckedDelay::new(&plan.delay),
        config,
    )
    .with_backlight(PinMock::new(&plan.bl))
}

fn driver(plan: &Plan) -> TestDriver {
    build(plan, Config::default())
}

/// Checks that every mock saw exactly its planned traffic.
fn finish(display: TestDriver) {
    let (mut spi, mut dc, mut rst, mut delay, mut bl) = display.release();
    spi.done();
    dc.done();
    rst.done();
    delay.done();
    bl.done();
}

/// A SPI device whose every transaction fails.
struct FailingSpi;

impl ErrorType for FailingSpi {
    type Error = ErrorKind;
}

impl embedded_hal_async::spi::SpiDevice for FailingSpi {
    async fn transaction(
        &mut self,
        _operations: &mut [embedded_hal_async::spi::Operation<'_, u8>],
    ) -> core::result::Result<(), ErrorKind> {
        Err(ErrorKind::Other)
    }
}

fn pin_error() -> PinError {
    PinError::Io(std::io::ErrorKind::Other)
}

/// Big-endian bytes of `count` pixels of one colour.
fn solid(color: u16, count: usize) -> Vec<u8> {
    color.to_be_bytes().repeat(count)
}

#[test]
fn constants_match_the_panel() {
    assert_eq!(WIDTH, 240);
    assert_eq!(HEIGHT, 240);
    assert_eq!(PIXEL_COUNT, 57_600);
    assert_eq!(FRAME_LEN, 115_200);
}

#[test]
fn area_rejects_empty_and_out_of_frame() {
    assert!(Area::new(0, 0, 0, 1).is_none());
    assert!(Area::new(0, 0, 1, 0).is_none());
    assert!(Area::new(240, 0, 1, 1).is_none());
    assert!(Area::new(0, 239, 1, 2).is_none());
    assert!(Area::new(200, 0, 41, 1).is_none());
    assert_eq!(Area::new(0, 0, 240, 240), Some(Area::FULL));
    let corner = Area::new(239, 239, 1, 1).unwrap();
    assert_eq!((corner.x_end(), corner.y_end()), (239, 239));
}

#[test]
fn address_window_bytes_are_inclusive_and_big_endian() {
    let area = Area::new(10, 20, 100, 50).unwrap();
    assert_eq!(area.caset_data(), [0x00, 10, 0x00, 109]);
    assert_eq!(area.raset_data(), [0x00, 20, 0x00, 69]);
    assert_eq!(area.pixel_count(), 5_000);
    assert_eq!(Area::FULL.caset_data(), [0x00, 0x00, 0x00, 0xEF]);
    assert_eq!(Area::FULL.raset_data(), [0x00, 0x00, 0x00, 0xEF]);
}

#[test]
fn madctl_matches_the_vendor_rotations() {
    // lcdwiki MSP1281 lcd.c LCD_direction: 0x08, 0x68, 0xC8, 0xA8.
    assert_eq!(madctl(Orientation::Rotate0, ColorOrder::Bgr), 0x08);
    assert_eq!(madctl(Orientation::Rotate90, ColorOrder::Bgr), 0x68);
    assert_eq!(madctl(Orientation::Rotate180, ColorOrder::Bgr), 0xC8);
    assert_eq!(madctl(Orientation::Rotate270, ColorOrder::Bgr), 0xA8);
    assert_eq!(madctl(Orientation::Rotate0, ColorOrder::Rgb), 0x00);
    assert_eq!(madctl(Orientation::Rotate90, ColorOrder::Rgb), 0x60);
    assert_eq!(Config::default().madctl(), 0x08);
}

#[test]
fn rgb565_packs_components() {
    assert_eq!(rgb565(0xFF, 0, 0), 0xF800);
    assert_eq!(rgb565(0, 0xFF, 0), 0x07E0);
    assert_eq!(rgb565(0, 0, 0xFF), 0x001F);
    assert_eq!(rgb565(0xFF, 0xFF, 0xFF), 0xFFFF);
    assert_eq!(rgb565(0x07, 0x03, 0x07), 0x0000);
}

#[test]
fn visibility_follows_the_round_glass() {
    for (x, y) in [(0, 0), (239, 0), (0, 239), (239, 239), (34, 34)] {
        assert!(!is_visible(x, y), "({x}, {y}) should be hidden");
    }
    for (x, y) in [
        (119, 119),
        (120, 120),
        (0, 119),
        (0, 120),
        (239, 120),
        (120, 0),
        (35, 35),
    ] {
        assert!(is_visible(x, y), "({x}, {y}) should be visible");
    }
    assert!(!is_visible(240, 120));
    assert!(!is_visible(120, 240));
}

#[test]
fn visible_span_agrees_with_is_visible() {
    let mut visible = 0;
    for y in 0..HEIGHT {
        let (first, last) = visible_span(y).unwrap();
        assert_eq!(first + last, WIDTH - 1, "row {y} not symmetric");
        for x in 0..WIDTH {
            assert_eq!(is_visible(x, y), (first..=last).contains(&x), "({x}, {y})");
        }
        visible += usize::from(last - first + 1);
    }
    assert_eq!(visible_span(HEIGHT), None);
    // About pi * 120^2 = 45 239 pixels.
    assert!((45_000..45_500).contains(&visible), "{visible}");
}

#[test]
fn init_sends_reset_vendor_sequence_sleep_out_and_display_on() {
    block_on(async {
        let mut display = driver(&init_traffic(0x08, 0x21));
        display.init().await.unwrap();
        finish(display);
    })
}

#[test]
fn init_applies_orientation_color_order_and_inversion() {
    block_on(async {
        let config = Config {
            orientation: Orientation::Rotate90,
            color_order: ColorOrder::Rgb,
            inverted: false,
        };
        let mut display = build(&init_traffic(0x60, 0x20), config);
        display.init().await.unwrap();
        assert_eq!(display.config(), config);
        finish(display);
    })
}

#[test]
fn hardware_reset_holds_low_then_waits() {
    block_on(async {
        let mut display = driver(&reset_events());
        display.hardware_reset().await.unwrap();
        finish(display);
    })
}

#[test]
fn address_window_sends_caset_then_raset() {
    block_on(async {
        let area = Area::new(1, 2, 3, 4).unwrap();
        let mut display = driver(&window([0, 1, 0, 3], [0, 2, 0, 5]));
        display.set_address_window(area).await.unwrap();
        finish(display);
    })
}

#[test]
fn write_pixels_sends_big_endian_in_chunks() {
    block_on(async {
        // 300 pixels: one full 512-byte chunk (256 pixels) and 88 bytes.
        let pixels: Vec<u16> = (0..300u16).map(|i| i.wrapping_mul(0x0101)).collect();
        let bytes: Vec<u8> = pixels.iter().flat_map(|p| p.to_be_bytes()).collect();
        let mut display = driver(&ramwr(&[&bytes[..512], &bytes[512..]]));
        display.write_pixels(pixels.iter().copied()).await.unwrap();
        finish(display);
    })
}

#[test]
fn write_pixels_sends_high_byte_first() {
    block_on(async {
        let mut display = driver(&ramwr(&[&[0xF8, 0x00, 0x00, 0x1F]]));
        display.write_pixels([0xF800, 0x001F]).await.unwrap();
        finish(display);
    })
}

#[test]
fn draw_pixels_sets_window_then_writes() {
    block_on(async {
        let area = Area::new(100, 100, 2, 1).unwrap();
        let mut display = driver(&join(&[
            window([0, 100, 0, 101], [0, 100, 0, 100]),
            ramwr(&[&[0x12, 0x34, 0x56, 0x78]]),
        ]));
        display.draw_pixels(area, [0x1234, 0x5678]).await.unwrap();
        finish(display);
    })
}

#[test]
fn fill_rect_writes_one_colour_for_the_whole_area() {
    block_on(async {
        let area = Area::new(0, 0, 10, 10).unwrap();
        let mut display = driver(&join(&[
            window([0, 0, 0, 9], [0, 0, 0, 9]),
            ramwr(&[&solid(0xABCD, 100)]),
        ]));
        display.fill_rect(area, 0xABCD).await.unwrap();
        finish(display);
    })
}

#[test]
fn clear_fills_the_full_frame_in_512_byte_chunks() {
    block_on(async {
        let chunk = solid(0x07E0, 256);
        let chunks: Vec<&[u8]> = vec![&chunk[..]; FRAME_LEN / 512];
        assert_eq!(chunks.len(), 225);
        let mut display = driver(&join(&[
            window([0, 0, 0, 0xEF], [0, 0, 0, 0xEF]),
            ramwr(&chunks),
        ]));
        display.clear(0x07E0).await.unwrap();
        finish(display);
    })
}

#[test]
fn set_pixel_is_a_one_pixel_window() {
    block_on(async {
        let mut display = driver(&join(&[
            window([0, 239, 0, 239], [0, 0, 0, 0]),
            ramwr(&[&[0xFF, 0xFF]]),
        ]));
        display.set_pixel(239, 0, 0xFFFF).await.unwrap();
        // Outside the frame: no traffic.
        display.set_pixel(240, 0, 0xFFFF).await.unwrap();
        finish(display);
    })
}

#[test]
fn write_pixel_bytes_is_one_spi_write_and_skips_empty_slice() {
    block_on(async {
        let bytes = solid(0x1234, 1_000);
        let mut display = driver(&ramwr(&[&bytes]));
        display.write_pixel_bytes(&[]).await.unwrap();
        display.write_pixel_bytes(&bytes).await.unwrap();
        finish(display);
    })
}

#[test]
fn flush_sends_the_framebuffer_area() {
    block_on(async {
        let area = Area::new(0, 100, 240, 2).unwrap();
        let mut buffer = [0u8; 960];
        let mut framebuffer = Framebuffer::new(&mut buffer, area).unwrap();
        framebuffer.fill(0xFFFF);
        framebuffer.set_pixel(0, 100, 0xF800);
        let mut expected = solid(0xFFFF, 480);
        expected[0] = 0xF8;
        expected[1] = 0x00;

        let mut display = driver(&join(&[
            window([0, 0, 0, 0xEF], [0, 100, 0, 101]),
            ramwr(&[&expected]),
        ]));
        display.flush(&framebuffer).await.unwrap();
        finish(display);
    })
}

#[test]
fn orientation_writes_madctl_and_keeps_color_order() {
    block_on(async {
        let mut display = driver(&join(&[cmd(0x36, &[0xC8]), cmd(0x36, &[0x08])]));
        display
            .set_orientation(Orientation::Rotate180)
            .await
            .unwrap();
        assert_eq!(display.config().orientation, Orientation::Rotate180);
        display.set_orientation(Orientation::Rotate0).await.unwrap();
        finish(display);
    })
}

#[test]
fn inversion_display_and_sleep_commands() {
    block_on(async {
        let mut display = driver(&join(&[
            cmd(0x20, &[]),
            cmd(0x21, &[]),
            cmd(0x28, &[]),
            cmd(0x29, &[]),
            cmd(0x10, &[]),
            delay_ms(120),
            cmd(0x11, &[]),
            delay_ms(120),
        ]));
        display.set_inversion(false).await.unwrap();
        assert!(!display.config().inverted);
        display.set_inversion(true).await.unwrap();
        assert!(display.config().inverted);
        display.display_off().await.unwrap();
        display.display_on().await.unwrap();
        display.sleep_in().await.unwrap();
        display.sleep_out().await.unwrap();
        finish(display);
    })
}

#[test]
fn backlight_pin_follows_set_backlight() {
    let mut display = driver(&Plan {
        bl: vec![PinTx::set(State::High), PinTx::set(State::Low)],
        ..Plan::default()
    });
    display.set_backlight(true).unwrap();
    display.set_backlight(false).unwrap();
    finish(display);
}

#[test]
fn no_backlight_is_a_no_op() {
    let mut display = Gc9a01::new(
        SpiMock::<u8>::new(&[]),
        PinMock::new(&[]),
        PinMock::new(&[]),
        CheckedDelay::new(&[]),
    );
    display.set_backlight(true).unwrap();
    let (mut spi, mut dc, mut rst, mut delay, NoBacklight) = display.release();
    spi.done();
    dc.done();
    rst.done();
    delay.done();
}

#[test]
fn bus_error_is_reported() {
    block_on(async {
        let mut display = Gc9a01::new(
            FailingSpi,
            PinMock::new(&[PinTx::set(State::Low)]),
            PinMock::new(&[]),
            CheckedDelay::new(&[]),
        );
        assert_eq!(
            display.write_command(0x29, &[]).await,
            Err(Error::Bus(ErrorKind::Other))
        );
        let (_spi, mut dc, mut rst, mut delay, _bl) = display.release();
        dc.done();
        rst.done();
        delay.done();
    })
}

#[test]
fn pin_errors_name_the_pin() {
    block_on(async {
        let mut display = driver(&Plan {
            dc: vec![PinTx::set(State::Low).with_error(pin_error())],
            ..Plan::default()
        });
        assert_eq!(
            display.write_command(0x29, &[]).await,
            Err(Error::Pin(Pin::DataCommand))
        );
        finish(display);

        let mut display = driver(&Plan {
            rst: vec![PinTx::set(State::Low).with_error(pin_error())],
            ..Plan::default()
        });
        assert_eq!(display.hardware_reset().await, Err(Error::Pin(Pin::Reset)));
        finish(display);

        let mut display = driver(&Plan {
            bl: vec![PinTx::set(State::High).with_error(pin_error())],
            ..Plan::default()
        });
        assert_eq!(display.set_backlight(true), Err(Error::Pin(Pin::Backlight)));
        finish(display);
    })
}

#[test]
fn failed_madctl_keeps_the_old_orientation() {
    block_on(async {
        let mut display = driver(&Plan {
            dc: vec![PinTx::set(State::Low).with_error(pin_error())],
            ..Plan::default()
        });
        assert!(
            display
                .set_orientation(Orientation::Rotate90)
                .await
                .is_err()
        );
        assert_eq!(display.config().orientation, Orientation::Rotate0);
        finish(display);
    })
}

#[test]
fn error_display_and_source_work() {
    use core::error::Error as _;
    use std::string::ToString;

    let pin_err = Error::<std::io::Error>::Pin(Pin::Reset);
    assert_eq!(pin_err.to_string(), "display pin error: Reset");
    assert!(pin_err.source().is_none());

    let bus_err = Error::Bus(std::io::Error::other("spi fault"));
    assert!(bus_err.source().is_some());
}

#[test]
fn framebuffer_checks_length_and_uses_display_coordinates() {
    let area = Area::new(10, 20, 4, 2).unwrap();
    let mut short = [0u8; 15];
    assert!(Framebuffer::new(&mut short, area).is_none());

    let mut buffer = [0u8; 16];
    let mut framebuffer = Framebuffer::new(&mut buffer, area).unwrap();
    framebuffer.set_pixel(13, 21, 0xBEEF);
    framebuffer.set_pixel(9, 20, 0xFFFF); // outside: ignored
    assert_eq!(framebuffer.pixel(13, 21), Some(0xBEEF));
    assert_eq!(framebuffer.pixel(9, 20), None);
    assert_eq!(&framebuffer.as_bytes()[14..], &[0xBE, 0xEF]);
    assert_eq!(framebuffer.as_bytes()[..14], [0; 14]);

    assert!(framebuffer.set_area(Area::new(0, 0, 8, 1).unwrap()));
    assert!(!framebuffer.set_area(Area::new(0, 0, 8, 2).unwrap()));
    assert_eq!(framebuffer.area(), Area::new(0, 0, 8, 1).unwrap());
}

#[test]
fn full_framebuffer_covers_the_frame_and_has_concise_debug() {
    let mut buffer = [0u8; FRAME_LEN];
    let mut framebuffer = Framebuffer::full(&mut buffer);
    framebuffer.set_pixel(239, 239, 0x1234);
    assert_eq!(framebuffer.area(), Area::FULL);
    assert_eq!(&framebuffer.as_bytes()[FRAME_LEN - 2..], &[0x12, 0x34]);

    let formatted = std::format!("{framebuffer:?}");
    assert!(formatted.contains("buffer_len: 115200"), "{formatted}");
    assert!(formatted.len() < 160, "{formatted}");
}

#[cfg(feature = "graphics")]
#[test]
fn draw_target_writes_rgb565_and_clips_to_the_area() {
    use embedded_graphics_core::Pixel;
    use embedded_graphics_core::draw_target::DrawTarget;
    use embedded_graphics_core::geometry::{Dimensions, Point, Size};
    use embedded_graphics_core::pixelcolor::{Rgb565, RgbColor};
    use embedded_graphics_core::primitives::Rectangle;

    let area = Area::new(100, 50, 4, 3).unwrap();
    let mut buffer = [0u8; 24];
    let mut framebuffer = Framebuffer::new(&mut buffer, area).unwrap();
    assert_eq!(
        framebuffer.bounding_box(),
        Rectangle::new(Point::new(100, 50), Size::new(4, 3))
    );

    framebuffer
        .draw_iter([
            Pixel(Point::new(100, 50), Rgb565::RED),
            Pixel(Point::new(-1, 50), Rgb565::RED),
            Pixel(Point::new(104, 50), Rgb565::RED),
        ])
        .unwrap();
    assert_eq!(framebuffer.pixel(100, 50), Some(0xF800));
    assert_eq!(framebuffer.pixel(101, 50), Some(0));

    framebuffer
        .fill_solid(
            &Rectangle::new(Point::new(102, 40), Size::new(10, 12)),
            Rgb565::BLUE,
        )
        .unwrap();
    // Rows 50..=51 (40..=51 clipped to 50..=52), columns 102..=103.
    assert_eq!(framebuffer.pixel(101, 50), Some(0));
    assert_eq!(framebuffer.pixel(102, 50), Some(0x001F));
    assert_eq!(framebuffer.pixel(103, 50), Some(0x001F));
    assert_eq!(framebuffer.pixel(101, 51), Some(0));
    assert_eq!(framebuffer.pixel(102, 51), Some(0x001F));
    assert_eq!(framebuffer.pixel(103, 51), Some(0x001F));
    assert_eq!(framebuffer.pixel(102, 52), Some(0));

    framebuffer.clear(Rgb565::GREEN).unwrap();
    assert!(framebuffer.as_bytes().chunks(2).all(|p| p == [0x07, 0xE0]));
}

fn assert_send<T: Send>() {}

#[test]
fn driver_is_send_when_peripherals_are_send() {
    assert_send::<Gc9a01<SpiMock<u8>, PinMock, PinMock, CheckedDelay>>();
    assert_send::<Gc9a01<SpiMock<u8>, PinMock, PinMock, CheckedDelay, PinMock>>();
    assert_send::<Framebuffer<'_>>();
}

#[cfg(feature = "defmt")]
#[test]
fn public_types_implement_defmt_format() {
    fn assert_format<T: defmt::Format>() {}
    assert_format::<Area>();
    assert_format::<Orientation>();
    assert_format::<ColorOrder>();
    assert_format::<Config>();
    assert_format::<Pin>();
    assert_format::<Error<u8>>();
    assert_format::<NoBacklight>();
}
