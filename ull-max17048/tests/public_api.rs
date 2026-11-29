use embassy_futures::block_on;
use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTx};
use ull_max17048::{Address, Error, Max17048, VoltageAlert};

fn word(value: u16) -> Vec<u8> {
    Vec::from(value.to_be_bytes())
}

/// One register read: write the register address, repeated start, read two bytes.
fn reg_read(register: u8, value: u16) -> I2cTx {
    I2cTx::write_read(0x36, vec![register], word(value))
}

/// One register write: register address then the word, MSB first.
fn reg_write(register: u8, value: u16) -> I2cTx {
    let [msb, lsb] = value.to_be_bytes();
    I2cTx::write(0x36, vec![register, msb, lsb])
}

#[test]
fn flow_reads_battery_state() {
    let mut gauge = Max17048::with_address(
        I2cMock::new(&[reg_read(0x02, 0xB900), reg_read(0x04, 0x3200)]),
        Address::DEFAULT,
    );
    assert_eq!(gauge.address(), 0x36);

    assert_eq!(block_on(gauge.vcell_millivolts()).unwrap(), 3_700);
    assert_eq!(block_on(gauge.soc_hundredths()).unwrap(), 5_000);

    // release() hands back the bus, with every expected transaction used.
    gauge.release().done();
}

#[test]
fn alert_setup_and_clear_before_deep_sleep() {
    let mut gauge = Max17048::new(I2cMock::new(&[
        // set_low_soc_threshold(15): ATHD = 32 - 15 = 17.
        reg_read(0x0C, 0x971C),
        reg_write(0x0C, 0x9711),
        // set_voltage_alert: 3300 mV -> 0xA5, 4300 mV -> 0xD7.
        reg_write(0x14, 0xA5D7),
        // clear_alert: STATUS, cleared STATUS, CONFIG, CONFIG without ALRT.
        reg_read(0x1A, 0x1000),
        reg_write(0x1A, 0x0000),
        reg_read(0x0C, 0x973C),
        reg_write(0x0C, 0x971C),
    ]));

    block_on(gauge.set_low_soc_threshold(15)).unwrap();
    block_on(gauge.set_voltage_alert(VoltageAlert {
        min_mv: 3300,
        max_mv: 4300,
    }))
    .unwrap();
    let pending = block_on(gauge.clear_alert()).unwrap();

    assert!(pending.soc_low());
    gauge.release().done();
}

#[test]
fn invalid_threshold_is_rejected() {
    let mut gauge = Max17048::new(I2cMock::new(&[]));
    assert_eq!(
        block_on(gauge.set_low_soc_threshold(0)),
        Err(Error::InvalidThreshold)
    );
    gauge.release().done();
}

#[test]
fn raw_register_escape_hatch() {
    let mut gauge = Max17048::new(I2cMock::new(&[
        reg_read(0x08, 0x0012),
        reg_write(0x0A, 0x8030),
    ]));
    assert_eq!(block_on(gauge.read_register(0x08)).unwrap(), 0x0012);
    block_on(gauge.write_register(0x0A, 0x8030)).unwrap();
    gauge.release().done();
}

#[test]
fn smoke() {
    let mut gauge = Max17048::new(I2cMock::new(&[reg_read(0x02, 0xB900)]));
    assert_eq!(block_on(gauge.vcell_millivolts()).unwrap(), 3_700);
    gauge.release().done();
}
