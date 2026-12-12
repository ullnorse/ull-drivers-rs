//! Public API smoke tests for `ull-max30101`.

use embassy_futures::block_on;
use embedded_hal_async::i2c::ErrorKind;
use embedded_hal_mock::eh1::delay::{CheckedDelay, Transaction as DelayTx};
use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTx};
use ull_max30101::{
    AdcRange, Address, AlmostFull, Config, Error, FifoConfig, FifoRead, InterruptEnable, Led,
    Max30101, Mode, PulseWidth, Sample, SampleRate, Slots, Spo2Config,
};

const ADDRESS: u8 = 0x57;

/// Register read: write the register address, repeated start, read the bytes.
fn rd(register: u8, data: &[u8]) -> I2cTx {
    I2cTx::write_read(ADDRESS, vec![register], data.to_vec())
}

/// Write of a register address followed by its data bytes, in one transfer.
fn wr(bytes: &[u8]) -> I2cTx {
    I2cTx::write(ADDRESS, bytes.to_vec())
}

#[test]
fn default_address_is_0x57() {
    let mut i2c = I2cMock::new(&[]);
    let driver = Max30101::new(i2c.clone());
    assert_eq!(driver.address(), 0x57);
    let driver = Max30101::with_address(i2c.clone(), Address::DEFAULT);
    assert_eq!(driver.address(), 0x57);
    assert_eq!(Address::custom(0x56), None);
    i2c.done();
}

#[test]
fn start_up_and_drain_flow() {
    let mut driver = Max30101::new(I2cMock::new(&[
        // init: reset, MODE after reset, PART_ID.
        wr(&[0x09, 0x40]),
        rd(0x09, &[0x00]),
        rd(0xFF, &[0x15]),
        // configure: FIFO (24 unread -> A_FULL 8), SpO2, LEDs, clear, MODE.
        wr(&[0x08, 0x58]),
        wr(&[0x0A, 0x27]),
        wr(&[0x0C, 0x1F, 0x1F, 0x00, 0x00]),
        wr(&[0x04, 0x00, 0x00, 0x00]),
        wr(&[0x09, 0x03]),
        // read_fifo: WR 3, OVF 0, RD 1: two samples.
        rd(0x04, &[0x03, 0x00, 0x01]),
        // Red 0x00001, IR 0x00002; red 0x3FFFF, IR 0x20000 (18-bit, spo2).
        rd(
            0x07,
            &[
                0x00, 0x00, 0x01, 0x00, 0x00, 0x02, 0x03, 0xFF, 0xFF, 0x02, 0x00, 0x00,
            ],
        ),
    ]));
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(1)]);
    let config = Config {
        mode: Mode::Spo2,
        spo2: Spo2Config {
            adc_range: AdcRange::Na4096,
            sample_rate: SampleRate::Hz100,
            pulse_width: PulseWidth::Us411,
        },
        fifo: FifoConfig {
            almost_full: AlmostFull::unread(24).unwrap(),
            ..FifoConfig::default()
        },
        ..Config::default()
    };

    block_on(driver.init(&mut delay)).unwrap();
    block_on(driver.configure(&config)).unwrap();
    let mut samples = [Sample::default(); 4];
    let read = block_on(driver.read_fifo(&mut samples)).unwrap();

    assert_eq!(
        read,
        FifoRead {
            samples: 2,
            lost: 0
        }
    );
    assert_eq!(samples[0].red, Some(1));
    assert_eq!(samples[0].ir, Some(2));
    assert_eq!(samples[1].red, Some(0x3FFFF));
    assert_eq!(samples[1].ir, Some(0x20000));
    assert_eq!(samples[1].green, None);
    // release() hands back the bus, with every expected transaction used.
    driver.release().done();
    delay.done();
}

#[test]
fn interrupts_and_raw_registers() {
    let mut driver = Max30101::new(I2cMock::new(&[
        wr(&[0x02, 0x80, 0x00]),
        rd(0x00, &[0x80, 0x00]),
        rd(0x08, &[0x42]),
    ]));

    block_on(driver.set_interrupt_enable(InterruptEnable {
        a_full: true,
        ..InterruptEnable::default()
    }))
    .unwrap();
    assert!(block_on(driver.interrupt_status()).unwrap().a_full);
    assert_eq!(block_on(driver.read_register(0x08)).unwrap(), 0x42);
    driver.release().done();
}

#[test]
fn multi_led_config_is_validated() {
    assert_eq!(Slots::new(&[Led::Red, Led::Green, Led::Red]), None);
    let slots = Slots::new(&[Led::Red, Led::Ir, Led::Green]).unwrap();
    // Three LEDs at 400 sps leave no room for 411 us pulses.
    let config = Config {
        mode: Mode::MultiLed(slots),
        spo2: Spo2Config {
            sample_rate: SampleRate::Hz400,
            ..Spo2Config::default()
        },
        ..Config::default()
    };
    assert!(!config.is_valid());
    let mut driver = Max30101::new(I2cMock::new(&[]));
    assert!(matches!(
        block_on(driver.configure(&config)),
        Err(Error::InvalidConfig)
    ));
    assert_eq!(config.mode.slots().count(), 3);
    driver.release().done();
}

#[test]
fn errors_are_visible_to_callers() {
    let mut driver = Max30101::new(I2cMock::new(&[rd(0xFF, &[0x00])]));
    assert!(matches!(
        block_on(driver.check_part_id()),
        Err(Error::UnexpectedPartId(0x00))
    ));
    assert!(matches!(
        block_on(driver.read_fifo(&mut [Sample::default(); 1])),
        Err(Error::NotConfigured)
    ));
    driver.release().done();

    let mut driver = Max30101::new(I2cMock::new(&[wr(&[0x09, 0]).with_error(ErrorKind::Other)]));
    assert!(matches!(
        block_on(driver.write_register(0x09, 0)),
        Err(Error::Bus(_))
    ));
    driver.release().done();
}
