//! Public API smoke tests for `ull-gc9a01`.

use embassy_futures::block_on;
use embedded_hal_mock::eh1::{
    delay::{CheckedDelay, NoopDelay, Transaction as DelayTx},
    digital::{Mock as PinMock, State, Transaction as PinTx},
    spi::{Mock as SpiMock, Transaction as SpiTx},
};
use ull_gc9a01::{
    Area, Config, FRAME_LEN, Framebuffer, Gc9a01, NoBacklight, Orientation, is_visible,
    visible_span,
};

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

type TestDriver = Gc9a01<SpiMock<u8>, PinMock, PinMock, CheckedDelay, PinMock>;

fn driver(plan: &Plan) -> TestDriver {
    Gc9a01::new(
        SpiMock::new(&plan.spi),
        PinMock::new(&plan.dc),
        PinMock::new(&plan.rst),
        CheckedDelay::new(&plan.delay),
    )
    .with_backlight(PinMock::new(&plan.bl))
}

fn finish(display: TestDriver) {
    let (mut spi, mut dc, mut rst, mut delay, mut bl) = display.release();
    spi.done();
    dc.done();
    rst.done();
    delay.done();
    bl.done();
}

#[test]
fn draw_flow_and_release() {
    block_on(async {
        let area = Area::new(0, 0, 2, 1).unwrap();
        let mut display = driver(&join(&[
            cmd(0x2A, &[0, 0, 0, 1]),
            cmd(0x2B, &[0, 0, 0, 0]),
            ramwr(&[&[0xF8, 0x00, 0xF8, 0x00]]),
            Plan {
                bl: vec![PinTx::set(State::High)],
                ..Plan::default()
            },
            cmd(0x36, &[0x68]),
            cmd(0x10, &[]),
            Plan {
                delay: vec![DelayTx::delay_ms(120)],
                ..Plan::default()
            },
        ]));
        assert_eq!(display.config(), Config::default());

        display.fill_rect(area, 0xF800).await.unwrap();
        display.set_backlight(true).unwrap();
        display
            .set_orientation(Orientation::Rotate90)
            .await
            .unwrap();
        display.sleep_in().await.unwrap();

        finish(display);
    })
}

#[test]
fn raw_command_escape_hatch() {
    block_on(async {
        let mut display = driver(&cmd(0xE8, &[0x34]));
        display.write_command(0xE8, &[0x34]).await.unwrap();
        finish(display);
    })
}

#[test]
fn framebuffer_flush() {
    block_on(async {
        let mut frame = [0u8; FRAME_LEN];
        let mut framebuffer = Framebuffer::full(&mut frame);
        framebuffer.fill(0x001F);
        let expected = 0x001Fu16.to_be_bytes().repeat(FRAME_LEN / 2);

        let mut display = driver(&join(&[
            cmd(0x2A, &[0, 0, 0, 0xEF]),
            cmd(0x2B, &[0, 0, 0, 0xEF]),
            ramwr(&[&expected]),
        ]));
        display.flush(&framebuffer).await.unwrap();
        finish(display);
    })
}

#[test]
fn without_backlight_pin() {
    let display = Gc9a01::new(
        SpiMock::<u8>::new(&[]),
        PinMock::new(&[]),
        PinMock::new(&[]),
        NoopDelay::new(),
    );
    let (mut spi, mut dc, mut rst, _delay, NoBacklight) = display.release();
    spi.done();
    dc.done();
    rst.done();
}

#[test]
fn round_panel_helpers() {
    assert!(is_visible(120, 120));
    assert!(!is_visible(0, 0));
    assert_eq!(visible_span(0), Some((109, 130)));
    assert_eq!(visible_span(120), Some((0, 239)));
}
