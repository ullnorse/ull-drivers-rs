extern crate std;

use crate::types::{parse_raw_measurement, parse_serial_number};
use crate::*;
use core::convert::Infallible;
use embassy_futures::block_on;
use embedded_hal_async::i2c::{ErrorKind, NoAcknowledgeSource};
use embedded_hal_mock::eh1::delay::{CheckedDelay, NoopDelay, Transaction as DelayTx};
use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTx};
use std::vec;
use std::vec::Vec;

const ADDRESS: u8 = 0x44;

/// Command write, then the six-byte response read.
fn command_then_read(address: u8, command: u8, response: Vec<u8>) -> [I2cTx; 2] {
    [
        I2cTx::write(address, vec![command]),
        I2cTx::read(address, response),
    ]
}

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
fn crc_matches_datasheet_example() {
    // Table 6 (p. 9): CRC(0xBEEF) = 0x92.
    assert_eq!(crc8([0xBE, 0xEF]), 0x92);
}

#[test]
fn converts_endpoints() {
    let zero = RawMeasurement {
        temperature: 0,
        humidity: 0,
    };
    // Equations (1)/(2): T = -45 degC and RH = -6 % (cropped to 0).
    assert_eq!(zero.temperature_millicelsius(), -45_000);
    assert_eq!(zero.relative_humidity_hundredths(), 0);
    assert_eq!(zero.temperature_celsius(), -45.0);
    assert_eq!(zero.relative_humidity(), 0.0);

    let full = RawMeasurement {
        temperature: 0xFFFF,
        humidity: 0xFFFF,
    };
    // T = -45 + 175 = 130 degC, RH = -6 + 125 = 119 % (cropped to 100).
    assert_eq!(full.temperature_millicelsius(), 130_000);
    assert_eq!(full.relative_humidity_hundredths(), 10_000);
    assert_eq!(full.temperature_celsius(), 130.0);
    assert_eq!(full.relative_humidity(), 100.0);
}

#[test]
fn converts_hand_computed_points() {
    // 0x6666 = 26214 = 0.4 * 65535, so T = -45 + 0.4 * 175 = 25 degC and
    // RH = -6 + 0.4 * 125 = 44 %.
    let raw = RawMeasurement {
        temperature: 0x6666,
        humidity: 0x6666,
    };
    assert_eq!(
        raw.to_fixed_point(),
        FixedPointMeasurement {
            temperature_millicelsius: 25_000,
            relative_humidity_hundredths: 4_400,
        }
    );
    let measurement = raw.to_measurement();
    assert!((measurement.temperature_celsius - 25.0).abs() < 1e-3);
    assert!((measurement.relative_humidity - 44.0).abs() < 1e-3);

    // 0x8000 = 32768: T = -45 + 175 * 32768 / 65535 = 42.5013 degC,
    // RH = -6 + 125 * 32768 / 65535 = 56.5009 %.
    let raw = RawMeasurement {
        temperature: 0x8000,
        humidity: 0x8000,
    };
    assert_eq!(raw.temperature_millicelsius(), 42_501);
    assert_eq!(raw.relative_humidity_hundredths(), 5_650);
}

#[test]
fn fixed_point_and_float_agree() {
    for raw in [0u16, 1, 1000, 12345, 40000, 65534, 65535] {
        let value = RawMeasurement {
            temperature: raw,
            humidity: raw,
        };
        let fixed = value.to_fixed_point();
        let float = value.to_measurement();
        assert!(
            (fixed.temperature_millicelsius as f32 / 1000.0 - float.temperature_celsius).abs()
                < 0.002
        );
        assert!(
            (f32::from(fixed.relative_humidity_hundredths) / 100.0 - float.relative_humidity).abs()
                < 0.011
        );
    }
}

#[test]
fn rejects_bad_crc_per_word() {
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
fn formats_errors_for_logs() {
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
fn address_validation() {
    assert_eq!(Address::default().as_u8(), 0x44);
    assert_eq!(Address::ALTERNATE.as_u8(), 0x45);
    assert_eq!(Address::custom(0x45), Some(Address::ALTERNATE));
    assert_eq!(Address::custom(0x46), None);
}

#[test]
fn measure_high_writes_command_waits_and_reads_six_bytes() {
    let mut i2c = I2cMock::new(&command_then_read(
        ADDRESS,
        0xFD,
        measurement_bytes(0x6666, 0x6666),
    ));
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(9)]);
    let mut sensor = Sht4x::new(i2c.clone());

    let raw = block_on(sensor.measure_raw(&mut delay, Repeatability::High)).unwrap();

    assert_eq!(raw.temperature, 0x6666);
    i2c.done();
    delay.done();
}

#[test]
fn repeatability_commands_and_delays() {
    for (repeatability, command, delay_ms) in [
        (Repeatability::High, 0xFD, 9),
        (Repeatability::Medium, 0xF6, 5),
        (Repeatability::Low, 0xE0, 2),
    ] {
        let mut i2c = I2cMock::new(&command_then_read(
            ADDRESS,
            command,
            measurement_bytes(0, 0),
        ));
        let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(delay_ms)]);
        let mut sensor = Sht4x::new(i2c.clone());
        block_on(sensor.measure(&mut delay, repeatability)).unwrap();
        i2c.done();
        delay.done();
    }
}

#[test]
fn measure_returns_converted_units() {
    let mut i2c = I2cMock::new(&command_then_read(
        0x45,
        0xE0,
        measurement_bytes(0x6666, 0x6666),
    ));
    let mut sensor = Sht4x::with_address(i2c.clone(), Address::ALTERNATE);

    let measurement = block_on(sensor.measure(&mut NoopDelay::new(), Repeatability::Low)).unwrap();

    assert!((measurement.temperature_celsius - 25.0).abs() < 1e-3);
    assert_eq!(sensor.address(), 0x45);
    i2c.done();
}

#[test]
fn measure_rejects_bad_crc() {
    let mut bytes = measurement_bytes(0x1234, 0x5678);
    bytes[5] ^= 0xFF;
    let mut i2c = I2cMock::new(&command_then_read(ADDRESS, 0xFD, bytes));
    let mut sensor = Sht4x::new(i2c.clone());

    assert!(matches!(
        block_on(sensor.measure_raw(&mut NoopDelay::new(), Repeatability::High)),
        Err(Error::Crc {
            word: DataWord::Humidity,
            ..
        })
    ));
    i2c.done();
}

#[test]
fn reads_serial_number() {
    let mut bytes = word_bytes(0x1234);
    bytes.extend(word_bytes(0x5678));
    let mut i2c = I2cMock::new(&command_then_read(ADDRESS, 0x89, bytes));
    let mut sensor = Sht4x::new(i2c.clone());

    assert_eq!(block_on(sensor.serial_number()).unwrap(), 0x1234_5678);
    i2c.done();
}

#[test]
fn serial_number_checks_both_crcs() {
    let mut bytes = word_bytes(0x1234);
    bytes.extend(word_bytes(0x5678));
    bytes[2] ^= 1;
    assert!(matches!(
        parse_serial_number::<Infallible>(bytes.clone().try_into().unwrap()),
        Err(Error::Crc {
            word: DataWord::SerialHigh,
            ..
        })
    ));
    bytes[2] ^= 1;
    bytes[5] ^= 1;
    assert!(matches!(
        parse_serial_number::<Infallible>(bytes.try_into().unwrap()),
        Err(Error::Crc {
            word: DataWord::SerialLow,
            ..
        })
    ));
}

#[test]
fn soft_reset_writes_command_and_waits() {
    let mut i2c = I2cMock::new(&[I2cTx::write(ADDRESS, vec![0x94])]);
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(1)]);
    let mut sensor = Sht4x::new(i2c.clone());

    block_on(sensor.soft_reset(&mut delay)).unwrap();

    i2c.done();
    delay.done();
}

#[test]
fn heater_commands_match_table_7() {
    for (power, duration, command, delay_ms) in [
        (HeaterPower::Mw200, HeaterDuration::Long, 0x39, 1109),
        (HeaterPower::Mw200, HeaterDuration::Short, 0x32, 119),
        (HeaterPower::Mw110, HeaterDuration::Long, 0x2F, 1109),
        (HeaterPower::Mw110, HeaterDuration::Short, 0x24, 119),
        (HeaterPower::Mw20, HeaterDuration::Long, 0x1E, 1109),
        (HeaterPower::Mw20, HeaterDuration::Short, 0x15, 119),
    ] {
        let mut i2c = I2cMock::new(&command_then_read(
            ADDRESS,
            command,
            measurement_bytes(1, 2),
        ));
        let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(delay_ms)]);
        let mut sensor = Sht4x::new(i2c.clone());

        let raw = block_on(sensor.measure_with_heater_raw(&mut delay, power, duration)).unwrap();

        assert_eq!((raw.temperature, raw.humidity), (1, 2));
        i2c.done();
        delay.done();
    }
}

#[test]
fn raw_escape_hatches() {
    let mut i2c = I2cMock::new(&command_then_read(ADDRESS, 0xAB, vec![1, 2, 3, 4, 5, 6]));
    let mut sensor = Sht4x::new(i2c.clone());

    block_on(sensor.write_command(0xAB)).unwrap();
    assert_eq!(
        block_on(sensor.read_response_raw()).unwrap(),
        [1, 2, 3, 4, 5, 6]
    );
    i2c.done();
}

#[test]
fn bus_errors_propagate() {
    let mut i2c = I2cMock::new(&[I2cTx::write(ADDRESS, vec![0xFD]).with_error(ErrorKind::Other)]);
    let mut sensor = Sht4x::new(i2c.clone());
    assert_eq!(
        block_on(sensor.measure_raw(&mut NoopDelay::new(), Repeatability::High)),
        Err(Error::Bus(ErrorKind::Other))
    );
    i2c.done();

    // Reading before the conversion finished is NACKed by the sensor.
    let no_ack = ErrorKind::NoAcknowledge(NoAcknowledgeSource::Address);
    let mut i2c = I2cMock::new(&[
        I2cTx::write(ADDRESS, vec![0xFD]),
        I2cTx::read(ADDRESS, vec![0; 6]).with_error(no_ack),
    ]);
    let mut sensor = Sht4x::new(i2c.clone());
    assert_eq!(
        block_on(sensor.measure_raw(&mut NoopDelay::new(), Repeatability::High)),
        Err(Error::Bus(no_ack))
    );
    i2c.done();
}

fn assert_send<T: Send>() {}

#[test]
fn driver_is_send_when_i2c_is_send() {
    assert_send::<Sht4x<I2cMock>>();
}
