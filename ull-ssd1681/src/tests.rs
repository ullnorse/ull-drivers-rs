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
    busy: Vec<PinTx>,
    delay: Vec<DelayTx>,
}

fn join(parts: &[Plan]) -> Plan {
    let mut all = Plan::default();
    for part in parts {
        all.spi.extend(part.spi.iter().cloned());
        all.dc.extend(part.dc.iter().cloned());
        all.rst.extend(part.rst.iter().cloned());
        all.busy.extend(part.busy.iter().cloned());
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

fn idle() -> Plan {
    Plan {
        busy: vec![PinTx::get(State::Low)],
        ..Plan::default()
    }
}

fn delay_ms(ms: u32) -> Plan {
    Plan {
        delay: vec![DelayTx::delay_ms(ms)],
        ..Plan::default()
    }
}

/// BUSY stuck high for a whole `timeout_ms`: one poll per millisecond waited, plus the last.
fn stuck(timeout_ms: u32) -> Plan {
    Plan {
        busy: vec![PinTx::get(State::High); timeout_ms as usize + 1],
        delay: vec![DelayTx::delay_ms(1); timeout_ms as usize],
        ..Plan::default()
    }
}

fn reset_events() -> Plan {
    join(&[
        Plan {
            rst: vec![PinTx::set(State::Low), PinTx::set(State::High)],
            ..Plan::default()
        },
        delay_ms(10),
        delay_ms(10),
    ])
}

fn reset_and_config() -> Plan {
    join(&[
        reset_events(),
        idle(),
        cmd(0x12, &[]),
        delay_ms(10),
        idle(),
        cmd(0x01, &[0xC7, 0x00, 0x00]),
        cmd(0x11, &[0x03]),
        cmd(0x44, &[0x00, 0x18]),
        cmd(0x45, &[0x00, 0x00, 0xC7, 0x00]),
        cmd(0x3C, &[0x05]),
        cmd(0x18, &[0x80]),
    ])
}

fn load_lut() -> Plan {
    join(&[cmd(0x22, &[0xB1]), cmd(0x20, &[]), idle()])
}

fn auto_fill() -> Plan {
    join(&[cmd(0x47, &[0xF7]), idle(), cmd(0x46, &[0xF7]), idle()])
}

fn ram_write(command: u8, frame: &[u8]) -> Plan {
    join(&[
        cmd(0x4E, &[0x00]),
        cmd(0x4F, &[0x00, 0x00]),
        cmd(command, frame),
    ])
}

fn full_refresh_events() -> Plan {
    join(&[
        cmd(0x3C, &[0x05]),
        cmd(0x22, &[0xF7]),
        cmd(0x20, &[]),
        idle(),
    ])
}

fn partial_refresh_events() -> Plan {
    join(&[
        cmd(0x3C, &[0x80]),
        cmd(0x22, &[0xFF]),
        cmd(0x20, &[]),
        idle(),
    ])
}

fn test_frame() -> [u8; FRAME_LEN] {
    let mut frame = [0xFF; FRAME_LEN];
    frame[0] = 0x7F;
    frame[FRAME_LEN - 1] = 0xFE;
    frame
}

type TestDriver = Ssd1681<SpiMock<u8>, PinMock, PinMock, PinMock, CheckedDelay>;

fn build(plan: &Plan, config: Config) -> TestDriver {
    Ssd1681::with_config(
        SpiMock::new(&plan.spi),
        PinMock::new(&plan.dc),
        PinMock::new(&plan.rst),
        PinMock::new(&plan.busy),
        CheckedDelay::new(&plan.delay),
        config,
    )
}

fn driver(plan: &Plan) -> TestDriver {
    build(plan, Config::default())
}

/// Checks that every mock saw exactly its planned traffic.
fn finish(epd: TestDriver) {
    let (mut spi, mut dc, mut rst, mut busy, mut delay) = epd.release();
    spi.done();
    dc.done();
    rst.done();
    busy.done();
    delay.done();
}

/// A SPI device whose every transaction fails; embedded-hal-mock's SPI mock cannot inject errors.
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

#[test]
fn constants_match_the_panel() {
    assert_eq!(WIDTH, 200);
    assert_eq!(HEIGHT, 200);
    assert_eq!(BYTES_PER_ROW, 25);
    assert_eq!(FRAME_LEN, 5000);
}

#[test]
fn default_config_timeouts_exceed_typical_times() {
    let config = Config::default();
    assert!(config.full_refresh_timeout_ms > FULL_REFRESH_TYPICAL_MS);
    assert!(config.partial_refresh_timeout_ms > PARTIAL_REFRESH_TYPICAL_MS);
    assert!(config.command_timeout_ms >= 1_000);
}

#[test]
fn deep_sleep_mode_codes() {
    assert_eq!(DeepSleepMode::Mode1.as_u8(), 0x01);
    assert_eq!(DeepSleepMode::Mode2.as_u8(), 0x03);
}

#[test]
fn init_sends_reset_config_fill_and_lut_load() {
    block_on(async {
        let mut epd = driver(&join(&[reset_and_config(), auto_fill(), load_lut()]));
        epd.init().await.unwrap();
        finish(epd);
    })
}

#[test]
fn wake_waits_for_busy_after_hardware_reset_and_skips_ram_fill() {
    block_on(async {
        let busy_after_hw_reset = Plan {
            busy: vec![
                PinTx::get(State::High),
                PinTx::get(State::High),
                PinTx::get(State::Low),
            ],
            delay: vec![DelayTx::delay_ms(1), DelayTx::delay_ms(1)],
            ..Plan::default()
        };
        let mut epd = driver(&join(&[
            reset_events(),
            busy_after_hw_reset,
            cmd(0x12, &[]),
            delay_ms(10),
            idle(),
            cmd(0x01, &[0xC7, 0x00, 0x00]),
            cmd(0x11, &[0x03]),
            cmd(0x44, &[0x00, 0x18]),
            cmd(0x45, &[0x00, 0x00, 0xC7, 0x00]),
            cmd(0x3C, &[0x05]),
            cmd(0x18, &[0x80]),
            load_lut(),
        ]));
        epd.wake().await.unwrap();
        finish(epd);
    })
}

#[test]
fn clear_fills_both_rams_white_then_refreshes() {
    block_on(async {
        let mut epd = driver(&join(&[auto_fill(), full_refresh_events()]));
        epd.clear().await.unwrap();
        finish(epd);
    })
}

#[test]
fn write_frame_targets_bw_ram_with_cursor_reset() {
    block_on(async {
        let frame = test_frame();
        let mut epd = driver(&ram_write(0x24, &frame));
        epd.write_frame(&frame).await.unwrap();
        finish(epd);
    })
}

#[test]
fn write_previous_frame_targets_red_ram() {
    block_on(async {
        let frame = test_frame();
        let mut epd = driver(&ram_write(0x26, &frame));
        epd.write_previous_frame(&frame).await.unwrap();
        finish(epd);
    })
}

#[test]
fn full_refresh_sequence() {
    block_on(async {
        let mut epd = driver(&full_refresh_events());
        epd.full_refresh().await.unwrap();
        finish(epd);
    })
}

#[test]
fn partial_refresh_sequence() {
    block_on(async {
        let mut epd = driver(&partial_refresh_events());
        epd.partial_refresh().await.unwrap();
        finish(epd);
    })
}

#[test]
fn display_full_writes_both_rams_before_refresh() {
    block_on(async {
        let frame = test_frame();
        let mut epd = driver(&join(&[
            ram_write(0x24, &frame),
            ram_write(0x26, &frame),
            full_refresh_events(),
        ]));
        epd.display_full(&frame).await.unwrap();
        finish(epd);
    })
}

#[test]
fn display_partial_refreshes_then_updates_previous_ram() {
    block_on(async {
        let frame = test_frame();
        let mut epd = driver(&join(&[
            ram_write(0x24, &frame),
            partial_refresh_events(),
            ram_write(0x26, &frame),
        ]));
        epd.display_partial(&frame).await.unwrap();
        finish(epd);
    })
}

#[test]
fn deep_sleep_sends_mode_and_does_not_wait() {
    block_on(async {
        // BUSY stays high in deep sleep; the plan has no BUSY reads, so any poll would fail.
        let mut epd = driver(&join(&[cmd(0x10, &[0x01]), cmd(0x10, &[0x03])]));
        epd.deep_sleep(DeepSleepMode::Mode1).await.unwrap();
        epd.deep_sleep(DeepSleepMode::Mode2).await.unwrap();
        finish(epd);
    })
}

#[test]
fn busy_wait_polls_until_low() {
    block_on(async {
        let mut epd = driver(&Plan {
            busy: vec![
                PinTx::get(State::High),
                PinTx::get(State::High),
                PinTx::get(State::Low),
            ],
            delay: vec![DelayTx::delay_ms(1), DelayTx::delay_ms(1)],
            ..Plan::default()
        });
        epd.wait_until_idle(10).await.unwrap();
        finish(epd);
    })
}

#[test]
fn busy_timeout_returns_error_after_the_limit() {
    block_on(async {
        // Four polls and three 1 ms waits for a 3 ms limit.
        let mut epd = driver(&stuck(3));
        assert_eq!(epd.wait_until_idle(3).await, Err(Error::BusyTimeout));
        finish(epd);
    })
}

#[test]
fn stuck_busy_fails_a_refresh_with_the_refresh_timeout() {
    block_on(async {
        let timeout = Config::default().full_refresh_timeout_ms;
        let mut epd = driver(&join(&[
            cmd(0x3C, &[0x05]),
            cmd(0x22, &[0xF7]),
            cmd(0x20, &[]),
            stuck(timeout),
        ]));
        assert_eq!(epd.full_refresh().await, Err(Error::BusyTimeout));
        finish(epd);
    })
}

#[test]
fn bus_error_is_reported() {
    block_on(async {
        let mut epd = Ssd1681::new(
            FailingSpi,
            PinMock::new(&[PinTx::set(State::Low)]),
            PinMock::new(&[]),
            PinMock::new(&[]),
            CheckedDelay::new(&[]),
        );
        assert_eq!(
            epd.write_command(0x12, &[]).await,
            Err(Error::Bus(ErrorKind::Other))
        );
        let (_spi, mut dc, mut rst, mut busy, mut delay) = epd.release();
        dc.done();
        rst.done();
        busy.done();
        delay.done();
    })
}

#[test]
fn pin_errors_name_the_pin() {
    block_on(async {
        let mut epd = driver(&Plan {
            dc: vec![PinTx::set(State::Low).with_error(pin_error())],
            ..Plan::default()
        });
        assert_eq!(
            epd.write_command(0x12, &[]).await,
            Err(Error::Pin(Pin::DataCommand))
        );
        finish(epd);

        let mut epd = driver(&Plan {
            rst: vec![PinTx::set(State::Low).with_error(pin_error())],
            ..Plan::default()
        });
        assert_eq!(epd.hardware_reset().await, Err(Error::Pin(Pin::Reset)));
        finish(epd);

        let mut epd = driver(&Plan {
            busy: vec![PinTx::get(State::Low).with_error(pin_error())],
            ..Plan::default()
        });
        assert_eq!(epd.wait_until_idle(10).await, Err(Error::Pin(Pin::Busy)));
        finish(epd);
    })
}

#[test]
fn custom_config_sets_timeouts() {
    block_on(async {
        let config = Config {
            command_timeout_ms: 5,
            full_refresh_timeout_ms: 7,
            partial_refresh_timeout_ms: 9,
        };
        let mut epd = build(
            &join(&[
                cmd(0x3C, &[0x80]),
                cmd(0x22, &[0xFF]),
                cmd(0x20, &[]),
                stuck(9),
            ]),
            config,
        );
        assert_eq!(epd.config(), config);
        assert_eq!(epd.partial_refresh().await, Err(Error::BusyTimeout));
        finish(epd);
    })
}

#[test]
fn error_display_and_source_work() {
    use core::error::Error as _;
    use std::string::ToString;

    let timeout_err = Error::<std::io::Error>::BusyTimeout;
    assert_eq!(timeout_err.to_string(), "e-paper BUSY timeout");
    assert!(timeout_err.source().is_none());

    let pin_err = Error::<std::io::Error>::Pin(Pin::Busy);
    assert_eq!(pin_err.to_string(), "e-paper pin error: Busy");
    assert!(pin_err.source().is_none());

    let bus_err = Error::Bus(std::io::Error::other("spi fault"));
    assert!(bus_err.source().is_some());
}

#[test]
fn partial_refresh_busy_timeout() {
    block_on(async {
        let timeout = Config::default().partial_refresh_timeout_ms;
        let mut epd = driver(&join(&[
            cmd(0x3C, &[0x80]),
            cmd(0x22, &[0xFF]),
            cmd(0x20, &[]),
            stuck(timeout),
        ]));
        assert_eq!(epd.partial_refresh().await, Err(Error::BusyTimeout));
        finish(epd);
    })
}

#[test]
fn framebuffer_preserves_initial_bytes_and_has_concise_debug() {
    let mut storage = [0xA5u8; FRAME_LEN];
    let mut fb = Framebuffer::new(&mut storage);
    assert_eq!(fb.orientation(), Orientation::Rotate0);
    assert_eq!(fb.as_bytes()[0], 0xA5);

    let formatted = std::format!("{fb:?}");
    assert_eq!(
        formatted,
        "Framebuffer { orientation: Rotate0, buffer_len: 5000 }"
    );

    fb.as_bytes_mut()[0] = 0x5A;
    assert_eq!(fb.as_bytes()[0], 0x5A);

    fb.clear(Color::White);
    assert!(fb.as_bytes().iter().all(|&b| b == 0xFF));
    fb.clear(Color::Black);
    assert!(fb.as_bytes().iter().all(|&b| b == 0x00));
}

#[test]
fn framebuffer_packs_bits_msb_first_and_clips_out_of_bounds() {
    let mut storage = [0u8; FRAME_LEN];
    let mut fb = Framebuffer::new(&mut storage);
    fb.clear(Color::White);

    fb.set_pixel(0, 0, Color::Black);
    fb.set_pixel(7, 0, Color::Black);
    fb.set_pixel(8, 0, Color::Black);
    assert_eq!(fb.as_bytes()[0], 0b0111_1110);
    assert_eq!(fb.as_bytes()[1], 0b0111_1111);
    assert_eq!(fb.pixel(0, 0), Some(Color::Black));
    assert_eq!(fb.pixel(1, 0), Some(Color::White));
    assert_eq!(fb.pixel(7, 0), Some(Color::Black));

    fb.set_pixel(0, 0, Color::White);
    assert_eq!(fb.as_bytes()[0], 0b1111_1110);
    assert_eq!(fb.pixel(0, 0), Some(Color::White));

    // Out-of-bounds reads return None and writes are silently ignored.
    let snapshot = *fb.as_bytes();
    fb.set_pixel(200, 0, Color::Black);
    fb.set_pixel(0, 200, Color::Black);
    fb.set_pixel(u16::MAX, u16::MAX, Color::Black);
    assert_eq!(fb.as_bytes(), &snapshot);
    assert_eq!(fb.pixel(200, 0), None);
    assert_eq!(fb.pixel(0, 200), None);
}

#[test]
fn framebuffer_rotations_map_corners_and_asymmetric_points() {
    // Expected physical (byte_index, bit_mask) when setting logical (0, 0) and (10, 3) black.
    let cases = [
        (Orientation::Rotate0, (0, 0x80), (76, 0x20)),
        (Orientation::Rotate90, (24, 0x01), (274, 0x08)),
        (Orientation::Rotate180, (4999, 0x01), (4923, 0x04)),
        (Orientation::Rotate270, (4975, 0x80), (4725, 0x10)),
    ];

    for (orientation, (corner_byte, corner_mask), (pt_byte, pt_mask)) in cases {
        let mut storage = [0xFFu8; FRAME_LEN];
        let mut fb = Framebuffer::new(&mut storage).with_orientation(orientation);
        assert_eq!(fb.orientation(), orientation);

        fb.set_pixel(0, 0, Color::Black);
        assert_eq!(
            fb.as_bytes()[corner_byte],
            !corner_mask,
            "{orientation:?} corner"
        );
        assert_eq!(fb.pixel(0, 0), Some(Color::Black));
        assert_eq!(fb.pixel(199, 0), Some(Color::White));
        assert_eq!(fb.pixel(0, 199), Some(Color::White));
        assert_eq!(fb.pixel(199, 199), Some(Color::White));

        fb.set_pixel(10, 3, Color::Black);
        assert_eq!(fb.as_bytes()[pt_byte], !pt_mask, "{orientation:?} (10, 3)");
        assert_eq!(fb.pixel(10, 3), Some(Color::Black));
    }

    // Also verify all 4 corners round-trip distinctly under set_orientation.
    let mut storage = [0xFFu8; FRAME_LEN];
    let mut fb = Framebuffer::new(&mut storage);
    fb.set_orientation(Orientation::Rotate90);
    for (x, y) in [(0, 0), (199, 0), (0, 199), (199, 199)] {
        fb.clear(Color::White);
        fb.set_pixel(x, y, Color::Black);
        assert_eq!(fb.pixel(x, y), Some(Color::Black));
        let black_bits: u32 = fb.as_bytes().iter().map(|b| b.count_zeros()).sum();
        assert_eq!(black_bits, 1);
    }
}

#[cfg(feature = "graphics")]
#[test]
fn draw_target_uses_epaper_binary_color_polarity() {
    use embedded_graphics_core::Pixel;
    use embedded_graphics_core::draw_target::DrawTarget;
    use embedded_graphics_core::geometry::{OriginDimensions, Point, Size};
    use embedded_graphics_core::pixelcolor::BinaryColor;
    use embedded_graphics_core::primitives::Rectangle;

    let mut storage = [0u8; FRAME_LEN];
    let mut fb = Framebuffer::new(&mut storage);
    assert_eq!(fb.size(), Size::new(200, 200));

    // BinaryColor::Off = White paper (0xFF); BinaryColor::On = Black ink (0x00).
    DrawTarget::clear(&mut fb, BinaryColor::Off).unwrap();
    assert!(fb.as_bytes().iter().all(|&b| b == 0xFF));

    DrawTarget::clear(&mut fb, BinaryColor::On).unwrap();
    assert!(fb.as_bytes().iter().all(|&b| b == 0x00));

    DrawTarget::clear(&mut fb, BinaryColor::Off).unwrap();
    fb.draw_iter([
        Pixel(Point::new(0, 0), BinaryColor::On),
        Pixel(Point::new(-1, 0), BinaryColor::On),
        Pixel(Point::new(200, 0), BinaryColor::On),
    ])
    .unwrap();
    assert_eq!(fb.pixel(0, 0), Some(Color::Black));
    assert_eq!(fb.as_bytes()[0], 0x7F);

    fb.draw_iter([Pixel(Point::new(0, 0), BinaryColor::Off)])
        .unwrap();
    assert_eq!(fb.pixel(0, 0), Some(Color::White));
    assert_eq!(fb.as_bytes()[0], 0xFF);

    fb.fill_solid(
        &Rectangle::new(Point::new(0, 0), Size::new(8, 1)),
        BinaryColor::On,
    )
    .unwrap();
    assert_eq!(fb.as_bytes()[0], 0x00);
    assert_eq!(fb.as_bytes()[1], 0xFF);
}

fn assert_send<T: Send>() {}

#[test]
fn driver_is_send_when_peripherals_are_send() {
    assert_send::<Ssd1681<SpiMock<u8>, PinMock, PinMock, PinMock, CheckedDelay>>();
    assert_send::<Framebuffer<'_>>();
}

#[cfg(feature = "defmt")]
#[test]
fn public_types_implement_defmt_format() {
    fn assert_format<T: defmt::Format>() {}
    assert_format::<Color>();
    assert_format::<Orientation>();
    assert_format::<Config>();
    assert_format::<DeepSleepMode>();
    assert_format::<Pin>();
    assert_format::<Error<u8>>();
}
