extern crate std;

use crate::*;
use embassy_futures::block_on;
use embedded_hal_async::i2c::{ErrorKind, NoAcknowledgeSource};
use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTx};
use std::vec;
use std::vec::Vec;

const ADDRESS: u8 = 0x36;

/// One register read: write the register address, repeated start, read two bytes.
fn reg_read(register: u8, value: u16) -> I2cTx {
    I2cTx::write_read(ADDRESS, vec![register], word(value))
}

/// One register write: register address then the word, MSB first.
fn reg_write(register: u8, value: u16) -> I2cTx {
    let [msb, lsb] = value.to_be_bytes();
    I2cTx::write(ADDRESS, vec![register, msb, lsb])
}

fn word(value: u16) -> Vec<u8> {
    Vec::from(value.to_be_bytes())
}

#[test]
fn address_is_fixed() {
    assert_eq!(Address::default().as_u8(), 0x36);
    assert_eq!(Address::custom(0x36), Some(Address::DEFAULT));
    assert_eq!(Address::custom(0x37), None);
}

#[test]
fn vcell_conversion_matches_78_125_uv_per_lsb() {
    // 3.7 V / 78.125 uV = 47360 = 0xB900 exactly.
    assert_eq!(vcell_microvolts(0xB900), 3_700_000);
    assert_eq!(vcell_microvolts(0), 0);
    // 65535 * 78.125 uV = 5_119_921.875 uV, floored.
    assert_eq!(vcell_microvolts(0xFFFF), 5_119_921);
    for raw in 0..=u16::MAX {
        let expected = ((u64::from(raw) * 78_125) / 1000) as u32;
        assert_eq!(vcell_microvolts(raw), expected);
    }
}

#[test]
fn soc_conversion_matches_1_percent_per_256() {
    assert_eq!(soc_hundredths(0x3200), 5000); // 50 %
    assert_eq!(soc_hundredths(0x0180), 150); // 1.5 %
    assert_eq!(soc_hundredths(0x6400), 10_000); // 100 %
    assert_eq!(soc_hundredths(0x0001), 0); // 1/256 % = 0.39 -> 0 hundredths
    assert_eq!(soc_hundredths(0x0003), 1); // 3/256 % = 1.17 hundredths
}

#[test]
fn charge_rate_conversion_is_signed() {
    assert_eq!(charge_rate_milli_percent_per_hour(1), 208);
    assert_eq!(charge_rate_milli_percent_per_hour(-1), -208);
    assert_eq!(charge_rate_milli_percent_per_hour(100), 20_800);
    assert_eq!(charge_rate_milli_percent_per_hour(i16::MIN), -6_815_744);
}

#[test]
fn reads_use_one_write_read_transaction() {
    let mut gauge = Max17048::new(I2cMock::new(&[reg_read(0x02, 0xB900)]));

    assert_eq!(block_on(gauge.vcell_raw()).unwrap(), 0xB900);
    gauge.release().done();
}

#[test]
fn reads_converted_values_from_the_right_registers() {
    let mut gauge = Max17048::new(I2cMock::new(&[
        reg_read(0x02, 0xB900),
        reg_read(0x02, 0xB900),
        reg_read(0x04, 0x3200),
        reg_read(0x04, 0x3200),
        reg_read(0x16, 0xFFFF),
        reg_read(0x08, 0x0012),
    ]));

    assert_eq!(block_on(gauge.vcell_microvolts()).unwrap(), 3_700_000);
    assert_eq!(block_on(gauge.vcell_millivolts()).unwrap(), 3_700);
    assert_eq!(block_on(gauge.soc_hundredths()).unwrap(), 5000);
    assert!((block_on(gauge.soc_percent()).unwrap() - 50.0).abs() < 1e-4);
    assert_eq!(
        block_on(gauge.charge_rate_milli_percent_per_hour()).unwrap(),
        -208
    );
    assert_eq!(block_on(gauge.version()).unwrap(), 0x0012);
    gauge.release().done();
}

#[test]
fn float_conversions() {
    let mut gauge = Max17048::new(I2cMock::new(&[
        reg_read(0x02, 0xB900),
        reg_read(0x16, 0x0100),
    ]));

    assert!((block_on(gauge.vcell_volts()).unwrap() - 3.7).abs() < 1e-4);
    assert!((block_on(gauge.charge_rate_percent_per_hour()).unwrap() - 53.248).abs() < 1e-3);
    gauge.release().done();
}

#[test]
fn low_soc_threshold_preserves_other_config_bits() {
    // Reset value 0x971C has ATHD = 0x1C (4 %). 10 % -> ATHD = 22 = 0x16.
    let mut gauge = Max17048::new(I2cMock::new(&[
        reg_read(0x0C, 0x971C),
        reg_write(0x0C, 0x9716),
    ]));

    block_on(gauge.set_low_soc_threshold(10)).unwrap();
    gauge.release().done();
}

#[test]
fn low_soc_threshold_limits() {
    for (percent, athd) in [(1u8, 0x1Fu8), (32, 0x00)] {
        let mut gauge = Max17048::new(I2cMock::new(&[
            reg_read(0x0C, 0x971C),
            reg_write(0x0C, 0x9700 | u16::from(athd)),
        ]));
        block_on(gauge.set_low_soc_threshold(percent)).unwrap();
        gauge.release().done();
    }
    for percent in [0u8, 33, 255] {
        // No bus traffic at all for an out-of-range value.
        let mut gauge = Max17048::new(I2cMock::new(&[]));
        assert_eq!(
            block_on(gauge.set_low_soc_threshold(percent)),
            Err(Error::InvalidThreshold)
        );
        gauge.release().done();
    }
}

#[test]
fn config_decoding() {
    let config = Config::default();
    assert_eq!(config, Config(Config::RESET_VALUE));
    assert_eq!(config.rcomp(), 0x97);
    assert_eq!(config.low_soc_threshold_percent(), 4);
    assert!(!config.alert());
    assert!(!config.sleep());
    assert!(!config.soc_change_alert_enabled());
    assert!(Config(0x97FF).alert() && Config(0x97FF).sleep());
}

#[test]
fn soc_change_alert_toggles_alsc_only() {
    let mut gauge = Max17048::new(I2cMock::new(&[
        reg_read(0x0C, 0x971C),
        reg_write(0x0C, 0x975C),
        reg_read(0x0C, 0x975C),
        reg_write(0x0C, 0x971C),
    ]));

    block_on(gauge.set_soc_change_alert(true)).unwrap();
    block_on(gauge.set_soc_change_alert(false)).unwrap();
    gauge.release().done();
}

#[test]
fn voltage_alert_encodes_20mv_units() {
    // 3000 mV -> 150 = 0x96, 4200 mV -> 210 = 0xD2.
    let mut gauge = Max17048::new(I2cMock::new(&[reg_write(0x14, 0x96D2)]));

    block_on(gauge.set_voltage_alert(VoltageAlert {
        min_mv: 3000,
        max_mv: 4200,
    }))
    .unwrap();
    gauge.release().done();
}

#[test]
fn voltage_alert_truncates_and_limits() {
    assert_eq!(VoltageAlert::default(), VoltageAlert::DISABLED);

    let mut gauge = Max17048::new(I2cMock::new(&[
        reg_write(0x14, 0x96FF),
        reg_write(0x14, 0xFF00),
    ]));
    block_on(gauge.set_voltage_alert(VoltageAlert {
        min_mv: 3019,
        max_mv: 5100,
    }))
    .unwrap();
    block_on(gauge.set_voltage_alert(VoltageAlert {
        min_mv: 5100,
        max_mv: 0,
    }))
    .unwrap();
    gauge.release().done();

    for bad in [
        VoltageAlert {
            min_mv: 0,
            max_mv: 5101,
        },
        VoltageAlert {
            min_mv: 5101,
            max_mv: 5100,
        },
        VoltageAlert {
            min_mv: 0,
            max_mv: 5119,
        },
        VoltageAlert {
            min_mv: 0,
            max_mv: 5120,
        },
    ] {
        let mut gauge = Max17048::new(I2cMock::new(&[]));
        assert_eq!(
            block_on(gauge.set_voltage_alert(bad)),
            Err(Error::InvalidThreshold)
        );
        gauge.release().done();
    }
}

#[test]
fn voltage_alert_reads_back_and_disabled_matches_reset_value() {
    let mut gauge = Max17048::new(I2cMock::new(&[
        reg_read(0x14, 0x96D2),
        reg_read(0x14, 0x00FF),
    ]));

    assert_eq!(
        block_on(gauge.voltage_alert()).unwrap(),
        VoltageAlert {
            min_mv: 3000,
            max_mv: 4200
        }
    );
    assert_eq!(
        block_on(gauge.voltage_alert()).unwrap(),
        VoltageAlert::DISABLED
    );
    gauge.release().done();
}

#[test]
fn status_decoding() {
    let status = Status(0x5500);
    assert!(status.voltage_reset_alert_enabled());
    assert!(status.reset_indicator());
    assert!(status.soc_low());
    assert!(status.voltage_low());
    assert!(!status.voltage_high());
    assert!(!status.voltage_reset());
    assert!(!status.soc_change());
    assert!(status.any_alert());

    assert!(Status(0x0100).reset_indicator());
    assert!(!Status(0x0100).any_alert());
    assert!(Status(0x0200).voltage_high());
    assert!(Status(0x0800).voltage_reset());
    assert!(Status(0x2000).soc_change());
}

#[test]
fn clear_alert_clears_flags_then_config_alrt_and_returns_pending_status() {
    // STATUS: EnVR + HD + VL + RI (+ junk in the don't-care low byte).
    // CONFIG: reset value with ALRT (bit 5) set.
    let mut gauge = Max17048::new(I2cMock::new(&[
        reg_read(0x1A, 0x55AA),
        // HD and VL cleared, EnVR and RI preserved, low byte zeroed.
        reg_write(0x1A, 0x4100),
        reg_read(0x0C, 0x973C),
        // Only ALRT cleared; RCOMP and ATHD untouched.
        reg_write(0x0C, 0x971C),
    ]));

    let pending = block_on(gauge.clear_alert()).unwrap();

    assert!(pending.soc_low() && pending.voltage_low());
    gauge.release().done();
}

#[test]
fn clear_alert_clears_every_alert_flag() {
    let mut gauge = Max17048::new(I2cMock::new(&[
        reg_read(0x1A, 0x7F00),
        reg_write(0x1A, 0x4100),
        reg_read(0x0C, 0x973C),
        reg_write(0x0C, 0x971C),
    ]));

    block_on(gauge.clear_alert()).unwrap();
    gauge.release().done();
}

#[test]
fn clear_alert_still_clears_config_alrt_when_status_is_empty() {
    let mut gauge = Max17048::new(I2cMock::new(&[
        reg_read(0x1A, 0x0000),
        reg_write(0x1A, 0x0000),
        reg_read(0x0C, 0x973C),
        reg_write(0x0C, 0x971C),
    ]));

    let pending = block_on(gauge.clear_alert()).unwrap();

    assert!(!pending.any_alert());
    gauge.release().done();
}

#[test]
fn clear_alert_preserves_sleep_and_alsc() {
    let mut gauge = Max17048::new(I2cMock::new(&[
        reg_read(0x1A, 0x0200),
        reg_write(0x1A, 0x0000),
        reg_read(0x0C, 0x97FC),
        reg_write(0x0C, 0x97DC),
    ]));

    block_on(gauge.clear_alert()).unwrap();
    gauge.release().done();
}

#[test]
fn clear_alert_stops_on_bus_error() {
    // The failed STATUS read ends the sequence: nothing is written.
    let mut gauge = Max17048::new(I2cMock::new(&[I2cTx::write_read(
        ADDRESS,
        vec![0x1A],
        vec![0, 0],
    )
    .with_error(ErrorKind::NoAcknowledge(NoAcknowledgeSource::Address))]));

    assert_eq!(
        block_on(gauge.clear_alert()),
        Err(Error::Bus(ErrorKind::NoAcknowledge(
            NoAcknowledgeSource::Address
        )))
    );
    gauge.release().done();
}

#[test]
fn clear_reset_indicator_only_clears_ri() {
    let mut gauge = Max17048::new(I2cMock::new(&[
        reg_read(0x1A, 0x4F00),
        reg_write(0x1A, 0x4E00),
    ]));

    block_on(gauge.clear_reset_indicator()).unwrap();
    gauge.release().done();
}

#[test]
fn alert_asserted_reads_config_alrt() {
    let mut gauge = Max17048::new(I2cMock::new(&[
        reg_read(0x0C, 0x973C),
        reg_read(0x0C, 0x971C),
    ]));

    assert!(block_on(gauge.alert_asserted()).unwrap());
    assert!(!block_on(gauge.alert_asserted()).unwrap());
    gauge.release().done();
}

#[test]
fn hibernate_control_writes_hibrt() {
    let mut gauge = Max17048::new(I2cMock::new(&[
        reg_write(0x0A, 0xFFFF),
        reg_write(0x0A, 0x0000),
        reg_write(0x0A, 0x8030),
    ]));

    block_on(gauge.enter_hibernate()).unwrap();
    block_on(gauge.exit_hibernate()).unwrap();
    block_on(gauge.set_auto_hibernate()).unwrap();
    gauge.release().done();
}

#[test]
fn hibernate_status_reads_mode_hibstat() {
    let mut gauge = Max17048::new(I2cMock::new(&[
        reg_read(0x06, 0x1000),
        reg_read(0x06, 0x0000),
    ]));

    assert!(block_on(gauge.is_hibernating()).unwrap());
    assert!(!block_on(gauge.is_hibernating()).unwrap());
    gauge.release().done();
}

#[test]
fn sleep_sets_ensleep_then_config_sleep_and_wake_clears_both() {
    let mut gauge = Max17048::new(I2cMock::new(&[
        reg_write(0x06, 0x2000),
        reg_read(0x0C, 0x971C),
        reg_write(0x0C, 0x979C),
        reg_read(0x0C, 0x979C),
        reg_write(0x0C, 0x971C),
        reg_write(0x06, 0x0000),
    ]));

    block_on(gauge.enter_sleep()).unwrap();
    block_on(gauge.wake()).unwrap();
    gauge.release().done();
}

#[test]
fn raw_register_access() {
    let mut gauge = Max17048::new(I2cMock::new(&[
        reg_read(0x40, 0x1234),
        reg_write(0xFE, 0x5400),
    ]));

    assert_eq!(block_on(gauge.read_register(0x40)).unwrap(), 0x1234);
    block_on(gauge.write_register(0xFE, 0x5400)).unwrap();
    gauge.release().done();
}

#[test]
fn bus_errors_propagate() {
    let mut gauge = Max17048::new(I2cMock::new(&[
        I2cTx::write_read(ADDRESS, vec![0x02], vec![0, 0]).with_error(ErrorKind::Other),
        reg_write(0x0C, 0).with_error(ErrorKind::Other),
    ]));

    assert_eq!(
        block_on(gauge.vcell_raw()),
        Err(Error::Bus(ErrorKind::Other))
    );
    assert_eq!(
        block_on(gauge.write_register(0x0C, 0)),
        Err(Error::Bus(ErrorKind::Other))
    );
    gauge.release().done();
}

#[test]
fn formats_errors_for_logs() {
    assert_eq!(
        std::format!("{}", Error::<ErrorKind>::InvalidThreshold),
        "threshold out of range"
    );
}

fn assert_send<T: Send>() {}

#[test]
fn driver_is_send_when_i2c_is_send() {
    assert_send::<Max17048<I2cMock>>();
}
