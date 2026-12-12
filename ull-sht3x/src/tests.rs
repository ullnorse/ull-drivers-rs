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
    const BEEF_CRC: u8 = crc8([0xBE, 0xEF]);
    assert_eq!(BEEF_CRC, 0x92);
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
fn converts_units_with_exact_32bit_integer_math() {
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

    // Exhaustive check across all 65,536 u16 ticks against 64-bit reference formulas.
    for ticks in 0..=u16::MAX {
        let raw = RawMeasurement {
            temperature: ticks,
            humidity: ticks,
        };
        let expected_temp = (-45_000 + (175_000 * i64::from(ticks)) / 65_535) as i32;
        let expected_rh = ((10_000 * u64::from(ticks)) / 65_535) as u16;
        assert_eq!(raw.temperature_millicelsius(), expected_temp);
        assert_eq!(raw.relative_humidity_hundredths(), expected_rh);
    }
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
    let mut sensor = Sht3x::new(I2cMock::new(&[I2cTx::write_read(
        ADDRESS,
        vec![0xF3, 0x2D],
        vec![msb, lsb, crc8([msb, lsb]) ^ 0x01],
    )]));

    assert_eq!(
        block_on(sensor.status()),
        Err(Error::Crc {
            word: DataWord::Status,
            expected: crc8([msb, lsb]),
            actual: crc8([msb, lsb]) ^ 0x01,
        })
    );
    sensor.release().done();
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
fn measures_temperature_only_raw_millicelsius_and_celsius() {
    // 0x6666 = 26214 -> -45 + 175 * 26214 / 65535 = 25.0 degC = 25_000 mdegC.
    let i2c = I2cMock::new(&[
        I2cTx::write(ADDRESS, vec![0x24, 0x00]),
        I2cTx::read(ADDRESS, temperature_bytes(0x6666)),
        I2cTx::write(ADDRESS, vec![0x24, 0x0B]),
        I2cTx::read(ADDRESS, temperature_bytes(0x6666)),
        I2cTx::write(ADDRESS, vec![0x24, 0x16]),
        I2cTx::read(ADDRESS, temperature_bytes(0x6666)),
    ]);
    let mut delay = CheckedDelay::new(&[
        DelayTx::delay_ms(15),
        DelayTx::delay_ms(6),
        DelayTx::delay_ms(4),
    ]);
    let mut sensor = Sht3x::new(i2c);

    let raw = block_on(sensor.measure_temperature_raw(&mut delay, Repeatability::High)).unwrap();
    let milli =
        block_on(sensor.measure_temperature_millicelsius(&mut delay, Repeatability::Medium))
            .unwrap();
    let celsius = block_on(sensor.measure_temperature(&mut delay, Repeatability::Low)).unwrap();

    assert_eq!(raw, 0x6666);
    assert_eq!(milli, 25_000);
    assert!((celsius - 25.0).abs() < 0.001);
    sensor.release().done();
    delay.done();
}

#[test]
fn measures_with_clock_stretching() {
    let i2c = I2cMock::new(&[
        I2cTx::write(ADDRESS, vec![0x2C, 0x06]),
        I2cTx::read(ADDRESS, measurement_bytes(0x6666, 0x6666)),
        I2cTx::write(ADDRESS, vec![0x2C, 0x0D]),
        I2cTx::read(ADDRESS, measurement_bytes(0x1111, 0x2222)),
        I2cTx::write(ADDRESS, vec![0x2C, 0x10]),
        I2cTx::read(ADDRESS, temperature_bytes(0x6666)),
    ]);
    let mut sensor = Sht3x::new(i2c);

    let m = block_on(sensor.measure_with_clock_stretching(Repeatability::High)).unwrap();
    assert!((m.temperature_celsius - 25.0).abs() < 0.001);
    assert!((m.relative_humidity - 40.0).abs() < 0.001);

    let raw = block_on(sensor.measure_raw_with_clock_stretching(Repeatability::Medium)).unwrap();
    assert_eq!(
        raw,
        RawMeasurement {
            temperature: 0x1111,
            humidity: 0x2222,
        }
    );

    let t =
        block_on(sensor.measure_temperature_raw_with_clock_stretching(Repeatability::Low)).unwrap();
    assert_eq!(t, 0x6666);

    sensor.release().done();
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
fn art_mode_fetches_raw_and_converted_and_stops() {
    let i2c = I2cMock::new(&[
        I2cTx::write(ADDRESS, vec![0x2B, 0x32]),
        I2cTx::write(ADDRESS, vec![0xE0, 0x00]),
        I2cTx::read(ADDRESS, measurement_bytes(0x6666, 0x6666)),
        I2cTx::write(ADDRESS, vec![0xE0, 0x00]),
        I2cTx::read(ADDRESS, measurement_bytes(0x6666, 0x6666)),
        I2cTx::write(ADDRESS, vec![0x30, 0x93]),
    ]);
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(1)]);

    let mut sensor = block_on(Sht3x::new(i2c).start_art()).unwrap();
    let raw = block_on(sensor.fetch_raw()).unwrap();
    assert_eq!(raw.temperature, 0x6666);
    let m = block_on(sensor.fetch()).unwrap();
    assert!((m.temperature_celsius - 25.0).abs() < 0.001);
    assert!((m.relative_humidity - 40.0).abs() < 0.001);

    let sensor = block_on(sensor.stop_periodic(&mut delay)).unwrap();
    sensor.release().done();
    delay.done();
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
fn heater_and_clear_status_commands_with_and_without_wait() {
    let i2c = I2cMock::new(&[
        I2cTx::write(ADDRESS, vec![0x30, 0x6D]),
        I2cTx::write(ADDRESS, vec![0x30, 0x66]),
        I2cTx::write(ADDRESS, vec![0x30, 0x41]),
        I2cTx::write(ADDRESS, vec![0x30, 0x41]),
        I2cTx::write(ADDRESS, vec![0x30, 0x6D]),
        I2cTx::write(ADDRESS, vec![0x30, 0x66]),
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
        DelayTx::delay_ms(1),
    ]);
    let mut sensor = Sht3x::new(i2c);

    block_on(sensor.set_heater(true)).unwrap();
    block_on(sensor.set_heater(false)).unwrap();
    block_on(sensor.clear_status()).unwrap();
    block_on(sensor.clear_status_and_wait(&mut delay)).unwrap();
    block_on(sensor.set_heater_and_wait(&mut delay, true)).unwrap();
    block_on(sensor.set_heater_and_wait(&mut delay, false)).unwrap();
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
fn reads_status_with_repeated_start_and_exposes_all_bits() {
    let status = 0b1010_0100_0001_0011u16; // alert_pending, heater, temperature_alert, reset, cmd, crc
    let [msb, lsb] = status.to_be_bytes();
    let status2 = 0b0000_1000_0000_0000u16; // humidity_alert only
    let [msb2, lsb2] = status2.to_be_bytes();
    let i2c = I2cMock::new(&[
        I2cTx::write_read(ADDRESS, vec![0xF3, 0x2D], vec![msb, lsb, crc8([msb, lsb])]),
        I2cTx::write_read(
            ADDRESS,
            vec![0xF3, 0x2D],
            vec![msb2, lsb2, crc8([msb2, lsb2])],
        ),
    ]);
    let mut sensor = Sht3x::new(i2c);

    let s1 = block_on(sensor.status()).unwrap();
    assert!(s1.alert_pending());
    assert!(s1.heater_enabled());
    assert!(s1.temperature_alert());
    assert!(!s1.humidity_alert());
    assert!(s1.reset_detected());
    assert!(s1.command_failed());
    assert!(s1.write_checksum_failed());

    let s2 = block_on(sensor.status()).unwrap();
    assert!(s2.humidity_alert());
    assert!(!s2.temperature_alert());
    assert!(!s2.alert_pending());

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
fn break_acquisition_and_raw_escape_hatches_work_from_single_shot_mode() {
    // Models recovery after a cancelled start_periodic_and_wait: Break (0x3093),
    // wait 1 ms, soft_reset (0x30A2), plus raw command/read escape hatches.
    let i2c = I2cMock::new(&[
        I2cTx::write(ADDRESS, vec![0x30, 0x93]),
        I2cTx::write(ADDRESS, vec![0x30, 0xA2]),
        I2cTx::write(ADDRESS, vec![0x37, 0x80]),
        I2cTx::read(ADDRESS, vec![0xAA, 0xBB, 0xCC]),
    ]);
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(2)]);
    let mut sensor = Sht3x::new(i2c);

    block_on(sensor.break_acquisition()).unwrap();
    block_on(sensor.soft_reset(&mut delay)).unwrap();
    block_on(sensor.write_raw_command(0x3780)).unwrap();
    let mut buf = [0u8; 3];
    block_on(sensor.read_raw_bytes(&mut buf)).unwrap();
    assert_eq!(buf, [0xAA, 0xBB, 0xCC]);

    sensor.release().done();
    delay.done();
}

#[test]
fn state_change_error_preserves_driver_across_all_mode_transitions() {
    let i2c = I2cMock::new(&[
        // 1. start_periodic fails -> recover SingleShotMode
        I2cTx::write(ADDRESS, vec![0x21, 0x30]).with_error(ErrorKind::Other),
        // 2. start_periodic_and_wait fails -> recover SingleShotMode (no delay!)
        I2cTx::write(ADDRESS, vec![0x21, 0x30]).with_error(ErrorKind::ArbitrationLoss),
        // 3. start_art fails -> recover SingleShotMode
        I2cTx::write(ADDRESS, vec![0x2B, 0x32]).with_error(ErrorKind::Bus),
        // 4. start_art_and_wait fails -> recover SingleShotMode (no delay!)
        I2cTx::write(ADDRESS, vec![0x2B, 0x32]).with_error(ErrorKind::Overrun),
        // 5. start_art succeeds
        I2cTx::write(ADDRESS, vec![0x2B, 0x32]),
        // 6. stop_periodic fails -> recover ArtMode (no delay!)
        I2cTx::write(ADDRESS, vec![0x30, 0x93]).with_error(ErrorKind::Other),
        // 7. stop_periodic retry succeeds
        I2cTx::write(ADDRESS, vec![0x30, 0x93]),
    ]);
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(1)]);
    let sensor = Sht3x::new(i2c);

    let err = block_on(sensor.start_periodic(Repeatability::High, PeriodicRate::Mps1)).unwrap_err();
    assert_eq!(err.driver().address(), ADDRESS);
    assert_eq!(err.error(), &Error::Bus(ErrorKind::Other));
    assert!(std::format!("{err}").contains("acquisition mode change failed"));
    let (sensor, error) = err.into_parts();
    assert_eq!(error, Error::Bus(ErrorKind::Other));

    let (sensor, error) = block_on(sensor.start_periodic_and_wait(
        &mut delay,
        Repeatability::High,
        PeriodicRate::Mps1,
    ))
    .unwrap_err()
    .into_parts();
    assert_eq!(error, Error::Bus(ErrorKind::ArbitrationLoss));

    let (sensor, error) = block_on(sensor.start_art()).unwrap_err().into_parts();
    assert_eq!(error, Error::Bus(ErrorKind::Bus));

    let (sensor, error) = block_on(sensor.start_art_and_wait(&mut delay))
        .unwrap_err()
        .into_parts();
    assert_eq!(error, Error::Bus(ErrorKind::Overrun));

    let art = block_on(sensor.start_art()).unwrap();
    let (art, error) = block_on(art.stop_periodic(&mut delay))
        .unwrap_err()
        .into_parts();
    assert_eq!(error, Error::Bus(ErrorKind::Other));

    let sensor = block_on(art.stop_periodic(&mut delay)).unwrap();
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
    let sensor = Sht3x::from(I2cMock::new(&[]));
    assert_eq!(sensor.address(), 0x44);
    sensor.release().done();
}

fn assert_send<T: Send>() {}

#[test]
fn driver_is_send_when_i2c_is_send() {
    assert_send::<Sht3x<I2cMock, SingleShotMode>>();
    assert_send::<Sht3x<I2cMock, PeriodicMode>>();
    assert_send::<Sht3x<I2cMock, ArtMode>>();
}
