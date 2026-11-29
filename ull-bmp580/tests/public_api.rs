use embassy_futures::block_on;
use embedded_hal_mock::eh1::delay::{CheckedDelay, NoopDelay, Transaction as DelayTx};
use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTx};
use ull_bmp580::{
    Address, Bmp580, Config, Error, InterruptConfig, InterruptMode, InterruptOutput,
    InterruptPolarity, OutputDataRate, Oversampling, PowerMode,
};

/// Register read: write the register address, repeated start, read the bytes.
fn read_regs(address: u8, register: u8, data: &[u8]) -> I2cTx {
    I2cTx::write_read(address, vec![register], data.to_vec())
}

/// Single register write.
fn write_reg(address: u8, register: u8, value: u8) -> I2cTx {
    I2cTx::write(address, vec![register, value])
}

#[test]
fn forced_measurement_flow_on_default_address() {
    let data = [0x00, 0x00, 0x19, 0x40, 0xF3, 0x62];
    let mut sensor = Bmp580::new(I2cMock::new(&[
        // init: soft reset, CHIP_ID, STATUS, INT_STATUS.
        write_reg(0x46, 0x7E, 0xB6),
        read_regs(0x46, 0x01, &[0x50]),
        read_regs(0x46, 0x28, &[0x02]),
        read_regs(0x46, 0x27, &[0x10]),
        // configure from standby.
        read_regs(0x46, 0x37, &[0x70]),
        write_reg(0x46, 0x31, 0x00),
        write_reg(0x46, 0x36, 0x50),
        write_reg(0x46, 0x37, 0x70),
        // measure_forced: OSR/ODR, trigger forced mode, burst read.
        read_regs(0x46, 0x36, &[0x50, 0x70]),
        write_reg(0x46, 0x37, 0x72),
        read_regs(0x46, 0x1D, &data),
    ]));
    // init waits the 2 ms reset; configure is in standby already; forced
    // conversion at the default 1x / 4x oversampling waits 9 ms.
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(2), DelayTx::delay_ms(9)]);
    assert_eq!(sensor.address(), 0x46);

    block_on(sensor.init(&mut delay)).unwrap();
    block_on(sensor.configure(&mut delay, &Config::default())).unwrap();
    let measurement = block_on(sensor.measure_forced(&mut delay))
        .unwrap()
        .to_fixed_point();

    assert_eq!(measurement.temperature_millicelsius, 25_000);
    assert_eq!(measurement.pressure_millipascal, 101_325_000);
    // release() hands back the bus, with every expected transaction used.
    sensor.release().done();
    delay.done();
}

#[test]
fn alternate_address_is_used_on_the_wire() {
    let mut sensor = Bmp580::with_address(
        I2cMock::new(&[read_regs(0x47, 0x01, &[0x50])]),
        Address::ALTERNATE,
    );
    block_on(sensor.check_chip_id()).unwrap();
    sensor.release().done();
}

#[test]
fn interrupt_default_keeps_open_drain_active_low() {
    let mut sensor = Bmp580::new(I2cMock::new(&[
        write_reg(0x46, 0x15, 0x00),
        read_regs(0x46, 0x27, &[0x00]),
        // Reset value 0x35 plus int_en: open drain and active low are untouched.
        write_reg(0x46, 0x14, 0x3D),
        write_reg(0x46, 0x15, 0x01),
    ]));

    block_on(sensor.configure_data_ready_interrupt(&InterruptConfig::default())).unwrap();

    assert_eq!(
        InterruptConfig::default().output,
        InterruptOutput::OpenDrain
    );
    assert_eq!(
        InterruptConfig::default().polarity,
        InterruptPolarity::ActiveLow
    );
    assert_eq!(InterruptConfig::default().mode, InterruptMode::Latched);
    sensor.release().done();
}

#[test]
fn invalid_config_and_wrong_chip_are_errors() {
    let mut sensor = Bmp580::new(I2cMock::new(&[read_regs(0x46, 0x01, &[0x51])]));
    assert_eq!(
        block_on(sensor.check_chip_id()),
        Err(Error::UnexpectedChipId(0x51))
    );
    let bad = InterruptConfig {
        output: InterruptOutput::PushPull,
        drive_strength: 15,
        ..InterruptConfig::default()
    };
    assert_eq!(
        block_on(sensor.set_interrupt_config(&bad, true)),
        Err(Error::InvalidConfig)
    );
    sensor.release().done();
}

#[test]
fn normal_mode_with_odr_and_raw_registers() {
    let config = Config {
        odr: OutputDataRate::Hz10,
        osr_pressure: Oversampling::X16,
        ..Config::default()
    };
    let mut sensor = Bmp580::new(I2cMock::new(&[
        // configure from standby: IIR, OSR (press_en | 4 << 3), ODR 10 Hz.
        read_regs(0x46, 0x37, &[0x70]),
        write_reg(0x46, 0x31, 0x00),
        write_reg(0x46, 0x36, 0x60),
        write_reg(0x46, 0x37, 0x5C),
        // set_power_mode(Normal) keeps the ODR bits.
        read_regs(0x46, 0x37, &[0x5C]),
        write_reg(0x46, 0x37, 0x5D),
        // raw escape hatch.
        write_reg(0x46, 0x34, 0x32),
    ]));

    block_on(sensor.configure(&mut NoopDelay::new(), &config)).unwrap();
    block_on(sensor.set_power_mode(PowerMode::Normal)).unwrap();
    block_on(sensor.write_register(0x34, 0x32)).unwrap();
    sensor.release().done();
}

#[test]
fn smoke() {
    let mut sensor = Bmp580::new(I2cMock::new(&[
        read_regs(0x46, 0x36, &[0x50, 0x70]),
        write_reg(0x46, 0x37, 0x72),
        read_regs(0x46, 0x1D, &[0; 6]),
    ]));
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(9)]);

    let raw = block_on(sensor.measure_forced(&mut delay)).unwrap();

    assert_eq!(raw.temperature_millicelsius(), 0);
    sensor.release().done();
    delay.done();
}
