extern crate std;

use crate::*;
use embassy_futures::block_on;
use embedded_hal_async::i2c::{ErrorKind, NoAcknowledgeSource};
use embedded_hal_mock::eh1::delay::{CheckedDelay, NoopDelay, Transaction as DelayTx};
use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTx};
use std::vec;

const ADDRESS: u8 = 0x46;

/// Register read: write the register address, repeated start, read the bytes.
fn read_regs(register: u8, data: &[u8]) -> I2cTx {
    I2cTx::write_read(ADDRESS, vec![register], data.to_vec())
}

/// Single register write.
fn write_reg(register: u8, value: u8) -> I2cTx {
    I2cTx::write(ADDRESS, vec![register, value])
}

const NACK: ErrorKind = ErrorKind::NoAcknowledge(NoAcknowledgeSource::Address);

#[test]
fn addresses() {
    assert_eq!(Address::default().as_u8(), 0x46);
    assert_eq!(Address::ALTERNATE.as_u8(), 0x47);
    assert_eq!(Address::custom(0x47), Some(Address::ALTERNATE));
    assert_eq!(Address::custom(0x76), None);
}

#[test]
fn default_config_matches_register_reset_values_where_expected() {
    let config = Config::default();
    // 0x70 is the ODR_CONFIG reset value: odr = 0x1C (1 Hz), standby, deep standby allowed.
    assert_eq!(config.odr_register(PowerMode::Standby), 0x70);
    // press_en (bit 6) | osr_p = x4 (010 << 3) | osr_t = x1.
    assert_eq!(config.osr_register(), 0x50);
    assert_eq!(config.iir_register(), 0x00);
}

#[test]
fn config_encoding() {
    let config = Config {
        osr_temperature: Oversampling::X8,
        osr_pressure: Oversampling::X32,
        pressure_enabled: true,
        odr: OutputDataRate::Hz10,
        iir: IirFilter::Coeff7,
        deep_standby_disabled: true,
    };
    // 0x40 | (5 << 3) | 3
    assert_eq!(config.osr_register(), 0x6B);
    // deep_dis 0x80 | (0x17 << 2) | normal
    assert_eq!(config.odr_register(PowerMode::Normal), 0xDD);
    assert_eq!(config.odr_register(PowerMode::Forced), 0xDE);
    assert_eq!(config.odr_register(PowerMode::Continuous), 0xDF);
    // set_iir_t bits 2:0, set_iir_p bits 5:3.
    assert_eq!(config.iir_register(), 0x1B);

    let temperature_only = Config {
        pressure_enabled: false,
        ..Config::default()
    };
    assert_eq!(temperature_only.osr_register(), 0x10);
}

#[test]
fn odr_table_matches_datasheet() {
    assert_eq!(OutputDataRate::Hz240.as_u8(), 0x00);
    assert_eq!(OutputDataRate::Hz1.as_u8(), 0x1C);
    assert_eq!(OutputDataRate::Hz0_125.as_u8(), 0x1F);
    assert_eq!(OutputDataRate::Hz218_537.millihertz(), 218_537);
    assert_eq!(OutputDataRate::Hz50_056.millihertz(), 50_056);
    assert_eq!(OutputDataRate::Hz0_125.millihertz(), 125);
    for value in 0..=0x1F {
        assert_eq!(OutputDataRate::from_u8(value).unwrap().as_u8(), value);
    }
    assert_eq!(OutputDataRate::from_u8(0x20), None);
}

#[test]
fn forced_measurement_delay_follows_conversion_times() {
    use crate::types::forced_measurement_delay_ms;
    // 4 ms start-up + (1.0 + 2.9) ms * 1.05 = 8.095 ms -> 9 ms.
    assert_eq!(forced_measurement_delay_ms(0x50), 9);
    // Temperature only, x1: 4 + 1.05 = 5.05 ms -> 6 ms.
    assert_eq!(forced_measurement_delay_ms(0x00), 6);
    // x128 / x128: 4 + (80.4 + 20.8) * 1.05 = 110.26 ms -> 111 ms.
    assert_eq!(forced_measurement_delay_ms(0x7F | 0x40), 111);
    // Pressure bits are ignored when press_en is clear: 4 + 20.8 * 1.05 = 25.84.
    assert_eq!(forced_measurement_delay_ms(0x3F), 26);
}

#[test]
fn interrupt_reset_config_is_0x35() {
    let config = InterruptConfig::default();
    assert_eq!(config, InterruptConfig::RESET);
    assert_eq!(config.output, InterruptOutput::OpenDrain);
    assert_eq!(config.polarity, InterruptPolarity::ActiveLow);
    assert_eq!(config.mode, InterruptMode::Latched);
    // Datasheet p. 52: INT_CONFIG reset value 0x35 (INT pin disabled).
    assert_eq!(
        config.to_register(false),
        Some(crate::types::INT_CONFIG_RESET)
    );
    assert_eq!(config.to_register(false), Some(0x35));
    assert_eq!(config.to_register(true), Some(0x3D));
    assert_eq!(InterruptConfig::from_register(0x35), Some((config, false)));
    assert_eq!(InterruptConfig::from_register(0x3D), Some((config, true)));
}

#[test]
fn interrupt_config_encoding() {
    let pushpull = InterruptConfig {
        mode: InterruptMode::Pulsed,
        polarity: InterruptPolarity::ActiveHigh,
        output: InterruptOutput::PushPull,
        drive_strength: 3,
    };
    // drive 3 | int_en | int_pol, no int_od, no int_mode.
    assert_eq!(pushpull.to_register(true), Some(0x3A));
    assert_eq!(InterruptConfig::from_register(0x3A), Some((pushpull, true)));

    // The drive MSB is only allowed with open drain.
    let strong_open_drain = InterruptConfig {
        drive_strength: 0x0F,
        ..InterruptConfig::RESET
    };
    assert_eq!(strong_open_drain.to_register(false), Some(0xF5));
    assert_eq!(
        InterruptConfig {
            drive_strength: 8,
            ..pushpull
        }
        .to_register(true),
        None
    );
    assert_eq!(
        InterruptConfig {
            drive_strength: 16,
            ..InterruptConfig::RESET
        }
        .to_register(true),
        None
    );

    for raw in 0..=u8::MAX {
        let open_drain = raw & 0x04 != 0;
        let drive = raw >> 4;
        if !open_drain && drive > 7 {
            assert_eq!(InterruptConfig::from_register(raw), None);
        } else {
            let (decoded, enabled) = InterruptConfig::from_register(raw).unwrap();
            assert_eq!(decoded.to_register(enabled), Some(raw));
        }
    }
}

#[test]
fn interrupt_status_decoding() {
    let status = InterruptStatus(0x11);
    assert!(status.data_ready() && status.por());
    assert!(!status.fifo_full() && !status.fifo_threshold() && !status.pressure_out_of_range());
    assert!(InterruptStatus(0x02).fifo_full());
    assert!(InterruptStatus(0x04).fifo_threshold());
    assert!(InterruptStatus(0x08).pressure_out_of_range());
}

#[test]
fn converts_raw_data_at_25_degc_and_standard_pressure() {
    // 25 degC = 25 * 65536 = 0x190000; 101325 Pa = 101325 * 64 = 0x62F340.
    let raw = RawMeasurement::from_bytes([0x00, 0x00, 0x19, 0x40, 0xF3, 0x62]);
    assert_eq!(raw.temperature, 25 * 65_536);
    assert_eq!(raw.pressure, 101_325 * 64);
    assert_eq!(raw.temperature_millicelsius(), 25_000);
    assert_eq!(raw.pressure_pa(), 101_325);
    assert_eq!(raw.pressure_millipascal(), 101_325_000);
    assert_eq!(raw.temperature_celsius(), 25.0);
    assert_eq!(raw.pressure_pa_f32(), 101_325.0);
    assert_eq!(
        raw.to_fixed_point(),
        FixedPointMeasurement {
            temperature_millicelsius: 25_000,
            pressure_millipascal: 101_325_000,
        }
    );
    assert_eq!(
        raw.to_measurement(),
        Measurement {
            temperature_celsius: 25.0,
            pressure_pa: 101_325.0
        }
    );
}

#[test]
fn pressure_keeps_sub_pascal_resolution() {
    // One LSb is 1/64 Pa = 15.625 mPa; 32 LSb = 0.5 Pa.
    let raw = RawMeasurement {
        temperature: 0,
        pressure: 101_325 * 64 + 32,
    };
    assert_eq!(raw.pressure_pa(), 101_325);
    assert_eq!(raw.pressure_millipascal(), 101_325_500);
    assert_eq!(raw.pressure_pa_f32(), 101_325.5);
    let one_lsb = RawMeasurement {
        temperature: 1,
        pressure: 1,
    };
    assert_eq!(one_lsb.pressure_millipascal(), 15); // 15.625 floored
}

#[test]
fn temperature_is_sign_extended() {
    // 0xFF0000 as signed 24 bit is -65536 = -1 degC.
    let raw = RawMeasurement::from_bytes([0x00, 0x00, 0xFF, 0, 0, 0]);
    assert_eq!(raw.temperature, -65_536);
    assert_eq!(raw.temperature_millicelsius(), -1_000);
    assert_eq!(raw.temperature_celsius(), -1.0);
    // 0x800000 is the most negative value, -128 degC.
    let raw = RawMeasurement::from_bytes([0x00, 0x00, 0x80, 0, 0, 0]);
    assert_eq!(raw.temperature_millicelsius(), -128_000);
    // Reset value of the data registers, 0x7F7F7F / 65536 = 127.498 degC.
    let raw = RawMeasurement::from_bytes([0x7F; 6]);
    assert_eq!(raw.temperature_millicelsius(), 127_498);
    // Half a degree below zero is floored: -0.5 degC = -32768 LSb.
    let raw = RawMeasurement::from_bytes([0x00, 0x80, 0xFF, 0, 0, 0]);
    assert_eq!(raw.temperature_millicelsius(), -500);
}

#[test]
fn chip_id_reads_register_0x01() {
    let mut sensor = Bmp580::new(I2cMock::new(&[read_regs(0x01, &[0x50])]));

    assert_eq!(block_on(sensor.chip_id()).unwrap(), 0x50);
    sensor.release().done();
}

#[test]
fn check_chip_id_rejects_other_ids() {
    let mut sensor = Bmp580::new(I2cMock::new(&[
        read_regs(0x01, &[0x50]),
        read_regs(0x01, &[0x51]),
    ]));

    assert_eq!(block_on(sensor.check_chip_id()), Ok(()));
    assert_eq!(
        block_on(sensor.check_chip_id()),
        Err(Error::UnexpectedChipId(0x51))
    );
    sensor.release().done();
}

#[test]
fn soft_reset_writes_cmd_and_waits() {
    let mut sensor = Bmp580::new(I2cMock::new(&[write_reg(0x7E, 0xB6)]));
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(2)]);

    block_on(sensor.soft_reset(&mut delay)).unwrap();

    sensor.release().done();
    delay.done();
}

#[test]
fn soft_reset_tolerates_data_or_unknown_nack_but_rejects_address_nack() {
    for source in [NoAcknowledgeSource::Data, NoAcknowledgeSource::Unknown] {
        let err = ErrorKind::NoAcknowledge(source);
        let mut sensor = Bmp580::new(I2cMock::new(&[write_reg(0x7E, 0xB6).with_error(err)]));
        let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(2)]);
        assert_eq!(block_on(sensor.soft_reset(&mut delay)), Ok(()));
        sensor.release().done();
        delay.done();
    }

    // Address NACK (unwired chip) and other bus errors fail without waiting.
    for err in [NACK, ErrorKind::Other] {
        let mut sensor = Bmp580::new(I2cMock::new(&[write_reg(0x7E, 0xB6).with_error(err)]));
        let mut delay = CheckedDelay::new(&[]);
        assert_eq!(
            block_on(sensor.soft_reset(&mut delay)),
            Err(Error::Bus(err))
        );
        sensor.release().done();
        delay.done();
    }
}

#[test]
fn init_runs_the_post_power_up_checks() {
    let mut sensor = Bmp580::new(I2cMock::new(&[
        write_reg(0x7E, 0xB6),
        read_regs(0x01, &[0x50]),
        read_regs(0x28, &[0x02]),
        read_regs(0x27, &[0x10]),
    ]));
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(2)]);

    block_on(sensor.init(&mut delay)).unwrap();

    sensor.release().done();
    delay.done();
}

#[test]
fn init_reports_nvm_problems_and_wrong_chip() {
    for status in [0x00, 0x04, 0x06] {
        let mut sensor = Bmp580::new(I2cMock::new(&[
            write_reg(0x7E, 0xB6),
            read_regs(0x01, &[0x50]),
            read_regs(0x28, &[status]),
        ]));
        assert_eq!(
            block_on(sensor.init(&mut NoopDelay::new())),
            Err(Error::Nvm),
            "{status:#x}"
        );
        sensor.release().done();
    }
    let mut sensor = Bmp580::new(I2cMock::new(&[
        write_reg(0x7E, 0xB6),
        read_regs(0x01, &[0x00]),
    ]));
    assert_eq!(
        block_on(sensor.init(&mut NoopDelay::new())),
        Err(Error::UnexpectedChipId(0))
    );
    sensor.release().done();
}

#[test]
fn power_mode_reads_the_actual_mode() {
    for (register, mode) in [
        (0x70, PowerMode::Standby),
        (0x71, PowerMode::Normal),
        (0x72, PowerMode::Forced),
        (0xF3, PowerMode::Continuous),
    ] {
        let mut sensor = Bmp580::new(I2cMock::new(&[read_regs(0x37, &[register])]));
        assert_eq!(block_on(sensor.power_mode()).unwrap(), mode);
        sensor.release().done();
    }
}

#[test]
fn set_power_mode_writes() {
    for (before, mode, after) in [
        (0x70, PowerMode::Normal, 0x71),
        (0xF0, PowerMode::Forced, 0xF2),
        (0x70, PowerMode::Continuous, 0x73),
        (0x73, PowerMode::Standby, 0x70),
    ] {
        let mut sensor = Bmp580::new(I2cMock::new(&[
            read_regs(0x37, &[before]),
            write_reg(0x37, after),
        ]));
        block_on(sensor.set_power_mode(mode)).unwrap();
        sensor.release().done();
    }
}

#[test]
fn set_standby_waits_for_transition() {
    let mut sensor = Bmp580::new(I2cMock::new(&[
        read_regs(0x37, &[0x71]),
        write_reg(0x37, 0x70),
    ]));
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(3)]);

    block_on(sensor.set_standby(&mut delay)).unwrap();

    sensor.release().done();
    delay.done();
}

#[test]
fn configure_from_standby_writes_iir_osr_odr_in_order() {
    let mut sensor = Bmp580::new(I2cMock::new(&[
        read_regs(0x37, &[0x70]),
        read_regs(0x30, &[0x03]),
        write_reg(0x30, 0x03),
        write_reg(0x31, 0x00),
        write_reg(0x36, 0x50),
        write_reg(0x37, 0x70),
    ]));
    // Already in standby: no wait.
    let mut delay = CheckedDelay::new(&[]);

    block_on(sensor.configure(&mut delay, &Config::default())).unwrap();

    sensor.release().done();
    delay.done();
}

#[test]
fn configure_leaves_other_modes_via_standby_first() {
    let mut sensor = Bmp580::new(I2cMock::new(&[
        // Single ODR_CONFIG read, followed by standby write and DSP_CONFIG RMW.
        read_regs(0x37, &[0x71]),
        write_reg(0x37, 0x70),
        read_regs(0x30, &[0x03]),
        write_reg(0x30, 0x2B),
        write_reg(0x31, 0x12),
        write_reg(0x36, 0x50),
        write_reg(0x37, 0x5C),
    ]));
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(3)]);
    let config = Config {
        odr: OutputDataRate::Hz10,
        iir: IirFilter::Coeff3,
        ..Config::default()
    };

    block_on(sensor.configure(&mut delay, &config)).unwrap();

    sensor.release().done();
    delay.done();
}

#[test]
fn configure_dsp_config_rmw_toggles_iir_routing_and_preserves_other_bits() {
    let mut sensor = Bmp580::new(I2cMock::new(&[
        // Non-Bypass: sets bits 3 & 5 (0x28), preserving bits 7,6,4,2,1,0 (0xD7 -> 0xFF).
        read_regs(0x37, &[0x70]),
        read_regs(0x30, &[0xD7]),
        write_reg(0x30, 0xFF),
        write_reg(0x31, 0x09),
        write_reg(0x36, 0x50),
        write_reg(0x37, 0x70),
        // Bypass: clears bits 3 & 5 (0x28), preserving bits 7,6,4,2,1,0 (0xFF -> 0xD7).
        read_regs(0x37, &[0x70]),
        read_regs(0x30, &[0xFF]),
        write_reg(0x30, 0xD7),
        write_reg(0x31, 0x00),
        write_reg(0x36, 0x50),
        write_reg(0x37, 0x70),
    ]));
    let mut delay = CheckedDelay::new(&[]);

    block_on(sensor.configure(
        &mut delay,
        &Config {
            iir: IirFilter::Coeff1,
            ..Config::default()
        },
    ))
    .unwrap();
    block_on(sensor.configure(&mut delay, &Config::default())).unwrap();

    sensor.release().done();
    delay.done();
}

#[test]
fn measure_forced_from_standby() {
    let data = [0x00, 0x00, 0x19, 0x40, 0xF3, 0x62];
    let mut sensor = Bmp580::new(I2cMock::new(&[
        read_regs(0x36, &[0x50, 0x70]),
        write_reg(0x37, 0x72),
        read_regs(0x1D, &data),
    ]));
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(9)]);

    let raw = block_on(sensor.measure_forced(&mut delay)).unwrap();

    assert_eq!(raw.to_fixed_point().temperature_millicelsius, 25_000);
    sensor.release().done();
    delay.done();
}

#[test]
fn measure_forced_goes_through_standby_and_keeps_odr_bits() {
    let mut sensor = Bmp580::new(I2cMock::new(&[
        read_regs(0x36, &[0x7F, 0xF1]),
        write_reg(0x37, 0xF0),
        write_reg(0x37, 0xF2),
        read_regs(0x1D, &[0; 6]),
    ]));
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(3), DelayTx::delay_ms(111)]);

    block_on(sensor.measure_forced(&mut delay)).unwrap();

    sensor.release().done();
    delay.done();
}

#[test]
fn read_measurement_is_one_six_byte_burst() {
    let mut sensor = Bmp580::new(I2cMock::new(&[read_regs(0x1D, &[1, 2, 3, 4, 5, 6])]));

    let raw = block_on(sensor.read_measurement()).unwrap();

    assert_eq!(raw.temperature, 0x03_02_01);
    assert_eq!(raw.pressure, 0x06_05_04);
    sensor.release().done();
}

#[test]
fn read_temperature_only_is_a_three_byte_burst() {
    let mut sensor = Bmp580::new(I2cMock::new(&[read_regs(0x1D, &[0x00, 0x00, 0xFF])]));

    assert_eq!(block_on(sensor.read_temperature_raw()).unwrap(), -65_536);
    sensor.release().done();
}

#[test]
fn odr_osr_valid_reads_osr_eff_bit7() {
    let mut sensor = Bmp580::new(I2cMock::new(&[
        read_regs(0x38, &[0x80]),
        read_regs(0x38, &[0x12]),
    ]));

    assert!(block_on(sensor.odr_osr_valid()).unwrap());
    assert!(!block_on(sensor.odr_osr_valid()).unwrap());
    sensor.release().done();
}

#[test]
fn data_ready_interrupt_with_reset_pin_settings_keeps_open_drain_active_low() {
    let mut sensor = Bmp580::new(I2cMock::new(&[
        write_reg(0x15, 0x00),
        read_regs(0x27, &[0x01]),
        // 0x3D = reset value 0x35 with int_en set: still open drain, active low.
        write_reg(0x14, 0x3D),
        write_reg(0x15, 0x01),
    ]));

    block_on(sensor.configure_data_ready_interrupt(&InterruptConfig::default())).unwrap();
    sensor.release().done();
}

#[test]
fn data_ready_interrupt_can_be_made_push_pull_only_explicitly() {
    let mut sensor = Bmp580::new(I2cMock::new(&[
        write_reg(0x15, 0x00),
        read_regs(0x27, &[0x00]),
        write_reg(0x14, 0x3A),
        write_reg(0x15, 0x01),
    ]));

    block_on(sensor.configure_data_ready_interrupt(&InterruptConfig {
        output: InterruptOutput::PushPull,
        mode: InterruptMode::Pulsed,
        polarity: InterruptPolarity::ActiveHigh,
        ..InterruptConfig::default()
    }))
    .unwrap();
    sensor.release().done();
}

#[test]
fn invalid_interrupt_config_writes_nothing() {
    let bad = InterruptConfig {
        output: InterruptOutput::PushPull,
        drive_strength: 9,
        ..InterruptConfig::default()
    };
    let mut sensor = Bmp580::new(I2cMock::new(&[]));

    assert_eq!(
        block_on(sensor.configure_data_ready_interrupt(&bad)),
        Err(Error::InvalidConfig)
    );
    assert_eq!(
        block_on(sensor.set_interrupt_config(&bad, true)),
        Err(Error::InvalidConfig)
    );
    sensor.release().done();
}

#[test]
fn interrupt_config_and_status_accessors() {
    let mut sensor = Bmp580::new(I2cMock::new(&[
        read_regs(0x14, &[0x35]),
        read_regs(0x14, &[0x80]),
        read_regs(0x27, &[0x11]),
        write_reg(0x14, 0x35),
        write_reg(0x15, 0x00),
    ]));

    assert_eq!(
        block_on(sensor.interrupt_config()).unwrap(),
        (InterruptConfig::RESET, false)
    );
    assert_eq!(
        block_on(sensor.interrupt_config()),
        Err(Error::InvalidConfig)
    );
    let status = block_on(sensor.interrupt_status()).unwrap();
    assert!(status.data_ready() && status.por());
    block_on(sensor.set_interrupt_config(&InterruptConfig::RESET, false)).unwrap();
    block_on(sensor.disable_interrupts()).unwrap();
    sensor.release().done();
}

#[test]
fn raw_register_access() {
    let mut sensor = Bmp580::with_address(
        I2cMock::new(&[
            I2cTx::write_read(0x47, vec![0x30], vec![0xAB]),
            I2cTx::write_read(0x47, vec![0x32], vec![1, 2, 3]),
            I2cTx::write(0x47, vec![0x34, 0x32]),
        ]),
        Address::ALTERNATE,
    );

    assert_eq!(block_on(sensor.read_register(0x30)).unwrap(), 0xAB);
    let mut buffer = [0u8; 3];
    block_on(sensor.read_registers(0x32, &mut buffer)).unwrap();
    assert_eq!(buffer, [1, 2, 3]);
    block_on(sensor.write_register(0x34, 0x32)).unwrap();
    sensor.release().done();
}

#[test]
fn bus_errors_propagate() {
    let mut sensor = Bmp580::new(I2cMock::new(&[I2cTx::write_read(
        ADDRESS,
        vec![0x01],
        vec![0],
    )
    .with_error(NACK)]));
    assert_eq!(block_on(sensor.chip_id()), Err(Error::Bus(NACK)));
    sensor.release().done();

    let mut sensor = Bmp580::new(I2cMock::new(&[
        write_reg(0x37, 0).with_error(ErrorKind::Other)
    ]));
    assert_eq!(
        block_on(sensor.write_register(0x37, 0)),
        Err(Error::Bus(ErrorKind::Other))
    );
    sensor.release().done();
}

#[test]
fn formats_errors_for_logs() {
    assert_eq!(
        std::format!("{}", Error::<ErrorKind>::UnexpectedChipId(0x51)),
        "unexpected chip id 0x51, expected 0x50"
    );
}

fn assert_send<T: Send>() {}

#[test]
fn driver_is_send_when_i2c_is_send() {
    assert_send::<Bmp580<I2cMock>>();
}
