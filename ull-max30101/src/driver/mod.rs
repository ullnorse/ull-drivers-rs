mod blocking;

#[cfg(feature = "async")]
mod r#async;

use crate::types::{
    Address, BYTES_PER_CHANNEL, Error, FifoFormat, FifoStatus, PART_ID, Result, Sample,
};

// Register addresses, register map (pp. 11-12).
const REG_INTERRUPT_STATUS_1: u8 = 0x00; // 0x01 (status 2) follows
const REG_INTERRUPT_STATUS_2: u8 = 0x01;
const REG_INTERRUPT_ENABLE_1: u8 = 0x02; // 0x03 (enable 2) follows
const REG_INTERRUPT_ENABLE_2: u8 = 0x03;
const REG_FIFO_WRITE_POINTER: u8 = 0x04; // 0x05 overflow counter, 0x06 read pointer follow
const REG_FIFO_DATA: u8 = 0x07;
const REG_FIFO_CONFIG: u8 = 0x08;
const REG_MODE_CONFIG: u8 = 0x09;
const REG_SPO2_CONFIG: u8 = 0x0A;
const REG_LED_PULSE_AMPLITUDE_1: u8 = 0x0C; // 0x0D to 0x0F (LED2 to LED4) follow
const REG_MULTI_LED_SLOTS_1_2: u8 = 0x11; // 0x12 (slots 3 and 4) follows
const REG_DIE_TEMP_INTEGER: u8 = 0x1F; // 0x20 fraction follows
const REG_DIE_TEMP_CONFIG: u8 = 0x21;
const REG_REVISION_ID: u8 = 0xFE;
const REG_PART_ID: u8 = 0xFF;

/// Mode config (0x09) SHDN bit 7 and RESET bit 6, p. 19.
const MODE_SHUTDOWN: u8 = 1 << 7;
const MODE_RESET: u8 = 1 << 6;
/// Die temp config (0x21) TEMP_EN bit 0, p. 23. It reads back 0 straight
/// after the write on real parts, so it cannot be polled for completion.
const DIE_TEMP_EN: u8 = 1 << 0;

/// The datasheet gives no reset duration, only that RESET "is cleared
/// automatically ... after the reset sequence is completed" (p. 19). The bit
/// is polled once per millisecond, up to this many times.
const RESET_POLL_MS: u32 = 1;
const RESET_POLL_ATTEMPTS: u32 = 10;

/// Die temperature acquisition time is 29 ms typical (electrical
/// characteristics, p. 4; no maximum is given). DIE_TEMP_RDY is polled every
/// 5 ms for up to 100 ms.
const TEMPERATURE_POLL_MS: u32 = 5;
const TEMPERATURE_POLL_ATTEMPTS: u32 = 20;

/// FIFO_DATA is read in transfers of at most this many bytes, the whole
/// samples that fit (16 HR, 8 SpO2 or 5 three-LED samples). Each transfer
/// ends on a sample boundary and the read pointer advances per sample
/// (pp. 14-15), so several transfers read the same data as one burst, and the
/// buffer stays small inside async futures.
const FIFO_CHUNK_LEN: usize = 16 * BYTES_PER_CHANNEL;

/// Returns [`Error::UnexpectedPartId`] unless `id` is the MAX30101's.
fn verify_part_id<E>(id: u8) -> Result<(), E> {
    if id == PART_ID {
        Ok(())
    } else {
        Err(Error::UnexpectedPartId(id))
    }
}

/// Samples [`Max30101::read_fifo`] reads: the waiting ones, at most `capacity`.
fn fifo_read_count(status: FifoStatus, capacity: usize) -> usize {
    usize::from(status.available()).min(capacity)
}

/// Whole samples per FIFO_DATA transfer.
const fn samples_per_chunk(format: FifoFormat) -> usize {
    FIFO_CHUNK_LEN / format.bytes_per_sample()
}

/// Decodes `bytes` into `samples`, one sample per [`FifoFormat::bytes_per_sample`].
fn decode_samples(format: FifoFormat, bytes: &[u8], samples: &mut [Sample]) {
    for (sample, bytes) in samples
        .iter_mut()
        .zip(bytes.chunks_exact(format.bytes_per_sample()))
    {
        *sample = format.decode(bytes);
    }
}

/// Maxim MAX30101 embedded-hal 1.0 I2C driver.
///
/// Typical flow: [`Self::init`], [`Self::configure`], then drain the FIFO
/// with [`Self::read_fifo`] when [`Self::fifo_status`] or the A_FULL
/// interrupt says data is waiting. Reading FIFO_DATA clears all interrupt
/// flags, so read [`Self::interrupt_status`] first. The driver does not run
/// an HR or SpO2 algorithm.
///
/// The driver remembers the FIFO layout [`Self::configure`] set. Raw
/// register writes that change the mode, slots or pulse width bypass it;
/// call [`Self::configure`] again afterwards.
#[derive(Debug)]
pub struct Max30101<I2C> {
    i2c: I2C,
    address: u8,
    /// FIFO layout set by the last `configure`; `None` before it, after a
    /// reset and after a failed `configure`.
    format: Option<FifoFormat>,
}

impl<I2C> Max30101<I2C> {
    /// Creates a driver using the `0x57` address.
    #[must_use]
    pub fn new(i2c: I2C) -> Self {
        Self::with_address(i2c, Address::DEFAULT)
    }

    /// Creates a driver using the selected 7-bit address.
    #[must_use]
    pub fn with_address(i2c: I2C, address: Address) -> Self {
        Self {
            i2c,
            address: address.as_u8(),
            format: None,
        }
    }

    /// Returns the configured 7-bit I2C address.
    #[must_use]
    pub const fn address(&self) -> u8 {
        self.address
    }

    /// Releases the I2C bus.
    #[must_use]
    pub fn release(self) -> I2C {
        self.i2c
    }
}

impl<I2C> From<I2C> for Max30101<I2C> {
    fn from(i2c: I2C) -> Self {
        Self::new(i2c)
    }
}
