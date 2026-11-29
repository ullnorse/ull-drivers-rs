#![allow(dead_code)]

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
use ull_max30101::{
    AdcRange, Address, AlmostFull, Config, Error, FifoConfig, FifoRead, InterruptEnable, Led,
    Max30101, Mode, PulseWidth, Sample, SampleRate, Slots, Spo2Config,
};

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

#[test]
fn default_address_is_0x57() {
    let driver = Max30101::new(MockI2c::default());
    assert_eq!(driver.address(), 0x57);
    let driver = Max30101::with_address(MockI2c::default(), Address::DEFAULT);
    assert_eq!(driver.address(), 0x57);
    assert_eq!(Address::custom(0x56), None);
}

#[test]
fn start_up_and_drain_flow() {
    let mut driver = Max30101::new(MockI2c::new([
        Vec::from([0x00]),             // MODE after reset
        Vec::from([0x15]),             // PART_ID
        Vec::from([0x03, 0x00, 0x01]), // WR 3, OVF 0, RD 1: two samples
        // Red 0x00001, IR 0x00002; red 0x3FFFF, IR 0x20000 (18-bit, spo2).
        Vec::from([
            0x00, 0x00, 0x01, 0x00, 0x00, 0x02, 0x03, 0xFF, 0xFF, 0x02, 0x00, 0x00,
        ]),
    ]));
    let mut delay = MockDelay::default();
    let config = Config {
        mode: Mode::Spo2,
        spo2: Spo2Config {
            adc_range: AdcRange::Na4096,
            sample_rate: SampleRate::Hz100,
            pulse_width: PulseWidth::Us411,
        },
        fifo: FifoConfig {
            almost_full: AlmostFull::unread(24).unwrap(),
            ..FifoConfig::default()
        },
        ..Config::default()
    };

    driver.init(&mut delay).unwrap();
    driver.configure(&config).unwrap();
    let mut samples = [Sample::default(); 4];
    let read = driver.read_fifo(&mut samples).unwrap();
    let i2c = driver.release();

    assert_eq!(
        read,
        FifoRead {
            samples: 2,
            lost: 0
        }
    );
    assert_eq!(samples[0].red, Some(1));
    assert_eq!(samples[0].ir, Some(2));
    assert_eq!(samples[1].red, Some(0x3FFFF));
    assert_eq!(samples[1].ir, Some(0x20000));
    assert_eq!(samples[1].green, None);
    assert!(i2c.writes().contains(&Vec::from([0x09, 0x03])));
    assert!(i2c.events.iter().all(|event| matches!(
        event,
        Event::Write { address: 0x57, .. } | Event::Read { address: 0x57, .. }
    )));
}

#[test]
fn interrupts_and_raw_registers() {
    let mut driver = Max30101::new(MockI2c::new([Vec::from([0x80, 0x00]), Vec::from([0x42])]));
    driver
        .set_interrupt_enable(InterruptEnable {
            a_full: true,
            ..InterruptEnable::default()
        })
        .unwrap();
    assert!(driver.interrupt_status().unwrap().a_full);
    assert_eq!(driver.read_register(0x08).unwrap(), 0x42);
    assert_eq!(
        driver.release().writes(),
        Vec::from([Vec::from([0x02, 0x80, 0x00])])
    );
}

#[test]
fn multi_led_config_is_validated() {
    assert_eq!(Slots::new(&[Led::Red, Led::Green, Led::Red]), None);
    let slots = Slots::new(&[Led::Red, Led::Ir, Led::Green]).unwrap();
    // Three LEDs at 400 sps leave no room for 411 us pulses.
    let config = Config {
        mode: Mode::MultiLed(slots),
        spo2: Spo2Config {
            sample_rate: SampleRate::Hz400,
            ..Spo2Config::default()
        },
        ..Config::default()
    };
    assert!(!config.is_valid());
    let mut driver = Max30101::new(MockI2c::default());
    assert!(matches!(
        driver.configure(&config),
        Err(Error::InvalidConfig)
    ));
    assert_eq!(config.mode.slots().count(), 3);
}

#[test]
fn errors_are_visible_to_callers() {
    let mut driver = Max30101::new(MockI2c::new([Vec::from([0x00])]));
    assert!(matches!(
        driver.check_part_id(),
        Err(Error::UnexpectedPartId(0x00))
    ));
    assert!(matches!(
        driver.read_fifo(&mut [Sample::default(); 1]),
        Err(Error::NotConfigured)
    ));
    let mut driver = Max30101::new(MockI2c::failing_writes());
    assert!(matches!(driver.write_register(0x09, 0), Err(Error::Bus(_))));
}

#[cfg(feature = "async")]
#[test]
fn async_flow_matches_blocking() {
    let reads = || {
        [
            Vec::from([0x00]),
            Vec::from([0x15]),
            Vec::from([0x01, 0x00, 0x00]),
            Vec::from([0x00, 0x00, 0x05, 0x00, 0x00, 0x06]),
        ]
    };
    let config = Config::default();
    let mut blocking = Max30101::new(MockI2c::new(reads()));
    let mut delay = MockDelay::default();
    blocking.init(&mut delay).unwrap();
    blocking.configure(&config).unwrap();
    let mut samples = [Sample::default(); 2];
    let read = blocking.read_fifo(&mut samples).unwrap();

    let mut driver = Max30101::new(MockI2c::new(reads()));
    let mut async_delay = MockAsyncDelay::default();
    block_on(driver.init_async(&mut async_delay)).unwrap();
    block_on(driver.configure_async(&config)).unwrap();
    let mut async_samples = [Sample::default(); 2];
    let async_read = block_on(driver.read_fifo_async(&mut async_samples)).unwrap();

    assert_eq!((read, samples), (async_read, async_samples));
    assert_eq!(samples[0].red, Some(5));
    assert_eq!(blocking.release().events, driver.release().events);
    assert_eq!(delay.delayed_ms, async_delay.delayed_ms);
}
