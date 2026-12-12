//! Public API smoke tests for `ull-sht4x`.

use embassy_futures::block_on;
use embedded_hal_mock::eh1::delay::{CheckedDelay, NoopDelay, Transaction as DelayTx};
use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTx};
use ull_sht4x::{Address, Error, HeaterDuration, HeaterPower, Repeatability, Sht4x, crc8};

fn word_bytes(word: u16) -> Vec<u8> {
    let [msb, lsb] = word.to_be_bytes();
    Vec::from([msb, lsb, crc8([msb, lsb])])
}

fn measurement_bytes(temperature: u16, humidity: u16) -> Vec<u8> {
    let mut bytes = word_bytes(temperature);
    bytes.extend(word_bytes(humidity));
    bytes
}

#[test]
fn flow_with_alternate_and_cd1b_addresses() {
    for (address, raw_addr) in [(Address::ALTERNATE, 0x45), (Address::CD1B, 0x46)] {
        let i2c = I2cMock::new(&[
            I2cTx::write(raw_addr, vec![0xFD]),
            I2cTx::read(raw_addr, measurement_bytes(0x6666, 0x6666)),
        ]);
        let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(9)]);
        let mut sensor = Sht4x::with_address(i2c, address);

        let fixed = block_on(sensor.measure_raw(&mut delay, Repeatability::High))
            .unwrap()
            .to_fixed_point();

        assert_eq!(fixed.temperature_millicelsius, 25_000);
        assert_eq!(fixed.relative_humidity_hundredths, 4_400);
        // release() hands back the bus, with every expected transaction used.
        sensor.release().done();
        delay.done();
    }
}

#[test]
fn default_address_and_serial_number() {
    let mut bytes = word_bytes(0xDEAD);
    bytes.extend(word_bytes(0xBEEF));
    let mut sensor = Sht4x::new(I2cMock::new(&[
        I2cTx::write(0x44, vec![0x89]),
        I2cTx::read(0x44, bytes),
    ]));

    assert_eq!(sensor.address(), 0x44);
    assert_eq!(block_on(sensor.serial_number()).unwrap(), 0xDEAD_BEEF);
    sensor.release().done();
}

#[test]
fn bad_crc_is_reported() {
    let mut bytes = measurement_bytes(1, 2);
    bytes[2] ^= 1;
    let mut sensor = Sht4x::new(I2cMock::new(&[
        I2cTx::write(0x44, vec![0xE0]),
        I2cTx::read(0x44, bytes),
    ]));

    assert!(matches!(
        block_on(sensor.measure(&mut NoopDelay::new(), Repeatability::Low)),
        Err(Error::Crc { .. })
    ));
    sensor.release().done();
}

#[test]
fn heater_raw_escape_hatch() {
    let mut sensor = Sht4x::new(I2cMock::new(&[
        I2cTx::write(0x44, vec![0x32]),
        I2cTx::read(0x44, measurement_bytes(1, 2)),
    ]));

    let raw = block_on(sensor.measure_with_heater_raw(
        &mut NoopDelay::new(),
        HeaterPower::Mw200,
        HeaterDuration::Short,
    ))
    .unwrap();

    assert_eq!(raw.temperature, 1);
    sensor.release().done();
}
