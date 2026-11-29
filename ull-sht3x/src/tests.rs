extern crate std;

use core::convert::Infallible;
use embassy_futures::block_on;
use embedded_hal_async::i2c::{ErrorKind, NoAcknowledgeSource};
use embedded_hal_mock::eh1::delay::{CheckedDelay, Transaction as DelayTx};
use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTx};
use std::vec;
use std::vec::Vec;

use crate::types::parse_raw_measurement;
use crate::*;

const ADDRESS: u8 = 0x44;

fn measurement_bytes(temperature: u16, humidity: u16) -> Vec<u8> {
    let [t_msb, t_lsb] = temperature.to_be_bytes();
    let [h_msb, h_lsb] = humidity.to_be_bytes();
    Vec::from([
        t_msb,
        t_lsb,
        crc8([t_msb, t_lsb]),
        h_msb,
        h_lsb,
        crc8([h_msb, h_lsb]),
    ])
}

fn temperature_bytes(temperature: u16) -> Vec<u8> {
    let [msb, lsb] = temperature.to_be_bytes();
    Vec::from([msb, lsb, crc8([msb, lsb])])
}

#[test]
fn crc_matches_datasheet_example() {
    assert_eq!(crc8([0xBE, 0xEF]), 0x92);
}

#[test]
fn parses_raw_measurement_and_converts_units() {
    let raw =
        parse_raw_measurement::<Infallible>(measurement_bytes(0, 0).try_into().unwrap()).unwrap();

    assert_eq!(raw.temperature, 0);
    assert_eq!(raw.humidity, 0);
    assert_eq!(raw.temperature_celsius(), -45.0);
    assert_eq!(raw.relative_humidity(), 0.0);

    let raw =
        parse_raw_measurement::<Infallible>(measurement_bytes(0xFFFF, 0xFFFF).try_into().unwrap())
            .unwrap();

    assert_eq!(raw.temperature_celsius(), 130.0);
    assert_eq!(raw.relative_humidity(), 100.0);
}

#[test]
fn converts_units_with_integer_only_math() {
    let raw = RawMeasurement {
        temperature: 0,
        humidity: 0,
    };

    assert_eq!(raw.temperature_millicelsius(), -45_000);
    assert_eq!(raw.relative_humidity_hundredths(), 0);
    assert_eq!(
        raw.to_fixed_point(),
        FixedPointMeasurement {
            temperature_millicelsius: -45_000,
            relative_humidity_hundredths: 0,
        }
    );

    let raw = RawMeasurement {
        temperature: 0xFFFF,
        humidity: 0xFFFF,
    };

    assert_eq!(raw.temperature_millicelsius(), 130_000);
    assert_eq!(raw.relative_humidity_hundredths(), 10_000);
}

#[test]
fn rejects_bad_temperature_crc() {
    let mut bytes = measurement_bytes(0x1234, 0x5678);
    bytes[2] ^= 0x01;

    assert_eq!(
        parse_raw_measurement::<Infallible>(bytes.try_into().unwrap()),
        Err(Error::Crc {
            word: DataWord::Temperature,
            expected: crc8([0x12, 0x34]),
            actual: crc8([0x12, 0x34]) ^ 0x01,
        })
    );
}

#[test]
fn rejects_bad_humidity_crc() {
    let mut bytes = measurement_bytes(0x1234, 0x5678);
    bytes[5] ^= 0x01;

    assert_eq!(
        parse_raw_measurement::<Infallible>(bytes.try_into().unwrap()),
        Err(Error::Crc {
            word: DataWord::Humidity,
            expected: crc8([0x56, 0x78]),
            actual: crc8([0x56, 0x78]) ^ 0x01,
        })
    );
}

#[test]
fn rejects_bad_status_crc() {
    let status = 0x1234u16;
    let [msb, lsb] = status.to_be_bytes();
    let mut i2c = I2cMock::new(&[
        I2cTx::write(ADDRESS, vec![0xF3, 0x2D]),
        I2cTx::read(ADDRESS, vec![msb, lsb, crc8([msb, lsb]) ^ 0x01]),
    ]);
    let mut sensor = Sht3x::new(i2c.clone());

    assert_eq!(
        block_on(sensor.status()),
        Err(Error::Crc {
            word: DataWord::Status,
            expected: crc8([msb, lsb]),
            actual: crc8([msb, lsb]) ^ 0x01,
        })
    );
    i2c.done();
}

#[test]
fn formats_crc_errors_for_logs() {
    let error = Error::<Infallible>::Crc {
        word: DataWord::Humidity,
        expected: 0x92,
        actual: 0x93,
    };

    assert_eq!(
        std::format!("{error}"),
        "CRC mismatch for Humidity: expected 0x92, got 0x93"
    );
}

#[test]
fn measures_single_shot_high_repeatability_without_clock_stretching() {
    let i2c = I2cMock::new(&[
        I2cTx::write(ADDRESS, vec![0x24, 0x00]),
        I2cTx::read(ADDRESS, measurement_bytes(0x6666, 0x8000)),
    ]);
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(15)]);
    let mut sensor = Sht3x::new(i2c);

    let raw = block_on(sensor.measure_raw(&mut delay, Repeatability::High)).unwrap();

    assert_eq!(raw.temperature, 0x6666);
    assert_eq!(raw.humidity, 0x8000);
    sensor.release().done();
    delay.done();
}

#[test]
fn measures_temperature_only_with_short_read() {
    // The three-byte read is part of the expected traffic.
    let i2c = I2cMock::new(&[
        I2cTx::write(ADDRESS, vec![0x24, 0x00]),
        I2cTx::read(ADDRESS, temperature_bytes(0x6666)),
    ]);
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(15)]);
    let mut sensor = Sht3x::new(i2c);

    let raw = block_on(sensor.measure_temperature_raw(&mut delay, Repeatability::High)).unwrap();

    assert_eq!(raw, 0x6666);
    sensor.release().done();
    delay.done();
}

#[test]
fn repeatability_delay_tables_match_datasheet_maxima() {
    assert_eq!(Repeatability::Low.delay_ms(), 4);
    assert_eq!(Repeatability::Medium.delay_ms(), 6);
    assert_eq!(Repeatability::High.delay_ms(), 15);

    assert_eq!(Repeatability::Low.low_voltage_delay_ms(), 5);
    assert_eq!(Repeatability::Medium.low_voltage_delay_ms(), 7);
    assert_eq!(Repeatability::High.low_voltage_delay_ms(), 16);
}

#[test]
fn periodic_commands_match_datasheet_table() {
    let expected = [
        (PeriodicRate::Mps0_5, Repeatability::High, 0x2032),
        (PeriodicRate::Mps0_5, Repeatability::Medium, 0x2024),
        (PeriodicRate::Mps0_5, Repeatability::Low, 0x202F),
        (PeriodicRate::Mps1, Repeatability::High, 0x2130),
        (PeriodicRate::Mps1, Repeatability::Medium, 0x2126),
        (PeriodicRate::Mps1, Repeatability::Low, 0x212D),
        (PeriodicRate::Mps2, Repeatability::High, 0x2236),
        (PeriodicRate::Mps2, Repeatability::Medium, 0x2220),
        (PeriodicRate::Mps2, Repeatability::Low, 0x222B),
        (PeriodicRate::Mps4, Repeatability::High, 0x2334),
        (PeriodicRate::Mps4, Repeatability::Medium, 0x2322),
        (PeriodicRate::Mps4, Repeatability::Low, 0x2329),
        (PeriodicRate::Mps10, Repeatability::High, 0x2737),
        (PeriodicRate::Mps10, Repeatability::Medium, 0x2721),
        (PeriodicRate::Mps10, Repeatability::Low, 0x272A),
    ];

    for (rate, repeatability, command) in expected {
        assert_eq!(rate.command(repeatability), command);
    }
}

#[test]
fn uses_alternate_address_and_periodic_commands() {
    let i2c = I2cMock::new(&[
        I2cTx::write(0x45, vec![0x23, 0x22]),
        I2cTx::write(0x45, vec![0xE0, 0x00]),
        I2cTx::read(0x45, measurement_bytes(0x1111, 0x2222)),
    ]);
    let sensor = Sht3x::with_address(i2c, Address::ALTERNATE);

    let mut sensor =
        block_on(sensor.start_periodic(Repeatability::Medium, PeriodicRate::Mps4)).unwrap();
    let raw = block_on(sensor.fetch_raw()).unwrap();

    assert_eq!(raw.temperature, 0x1111);
    assert_eq!(raw.humidity, 0x2222);
    sensor.release().done();
}

#[test]
fn fetch_maps_not_ready_nack() {
    let i2c = I2cMock::new(&[
        I2cTx::write(ADDRESS, vec![0x21, 0x2D]),
        I2cTx::write(ADDRESS, vec![0xE0, 0x00]),
        I2cTx::read(ADDRESS, vec![0; 6])
            .with_error(ErrorKind::NoAcknowledge(NoAcknowledgeSource::Address)),
    ]);
    let sensor = Sht3x::new(i2c);
    let mut sensor =
        block_on(sensor.start_periodic(Repeatability::Low, PeriodicRate::Mps1)).unwrap();

    assert_eq!(block_on(sensor.fetch_raw()), Err(Error::NotReady));
    sensor.release().done();
}

#[test]
fn fetch_propagates_data_nack_as_i2c_error() {
    let i2c = I2cMock::new(&[
        I2cTx::write(ADDRESS, vec![0x21, 0x2D]),
        I2cTx::write(ADDRESS, vec![0xE0, 0x00]),
        I2cTx::read(ADDRESS, vec![0; 6])
            .with_error(ErrorKind::NoAcknowledge(NoAcknowledgeSource::Data)),
    ]);
    let sensor = Sht3x::new(i2c);
    let mut sensor =
        block_on(sensor.start_periodic(Repeatability::Low, PeriodicRate::Mps1)).unwrap();

    assert_eq!(
        block_on(sensor.fetch_raw()),
        Err(Error::Bus(ErrorKind::NoAcknowledge(
            NoAcknowledgeSource::Data
        )))
    );
    sensor.release().done();
}

#[test]
fn fetch_propagates_other_i2c_error() {
    let i2c = I2cMock::new(&[
        I2cTx::write(ADDRESS, vec![0x21, 0x2D]),
        I2cTx::write(ADDRESS, vec![0xE0, 0x00]),
        I2cTx::read(ADDRESS, vec![0; 6]).with_error(ErrorKind::Other),
    ]);
    let sensor = Sht3x::new(i2c);
    let mut sensor =
        block_on(sensor.start_periodic(Repeatability::Low, PeriodicRate::Mps1)).unwrap();

    assert_eq!(
        block_on(sensor.fetch_raw()),
        Err(Error::Bus(ErrorKind::Other))
    );
    sensor.release().done();
}

#[test]
fn configuration_wait_variants_enforce_command_gap() {
    let i2c = I2cMock::new(&[
        I2cTx::write(ADDRESS, vec![0x30, 0x41]),
        I2cTx::write(ADDRESS, vec![0x30, 0x6D]),
        I2cTx::write(ADDRESS, vec![0x2B, 0x32]),
        I2cTx::write(ADDRESS, vec![0x30, 0x93]),
        I2cTx::write(ADDRESS, vec![0x21, 0x2D]),
    ]);
    let mut delay = CheckedDelay::new(&[
        DelayTx::delay_ms(1),
        DelayTx::delay_ms(1),
        DelayTx::delay_ms(1),
        DelayTx::delay_ms(1),
        DelayTx::delay_ms(1),
    ]);
    let mut sensor = Sht3x::new(i2c);

    block_on(sensor.clear_status_and_wait(&mut delay)).unwrap();
    block_on(sensor.set_heater_and_wait(&mut delay, true)).unwrap();
    let sensor = block_on(sensor.start_art_and_wait(&mut delay)).unwrap();
    let sensor = block_on(sensor.stop_periodic(&mut delay)).unwrap();
    let sensor = block_on(sensor.start_periodic_and_wait(
        &mut delay,
        Repeatability::Low,
        PeriodicRate::Mps1,
    ))
    .unwrap();

    sensor.release().done();
    delay.done();
}

#[test]
fn reads_status_and_exposes_bits() {
    let status = 0b1010_0000_0001_0011u16;
    let [msb, lsb] = status.to_be_bytes();
    let i2c = I2cMock::new(&[
        I2cTx::write(ADDRESS, vec![0xF3, 0x2D]),
        I2cTx::read(ADDRESS, vec![msb, lsb, crc8([msb, lsb])]),
    ]);
    let mut sensor = Sht3x::new(i2c);

    let status = block_on(sensor.status()).unwrap();

    assert!(status.alert_pending());
    assert!(status.heater_enabled());
    assert!(status.reset_detected());
    assert!(status.command_failed());
    assert!(status.write_checksum_failed());
    assert!(!status.humidity_alert());
    sensor.release().done();
}

#[test]
fn sends_general_call_reset_to_address_zero() {
    let i2c = I2cMock::new(&[I2cTx::write(0x00, vec![0x06])]);
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(2)]);
    let mut sensor = Sht3x::new(i2c);

    block_on(sensor.general_call_reset(&mut delay)).unwrap();

    sensor.release().done();
    delay.done();
}

#[test]
fn measure_uses_single_shot_delay_and_reads_measurement() {
    let i2c = I2cMock::new(&[
        I2cTx::write(ADDRESS, vec![0x24, 0x00]),
        I2cTx::read(ADDRESS, measurement_bytes(0x6666, 0x8000)),
    ]);
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(15)]);
    let mut sensor = Sht3x::new(i2c);

    let raw = block_on(sensor.measure_raw(&mut delay, Repeatability::High)).unwrap();

    assert_eq!(raw.temperature, 0x6666);
    assert_eq!(raw.humidity, 0x8000);
    sensor.release().done();
    delay.done();
}

#[test]
fn periodic_commands_match_expected_sequence() {
    let i2c = I2cMock::new(&[
        I2cTx::write(0x45, vec![0x23, 0x22]),
        I2cTx::write(0x45, vec![0xE0, 0x00]),
        I2cTx::read(0x45, measurement_bytes(0x1111, 0x2222)),
    ]);
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(1)]);
    let sensor = Sht3x::with_address(i2c, Address::ALTERNATE);

    let mut sensor = block_on(sensor.start_periodic_and_wait(
        &mut delay,
        Repeatability::Medium,
        PeriodicRate::Mps4,
    ))
    .unwrap();
    let raw = block_on(sensor.fetch_raw()).unwrap();

    assert_eq!(raw.temperature, 0x1111);
    assert_eq!(raw.humidity, 0x2222);
    sensor.release().done();
    delay.done();
}

#[test]
fn general_call_reset_waits_and_uses_address_zero() {
    let i2c = I2cMock::new(&[I2cTx::write(0x00, vec![0x06])]);
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(2)]);
    let mut sensor = Sht3x::new(i2c);

    block_on(sensor.general_call_reset(&mut delay)).unwrap();

    sensor.release().done();
    delay.done();
}

#[test]
fn status_reads_and_validates_crc() {
    let status = 0b1010_0000_0001_0011u16;
    let [msb, lsb] = status.to_be_bytes();
    let i2c = I2cMock::new(&[
        I2cTx::write(ADDRESS, vec![0xF3, 0x2D]),
        I2cTx::read(ADDRESS, vec![msb, lsb, crc8([msb, lsb])]),
    ]);
    let mut sensor = Sht3x::new(i2c);

    let status = block_on(sensor.status()).unwrap();

    assert!(status.alert_pending());
    assert!(status.heater_enabled());
    assert!(status.reset_detected());
    assert!(status.command_failed());
    assert!(status.write_checksum_failed());
    assert!(!status.humidity_alert());
    sensor.release().done();
}

#[test]
fn reset_and_break_commands_wait_long_enough() {
    let i2c = I2cMock::new(&[
        I2cTx::write(ADDRESS, vec![0x21, 0x2D]),
        I2cTx::write(ADDRESS, vec![0x30, 0x93]),
        I2cTx::write(ADDRESS, vec![0x30, 0xA2]),
    ]);
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(1), DelayTx::delay_ms(2)]);
    let sensor = Sht3x::new(i2c);

    let sensor = block_on(sensor.start_periodic(Repeatability::Low, PeriodicRate::Mps1)).unwrap();
    let mut sensor = block_on(sensor.stop_periodic(&mut delay)).unwrap();
    block_on(sensor.soft_reset(&mut delay)).unwrap();

    sensor.release().done();
    delay.done();
}

#[test]
fn custom_address_accepts_only_supported_sensor_addresses() {
    assert_eq!(Address::custom(0x44), Some(Address::DEFAULT));
    assert_eq!(Address::custom(0x45), Some(Address::ALTERNATE));
    assert_eq!(Address::custom(0x00), None);
    assert_eq!(Address::custom(0x43), None);
    assert_eq!(Address::custom(0x46), None);
    assert_eq!(Address::custom(0x7F), None);
}

#[test]
fn address_default_is_sensor_default() {
    assert_eq!(Address::default(), Address::DEFAULT);
    assert_eq!(Address::default().as_u8(), 0x44);
}

#[test]
fn driver_can_be_created_from_i2c_directly() {
    let mut i2c = I2cMock::new(&[]);
    let sensor = Sht3x::from(i2c.clone());
    assert_eq!(sensor.address(), 0x44);
    i2c.done();
}

fn assert_send<T: Send>() {}

#[test]
fn driver_is_send_when_i2c_is_send() {
    assert_send::<Sht3x<I2cMock>>();
}
