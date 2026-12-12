extern crate std;

use crate::*;
use embassy_futures::block_on;
use embedded_hal_async::i2c::{ErrorKind, NoAcknowledgeSource};
use embedded_hal_mock::eh1::delay::{CheckedDelay, Transaction as DelayTx};
use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTx};
use std::vec;
use std::vec::Vec;

const ADDRESS: u8 = 0x57;

/// Register read: write the register address, repeated start, read the bytes.
fn rd(register: u8, data: &[u8]) -> I2cTx {
    I2cTx::write_read(ADDRESS, vec![register], data.to_vec())
}

/// Write of a register address followed by its data bytes, in one transfer.
fn wr(bytes: &[u8]) -> I2cTx {
    I2cTx::write(ADDRESS, bytes.to_vec())
}

/// The writes `configure` makes, in order, for `config`.
fn configure_txs(config: &Config) -> Vec<I2cTx> {
    let leds = config.leds;
    let mut txs = vec![
        wr(&[0x08, config.fifo.register()]),
        wr(&[0x0A, config.spo2.register()]),
        wr(&[0x0C, leds.red, leds.ir, leds.green, leds.green]),
    ];
    if let Mode::MultiLed(slots) = config.mode {
        let [slots12, slots34] = slots.registers();
        txs.push(wr(&[0x11, slots12, slots34]));
    }
    txs.push(wr(&[0x04, 0x00, 0x00, 0x00]));
    txs.push(wr(&[0x09, config.mode.bits()]));
    txs
}

/// Transactions of a `configure` followed by `rest`.
fn after_configure(config: &Config, rest: &[I2cTx]) -> Vec<I2cTx> {
    let mut txs = configure_txs(config);
    txs.extend_from_slice(rest);
    txs
}

/// Pointer registers WR, OVF, RD.
fn pointers(write: u8, overflow: u8, read: u8) -> Vec<u8> {
    Vec::from([write, overflow, read])
}

fn slots(leds: &[Led]) -> Slots {
    Slots::new(leds).unwrap()
}

/// SpO2 mode with `pulse_width` and an allowed sample rate.
fn spo2_config(pulse_width: PulseWidth) -> Config {
    Config {
        spo2: Spo2Config {
            pulse_width,
            ..Spo2Config::default()
        },
        ..Config::default()
    }
}

/// `count` SpO2 samples: red `n + 1`, IR `0x10000 + n + 1` (18-bit).
fn spo2_data(count: u8) -> Vec<u8> {
    (0..count)
        .flat_map(|n| [0x00, 0x00, n + 1, 0x01, 0x00, n + 1])
        .collect()
}

#[test]
fn addresses() {
    assert_eq!(Address::default().as_u8(), 0x57);
    assert_eq!(Address::custom(0x57), Some(Address::DEFAULT));
    assert_eq!(Address::custom(0x58), None);
    let mut i2c = I2cMock::new(&[]);
    let driver = Max30101::with_address(i2c.clone(), Address::DEFAULT);
    assert_eq!(driver.address(), 0x57);
    assert_eq!(Max30101::from(i2c.clone()).address(), 0x57);
    i2c.done();
}

#[test]
fn decodes_left_justified_samples_for_every_resolution() {
    // 18-bit word 0x23456 in bits 17:0; bits 23:18 are unused and ignored.
    let bytes = [0x02, 0x34, 0x56];
    let dirty = [0xFE, 0x34, 0x56];
    assert_eq!(AdcResolution::Bits18.decode(bytes), 0x23456);
    assert_eq!(AdcResolution::Bits17.decode(bytes), 0x11A2B);
    assert_eq!(AdcResolution::Bits16.decode(bytes), 0x8D15);
    assert_eq!(AdcResolution::Bits15.decode(bytes), 0x468A);
    assert_eq!(AdcResolution::Bits18.decode(dirty), 0x23456);
    assert_eq!(AdcResolution::Bits15.decode(dirty), 0x468A);
    // Full scale of each resolution.
    let full = [0x03, 0xFF, 0xFF];
    assert_eq!(AdcResolution::Bits18.decode(full), (1 << 18) - 1);
    assert_eq!(AdcResolution::Bits17.decode(full), (1 << 17) - 1);
    assert_eq!(AdcResolution::Bits16.decode(full), (1 << 16) - 1);
    assert_eq!(AdcResolution::Bits15.decode(full), (1 << 15) - 1);
    assert_eq!(AdcResolution::Bits18.decode([0, 0, 0]), 0);
}

#[test]
fn pulse_width_selects_resolution() {
    assert_eq!(PulseWidth::Us69.resolution(), AdcResolution::Bits15);
    assert_eq!(PulseWidth::Us118.resolution(), AdcResolution::Bits16);
    assert_eq!(PulseWidth::Us215.resolution(), AdcResolution::Bits17);
    assert_eq!(PulseWidth::Us411.resolution(), AdcResolution::Bits18);
}

#[test]
fn config_registers_encode_the_datasheet_layouts() {
    // SMP_AVE 010, rollover, A_FULL 1111.
    assert_eq!(FifoConfig::default().register(), 0b0101_1111);
    let fifo = FifoConfig {
        averaging: SampleAveraging::X32,
        rollover: false,
        almost_full: AlmostFull::unread(29).unwrap(),
    };
    assert_eq!(fifo.register(), 0b1010_0011);
    // ADC range 01, rate 001, pulse width 11.
    assert_eq!(Spo2Config::default().register(), 0b0010_0111);
    let spo2 = Spo2Config {
        adc_range: AdcRange::Na16384,
        sample_rate: SampleRate::Hz3200,
        pulse_width: PulseWidth::Us69,
    };
    assert_eq!(spo2.register(), 0b0111_1100);
    // SLOT1 in bits 2:0, SLOT2 in bits 6:4.
    let three = slots(&[Led::Red, Led::Ir, Led::Green]);
    assert_eq!(three.registers(), [0x21, 0x03]);
    assert_eq!(slots(&[Led::Ir]).registers(), [0x02, 0x00]);
    assert_eq!(Mode::HeartRate.bits(), 0b010);
    assert_eq!(Mode::Spo2.bits(), 0b011);
    assert_eq!(Mode::MultiLed(three).bits(), 0b111);
    assert_eq!(SampleAveraging::X1.samples(), 1);
    assert_eq!(SampleAveraging::X4.samples(), 4);
    assert_eq!(SampleAveraging::X32.samples(), 32);
    assert_eq!(AdcRange::Na2048.full_scale_na(), 2048);
    assert_eq!(AdcRange::Na4096.full_scale_na(), 4096);
    assert_eq!(AdcRange::Na8192.full_scale_na(), 8192);
    assert_eq!(AdcRange::Na16384.full_scale_na(), 16384);
}

#[test]
fn interrupt_registers() {
    let all = InterruptEnable {
        a_full: true,
        ppg_ready: true,
        alc_overflow: true,
        die_temp_ready: true,
    };
    assert_eq!(all.registers(), [0xE0, 0x02]);
    assert_eq!(InterruptEnable::default().registers(), [0x00, 0x00]);

    let status = InterruptStatus::from_registers(0b1110_0001, 0b0000_0010);
    assert_eq!(
        status,
        InterruptStatus {
            a_full: true,
            ppg_ready: true,
            alc_overflow: true,
            power_ready: true,
            die_temp_ready: true,
        }
    );
    assert_eq!(
        InterruptStatus::from_registers(0, 0),
        InterruptStatus::default()
    );
    // Bits 4:1 of status 1 are unused.
    assert_eq!(
        InterruptStatus::from_registers(0x10, 0),
        InterruptStatus::default()
    );
}

#[test]
fn sample_rate_limits_follow_tables_11_and_12() {
    use Mode::{HeartRate, Spo2};
    use PulseWidth::{Us69, Us118, Us215, Us411};
    use SampleRate::*;
    assert!(Hz400.is_allowed(Us411, Spo2));
    assert!(Hz800.is_allowed(Us215, Spo2));
    assert!(!Hz800.is_allowed(Us411, Spo2));
    assert!(Hz1000.is_allowed(Us118, Spo2));
    assert!(!Hz1000.is_allowed(Us215, Spo2));
    assert!(Hz1600.is_allowed(Us69, Spo2));
    assert!(!Hz1600.is_allowed(Us118, Spo2));
    assert!(!Hz3200.is_allowed(Us69, Spo2));
    assert!(Hz1000.is_allowed(Us411, HeartRate));
    assert!(Hz1600.is_allowed(Us215, HeartRate));
    assert!(!Hz1600.is_allowed(Us411, HeartRate));
    assert!(Hz3200.is_allowed(Us69, HeartRate));
    assert!(!Hz3200.is_allowed(Us118, HeartRate));
}

#[test]
fn multi_led_rate_limits_depend_on_the_slot_count() {
    use PulseWidth::{Us69, Us215, Us411};
    use SampleRate::*;
    let one = Mode::MultiLed(slots(&[Led::Green]));
    let two = Mode::MultiLed(slots(&[Led::Green, Led::Ir]));
    let three = Mode::MultiLed(slots(&[Led::Green, Led::Ir, Led::Red]));
    // One LED: Table 12.
    assert!(Hz1600.is_allowed(Us215, one));
    assert!(Hz3200.is_allowed(Us69, one));
    // Two LEDs: Table 11.
    assert!(!Hz1600.is_allowed(Us215, two));
    assert!(Hz1600.is_allowed(Us69, two));
    assert!(!Hz3200.is_allowed(Us69, two));
    // Three LEDs: Table 11 at twice the rate.
    assert!(Hz200.is_allowed(Us411, three));
    assert!(!Hz400.is_allowed(Us411, three));
    assert!(Hz400.is_allowed(Us215, three));
    assert!(Hz800.is_allowed(Us69, three));
    assert!(!Hz1000.is_allowed(Us69, three));
}

#[test]
fn slots_hold_one_to_three_distinct_leds() {
    use Led::{Green, Ir, Red};
    assert_eq!(Slots::new(&[]), None);
    assert_eq!(Slots::new(&[Red, Ir, Red]), None);
    assert_eq!(Slots::new(&[Green, Green]), None);
    assert_eq!(Slots::new(&[Green, Red, Ir, Green]), None);
    let valid = slots(&[Green, Red]);
    assert_eq!(valid.count(), 2);
    assert_eq!(valid.leds(), [Green, Red]);
    assert_eq!(slots(&[Ir, Green, Red]).leds(), [Ir, Green, Red]);
    assert_eq!(Mode::Spo2.slots().leds(), [Red, Ir]);
    assert_eq!(Mode::HeartRate.slots().leds(), [Red]);
}

#[test]
fn almost_full_is_set_in_unread_samples() {
    assert_eq!(AlmostFull::unread(16), None);
    assert_eq!(AlmostFull::unread(32), None);
    assert_eq!(AlmostFull::unread(17), Some(AlmostFull::MIN));
    assert_eq!(AlmostFull::unread(31), Some(AlmostFull::MAX));
    assert_eq!(AlmostFull::default().unread_samples(), 17);
    // FIFO_A_FULL stores 32 - unread (p. 18).
    let code = |n| {
        FifoConfig {
            almost_full: AlmostFull::unread(n).unwrap(),
            ..FifoConfig::default()
        }
        .register()
            & 0x0F
    };
    assert_eq!(code(17), 0x0F);
    assert_eq!(code(31), 0x01);
}

#[test]
fn fifo_format_follows_the_mode() {
    let format = Config::default().fifo_format();
    assert_eq!(format.slots, Mode::Spo2.slots());
    assert_eq!(format.bytes_per_sample(), 6);
    assert_eq!(format.resolution, AdcResolution::Bits18);

    let hr = Config {
        mode: Mode::HeartRate,
        ..Config::default()
    };
    assert_eq!(hr.fifo_format().bytes_per_sample(), 3);

    let multi = Config {
        mode: Mode::MultiLed(slots(&[Led::Green, Led::Red, Led::Ir])),
        ..spo2_config(PulseWidth::Us69)
    };
    let format = multi.fifo_format();
    assert_eq!(format.bytes_per_sample(), 9);
    assert_eq!(format.resolution, AdcResolution::Bits15);
}

#[test]
fn config_validation_checks_the_rate() {
    assert!(Config::default().is_valid());
    let rate = |mode, sample_rate| Config {
        mode,
        spo2: Spo2Config {
            sample_rate,
            ..Spo2Config::default()
        },
        ..Config::default()
    };
    // 411 us: SpO2 up to 400 sps, HR up to 1000 sps.
    assert!(!rate(Mode::Spo2, SampleRate::Hz800).is_valid());
    assert!(rate(Mode::HeartRate, SampleRate::Hz1000).is_valid());
    let three = Mode::MultiLed(slots(&[Led::Red, Led::Ir, Led::Green]));
    assert!(rate(three, SampleRate::Hz200).is_valid());
    assert!(!rate(three, SampleRate::Hz400).is_valid());
}

#[test]
fn fifo_pointers_wrap_around() {
    let status = |wr, ovf, rd| FifoStatus::from_registers([wr, ovf, rd]);
    assert_eq!(status(5, 0, 2).available(), 3);
    assert_eq!(status(2, 0, 30).available(), 4); // write pointer wrapped
    assert_eq!(status(0, 0, 31).available(), 1);
    assert_eq!(status(31, 0, 0).available(), 31);
    assert_eq!(status(7, 0, 7).available(), 0);
    // Any non-zero overflow_count means the FIFO is full (32 unread samples),
    // both with equal pointers (rollover disabled) and unequal pointers
    // (rollover enabled, where WR advances past RD; pp. 14, 18).
    assert_eq!(status(7, 2, 7).available(), 32);
    assert_eq!(status(10, 3, 7).available(), 32);
    assert_eq!(status(1, 1, 0).available(), 32);
    assert_eq!(status(7, 0x1F, 7).overflow_count, 31);
    assert_eq!(status(7, 0x1F, 7).available(), 32);
    // Exactly full with nothing lost is indistinguishable from empty.
    assert_eq!(status(7, 0, 7).available(), 0);
    // Only the low five bits are pointer bits.
    assert_eq!(status(0xE5, 0, 0xE2).available(), 3);
}

#[test]
fn die_temperature_combines_integer_and_fraction() {
    let t = DieTemperature::from_registers(25, 0x0A);
    assert_eq!(t.sixteenths_celsius(), 25 * 16 + 10);
    assert_eq!(t.micro_celsius(), 25_625_000);
    assert!((t.celsius() - 25.625).abs() < f32::EPSILON);
    // Negative integer part: the fraction is still added (-1 + 0.5 = -0.5).
    let t = DieTemperature::from_registers(0xFF, 8);
    assert_eq!(t.integer(), -1);
    assert_eq!(t.fraction(), 8);
    assert_eq!(t.micro_celsius(), -500_000);
    let t = DieTemperature::from_registers(0x80, 8);
    assert_eq!(t.micro_celsius(), -127_500_000);
    assert_eq!(DieTemperature::from_registers(0x7F, 0xFF).fraction(), 0x0F);
}

#[test]
fn init_resets_then_checks_part_id() {
    let mut driver = Max30101::new(I2cMock::new(&[
        wr(&[0x09, 0x40]),
        rd(0x09, &[0x40]),
        rd(0x09, &[0x00]),
        rd(0xFF, &[0x15]),
    ]));
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(1), DelayTx::delay_ms(1)]);

    block_on(driver.init(&mut delay)).unwrap();

    driver.release().done();
    delay.done();
}

#[test]
fn reset_times_out_when_the_bit_never_clears() {
    let mut txs = vec![wr(&[0x09, 0x40])];
    txs.extend((0..10).map(|_| rd(0x09, &[0x40])));
    let mut driver = Max30101::new(I2cMock::new(&txs));
    let delays: Vec<_> = (0..10).map(|_| DelayTx::delay_ms(1)).collect();
    let mut delay = CheckedDelay::new(&delays);

    assert_eq!(block_on(driver.reset(&mut delay)), Err(Error::ResetTimeout));

    driver.release().done();
    delay.done();
}

#[test]
fn init_rejects_a_wrong_part_id() {
    let mut driver = Max30101::new(I2cMock::new(&[
        wr(&[0x09, 0x40]),
        rd(0x09, &[0x00]),
        rd(0xFF, &[0x11]),
    ]));
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(1)]);

    assert_eq!(
        block_on(driver.init(&mut delay)),
        Err(Error::UnexpectedPartId(0x11))
    );

    driver.release().done();
    delay.done();
}

#[test]
fn part_id_and_revision_are_single_register_reads() {
    let mut driver = Max30101::new(I2cMock::new(&[
        rd(0xFF, &[0x15]),
        rd(0xFF, &[0x15]),
        rd(0xFE, &[0x07]),
    ]));

    assert_eq!(block_on(driver.part_id()), Ok(0x15));
    block_on(driver.check_part_id()).unwrap();
    assert_eq!(block_on(driver.revision_id()), Ok(0x07));
    driver.release().done();
}

#[test]
fn configure_spo2_writes_in_order() {
    let mut driver = Max30101::new(I2cMock::new(&[
        wr(&[0x08, 0x5F]),
        wr(&[0x0A, 0x27]),
        wr(&[0x0C, 0x1F, 0x1F, 0x00, 0x00]),
        wr(&[0x04, 0x00, 0x00, 0x00]),
        wr(&[0x09, 0x03]),
    ]));

    block_on(driver.configure(&Config::default())).unwrap();

    driver.release().done();
}

#[test]
fn configure_multi_led_writes_the_slots_before_the_mode() {
    let mut driver = Max30101::new(I2cMock::new(&[
        wr(&[0x08, 0x5F]),
        wr(&[0x0A, 0b0100_1010]),
        // Green goes to LED3_PA and LED4_PA (Table 9).
        wr(&[0x0C, 0x10, 0x00, 0x40, 0x40]),
        wr(&[0x11, 0x13, 0x00]),
        wr(&[0x04, 0x00, 0x00, 0x00]),
        wr(&[0x09, 0x07]),
    ]));
    let config = Config {
        mode: Mode::MultiLed(slots(&[Led::Green, Led::Red])),
        leds: LedAmplitudes {
            red: 0x10,
            ir: 0,
            green: 0x40,
        },
        spo2: Spo2Config {
            sample_rate: SampleRate::Hz200,
            pulse_width: PulseWidth::Us215,
            adc_range: AdcRange::Na8192,
        },
        ..Config::default()
    };

    block_on(driver.configure(&config)).unwrap();

    driver.release().done();
}

#[test]
fn invalid_config_does_not_touch_the_bus() {
    let mut driver = Max30101::new(I2cMock::new(&[]));
    let config = Config {
        spo2: Spo2Config {
            sample_rate: SampleRate::Hz3200,
            ..Spo2Config::default()
        },
        ..Config::default()
    };

    assert_eq!(
        block_on(driver.configure(&config)),
        Err(Error::InvalidConfig)
    );
    driver.release().done();
}

#[test]
fn shutdown_and_wake_use_read_modify_write() {
    let mut driver = Max30101::new(I2cMock::new(&[
        rd(0x09, &[0x03]),
        wr(&[0x09, 0x83]),
        rd(0x09, &[0x83]),
        wr(&[0x09, 0x03]),
    ]));

    block_on(driver.shutdown()).unwrap();
    block_on(driver.wake()).unwrap();

    driver.release().done();
}

#[test]
fn interrupt_enable_and_status_use_one_transfer_each() {
    let mut driver = Max30101::new(I2cMock::new(&[
        wr(&[0x02, 0x80, 0x00]),
        rd(0x00, &[0xE1, 0x02]),
    ]));

    block_on(driver.set_interrupt_enable(InterruptEnable {
        a_full: true,
        ..InterruptEnable::default()
    }))
    .unwrap();
    let status = block_on(driver.interrupt_status()).unwrap();

    assert!(status.a_full && status.ppg_ready && status.alc_overflow);
    assert!(status.power_ready && status.die_temp_ready);
    driver.release().done();
}

#[test]
fn read_fifo_reads_the_waiting_samples() {
    let config = Config::default();
    let mut driver = Max30101::new(I2cMock::new(&after_configure(
        &config,
        &[rd(0x04, &pointers(5, 0, 2)), rd(0x07, &spo2_data(3))],
    )));
    block_on(driver.configure(&config)).unwrap();
    let mut samples = [Sample::default(); 8];

    let read = block_on(driver.read_fifo(&mut samples)).unwrap();

    assert_eq!(
        read,
        FifoRead {
            samples: 3,
            lost: 0
        }
    );
    assert_eq!(
        samples[..3],
        [1, 2, 3].map(|n| Sample {
            red: Some(n),
            ir: Some(0x10000 + n),
            green: None,
        })
    );
    assert_eq!(samples[3], Sample::default());
    driver.release().done();
}

#[test]
fn read_fifo_handles_pointer_wraparound_and_a_short_buffer() {
    // write 2, read 30: 4 samples waiting, but the buffer holds 2.
    let config = spo2_config(PulseWidth::Us118);
    let mut driver = Max30101::new(I2cMock::new(&after_configure(
        &config,
        &[
            rd(0x04, &pointers(2, 0, 30)),
            rd(0x07, &[0x02, 0x34, 0x56, 0, 0, 1, 0, 0, 0, 0, 0, 2]),
        ],
    )));
    block_on(driver.configure(&config)).unwrap();
    let mut samples = [Sample::default(); 2];

    assert_eq!(block_on(driver.read_fifo(&mut samples)).unwrap().samples, 2);

    assert_eq!(samples[0].red, Some(0x8D15));
    assert_eq!(samples[0].ir, Some(0));
    assert_eq!(samples[1].red, Some(0));
    assert_eq!(samples[1].ir, Some(0));
    driver.release().done();
}

#[test]
fn read_fifo_skips_the_data_read_when_there_is_nothing_to_do() {
    let config = Config::default();
    let mut driver = Max30101::new(I2cMock::new(&after_configure(
        &config,
        &[rd(0x04, &pointers(4, 0, 4))],
    )));
    block_on(driver.configure(&config)).unwrap();
    let read = block_on(driver.read_fifo(&mut [Sample::default(); 4])).unwrap();
    assert_eq!(read, FifoRead::default());
    driver.release().done();

    let mut driver = Max30101::new(I2cMock::new(&after_configure(
        &config,
        &[rd(0x04, &pointers(4, 0, 0))],
    )));
    block_on(driver.configure(&config)).unwrap();
    assert_eq!(block_on(driver.read_fifo(&mut [])).unwrap().samples, 0);
    driver.release().done();
}

#[test]
fn read_fifo_reads_nothing_from_an_exactly_full_fifo_with_nothing_lost() {
    // 32 unread samples and OVF 0: the pointers are equal, as when empty.
    let config = Config::default();
    let mut driver = Max30101::new(I2cMock::new(&after_configure(
        &config,
        &[rd(0x04, &pointers(9, 0, 9))],
    )));
    block_on(driver.configure(&config)).unwrap();

    let read = block_on(driver.read_fifo(&mut [Sample::default(); 32])).unwrap();

    assert_eq!(read, FifoRead::default());
    driver.release().done();
}

#[test]
fn read_fifo_needs_a_configuration() {
    let mut driver = Max30101::new(I2cMock::new(&[]));
    assert_eq!(
        block_on(driver.read_fifo(&mut [Sample::default(); 4])),
        Err(Error::NotConfigured)
    );
    driver.release().done();

    // A reset clears the stored layout.
    let config = Config::default();
    let mut driver = Max30101::new(I2cMock::new(&after_configure(
        &config,
        &[wr(&[0x09, 0x40]), rd(0x09, &[0x00])],
    )));
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(1)]);
    block_on(driver.configure(&config)).unwrap();
    block_on(driver.reset(&mut delay)).unwrap();
    assert_eq!(
        block_on(driver.read_fifo(&mut [Sample::default(); 4])),
        Err(Error::NotConfigured)
    );
    driver.release().done();
    delay.done();

    // So does a configure that fails part-way.
    let mut driver = Max30101::new(I2cMock::new(&[
        wr(&[0x08, 0x5F]).with_error(ErrorKind::Other)
    ]));
    assert!(block_on(driver.configure(&Config::default())).is_err());
    assert_eq!(
        block_on(driver.read_fifo(&mut [Sample::default(); 4])),
        Err(Error::NotConfigured)
    );
    driver.release().done();
}

#[test]
fn read_fifo_reads_a_full_fifo_in_whole_sample_chunks() {
    let config = Config {
        mode: Mode::MultiLed(slots(&[Led::Green, Led::Red, Led::Ir])),
        ..spo2_config(PulseWidth::Us69)
    };
    // Full FIFO: equal pointers with lost samples -> 32 samples x 9 bytes, in
    // transfers of 5 samples (45 bytes).
    let mut first = [0u8; 45];
    first[..9].copy_from_slice(&[0x03, 0xFF, 0xFF, 0, 0, 8, 0, 0, 16]);
    let mut rest = vec![rd(0x04, &pointers(9, 4, 9)), rd(0x07, &first)];
    rest.extend((0..5).map(|_| rd(0x07, &[0u8; 45])));
    rest.push(rd(0x07, &[0u8; 18]));
    let mut driver = Max30101::new(I2cMock::new(&after_configure(&config, &rest)));
    block_on(driver.configure(&config)).unwrap();
    let mut samples = [Sample::default(); 32];

    let read = block_on(driver.read_fifo(&mut samples)).unwrap();

    assert_eq!(
        read,
        FifoRead {
            samples: 32,
            lost: 4
        }
    );
    assert_eq!(
        samples[0],
        Sample {
            red: Some(1),
            ir: Some(2),
            green: Some(0x7FFF),
        }
    );
    driver.release().done();
}

#[test]
fn read_fifo_reports_lost_samples() {
    // Rollover off and the FIFO full: 32 waiting, 31 lost (the counter
    // saturates at 0x1F, p. 14).
    let config = Config::default();
    let mut driver = Max30101::new(I2cMock::new(&after_configure(
        &config,
        &[
            rd(0x04, &pointers(0, 0x1F, 0)),
            rd(0x07, &spo2_data(8)),
            rd(0x07, &spo2_data(2)),
        ],
    )));
    block_on(driver.configure(&config)).unwrap();
    let mut samples = [Sample::default(); 10];

    let read = block_on(driver.read_fifo(&mut samples)).unwrap();

    assert_eq!(
        read,
        FifoRead {
            samples: 10,
            lost: 31
        }
    );
    driver.release().done();
}

#[test]
fn clear_fifo_zeroes_all_three_pointers() {
    let mut driver = Max30101::new(I2cMock::new(&[wr(&[0x04, 0x00, 0x00, 0x00])]));

    block_on(driver.clear_fifo()).unwrap();

    driver.release().done();
}

#[test]
fn die_temperature_waits_for_die_temp_rdy() {
    // Only status 2 is read, so flags in status 1 (A_FULL, PPG_RDY) survive.
    let mut driver = Max30101::new(I2cMock::new(&[
        rd(0x03, &[0x80]), // interrupt enable 2 before: unrelated bit kept
        wr(&[0x03, 0x82]),
        rd(0x01, &[0x00]), // clear any stale DIE_TEMP_RDY before starting
        wr(&[0x21, 0x01]),
        rd(0x01, &[0x00]),       // status 2: not ready
        rd(0x01, &[0x02]),       // status 2: DIE_TEMP_RDY
        rd(0x1F, &[0x19, 0x0A]), // TINT, TFRAC
        wr(&[0x03, 0x80]),
    ]));
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(5), DelayTx::delay_ms(5)]);

    let temperature = block_on(driver.read_die_temperature(&mut delay)).unwrap();

    assert_eq!(temperature.integer(), 25);
    assert_eq!(temperature.fraction(), 10);
    driver.release().done();
    delay.done();
}

#[test]
fn die_temperature_skips_enable_writes_when_already_enabled_and_clears_stale_flag() {
    let mut driver = Max30101::new(I2cMock::new(&[
        rd(0x03, &[0x82]), // DIE_TEMP_RDY_EN already set: no writes to 0x03
        rd(0x01, &[0x02]), // stale DIE_TEMP_RDY cleared before conversion starts
        wr(&[0x21, 0x01]),
        rd(0x01, &[0x00]), // poll 1: still converting (stale flag did not short-circuit)
        rd(0x01, &[0x02]), // poll 2: fresh conversion ready
        rd(0x1F, &[0x14, 0x04]), // 20.25 degC
    ]));
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(5), DelayTx::delay_ms(5)]);

    let temperature = block_on(driver.read_die_temperature(&mut delay)).unwrap();

    assert_eq!(temperature.micro_celsius(), 20_250_000);
    driver.release().done();
    delay.done();
}

#[test]
fn die_temperature_times_out_and_restores_the_enable() {
    let mut txs = vec![
        rd(0x03, &[0x00]),
        wr(&[0x03, 0x02]),
        rd(0x01, &[0x00]),
        wr(&[0x21, 0x01]),
    ];
    txs.extend((0..20).map(|_| rd(0x01, &[0x00])));
    // The enable register is written back to its previous value.
    txs.push(wr(&[0x03, 0x00]));
    let mut driver = Max30101::new(I2cMock::new(&txs));
    let delays: Vec<_> = (0..20).map(|_| DelayTx::delay_ms(5)).collect();
    let mut delay = CheckedDelay::new(&delays);

    assert_eq!(
        block_on(driver.read_die_temperature(&mut delay)),
        Err(Error::TemperatureTimeout)
    );

    driver.release().done();
    delay.done();
}

#[test]
fn die_temperature_preserves_primary_error_when_restore_write_also_fails() {
    let mut driver = Max30101::new(I2cMock::new(&[
        rd(0x03, &[0x00]),
        wr(&[0x03, 0x02]),
        rd(0x01, &[0x00]),
        wr(&[0x21, 0x01]).with_error(ErrorKind::ArbitrationLoss),
        wr(&[0x03, 0x00]).with_error(ErrorKind::Other),
    ]));
    let mut delay = CheckedDelay::new(&[]);

    assert_eq!(
        block_on(driver.read_die_temperature(&mut delay)),
        Err(Error::Bus(ErrorKind::ArbitrationLoss))
    );

    driver.release().done();
    delay.done();

    // Also preserves TemperatureTimeout when the restore write fails.
    let mut txs = vec![
        rd(0x03, &[0x00]),
        wr(&[0x03, 0x02]),
        rd(0x01, &[0x00]),
        wr(&[0x21, 0x01]),
    ];
    txs.extend((0..20).map(|_| rd(0x01, &[0x00])));
    txs.push(wr(&[0x03, 0x00]).with_error(ErrorKind::Other));
    let mut driver = Max30101::new(I2cMock::new(&txs));
    let delays: Vec<_> = (0..20).map(|_| DelayTx::delay_ms(5)).collect();
    let mut delay = CheckedDelay::new(&delays);

    assert_eq!(
        block_on(driver.read_die_temperature(&mut delay)),
        Err(Error::TemperatureTimeout)
    );

    driver.release().done();
    delay.done();
}

#[test]
fn bus_errors_are_reported() {
    let mut driver = Max30101::new(I2cMock::new(&[
        wr(&[0x09, 0]).with_error(ErrorKind::Other),
        wr(&[0x08, 0x5F]).with_error(ErrorKind::Other),
    ]));
    assert_eq!(
        block_on(driver.write_register(0x09, 0)),
        Err(Error::Bus(ErrorKind::Other))
    );
    assert!(matches!(
        block_on(driver.configure(&Config::default())),
        Err(Error::Bus(_))
    ));
    driver.release().done();

    let nack = ErrorKind::NoAcknowledge(NoAcknowledgeSource::Address);
    let mut driver = Max30101::new(I2cMock::new(&[I2cTx::write_read(
        ADDRESS,
        vec![0xFF],
        vec![0],
    )
    .with_error(nack)]));
    assert_eq!(block_on(driver.part_id()), Err(Error::Bus(nack)));
    driver.release().done();
}

#[test]
fn errors_display() {
    use std::string::ToString;
    let error: Error<ErrorKind> = Error::UnexpectedPartId(0x11);
    assert_eq!(error.to_string(), "unexpected part id 0x11, expected 0x15");
    assert_eq!(
        Error::<ErrorKind>::NotConfigured.to_string(),
        "device not configured"
    );
    assert_eq!(
        Error::<ErrorKind>::ResetTimeout.to_string(),
        "reset did not complete"
    );
}

fn assert_send<T: Send>() {}

#[test]
fn driver_is_send_when_i2c_is_send() {
    assert_send::<Max30101<I2cMock>>();
}
