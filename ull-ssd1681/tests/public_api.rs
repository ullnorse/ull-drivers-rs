use embassy_futures::block_on;
use embedded_hal_mock::eh1::{
    delay::{CheckedDelay, Transaction as DelayTx},
    digital::{Mock as PinMock, State, Transaction as PinTx},
    spi::{Mock as SpiMock, Transaction as SpiTx},
};
use ull_ssd1681::{Config, DeepSleepMode, Error, FRAME_LEN, Ssd1681};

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

type TestDriver = Ssd1681<SpiMock<u8>, PinMock, PinMock, PinMock, CheckedDelay>;

fn driver(plan: &Plan) -> TestDriver {
    Ssd1681::new(
        SpiMock::new(&plan.spi),
        PinMock::new(&plan.dc),
        PinMock::new(&plan.rst),
        PinMock::new(&plan.busy),
        CheckedDelay::new(&plan.delay),
    )
}

fn finish(epd: TestDriver) {
    let (mut spi, mut dc, mut rst, mut busy, mut delay) = epd.release();
    spi.done();
    dc.done();
    rst.done();
    busy.done();
    delay.done();
}

fn init_traffic() -> Plan {
    join(&[reset_and_config(), auto_fill(), load_lut()])
}

#[test]
fn flow_and_release() {
    block_on(async {
        let frame = [0xFF; FRAME_LEN];
        let mut epd = driver(&join(&[
            init_traffic(),
            ram_write(0x24, &frame),
            ram_write(0x26, &frame),
            full_refresh_events(),
            ram_write(0x24, &frame),
            partial_refresh_events(),
            ram_write(0x26, &frame),
            cmd(0x10, &[0x01]),
        ]));
        assert_eq!(epd.config(), Config::default());

        epd.init().await.unwrap();
        epd.display_full(&frame).await.unwrap();
        epd.display_partial(&frame).await.unwrap();
        epd.deep_sleep(DeepSleepMode::Mode1).await.unwrap();

        finish(epd);
    })
}

#[test]
fn raw_command_escape_hatch() {
    block_on(async {
        let mut epd = driver(&cmd(0x3C, &[0x05]));
        epd.write_command(0x3C, &[0x05]).await.unwrap();
        finish(epd);
    })
}

#[test]
fn stuck_busy_times_out_instead_of_hanging() {
    block_on(async {
        let mut epd = driver(&stuck(2));
        assert_eq!(epd.wait_until_idle(2).await, Err(Error::BusyTimeout));
        finish(epd);
    })
}

#[test]
fn partial_flow_ends_in_deep_sleep_mode2() {
    block_on(async {
        let frame = [0xFF; FRAME_LEN];
        let mut epd = driver(&join(&[
            init_traffic(),
            ram_write(0x24, &frame),
            partial_refresh_events(),
            ram_write(0x26, &frame),
            cmd(0x10, &[0x03]),
        ]));
        epd.init().await.unwrap();
        epd.display_partial(&frame).await.unwrap();
        epd.deep_sleep(DeepSleepMode::Mode2).await.unwrap();
        finish(epd);
    })
}
