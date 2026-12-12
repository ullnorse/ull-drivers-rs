extern crate std;

use crate::*;
use embassy_futures::block_on;
use embedded_hal_async::i2c::{ErrorKind, NoAcknowledgeSource};
use embedded_hal_mock::eh1::delay::{CheckedDelay, Transaction as DelayTx};
use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTx};
use std::vec;
use std::vec::Vec;

const ADDRESS: u8 = 0x19;

/// One-byte register read: write the register address, repeated start, read.
fn rd(register: u8, value: u8) -> I2cTx {
    I2cTx::write_read(ADDRESS, vec![register], vec![value])
}

/// Multi-byte burst read.
fn rd_burst(register: u8, data: &[u8]) -> I2cTx {
    I2cTx::write_read(ADDRESS, vec![register], data.to_vec())
}

/// Single register write.
fn wr(register: u8, value: u8) -> I2cTx {
    I2cTx::write(ADDRESS, vec![register, value])
}

#[test]
fn addresses() {
    assert_eq!(Address::default().as_u8(), 0x19);
    assert_eq!(Address::ALTERNATE.as_u8(), 0x18);
    assert_eq!(Address::custom(0x18), Some(Address::ALTERNATE));
    assert_eq!(Address::custom(0x19), Some(Address::DEFAULT));
    assert_eq!(Address::custom(0x1A), None);
    let mut i2c = I2cMock::new(&[]);
    let sensor = Lis2dw12::with_address(i2c.clone(), Address::ALTERNATE);
    assert_eq!(sensor.address(), 0x18);
    assert_eq!(Lis2dw12::from(i2c.clone()).address(), 0x19);
    i2c.done();
}

#[test]
fn config_encodes_ctrl1_and_ctrl6() {
    // ODR 0101 (100 Hz), MODE 01 (HP), LP_MODE 00 -> 0101_0100.
    // BW 01, FS 10 (+-8 g), LOW_NOISE -> 01_10_0_1_00 = 0x64.
    let config = Config {
        odr: OutputDataRate::Hz100,
        mode: OperatingMode::HighPerformance,
        low_power_mode: LowPowerMode::Mode1,
        full_scale: FullScale::G8,
        bandwidth: BandwidthFilter::OdrDiv4,
        low_noise: true,
    };
    assert_eq!(config.ctrl1(), 0x54);
    assert_eq!(config.ctrl6(), 0x64);
    assert_eq!(Config::from_registers(0x54, 0x64), Some(config));

    // ODR 0001, MODE 10 (single conversion), LP_MODE 11; BW 11, FS 11.
    let config = Config {
        odr: OutputDataRate::Hz1_6,
        mode: OperatingMode::SingleConversion,
        low_power_mode: LowPowerMode::Mode4,
        full_scale: FullScale::G16,
        bandwidth: BandwidthFilter::OdrDiv20,
        low_noise: false,
    };
    assert_eq!(config.ctrl1(), 0b0001_1011);
    assert_eq!(config.ctrl6(), 0b1111_0000);
    assert_eq!(Config::from_registers(0x1B, 0xF0), Some(config));
}

#[test]
fn default_config_matches_reset_registers() {
    let config = Config::default();
    assert_eq!(config.ctrl1(), 0x00);
    assert_eq!(config.ctrl6(), 0x00);
    assert_eq!(Config::from_registers(0, 0), Some(config));
}

#[test]
fn reserved_register_values_do_not_decode() {
    assert_eq!(Config::from_registers(0b0001_1100, 0), None); // MODE 11
    assert_eq!(Config::from_registers(0b1010_0000, 0), None); // ODR 1010
    assert_eq!(
        OutputDataRate::from_bits(0b1001),
        Some(OutputDataRate::Hz1600)
    );
    assert_eq!(OutputDataRate::from_bits(0b1111), None);
}

#[test]
fn resolution_follows_mode_and_low_power_mode() {
    let mut config = Config::default();
    assert_eq!(config.resolution(), Resolution::Bits12);
    config.low_power_mode = LowPowerMode::Mode2;
    assert_eq!(config.resolution(), Resolution::Bits14);
    config.low_power_mode = LowPowerMode::Mode1;
    config.mode = OperatingMode::SingleConversion;
    assert_eq!(config.resolution(), Resolution::Bits12);
    config.mode = OperatingMode::HighPerformance;
    assert_eq!(config.resolution(), Resolution::Bits14);
}

#[test]
fn output_data_rate_depends_on_mode() {
    use OperatingMode::{HighPerformance, LowPower, SingleConversion};
    assert_eq!(OutputDataRate::PowerDown.millihertz(LowPower), 0);
    assert_eq!(OutputDataRate::Hz1_6.millihertz(LowPower), 1_600);
    assert_eq!(OutputDataRate::Hz1_6.millihertz(HighPerformance), 12_500);
    assert_eq!(OutputDataRate::Hz12_5.millihertz(LowPower), 12_500);
    assert_eq!(OutputDataRate::Hz100.millihertz(HighPerformance), 100_000);
    assert_eq!(OutputDataRate::Hz400.millihertz(LowPower), 200_000);
    assert_eq!(OutputDataRate::Hz400.millihertz(HighPerformance), 400_000);
    assert_eq!(OutputDataRate::Hz800.millihertz(HighPerformance), 800_000);
    assert_eq!(OutputDataRate::Hz1600.millihertz(LowPower), 200_000);
    assert_eq!(
        OutputDataRate::Hz1600.millihertz(HighPerformance),
        1_600_000
    );
    for odr in [
        OutputDataRate::PowerDown,
        OutputDataRate::Hz1_6,
        OutputDataRate::Hz50,
        OutputDataRate::Hz1600,
    ] {
        assert_eq!(odr.millihertz(SingleConversion), 0);
    }
    let config = Config {
        odr: OutputDataRate::Hz50,
        ..Config::default()
    };
    assert_eq!(config.rate_millihertz(), 50_000);
    let on_demand = Config {
        mode: SingleConversion,
        ..config
    };
    assert_eq!(on_demand.rate_millihertz(), 0);
}

#[test]
fn acceleration_converts_to_micro_g() {
    // 0x4000 is 16384; 14-bit digit = 4096; 4096 * 244 ug = 999_424 ug.
    let raw = RawAcceleration::from_bytes([0x00, 0x40, 0x00, 0xC0, 0x04, 0x00]);
    assert_eq!(
        raw,
        RawAcceleration {
            x: 16384,
            y: -16384,
            z: 4
        }
    );
    assert_eq!(
        raw.to_micro_g(FullScale::G2, Resolution::Bits14),
        [999_424, -999_424, 244]
    );
    // +-4 g: 488 ug/digit.
    assert_eq!(
        raw.to_micro_g(FullScale::G4, Resolution::Bits14),
        [1_998_848, -1_998_848, 488]
    );
    // 12-bit: 0x4000 >> 4 = 1024 digits; +-2 g is 976 ug/digit.
    assert_eq!(
        raw.to_micro_g(FullScale::G2, Resolution::Bits12),
        [999_424, -999_424, 0]
    );
    // +-16 g, 12-bit: 0x1000 >> 4 = 256 digits * 7808 ug.
    let raw = RawAcceleration {
        x: 0x1000,
        y: 0,
        z: -16,
    };
    assert_eq!(
        raw.to_micro_g(FullScale::G16, Resolution::Bits12),
        [1_998_848, 0, -7_808]
    );
    // +-8 g, 14-bit: 976 ug/digit.
    assert_eq!(FullScale::G8.micro_g_per_digit(Resolution::Bits14), 976);
    assert_eq!(FullScale::G16.micro_g_per_digit(Resolution::Bits14), 1_952);
    assert_eq!(FullScale::G4.micro_g_per_digit(Resolution::Bits12), 1_952);
    assert_eq!(FullScale::G8.micro_g_per_digit(Resolution::Bits12), 3_904);
}

#[test]
fn acceleration_converts_to_milli_g() {
    let raw = RawAcceleration {
        x: 0x4000,
        y: -0x4000,
        z: 4,
    };
    let mg = raw.to_milli_g(FullScale::G2, Resolution::Bits14);
    assert!((mg[0] - 999.424).abs() < 0.001);
    assert!((mg[1] + 999.424).abs() < 0.001);
    assert!((mg[2] - 0.244).abs() < 0.0001);
    // Most negative word, 14-bit +-2 g: -8192 digits * 244 ug.
    let raw = RawAcceleration {
        x: i16::MIN,
        y: 0,
        z: 0,
    };
    assert_eq!(
        raw.to_micro_g(FullScale::G2, Resolution::Bits14)[0],
        -1_998_848
    );
}

#[test]
fn single_conversion_times() {
    assert_eq!(LowPowerMode::Mode1.single_conversion_time_us(), 1_200);
    assert_eq!(LowPowerMode::Mode2.single_conversion_time_us(), 1_700);
    assert_eq!(LowPowerMode::Mode3.single_conversion_time_us(), 2_300);
    assert_eq!(LowPowerMode::Mode4.single_conversion_time_us(), 3_550);
}

#[test]
fn who_am_i_reads_register_0f() {
    let mut sensor = Lis2dw12::new(I2cMock::new(&[rd(0x0F, 0x44), rd(0x0F, 0x44)]));

    assert_eq!(block_on(sensor.who_am_i()).unwrap(), 0x44);
    block_on(sensor.check_who_am_i()).unwrap();
    sensor.release().done();
}

#[test]
fn wrong_who_am_i_is_reported() {
    let mut sensor = Lis2dw12::new(I2cMock::new(&[rd(0x0F, 0x33)]));

    assert_eq!(
        block_on(sensor.check_who_am_i()),
        Err(Error::UnexpectedChipId(0x33))
    );
    sensor.release().done();
}

#[test]
fn soft_reset_writes_ctrl2_and_polls_until_clear() {
    let mut sensor = Lis2dw12::new(I2cMock::new(&[
        wr(0x21, 0x44),
        rd(0x21, 0x44),
        rd(0x21, 0x44),
        rd(0x21, 0x04),
    ]));
    let mut delay = CheckedDelay::new(&[
        DelayTx::delay_ms(1),
        DelayTx::delay_ms(1),
        DelayTx::delay_ms(1),
    ]);

    block_on(sensor.soft_reset(&mut delay)).unwrap();

    sensor.release().done();
    delay.done();
}

#[test]
fn soft_reset_times_out_after_ten_polls() {
    let mut transactions = vec![wr(0x21, 0x44)];
    transactions.extend((0..10).map(|_| rd(0x21, 0x44)));
    let mut sensor = Lis2dw12::new(I2cMock::new(&transactions));
    let delays: Vec<_> = (0..10).map(|_| DelayTx::delay_ms(1)).collect();
    let mut delay = CheckedDelay::new(&delays);

    assert_eq!(
        block_on(sensor.soft_reset(&mut delay)),
        Err(Error::ResetTimeout)
    );

    sensor.release().done();
    delay.done();
}

#[test]
fn init_resets_then_checks_who_am_i() {
    let mut sensor = Lis2dw12::new(I2cMock::new(&[
        wr(0x21, 0x44),
        rd(0x21, 0x04),
        rd(0x0F, 0x44),
    ]));
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(1)]);

    block_on(sensor.init(&mut delay)).unwrap();

    sensor.release().done();
    delay.done();
}

#[test]
fn init_fails_on_wrong_chip() {
    let mut sensor = Lis2dw12::new(I2cMock::new(&[
        wr(0x21, 0x44),
        rd(0x21, 0x04),
        rd(0x0F, 0x00),
    ]));
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(1)]);

    assert_eq!(
        block_on(sensor.init(&mut delay)),
        Err(Error::UnexpectedChipId(0x00))
    );

    sensor.release().done();
    delay.done();
}

#[test]
fn configure_writes_ctrl6_before_ctrl1() {
    let mut sensor = Lis2dw12::new(I2cMock::new(&[wr(0x25, 0x64), wr(0x20, 0x54)]));
    let config = Config {
        odr: OutputDataRate::Hz100,
        mode: OperatingMode::HighPerformance,
        full_scale: FullScale::G8,
        bandwidth: BandwidthFilter::OdrDiv4,
        low_noise: true,
        ..Config::default()
    };

    block_on(sensor.configure(&config)).unwrap();

    sensor.release().done();
}

#[test]
fn read_config_reads_ctrl1_and_ctrl6() {
    let mut sensor = Lis2dw12::new(I2cMock::new(&[rd(0x20, 0x54), rd(0x25, 0x64)]));

    let config = block_on(sensor.read_config()).unwrap();

    assert_eq!(config.odr, OutputDataRate::Hz100);
    assert_eq!(config.full_scale, FullScale::G8);
    sensor.release().done();
}

#[test]
fn read_config_rejects_reserved_mode() {
    let mut sensor = Lis2dw12::new(I2cMock::new(&[rd(0x20, 0x1C), rd(0x25, 0x00)]));

    assert_eq!(block_on(sensor.read_config()), Err(Error::InvalidConfig));
    sensor.release().done();
}

#[test]
fn power_down_clears_only_the_odr_bits() {
    let mut sensor = Lis2dw12::new(I2cMock::new(&[rd(0x20, 0x57), wr(0x20, 0x07)]));

    block_on(sensor.power_down()).unwrap();

    sensor.release().done();
}

#[test]
fn block_data_update_is_read_modify_write() {
    let mut sensor = Lis2dw12::new(I2cMock::new(&[
        rd(0x21, 0x04),
        wr(0x21, 0x0C),
        rd(0x21, 0x0C),
        wr(0x21, 0x04),
    ]));

    block_on(sensor.set_block_data_update(true)).unwrap();
    block_on(sensor.set_block_data_update(false)).unwrap();

    sensor.release().done();
}

#[test]
fn trigger_single_conversion_sets_ctrl3_bits_1_and_0() {
    let mut sensor = Lis2dw12::new(I2cMock::new(&[rd(0x22, 0x08), wr(0x22, 0x0B)]));

    block_on(sensor.trigger_single_conversion()).unwrap();

    sensor.release().done();
}

#[test]
fn status_decodes_flags() {
    let mut sensor = Lis2dw12::new(I2cMock::new(&[rd(0x27, 0b0110_0011)]));

    let status = block_on(sensor.status()).unwrap();

    assert!(status.data_ready());
    assert!(status.free_fall());
    assert!(status.sleep_state());
    assert!(status.wake_up());
    assert!(!Status(0).data_ready());
    assert!(!Status(0b1001_1100).wake_up());
    sensor.release().done();
}

#[test]
fn acceleration_is_one_six_byte_burst_from_out_x_l() {
    let mut sensor = Lis2dw12::new(I2cMock::new(&[rd_burst(
        0x28,
        &[0x00, 0x40, 0x00, 0xC0, 0x04, 0x00],
    )]));

    let raw = block_on(sensor.read_acceleration()).unwrap();

    assert_eq!(
        raw,
        RawAcceleration {
            x: 16384,
            y: -16384,
            z: 4
        }
    );
    sensor.release().done();
}

#[test]
fn acceleration_in_mg_uses_config_scale_and_resolution() {
    let config = Config {
        odr: OutputDataRate::Hz50,
        mode: OperatingMode::HighPerformance,
        full_scale: FullScale::G4,
        ..Config::default()
    };
    let mut sensor = Lis2dw12::new(I2cMock::new(&[rd_burst(
        0x28,
        &[0x00, 0x40, 0x00, 0xC0, 0x04, 0x00],
    )]));

    let mg = block_on(sensor.read_acceleration_mg(&config)).unwrap();

    // 14-bit +-4 g: 4096 digits * 0.488 mg.
    assert!((mg[0] - 1998.848).abs() < 0.001);
    assert!((mg[1] + 1998.848).abs() < 0.001);
    assert!((mg[2] - 0.488).abs() < 0.0001);
    sensor.release().done();
}

#[test]
fn temperature_is_offset_from_25_degrees() {
    let mut sensor = Lis2dw12::new(I2cMock::new(&[rd(0x26, 0xFD), rd(0x26, 0x05)]));

    assert_eq!(block_on(sensor.read_temperature_raw()).unwrap(), -3);
    assert_eq!(block_on(sensor.read_temperature_celsius()).unwrap(), 30);
    sensor.release().done();
}

#[test]
fn interrupt_pin_config_encodes_ctrl3_bits() {
    let latched_low = InterruptPinConfig {
        polarity: InterruptPolarity::ActiveLow,
        output: InterruptOutput::PushPull,
        mode: InterruptMode::Latched,
    };
    assert_eq!(latched_low.ctrl3_bits(), 0b0001_1000);
    assert_eq!(InterruptPinConfig::default().ctrl3_bits(), 0);
    let open_drain = InterruptPinConfig {
        polarity: InterruptPolarity::ActiveHigh,
        output: InterruptOutput::OpenDrain,
        mode: InterruptMode::Pulsed,
    };
    assert_eq!(open_drain.ctrl3_bits(), 0b0010_0000);
    assert_eq!(
        InterruptPinConfig::from_ctrl3(0b0011_1000).mode,
        InterruptMode::Latched
    );
    assert_eq!(InterruptPinConfig::from_ctrl3(0b0001_1000), latched_low);
}

#[test]
fn set_interrupt_pin_config_preserves_other_ctrl3_bits() {
    // Self-test ST1 (0x40) and SLP_MODE bits (0x03) must survive.
    let mut sensor = Lis2dw12::new(I2cMock::new(&[
        rd(0x22, 0x43),
        wr(0x22, 0x4B),
        rd(0x22, 0x7B),
        wr(0x22, 0x43),
    ]));
    let active_low = InterruptPinConfig {
        polarity: InterruptPolarity::ActiveLow,
        output: InterruptOutput::PushPull,
        mode: InterruptMode::Pulsed,
    };

    block_on(sensor.set_interrupt_pin_config(&active_low)).unwrap();
    block_on(sensor.set_interrupt_pin_config(&InterruptPinConfig::default())).unwrap();

    sensor.release().done();
}

#[test]
fn interrupt_pin_config_is_read_from_ctrl3() {
    let mut sensor = Lis2dw12::new(I2cMock::new(&[rd(0x22, 0b0000_1000)]));

    let config = block_on(sensor.interrupt_pin_config()).unwrap();

    assert_eq!(config.polarity, InterruptPolarity::ActiveLow);
    assert_eq!(config.output, InterruptOutput::PushPull);
    assert_eq!(config.mode, InterruptMode::Pulsed);
    sensor.release().done();
}

#[test]
fn wake_up_threshold_from_milli_g() {
    // +-2 g: 1 LSB = 2000/64 = 31.25 mg, so 500 mg is exactly 16 LSB.
    let config = WakeUpConfig::from_milli_g(FullScale::G2, 500, 2).unwrap();
    assert_eq!(
        config,
        WakeUpConfig {
            threshold: 16,
            duration: 2
        }
    );
    assert_eq!(config.threshold_micro_g(FullScale::G2), 500_000);
    // +-16 g: 1 LSB = 250 mg.
    let config = WakeUpConfig::from_milli_g(FullScale::G16, 500, 0).unwrap();
    assert_eq!(config.threshold, 2);
    // +-4 g: 62.5 mg per LSB; 480 mg rounds to 8 LSB.
    assert_eq!(
        WakeUpConfig::from_milli_g(FullScale::G4, 480, 0)
            .unwrap()
            .threshold,
        8
    );
    // Largest representable value and rounding up to 63.
    assert_eq!(
        WakeUpConfig::from_milli_g(FullScale::G2, 1_969, 0)
            .unwrap()
            .threshold,
        63
    );
}

#[test]
fn wake_up_threshold_out_of_range_is_rejected() {
    const MAX_OVERFLOW_SAFE: Option<WakeUpConfig> =
        WakeUpConfig::from_milli_g(FullScale::G16, u32::MAX, 0);
    assert_eq!(MAX_OVERFLOW_SAFE, None);
    assert_eq!(WakeUpConfig::from_milli_g(FullScale::G2, u32::MAX, 0), None);
    assert_eq!(WakeUpConfig::from_milli_g(FullScale::G2, 0, 0), None);
    assert_eq!(WakeUpConfig::from_milli_g(FullScale::G2, 15, 0), None); // 15.625 mg midpoint: 15 -> 0
    assert_eq!(
        WakeUpConfig::from_milli_g(FullScale::G2, 16, 0)
            .unwrap()
            .threshold,
        1
    );
    assert_eq!(
        WakeUpConfig::from_milli_g(FullScale::G2, 1_984, 3)
            .unwrap()
            .threshold,
        63
    );
    assert_eq!(WakeUpConfig::from_milli_g(FullScale::G2, 1_985, 0), None); // rounds to 64
    assert_eq!(WakeUpConfig::from_milli_g(FullScale::G2, 2_000, 0), None); // 64
    assert_eq!(WakeUpConfig::from_milli_g(FullScale::G2, 500, 4), None);
}

#[test]
fn enable_wake_up_interrupt_wire_sequence() {
    // CTRL4 reads 0x01 (DRDY routed), CTRL7 reads 0x00, ALL_INT_SRC 0x00.
    let mut sensor = Lis2dw12::new(I2cMock::new(&[
        wr(0x34, 0x10),
        wr(0x35, 0x40),
        rd(0x23, 0x01),
        wr(0x23, 0x21),
        rd(0x3F, 0x00),
        wr(0x3F, 0x20),
        rd(0x3B, 0x00),
    ]));

    block_on(sensor.enable_wake_up_interrupt(&WakeUpConfig {
        threshold: 16,
        duration: 2,
    }))
    .unwrap();

    sensor.release().done();
}

#[test]
fn invalid_wake_up_config_touches_nothing() {
    let mut sensor = Lis2dw12::new(I2cMock::new(&[]));
    let too_high = WakeUpConfig {
        threshold: 64,
        duration: 0,
    };
    let too_long = WakeUpConfig {
        threshold: 1,
        duration: 4,
    };

    assert_eq!(
        block_on(sensor.enable_wake_up_interrupt(&too_high)),
        Err(Error::InvalidConfig)
    );
    assert_eq!(
        block_on(sensor.enable_wake_up_interrupt(&too_long)),
        Err(Error::InvalidConfig)
    );
    sensor.release().done();
}

#[test]
fn disable_wake_up_interrupt_clears_int1_wu_only() {
    let mut sensor = Lis2dw12::new(I2cMock::new(&[rd(0x23, 0x21), wr(0x23, 0x01)]));

    block_on(sensor.disable_wake_up_interrupt()).unwrap();

    sensor.release().done();
}

#[test]
fn wake_up_source_decodes_axes() {
    // WU_IA bit 3 and X_WU bit 2.
    let mut sensor = Lis2dw12::new(I2cMock::new(&[
        rd(0x38, 0b0000_1100),
        rd(0x38, 0b0011_0011),
    ]));

    let source = block_on(sensor.read_wake_up_source()).unwrap();
    assert!(source.wake_up() && source.x());
    assert!(!source.y() && !source.z());
    assert!(!source.sleep_state() && !source.free_fall());
    let source = block_on(sensor.read_wake_up_source()).unwrap();
    assert!(source.free_fall() && source.sleep_state());
    assert!(source.y() && source.z());
    sensor.release().done();
}

#[test]
fn clear_interrupts_reads_all_int_src() {
    let mut sensor = Lis2dw12::new(I2cMock::new(&[rd(0x3B, 0b0010_0011)]));

    let source = block_on(sensor.clear_interrupts()).unwrap();

    assert!(source.wake_up() && source.free_fall() && source.sleep_change());
    assert!(!AllInterruptSource(0b0001_1100).wake_up());
    sensor.release().done();
}

#[test]
fn raw_register_access() {
    let mut sensor = Lis2dw12::new(I2cMock::new(&[
        rd(0x30, 0xAB),
        rd_burst(0x30, &[1, 2, 3]),
        wr(0x33, 0x5A),
    ]));

    assert_eq!(block_on(sensor.read_register(0x30)).unwrap(), 0xAB);
    let mut buffer = [0u8; 3];
    block_on(sensor.read_registers(0x30, &mut buffer)).unwrap();
    assert_eq!(buffer, [1, 2, 3]);
    block_on(sensor.write_register(0x33, 0x5A)).unwrap();
    sensor.release().done();
}

#[test]
fn bus_errors_propagate() {
    let mut sensor = Lis2dw12::new(I2cMock::new(&[
        wr(0x20, 0).with_error(ErrorKind::Other),
        // configure writes CTRL6 first and stops at the error.
        wr(0x25, Config::default().ctrl6()).with_error(ErrorKind::Other),
    ]));
    assert_eq!(
        block_on(sensor.write_register(0x20, 0)),
        Err(Error::Bus(ErrorKind::Other))
    );
    assert_eq!(
        block_on(sensor.configure(&Config::default())),
        Err(Error::Bus(ErrorKind::Other))
    );
    sensor.release().done();

    let nack = ErrorKind::NoAcknowledge(NoAcknowledgeSource::Address);
    let mut sensor = Lis2dw12::new(I2cMock::new(&[I2cTx::write_read(
        ADDRESS,
        vec![0x27],
        vec![0],
    )
    .with_error(nack)]));
    assert_eq!(block_on(sensor.status()), Err(Error::Bus(nack)));
    sensor.release().done();
}

#[test]
fn read_failure_during_read_modify_write_writes_nothing() {
    let mut sensor = Lis2dw12::new(I2cMock::new(&[I2cTx::write_read(
        ADDRESS,
        vec![0x20],
        vec![0],
    )
    .with_error(ErrorKind::Other)]));

    assert_eq!(
        block_on(sensor.power_down()),
        Err(Error::Bus(ErrorKind::Other))
    );
    sensor.release().done();
}

#[test]
fn formats_errors_for_logs() {
    assert_eq!(
        std::format!("{}", Error::<ErrorKind>::UnexpectedChipId(0x33)),
        "unexpected chip id 0x33, expected 0x44"
    );
    assert_eq!(
        std::format!("{}", Error::<ErrorKind>::ResetTimeout),
        "soft reset did not complete"
    );
}

fn assert_send<T: Send>() {}

#[test]
fn driver_is_send_when_i2c_is_send() {
    assert_send::<Lis2dw12<I2cMock>>();
}
