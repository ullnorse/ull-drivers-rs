use core::future::Future;
use core::pin::pin;
use core::task::{Context, Poll, Waker};
use std::cell::RefCell;
use std::rc::Rc;
use std::vec::Vec;

use embedded_hal::digital::{ErrorType as PinErrorType, InputPin, OutputPin};
use embedded_hal_async::spi::ErrorType;
use ull_ssd1681::{Config, DeepSleepMode, Error, FRAME_LEN, Ssd1681};

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
struct MockError;

impl embedded_hal_async::spi::Error for MockError {
    fn kind(&self) -> embedded_hal_async::spi::ErrorKind {
        embedded_hal_async::spi::ErrorKind::Other
    }
}

impl embedded_hal::digital::Error for MockError {
    fn kind(&self) -> embedded_hal::digital::ErrorKind {
        embedded_hal::digital::ErrorKind::Other
    }
}

#[derive(Debug, Default)]
struct MockSpi {
    writes: Rc<RefCell<Vec<Vec<u8>>>>,
}

impl ErrorType for MockSpi {
    type Error = MockError;
}

#[derive(Debug, Default)]
struct MockOutput;

impl PinErrorType for MockOutput {
    type Error = MockError;
}

impl OutputPin for MockOutput {
    fn set_low(&mut self) -> core::result::Result<(), MockError> {
        Ok(())
    }

    fn set_high(&mut self) -> core::result::Result<(), MockError> {
        Ok(())
    }
}

#[derive(Debug)]
struct MockBusy(bool);

impl PinErrorType for MockBusy {
    type Error = MockError;
}

impl InputPin for MockBusy {
    fn is_high(&mut self) -> core::result::Result<bool, MockError> {
        Ok(self.0)
    }

    fn is_low(&mut self) -> core::result::Result<bool, MockError> {
        Ok(!self.0)
    }
}

#[derive(Debug, Default)]
struct MockDelay;

type TestDriver = Ssd1681<MockSpi, MockOutput, MockOutput, MockBusy, MockDelay>;
type Writes = Rc<RefCell<Vec<Vec<u8>>>>;

fn driver(busy: bool) -> (TestDriver, Writes) {
    let spi = MockSpi::default();
    let writes = spi.writes.clone();
    let epd = Ssd1681::new(spi, MockOutput, MockOutput, MockBusy(busy), MockDelay);
    (epd, writes)
}

#[test]
fn flow_and_release() {
    block_on(async {
        let (mut epd, writes) = driver(false);
        assert_eq!(epd.config(), Config::default());

        epd.init().await.unwrap();
        let frame = [0xFF; FRAME_LEN];
        epd.display_full(&frame).await.unwrap();
        epd.display_partial(&frame).await.unwrap();
        epd.deep_sleep(DeepSleepMode::Mode1).await.unwrap();

        let writes = writes.borrow();
        assert_eq!(writes.first(), Some(&Vec::from([0x12])));
        assert_eq!(writes.last(), Some(&Vec::from([0x01])));
        assert_eq!(writes[writes.len() - 2], Vec::from([0x10]));
        assert!(writes.iter().any(|write| write.len() == FRAME_LEN));
        drop(writes);

        let (_spi, _dc, _rst, busy, _delay) = epd.release();
        assert!(!busy.0);
    })
}

#[test]
fn raw_command_escape_hatch() {
    block_on(async {
        let (mut epd, writes) = driver(false);
        epd.write_command(0x3C, &[0x05]).await.unwrap();
        assert_eq!(*writes.borrow(), [Vec::from([0x3C]), Vec::from([0x05])]);
    })
}

#[test]
fn stuck_busy_times_out_instead_of_hanging() {
    block_on(async {
        let (mut epd, _writes) = driver(true);
        assert_eq!(epd.wait_until_idle(2).await, Err(Error::BusyTimeout));
    })
}

impl embedded_hal_async::spi::SpiDevice for MockSpi {
    async fn transaction(
        &mut self,
        operations: &mut [embedded_hal_async::spi::Operation<'_, u8>],
    ) -> core::result::Result<(), MockError> {
        for operation in operations {
            if let embedded_hal_async::spi::Operation::Write(bytes) = operation {
                self.writes.borrow_mut().push(bytes.to_vec());
            }
        }
        Ok(())
    }
}

impl embedded_hal_async::delay::DelayNs for MockDelay {
    async fn delay_ns(&mut self, _ns: u32) {}
}

fn block_on<F: Future>(future: F) -> F::Output {
    let mut context = Context::from_waker(Waker::noop());
    let mut future = pin!(future);
    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return output;
        }
    }
}

#[test]
fn partial_flow_ends_in_deep_sleep_mode2() {
    block_on(async {
        let (mut epd, writes) = driver(false);
        let frame = [0xFF; FRAME_LEN];
        epd.init().await.unwrap();
        epd.display_partial(&frame).await.unwrap();
        epd.deep_sleep(DeepSleepMode::Mode2).await.unwrap();
        assert_eq!(writes.borrow().last(), Some(&Vec::from([0x03])));
    })
}
