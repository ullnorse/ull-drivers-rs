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
fn wake_skips_the_ram_fill() {
    block_on(async {
        let mut epd = driver(&join(&[reset_and_config(), load_lut()]));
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
fn error_display_is_readable() {
    use std::string::ToString;
    assert_eq!(
        Error::<ErrorKind>::BusyTimeout.to_string(),
        "e-paper BUSY timeout"
    );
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
