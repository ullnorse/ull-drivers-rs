//! Public API smoke tests for `ull-lis2dw12`.

use embassy_futures::block_on;
use embedded_hal_async::i2c::ErrorKind;
use embedded_hal_mock::eh1::delay::{CheckedDelay, Transaction as DelayTx};
use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTx};
use ull_lis2dw12::{
    Address, Config, Error, FullScale, InterruptMode, InterruptOutput, InterruptPinConfig,
    InterruptPolarity, Lis2dw12, OperatingMode, OutputDataRate, WakeUpConfig,
};

const ADDRESS: u8 = 0x19;

/// One-byte register read: write the register address, repeated start, read.
fn rd(register: u8, value: u8) -> I2cTx {
    I2cTx::write_read(ADDRESS, vec![register], vec![value])
}

/// Single register write.
fn wr(register: u8, value: u8) -> I2cTx {
    I2cTx::write(ADDRESS, vec![register, value])
}

#[test]
fn default_address_is_0x19_and_alternate_is_0x18() {
    let mut i2c = I2cMock::new(&[]);
    let sensor = Lis2dw12::new(i2c.clone());
    assert_eq!(sensor.address(), 0x19);
    let sensor = Lis2dw12::with_address(i2c.clone(), Address::ALTERNATE);
    assert_eq!(sensor.address(), 0x18);
    i2c.done();
}

#[test]
fn start_up_and_read_flow() {
    let mut sensor = Lis2dw12::new(I2cMock::new(&[
        // init: soft reset, poll CTRL2 once, WHO_AM_I.
        wr(0x21, 0x44),
        rd(0x21, 0x04),
        rd(0x0F, 0x44),
        // configure: CTRL6 (+-2 g) then CTRL1 (50 Hz, high performance).
        wr(0x25, 0x00),
        wr(0x20, 0x44),
        // read_acceleration: six-byte burst from OUT_X_L.
        I2cTx::write_read(
            ADDRESS,
            vec![0x28],
            vec![0x00, 0x40, 0x00, 0xC0, 0x04, 0x00],
        ),
    ]));
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(1)]);
    let config = Config {
        odr: OutputDataRate::Hz50,
        mode: OperatingMode::HighPerformance,
        full_scale: FullScale::G2,
        ..Config::default()
    };

    block_on(sensor.init(&mut delay)).unwrap();
    block_on(sensor.configure(&config)).unwrap();
    let mg = block_on(sensor.read_acceleration_mg(&config)).unwrap();

    assert!((mg[0] - 999.424).abs() < 0.001);
    // release() hands back the bus, with every expected transaction used.
    sensor.release().done();
    delay.done();
}

#[test]
fn wake_on_motion_setup_for_an_active_low_latched_pin() {
    let mut sensor = Lis2dw12::new(I2cMock::new(&[
        // set_interrupt_pin_config: CTRL3.
        rd(0x22, 0x00),
        wr(0x22, 0x18),
        // enable_wake_up_interrupt: WAKE_UP_THS, WAKE_UP_DUR, CTRL4, CTRL7,
        // then ALL_INT_SRC to clear stale flags.
        wr(0x34, 0x10),
        wr(0x35, 0x20),
        rd(0x23, 0x00),
        wr(0x23, 0x20),
        rd(0x3F, 0x00),
        wr(0x3F, 0x20),
        rd(0x3B, 0x00),
    ]));
    let pins = InterruptPinConfig {
        polarity: InterruptPolarity::ActiveLow,
        output: InterruptOutput::PushPull,
        mode: InterruptMode::Latched,
    };
    let wake = WakeUpConfig::from_milli_g(FullScale::G2, 500, 1).unwrap();

    block_on(sensor.set_interrupt_pin_config(&pins)).unwrap();
    block_on(sensor.enable_wake_up_interrupt(&wake)).unwrap();

    sensor.release().done();
}

#[test]
fn errors_are_visible_to_callers() {
    let mut sensor = Lis2dw12::new(I2cMock::new(&[rd(0x0F, 0x00)]));
    assert!(matches!(
        block_on(sensor.check_who_am_i()),
        Err(Error::UnexpectedChipId(0x00))
    ));
    sensor.release().done();

    let mut sensor = Lis2dw12::new(I2cMock::new(&[wr(0x20, 0).with_error(ErrorKind::Other)]));
    assert!(matches!(
        block_on(sensor.write_register(0x20, 0)),
        Err(Error::Bus(_))
    ));
    sensor.release().done();
}
