#![allow(dead_code)]

extern crate std;

use crate::*;
#[cfg(feature = "async")]
use core::{
    future::Future,
    task::{Context, Poll, Waker},
};
use embedded_hal::{
    delay::DelayNs,
    i2c::{ErrorKind, ErrorType, I2c, NoAcknowledgeSource, Operation, SevenBitAddress},
};
#[cfg(feature = "async")]
use std::pin::pin;
use std::vec::Vec;

// ---- bus mock (same approach as ull-sht3x) ----

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
struct MockI2cError(ErrorKind);

impl MockI2cError {
    const fn other() -> Self {
        Self(ErrorKind::Other)
    }

    const fn no_ack() -> Self {
        Self(ErrorKind::NoAcknowledge(NoAcknowledgeSource::Address))
    }
}

impl embedded_hal::i2c::Error for MockI2cError {
    fn kind(&self) -> ErrorKind {
        self.0
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
enum Event {
    Write { address: u8, bytes: Vec<u8> },
    Read { address: u8, len: usize },
}

#[derive(Debug)]
enum ReadResponse {
    Data(Vec<u8>),
    Error(MockI2cError),
}

#[derive(Debug, Default)]
struct MockI2c {
    events: Vec<Event>,
    reads: Vec<ReadResponse>,
    write_error: Option<MockI2cError>,
}

impl MockI2c {
    fn new(reads: impl IntoIterator<Item = Vec<u8>>) -> Self {
        Self {
            events: Vec::new(),
            reads: reads.into_iter().map(ReadResponse::Data).collect(),
            write_error: None,
        }
    }

    fn with_read_responses(reads: impl IntoIterator<Item = ReadResponse>) -> Self {
        Self {
            events: Vec::new(),
            reads: reads.into_iter().collect(),
            write_error: None,
        }
    }

    fn failing_writes() -> Self {
        Self {
            write_error: Some(MockI2cError::other()),
            ..Self::default()
        }
    }

    fn nacking_writes() -> Self {
        Self {
            write_error: Some(MockI2cError(ErrorKind::NoAcknowledge(
                NoAcknowledgeSource::Data,
            ))),
            ..Self::default()
        }
    }

    /// Register writes in order (payloads of two or more bytes; the one-byte
    /// register-pointer writes of register reads are left out).
    fn writes(&self) -> Vec<Vec<u8>> {
        self.events
            .iter()
            .filter_map(|event| match event {
                Event::Write { bytes, .. } if bytes.len() > 1 => Some(bytes.clone()),
                Event::Write { .. } | Event::Read { .. } => None,
            })
            .collect()
    }

    fn run(&mut self, address: u8, op: MockOp<'_>) -> core::result::Result<(), MockI2cError> {
        match op {
            MockOp::Read(buffer) => {
                self.events.push(Event::Read {
                    address,
                    len: buffer.len(),
                });
                match self.reads.remove(0) {
                    ReadResponse::Data(read) => buffer.copy_from_slice(&read),
                    ReadResponse::Error(error) => return Err(error),
                }
            }
            MockOp::Write(bytes) => {
                self.events.push(Event::Write {
                    address,
                    bytes: bytes.to_vec(),
                });
                if let Some(error) = self.write_error {
                    return Err(error);
                }
            }
        }
        Ok(())
    }
}

enum MockOp<'a> {
    Read(&'a mut [u8]),
    Write(&'a [u8]),
}

impl ErrorType for MockI2c {
    type Error = MockI2cError;
}

impl I2c<SevenBitAddress> for MockI2c {
    fn transaction(
        &mut self,
        address: u8,
        operations: &mut [Operation<'_>],
    ) -> core::result::Result<(), Self::Error> {
        for operation in operations {
            match operation {
                Operation::Read(buffer) => self.run(address, MockOp::Read(buffer))?,
                Operation::Write(bytes) => self.run(address, MockOp::Write(bytes))?,
            }
        }
        Ok(())
    }
}

#[cfg(feature = "async")]
impl embedded_hal_async::i2c::I2c<embedded_hal_async::i2c::SevenBitAddress> for MockI2c {
    async fn transaction(
        &mut self,
        address: u8,
        operations: &mut [embedded_hal_async::i2c::Operation<'_>],
    ) -> core::result::Result<(), Self::Error> {
        for operation in operations {
            match operation {
                embedded_hal_async::i2c::Operation::Read(buffer) => {
                    self.run(address, MockOp::Read(buffer))?
                }
                embedded_hal_async::i2c::Operation::Write(bytes) => {
                    self.run(address, MockOp::Write(bytes))?
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Default)]
struct MockDelay {
    delayed_ms: Vec<u32>,
}

impl DelayNs for MockDelay {
    fn delay_ns(&mut self, _ns: u32) {}

    fn delay_ms(&mut self, ms: u32) {
        self.delayed_ms.push(ms);
    }
}

#[cfg(feature = "async")]
#[derive(Debug, Default)]
struct MockAsyncDelay {
    delayed_ms: Vec<u32>,
}

#[cfg(feature = "async")]
impl embedded_hal_async::delay::DelayNs for MockAsyncDelay {
    async fn delay_ns(&mut self, _ns: u32) {}

    async fn delay_ms(&mut self, ms: u32) {
        self.delayed_ms.push(ms);
    }
}

#[cfg(feature = "async")]
fn block_on<F: Future>(future: F) -> F::Output {
    let waker = Waker::noop();
    let mut context = Context::from_waker(waker);
    let mut future = pin!(future);

    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(output) => return output,
            Poll::Pending => core::hint::spin_loop(),
        }
    }
}
// ---- end mock ----

const ADDRESS: u8 = 0x57;

fn write_event(bytes: &[u8]) -> Event {
    Event::Write {
        address: ADDRESS,
        bytes: Vec::from(bytes),
    }
}

fn read_event(len: usize) -> Event {
    Event::Read {
        address: ADDRESS,
        len,
    }
}

/// Registers read: one request write followed by a read of `len` bytes.
fn read_events(register: u8, len: usize) -> [Event; 2] {
    [write_event(&[register]), read_event(len)]
}

fn sensor(reads: impl IntoIterator<Item = Vec<u8>>) -> Max30101<MockI2c> {
    Max30101::new(MockI2c::new(reads))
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

/// A driver that `configure` has set up with `config`.
fn configured(config: &Config, reads: impl IntoIterator<Item = Vec<u8>>) -> Max30101<MockI2c> {
    let mut driver = sensor(reads);
    driver.configure(config).unwrap();
    driver
}

/// Bus events after the MODE write that ends `configure`.
fn events_after_configure(i2c: MockI2c) -> Vec<Event> {
    let mode_write = i2c
        .events
        .iter()
        .position(|event| matches!(event, Event::Write { bytes, .. } if bytes[0] == 0x09))
        .unwrap();
    i2c.events[mode_write + 1..].to_vec()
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
    let driver = Max30101::with_address(MockI2c::default(), Address::DEFAULT);
    assert_eq!(driver.address(), 0x57);
    assert_eq!(Max30101::from(MockI2c::default()).address(), 0x57);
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
    assert_eq!(SampleAveraging::X32.samples(), 32);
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
    // Equal pointers with lost samples mean the FIFO is full; the counter
    // saturates at 31 (p. 14).
    assert_eq!(status(7, 2, 7).available(), 32);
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
    let mut driver = sensor([Vec::from([0x40]), Vec::from([0x00]), Vec::from([0x15])]);
    let mut delay = MockDelay::default();
    driver.init(&mut delay).unwrap();
    assert_eq!(delay.delayed_ms, Vec::from([1, 1]));
    assert_eq!(
        driver.release().events,
        [
            Vec::from([write_event(&[0x09, 0x40])]),
            Vec::from(read_events(0x09, 1)),
            Vec::from(read_events(0x09, 1)),
            Vec::from(read_events(0xFF, 1)),
        ]
        .concat()
    );
}

#[test]
fn reset_times_out_when_the_bit_never_clears() {
    let mut driver = sensor((0..10).map(|_| Vec::from([0x40])));
    let mut delay = MockDelay::default();
    assert_eq!(driver.reset(&mut delay), Err(Error::ResetTimeout));
    assert_eq!(delay.delayed_ms.len(), 10);
}

#[test]
fn init_rejects_a_wrong_part_id() {
    let mut driver = sensor([Vec::from([0x00]), Vec::from([0x11])]);
    assert_eq!(
        driver.init(&mut MockDelay::default()),
        Err(Error::UnexpectedPartId(0x11))
    );
}

#[test]
fn part_id_and_revision_are_single_register_reads() {
    let mut driver = sensor([Vec::from([0x15]), Vec::from([0x15]), Vec::from([0x07])]);
    assert_eq!(driver.part_id(), Ok(0x15));
    driver.check_part_id().unwrap();
    assert_eq!(driver.revision_id(), Ok(0x07));
    assert_eq!(
        driver.release().events,
        [
            read_events(0xFF, 1),
            read_events(0xFF, 1),
            read_events(0xFE, 1)
        ]
        .concat()
    );
}

#[test]
fn configure_spo2_writes_in_order() {
    let mut driver = sensor([]);
    driver.configure(&Config::default()).unwrap();
    assert_eq!(
        driver.release().writes(),
        Vec::from([
            Vec::from([0x08, 0x5F]),
            Vec::from([0x0A, 0x27]),
            Vec::from([0x0C, 0x1F, 0x1F, 0x00, 0x00]),
            Vec::from([0x04, 0x00, 0x00, 0x00]),
            Vec::from([0x09, 0x03]),
        ])
    );
}

#[test]
fn configure_multi_led_writes_the_slots_before_the_mode() {
    let mut driver = sensor([]);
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
    driver.configure(&config).unwrap();
    assert_eq!(
        driver.release().writes(),
        Vec::from([
            Vec::from([0x08, 0x5F]),
            Vec::from([0x0A, 0b0100_1010]),
            // Green goes to LED3_PA and LED4_PA (Table 9).
            Vec::from([0x0C, 0x10, 0x00, 0x40, 0x40]),
            Vec::from([0x11, 0x13, 0x00]),
            Vec::from([0x04, 0x00, 0x00, 0x00]),
            Vec::from([0x09, 0x07]),
        ])
    );
}

#[test]
fn invalid_config_does_not_touch_the_bus() {
    let mut driver = sensor([]);
    let config = Config {
        spo2: Spo2Config {
            sample_rate: SampleRate::Hz3200,
            ..Spo2Config::default()
        },
        ..Config::default()
    };
    assert_eq!(driver.configure(&config), Err(Error::InvalidConfig));
    assert!(driver.release().events.is_empty());
}

#[test]
fn shutdown_and_wake_use_read_modify_write() {
    let mut driver = sensor([Vec::from([0x03]), Vec::from([0x83])]);
    driver.shutdown().unwrap();
    driver.wake().unwrap();
    assert_eq!(
        driver.release().writes(),
        Vec::from([Vec::from([0x09, 0x83]), Vec::from([0x09, 0x03])])
    );
}

#[test]
fn interrupt_enable_and_status_use_one_transfer_each() {
    let mut driver = sensor([Vec::from([0xE1, 0x02])]);
    driver
        .set_interrupt_enable(InterruptEnable {
            a_full: true,
            ..InterruptEnable::default()
        })
        .unwrap();
    let status = driver.interrupt_status().unwrap();
    assert!(status.a_full && status.ppg_ready && status.alc_overflow);
    assert!(status.power_ready && status.die_temp_ready);
    assert_eq!(
        driver.release().events,
        [
            Vec::from([write_event(&[0x02, 0x80, 0x00])]),
            Vec::from(read_events(0x00, 2)),
        ]
        .concat()
    );
}

#[test]
fn read_fifo_reads_the_waiting_samples() {
    let mut driver = configured(&Config::default(), [pointers(5, 0, 2), spo2_data(3)]);
    let mut samples = [Sample::default(); 8];
    let read = driver.read_fifo(&mut samples).unwrap();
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
    assert_eq!(
        events_after_configure(driver.release()),
        [read_events(0x04, 3), read_events(0x07, 18)].concat()
    );
}

#[test]
fn read_fifo_handles_pointer_wraparound_and_a_short_buffer() {
    // write 2, read 30: 4 samples waiting, but the buffer holds 2.
    let mut driver = configured(
        &spo2_config(PulseWidth::Us118),
        [
            pointers(2, 0, 30),
            Vec::from([0x02, 0x34, 0x56, 0, 0, 1, 0, 0, 0, 0, 0, 2]),
        ],
    );
    let mut samples = [Sample::default(); 2];
    assert_eq!(driver.read_fifo(&mut samples).unwrap().samples, 2);
    assert_eq!(samples[0].red, Some(0x8D15));
    assert_eq!(samples[0].ir, Some(0));
    assert_eq!(samples[1].red, Some(0));
    assert_eq!(samples[1].ir, Some(0));
    assert_eq!(
        events_after_configure(driver.release()),
        [read_events(0x04, 3), read_events(0x07, 12)].concat()
    );
}

#[test]
fn read_fifo_skips_the_data_read_when_there_is_nothing_to_do() {
    let config = Config::default();
    let mut driver = configured(&config, [pointers(4, 0, 4)]);
    let read = driver.read_fifo(&mut [Sample::default(); 4]).unwrap();
    assert_eq!(read, FifoRead::default());
    assert_eq!(
        events_after_configure(driver.release()),
        Vec::from(read_events(0x04, 3))
    );

    let mut driver = configured(&config, [pointers(4, 0, 0)]);
    assert_eq!(driver.read_fifo(&mut []).unwrap().samples, 0);
    assert_eq!(
        events_after_configure(driver.release()),
        Vec::from(read_events(0x04, 3))
    );
}

#[test]
fn read_fifo_reads_nothing_from_an_exactly_full_fifo_with_nothing_lost() {
    // 32 unread samples and OVF 0: the pointers are equal, as when empty.
    let mut driver = configured(&Config::default(), [pointers(9, 0, 9)]);
    let read = driver.read_fifo(&mut [Sample::default(); 32]).unwrap();
    assert_eq!(read, FifoRead::default());
    assert_eq!(
        events_after_configure(driver.release()),
        Vec::from(read_events(0x04, 3))
    );
}

#[test]
fn read_fifo_needs_a_configuration() {
    let mut driver = sensor([]);
    assert_eq!(
        driver.read_fifo(&mut [Sample::default(); 4]),
        Err(Error::NotConfigured)
    );
    assert!(driver.release().events.is_empty());

    // A reset clears the stored layout.
    let mut driver = configured(&Config::default(), [Vec::from([0x00])]);
    driver.reset(&mut MockDelay::default()).unwrap();
    assert_eq!(
        driver.read_fifo(&mut [Sample::default(); 4]),
        Err(Error::NotConfigured)
    );

    // So does a configure that fails part-way.
    let mut driver = Max30101::new(MockI2c::failing_writes());
    assert!(driver.configure(&Config::default()).is_err());
    assert_eq!(
        driver.read_fifo(&mut [Sample::default(); 4]),
        Err(Error::NotConfigured)
    );
}

#[test]
fn read_fifo_reads_a_full_fifo_in_whole_sample_chunks() {
    let config = Config {
        mode: Mode::MultiLed(slots(&[Led::Green, Led::Red, Led::Ir])),
        ..spo2_config(PulseWidth::Us69)
    };
    // Full FIFO: equal pointers with lost samples -> 32 samples x 9 bytes, in
    // transfers of 5 samples (45 bytes).
    let mut reads = Vec::from([pointers(9, 4, 9)]);
    let mut first = Vec::from([0u8; 45]);
    first[..9].copy_from_slice(&[0x03, 0xFF, 0xFF, 0, 0, 8, 0, 0, 16]);
    reads.push(first);
    reads.extend((0..5).map(|_| Vec::from([0u8; 45])));
    reads.push(Vec::from([0u8; 18]));
    let mut driver = configured(&config, reads);
    let mut samples = [Sample::default(); 32];
    let read = driver.read_fifo(&mut samples).unwrap();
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
    let mut expected = Vec::from(read_events(0x04, 3));
    for _ in 0..6 {
        expected.extend(read_events(0x07, 45));
    }
    expected.extend(read_events(0x07, 18));
    assert_eq!(events_after_configure(driver.release()), expected);
}

#[test]
fn read_fifo_reports_lost_samples() {
    // Rollover off and the FIFO full: 32 waiting, 31 lost (the counter
    // saturates at 0x1F, p. 14).
    let mut driver = configured(
        &Config::default(),
        [pointers(0, 0x1F, 0), spo2_data(8), spo2_data(2)],
    );
    let mut samples = [Sample::default(); 10];
    let read = driver.read_fifo(&mut samples).unwrap();
    assert_eq!(
        read,
        FifoRead {
            samples: 10,
            lost: 31
        }
    );
}

#[test]
fn clear_fifo_zeroes_all_three_pointers() {
    let mut driver = sensor([]);
    driver.clear_fifo().unwrap();
    assert_eq!(
        driver.release().writes(),
        Vec::from([Vec::from([0x04, 0x00, 0x00, 0x00])])
    );
}

#[test]
fn die_temperature_waits_for_die_temp_rdy() {
    let mut driver = sensor([
        Vec::from([0x80]),       // interrupt enable 2 before: unrelated bit kept
        Vec::from([0x00]),       // status 2: not ready
        Vec::from([0x02]),       // status 2: DIE_TEMP_RDY
        Vec::from([0x19, 0x0A]), // TINT, TFRAC
    ]);
    let mut delay = MockDelay::default();
    let temperature = driver.read_die_temperature(&mut delay).unwrap();
    assert_eq!(temperature.integer(), 25);
    assert_eq!(temperature.fraction(), 10);
    assert_eq!(delay.delayed_ms, Vec::from([5, 5]));
    // Only status 2 is read, so flags in status 1 (A_FULL, PPG_RDY) survive.
    assert_eq!(
        driver.release().events,
        [
            Vec::from(read_events(0x03, 1)),
            Vec::from([write_event(&[0x03, 0x82])]),
            Vec::from([write_event(&[0x21, 0x01])]),
            Vec::from(read_events(0x01, 1)),
            Vec::from(read_events(0x01, 1)),
            Vec::from(read_events(0x1F, 2)),
            Vec::from([write_event(&[0x03, 0x80])]),
        ]
        .concat()
    );
}

#[test]
fn die_temperature_times_out_and_restores_the_enable() {
    let mut driver =
        sensor(core::iter::once(Vec::from([0x02])).chain((0..20).map(|_| Vec::from([0x00]))));
    let mut delay = MockDelay::default();
    assert_eq!(
        driver.read_die_temperature(&mut delay),
        Err(Error::TemperatureTimeout)
    );
    assert_eq!(delay.delayed_ms.len(), 20);
    assert_eq!(
        driver.release().writes().last(),
        Some(&Vec::from([0x03, 0x02]))
    );
}

#[test]
fn bus_errors_are_reported() {
    let mut driver = Max30101::new(MockI2c::failing_writes());
    assert_eq!(
        driver.write_register(0x09, 0),
        Err(Error::Bus(MockI2cError::other()))
    );
    assert!(matches!(
        driver.configure(&Config::default()),
        Err(Error::Bus(_))
    ));
    let mut driver = Max30101::new(MockI2c::with_read_responses([ReadResponse::Error(
        MockI2cError::no_ack(),
    )]));
    assert_eq!(driver.part_id(), Err(Error::Bus(MockI2cError::no_ack())));
}

#[test]
fn errors_display() {
    use std::string::ToString;
    let error: Error<MockI2cError> = Error::UnexpectedPartId(0x11);
    assert_eq!(error.to_string(), "unexpected part id 0x11, expected 0x15");
    assert_eq!(
        Error::<MockI2cError>::NotConfigured.to_string(),
        "device not configured"
    );
    assert_eq!(
        Error::<MockI2cError>::ResetTimeout.to_string(),
        "reset did not complete"
    );
}

/// The blocking and async APIs are written out separately, so this runs the
/// same call sequence through both and requires identical bus traffic and delays.
#[cfg(feature = "async")]
#[test]
fn blocking_and_async_apis_produce_identical_bus_traffic() {
    fn reads() -> Vec<Vec<u8>> {
        Vec::from([
            Vec::from([0x40]),             // reset poll 1
            Vec::from([0x00]),             // reset poll 2
            Vec::from([0x15]),             // part id
            Vec::from([0x07]),             // revision
            Vec::from([0xE0, 0x00]),       // interrupt status
            Vec::from([0x03]),             // shutdown RMW
            Vec::from([0x83]),             // wake RMW
            pointers(5, 0, 2),             // fifo_status
            pointers(10, 3, 0),            // read_fifo pointers: 10 waiting
            spo2_data(8),                  // first chunk: 8 samples
            spo2_data(2),                  // second chunk: 2 samples
            Vec::from([0x02]),             // die temp: interrupt enable 2
            Vec::from([0x00]),             // die temp: status 2 not ready
            Vec::from([0x02]),             // die temp: DIE_TEMP_RDY
            Vec::from([0xFF, 0x08]),       // TINT, TFRAC
            Vec::from([0x12]),             // raw read
            Vec::from([0x01, 0x02, 0x03]), // raw burst read
        ])
    }
    let config = Config {
        mode: Mode::MultiLed(slots(&[Led::Ir, Led::Green])),
        ..Config::default()
    };
    let enable = InterruptEnable {
        a_full: true,
        die_temp_ready: true,
        ..InterruptEnable::default()
    };

    let mut delay = MockDelay::default();
    let mut driver = sensor(reads());
    driver.init(&mut delay).unwrap();
    let revision = driver.revision_id().unwrap();
    let status = driver.interrupt_status().unwrap();
    driver.configure(&config).unwrap();
    driver.set_interrupt_enable(enable).unwrap();
    driver.shutdown().unwrap();
    driver.wake().unwrap();
    let pointers = driver.fifo_status().unwrap();
    let mut samples = [Sample::default(); 12];
    let read = driver.read_fifo(&mut samples).unwrap();
    driver.clear_fifo().unwrap();
    let temperature = driver.read_die_temperature(&mut delay).unwrap();
    let raw = driver.read_register(0x12).unwrap();
    let mut burst = [0u8; 3];
    driver.read_registers(0x30, &mut burst).unwrap();
    driver.write_register(0x30, 1).unwrap();
    let blocking_i2c = driver.release();

    let mut async_delay = MockAsyncDelay::default();
    let mut driver = sensor(reads());
    block_on(driver.init_async(&mut async_delay)).unwrap();
    assert_eq!(block_on(driver.revision_id_async()).unwrap(), revision);
    assert_eq!(block_on(driver.interrupt_status_async()).unwrap(), status);
    block_on(driver.configure_async(&config)).unwrap();
    block_on(driver.set_interrupt_enable_async(enable)).unwrap();
    block_on(driver.shutdown_async()).unwrap();
    block_on(driver.wake_async()).unwrap();
    assert_eq!(block_on(driver.fifo_status_async()).unwrap(), pointers);
    let mut async_samples = [Sample::default(); 12];
    let async_read = block_on(driver.read_fifo_async(&mut async_samples)).unwrap();
    block_on(driver.clear_fifo_async()).unwrap();
    let async_temperature = block_on(driver.read_die_temperature_async(&mut async_delay)).unwrap();
    assert_eq!(block_on(driver.read_register_async(0x12)).unwrap(), raw);
    let mut async_burst = [0u8; 3];
    block_on(driver.read_registers_async(0x30, &mut async_burst)).unwrap();
    block_on(driver.write_register_async(0x30, 1)).unwrap();
    let async_i2c = driver.release();

    assert_eq!(
        read,
        FifoRead {
            samples: 10,
            lost: 3
        }
    );
    // Decoded with the configured IR, green layout.
    assert_eq!(samples[0].ir, Some(1));
    assert_eq!(samples[0].green, Some(0x10001));
    assert_eq!(samples[0].red, None);
    assert_eq!(async_i2c.events, blocking_i2c.events);
    assert_eq!(async_delay.delayed_ms, delay.delayed_ms);
    assert_eq!((async_read, async_samples), (read, samples));
    assert_eq!(async_temperature, temperature);
    assert_eq!(async_burst, burst);
    assert!(blocking_i2c.reads.is_empty() && async_i2c.reads.is_empty());
}
