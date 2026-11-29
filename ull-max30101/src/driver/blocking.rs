use embedded_hal::{
    delay::DelayNs,
    i2c::{I2c, SevenBitAddress},
};

use crate::types::{
    Config, DieTemperature, Error, FifoRead, FifoStatus, INT2_DIE_TEMP_RDY, InterruptEnable,
    InterruptStatus, Mode, Result, Sample,
};

use super::{
    DIE_TEMP_EN, FIFO_CHUNK_LEN, MODE_RESET, MODE_SHUTDOWN, Max30101, REG_DIE_TEMP_CONFIG,
    REG_DIE_TEMP_INTEGER, REG_FIFO_CONFIG, REG_FIFO_DATA, REG_FIFO_WRITE_POINTER,
    REG_INTERRUPT_ENABLE_1, REG_INTERRUPT_ENABLE_2, REG_INTERRUPT_STATUS_1, REG_INTERRUPT_STATUS_2,
    REG_LED_PULSE_AMPLITUDE_1, REG_MODE_CONFIG, REG_MULTI_LED_SLOTS_1_2, REG_PART_ID,
    REG_REVISION_ID, REG_SPO2_CONFIG, RESET_POLL_ATTEMPTS, RESET_POLL_MS,
    TEMPERATURE_POLL_ATTEMPTS, TEMPERATURE_POLL_MS, decode_samples, fifo_read_count,
    samples_per_chunk, verify_part_id,
};

impl<I2C> Max30101<I2C>
where
    I2C: I2c<SevenBitAddress>,
{
    /// Reads PART_ID (`0x15` on the MAX30101).
    pub fn part_id(&mut self) -> Result<u8, I2C::Error> {
        self.read_register(REG_PART_ID)
    }

    /// Reads REV_ID. The value is a revision code with no fixed value.
    pub fn revision_id(&mut self) -> Result<u8, I2C::Error> {
        self.read_register(REG_REVISION_ID)
    }

    /// Reads PART_ID and returns [`Error::UnexpectedPartId`] if it is not `0x15`.
    pub fn check_part_id(&mut self) -> Result<(), I2C::Error> {
        verify_part_id(self.part_id()?)
    }

    /// Sets MODE.RESET and polls MODE once per millisecond until the bit
    /// clears.
    ///
    /// All configuration, threshold and data registers return to their
    /// power-on state, which also leaves the device in an unusable mode
    /// (`000`) until [`Self::configure`]; [`Self::read_fifo`] returns
    /// [`Error::NotConfigured`] until then. The datasheet gives no reset
    /// duration (p. 19). Returns [`Error::ResetTimeout`] after 10 polls. A
    /// reset does not raise PWR_RDY.
    pub fn reset<D>(&mut self, delay: &mut D) -> Result<(), I2C::Error>
    where
        D: DelayNs,
    {
        self.format = None;
        self.write_register(REG_MODE_CONFIG, MODE_RESET)?;
        for _ in 0..RESET_POLL_ATTEMPTS {
            delay.delay_ms(RESET_POLL_MS);
            if self.read_register(REG_MODE_CONFIG)? & MODE_RESET == 0 {
                return Ok(());
            }
        }
        Err(Error::ResetTimeout)
    }

    /// Resets the device and checks PART_ID.
    pub fn init<D>(&mut self, delay: &mut D) -> Result<(), I2C::Error>
    where
        D: DelayNs,
    {
        self.reset(delay)?;
        self.check_part_id()
    }

    /// Writes the whole configuration and starts the selected mode.
    ///
    /// Order: FIFO config, SpO2 config, LED amplitudes (one four-byte write,
    /// green to both LED3_PA and LED4_PA), the multi-LED slots (multi-LED
    /// mode only), clear the FIFO pointers (recommended before entering SpO2
    /// or HR mode, p. 15), then MODE. The MODE write also clears SHDN, so the
    /// device is running afterwards. This is also the way to change mode: the
    /// driver stores the FIFO layout for [`Self::read_fifo`].
    ///
    /// Returns [`Error::InvalidConfig`] without touching the bus unless
    /// [`Config::is_valid`]. After a bus error the stored layout is cleared.
    pub fn configure(&mut self, config: &Config) -> Result<(), I2C::Error> {
        if !config.is_valid() {
            return Err(Error::InvalidConfig);
        }
        self.format = None;
        self.write_register(REG_FIFO_CONFIG, config.fifo.register())?;
        self.write_register(REG_SPO2_CONFIG, config.spo2.register())?;
        let leds = config.leds;
        self.write_bytes(&[
            REG_LED_PULSE_AMPLITUDE_1,
            leds.red,
            leds.ir,
            leds.green,
            leds.green,
        ])?;
        if let Mode::MultiLed(slots) = config.mode {
            let [slots12, slots34] = slots.registers();
            self.write_bytes(&[REG_MULTI_LED_SLOTS_1_2, slots12, slots34])?;
        }
        self.clear_fifo()?;
        self.write_register(REG_MODE_CONFIG, config.mode.bits())?;
        self.format = Some(config.fifo_format());
        Ok(())
    }

    /// Enters shutdown by read-modify-write of MODE (SHDN = 1). Registers keep
    /// their values and all interrupts are cleared (p. 19).
    pub fn shutdown(&mut self) -> Result<(), I2C::Error> {
        self.update_register(REG_MODE_CONFIG, MODE_SHUTDOWN, MODE_SHUTDOWN)
    }

    /// Leaves shutdown by read-modify-write of MODE (SHDN = 0); the previous
    /// mode and configuration are still in place.
    pub fn wake(&mut self) -> Result<(), I2C::Error> {
        self.update_register(REG_MODE_CONFIG, MODE_SHUTDOWN, 0)
    }

    /// Writes the interrupt enable registers 0x02 and 0x03 in one transfer.
    /// Sources not set are disabled.
    pub fn set_interrupt_enable(&mut self, enable: InterruptEnable) -> Result<(), I2C::Error> {
        let [enable1, enable2] = enable.registers();
        self.write_bytes(&[REG_INTERRUPT_ENABLE_1, enable1, enable2])
    }

    /// Reads both interrupt status registers (0x00 and 0x01) in one transfer.
    ///
    /// **This clears the flags** and releases the INT pin (p. 13), so keep
    /// the returned value. Reading FIFO_DATA ([`Self::read_fifo`]) also clears
    /// all flags (p. 14), so call this first. Reading TFRAC
    /// ([`Self::read_die_temperature`]) clears DIE_TEMP_RDY.
    pub fn interrupt_status(&mut self) -> Result<InterruptStatus, I2C::Error> {
        let mut data = [0u8; 2];
        self.read_registers(REG_INTERRUPT_STATUS_1, &mut data)?;
        Ok(InterruptStatus::from_registers(data[0], data[1]))
    }

    /// Reads the FIFO write pointer, overflow counter and read pointer
    /// (0x04 to 0x06) in one transfer.
    pub fn fifo_status(&mut self) -> Result<FifoStatus, I2C::Error> {
        let mut data = [0u8; 3];
        self.read_registers(REG_FIFO_WRITE_POINTER, &mut data)?;
        Ok(FifoStatus::from_registers(data))
    }

    /// Clears the write pointer, overflow counter and read pointer to zero
    /// (one three-byte write), which empties the FIFO.
    pub fn clear_fifo(&mut self) -> Result<(), I2C::Error> {
        self.write_bytes(&[REG_FIFO_WRITE_POINTER, 0, 0, 0])
    }

    /// Reads up to `samples.len()` waiting samples into the front of
    /// `samples`.
    ///
    /// Reads the pointers and overflow counter first (one transfer), then
    /// the samples that were waiting at that point from FIFO_DATA, which does
    /// not auto-increment the register address (p. 15). Samples are read in
    /// transfers of at most 48 bytes (whole samples), so the stack buffer
    /// stays small. Nothing is read from FIFO_DATA if the FIFO is empty or
    /// `samples` is empty. Samples that arrive meanwhile stay for the next
    /// call.
    ///
    /// **Reading FIFO_DATA clears all interrupt flags** (p. 14), A_FULL and
    /// DIE_TEMP_RDY included; read [`Self::interrupt_status`] first.
    ///
    /// The returned [`FifoRead::lost`] reports samples dropped on a full
    /// FIFO. Samples are decoded with the layout the last
    /// [`Self::configure`] set; returns [`Error::NotConfigured`] without
    /// touching the bus if there is none.
    pub fn read_fifo(&mut self, samples: &mut [Sample]) -> Result<FifoRead, I2C::Error> {
        let format = self.format.ok_or(Error::NotConfigured)?;
        let status = self.fifo_status()?;
        let count = fifo_read_count(status, samples.len());
        let mut buffer = [0u8; FIFO_CHUNK_LEN];
        for chunk in samples[..count].chunks_mut(samples_per_chunk(format)) {
            let bytes = &mut buffer[..chunk.len() * format.bytes_per_sample()];
            self.read_registers(REG_FIFO_DATA, bytes)?;
            decode_samples(format, bytes, chunk);
        }
        Ok(FifoRead {
            samples: count,
            lost: status.overflow_count,
        })
    }

    /// Measures the die temperature.
    ///
    /// TEMP_EN reads back 0 straight after it is written (observed on
    /// hardware), so completion is detected with DIE_TEMP_RDY instead. That
    /// flag only sets while DIE_TEMP_RDY_EN is on, so this enables it, starts
    /// the conversion, polls interrupt status 2 every 5 ms (up to 100 ms;
    /// typical 29 ms, p. 4), reads TINT and TFRAC in one transfer, and then
    /// restores interrupt enable 2 to its previous value.
    ///
    /// Only interrupt status 2 is read: each status register clears only its
    /// own flags, so a pending A_FULL or PPG_RDY in status 1 survives.
    ///
    /// Returns [`Error::TemperatureTimeout`] if DIE_TEMP_RDY never sets.
    pub fn read_die_temperature<D>(&mut self, delay: &mut D) -> Result<DieTemperature, I2C::Error>
    where
        D: DelayNs,
    {
        let enable = self.read_register(REG_INTERRUPT_ENABLE_2)?;
        self.write_register(REG_INTERRUPT_ENABLE_2, enable | INT2_DIE_TEMP_RDY)?;
        let temperature = self.convert_die_temperature(delay);
        self.write_register(REG_INTERRUPT_ENABLE_2, enable)?;
        temperature
    }

    /// Starts a conversion and waits for DIE_TEMP_RDY; see
    /// [`Self::read_die_temperature`].
    fn convert_die_temperature<D>(&mut self, delay: &mut D) -> Result<DieTemperature, I2C::Error>
    where
        D: DelayNs,
    {
        self.write_register(REG_DIE_TEMP_CONFIG, DIE_TEMP_EN)?;
        for _ in 0..TEMPERATURE_POLL_ATTEMPTS {
            delay.delay_ms(TEMPERATURE_POLL_MS);
            if self.read_register(REG_INTERRUPT_STATUS_2)? & INT2_DIE_TEMP_RDY != 0 {
                let mut data = [0u8; 2];
                self.read_registers(REG_DIE_TEMP_INTEGER, &mut data)?;
                return Ok(DieTemperature::from_registers(data[0], data[1]));
            }
        }
        Err(Error::TemperatureTimeout)
    }

    /// Read-modify-write: `register = (register & !mask) | (value & mask)`.
    fn update_register(&mut self, register: u8, mask: u8, value: u8) -> Result<(), I2C::Error> {
        let current = self.read_register(register)?;
        self.write_register(register, (current & !mask) | (value & mask))
    }

    /// Raw escape hatch: reads one register.
    pub fn read_register(&mut self, register: u8) -> Result<u8, I2C::Error> {
        let mut data = [0u8; 1];
        self.read_registers(register, &mut data)?;
        Ok(data[0])
    }

    /// Raw escape hatch: reads registers starting at `register` in one
    /// transfer. The address auto-increments, except in FIFO_DATA (0x07),
    /// which is read repeatedly, and after 0xFF (p. 15).
    pub fn read_registers(&mut self, register: u8, buffer: &mut [u8]) -> Result<(), I2C::Error> {
        self.i2c
            .write_read(self.address, &[register], buffer)
            .map_err(Error::Bus)
    }

    /// Raw escape hatch: writes one register.
    pub fn write_register(&mut self, register: u8, value: u8) -> Result<(), I2C::Error> {
        self.write_bytes(&[register, value])
    }

    /// Writes a register address followed by data bytes in one transfer; the
    /// address auto-increments for each byte (p. 30).
    fn write_bytes(&mut self, bytes: &[u8]) -> Result<(), I2C::Error> {
        self.i2c.write(self.address, bytes).map_err(Error::Bus)
    }
}
