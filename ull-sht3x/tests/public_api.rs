//! Public API smoke tests for `ull-sht3x`.

use embassy_futures::block_on;
use embedded_hal_async::i2c::{ErrorKind, NoAcknowledgeSource};
use embedded_hal_mock::eh1::delay::{CheckedDelay, Transaction as DelayTx};
use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTx};
use ull_sht3x::{
    Address, Error, FixedPointMeasurement, Measurement, PeriodicRate, RawMeasurement,
    Repeatability, Sht3x, StateChangeError, crc8,
};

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

#[test]
fn single_measurement_uses_public_api() {
    let i2c = I2cMock::new(&[
        I2cTx::write(0x45, vec![0x24, 0x00]),
        I2cTx::read(0x45, measurement_bytes(0x6666, 0x6666)),
    ]);
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(15)]);
    let mut sensor = Sht3x::with_address(i2c, Address::ALTERNATE);

    let measurement = block_on(sensor.measure(&mut delay, Repeatability::High)).unwrap();

    assert_measurement_close(measurement, 25.0, 40.0);
    sensor.release().done();
    delay.done();
}

#[test]
fn raw_measurement_supports_fixed_point_conversion() {
    let i2c = I2cMock::new(&[
        I2cTx::write(0x44, vec![0x24, 0x0B]),
        I2cTx::read(0x44, measurement_bytes(0x6666, 0x6666)),
    ]);
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(6)]);
    let mut sensor = Sht3x::new(i2c);

    let raw = block_on(sensor.measure_raw(&mut delay, Repeatability::Medium)).unwrap();

    assert_eq!(
        raw,
        RawMeasurement {
            temperature: 0x6666,
            humidity: 0x6666,
        }
    );
    assert_eq!(
        raw.to_fixed_point(),
        FixedPointMeasurement {
            temperature_millicelsius: 25_000,
            relative_humidity_hundredths: 4_000,
        }
    );
    sensor.release().done();
    delay.done();
}

#[test]
fn periodic_fetch_maps_read_header_nack_to_not_ready() {
    let i2c = I2cMock::new(&[
        I2cTx::write(0x44, vec![0x21, 0x2D]),
        I2cTx::write(0x44, vec![0xE0, 0x00]),
        I2cTx::read(0x44, vec![0; 6])
            .with_error(ErrorKind::NoAcknowledge(NoAcknowledgeSource::Address)),
    ]);
    let sensor = Sht3x::new(i2c);
    let mut sensor =
        block_on(sensor.start_periodic(Repeatability::Low, PeriodicRate::Mps1)).unwrap();

    assert_eq!(block_on(sensor.fetch()), Err(Error::NotReady));

    sensor.release().done();
}

#[test]
fn periodic_mode_returns_single_shot_driver_after_stop() {
    let i2c = I2cMock::new(&[
        I2cTx::write(0x44, vec![0x21, 0x2D]),
        I2cTx::write(0x44, vec![0xE0, 0x00]),
        I2cTx::read(0x44, measurement_bytes(0x6666, 0x6666)),
        I2cTx::write(0x44, vec![0x30, 0x93]),
        I2cTx::write(0x44, vec![0x24, 0x16]),
        I2cTx::read(0x44, measurement_bytes(0x6666, 0x6666)),
    ]);
    let mut delay = CheckedDelay::new(&[
        DelayTx::delay_ms(1),
        DelayTx::delay_ms(1),
        DelayTx::delay_ms(4),
    ]);

    let mut sensor = block_on(Sht3x::new(i2c).start_periodic_and_wait(
        &mut delay,
        Repeatability::Low,
        PeriodicRate::Mps1,
    ))
    .unwrap();
    let periodic = block_on(sensor.fetch()).unwrap();
    let mut sensor = block_on(sensor.stop_periodic(&mut delay)).unwrap();
    let single_shot = block_on(sensor.measure(&mut delay, Repeatability::Low)).unwrap();

    assert_measurement_close(periodic, 25.0, 40.0);
    assert_measurement_close(single_shot, 25.0, 40.0);
    sensor.release().done();
    delay.done();
}

#[test]
fn state_change_error_recovery_and_break_escape_hatch() {
    let i2c = I2cMock::new(&[
        I2cTx::write(0x44, vec![0x2B, 0x32]).with_error(ErrorKind::Other),
        I2cTx::write(0x44, vec![0x30, 0x93]),
    ]);
    let sensor = Sht3x::new(i2c);

    let err: StateChangeError<_, _> = block_on(sensor.start_art()).unwrap_err();
    let (mut sensor, error) = err.into_parts();
    assert_eq!(error, Error::Bus(ErrorKind::Other));

    block_on(sensor.break_acquisition()).unwrap();
    sensor.release().done();
}

fn assert_measurement_close(
    measurement: Measurement,
    temperature_celsius: f32,
    relative_humidity: f32,
) {
    assert!((measurement.temperature_celsius - temperature_celsius).abs() < 0.001);
    assert!((measurement.relative_humidity - relative_humidity).abs() < 0.001);
}
