use embedded_hal_async::delay::DelayNs;
use embedded_hal_async::i2c::{I2c, SevenBitAddress};

use crate::types::{
    Config, DieTemperature, Error, FifoRead, FifoStatus, INT2_DIE_TEMP_RDY, InterruptEnable,
    InterruptStatus, Mode, PART_ID, Result, Sample,
};

use super::{
    DIE_TEMP_EN, FIFO_CHUNK_LEN, MODE_RESET, MODE_SHUTDOWN, Max30101, REG_DIE_TEMP_CONFIG,
    REG_DIE_TEMP_INTEGER, REG_FIFO_CONFIG, REG_FIFO_DATA, REG_FIFO_WRITE_POINTER,
    REG_INTERRUPT_ENABLE_1, REG_INTERRUPT_ENABLE_2, REG_INTERRUPT_STATUS_1, REG_INTERRUPT_STATUS_2,
    REG_LED_PULSE_AMPLITUDE_1, REG_MODE_CONFIG, REG_MULTI_LED_SLOTS_1_2, REG_PART_ID,
    REG_REVISION_ID, REG_SPO2_CONFIG, RESET_POLL_ATTEMPTS, RESET_POLL_MS,
    TEMPERATURE_POLL_ATTEMPTS, TEMPERATURE_POLL_MS, decode_samples,
};

impl<I2C> Max30101<I2C>
where
    I2C: I2c<SevenBitAddress>,
{
    /// Reads PART_ID (`0x15` on the MAX30101).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C read fails.
    pub async fn part_id(&mut self) -> Result<u8, I2C::Error> {
        self.read_register(REG_PART_ID).await
    }

    /// Reads REV_ID. The value is a revision code with no fixed value.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C read fails.
    pub async fn revision_id(&mut self) -> Result<u8, I2C::Error> {
        self.read_register(REG_REVISION_ID).await
    }

    /// Reads PART_ID and returns [`Error::UnexpectedPartId`] if it is not `0x15`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::UnexpectedPartId`] if `PART_ID` is not `0x15`, or
    /// [`Error::Bus`] if the I2C read fails.
    pub async fn check_part_id(&mut self) -> Result<(), I2C::Error> {
        match self.part_id().await? {
            PART_ID => Ok(()),
            other => Err(Error::UnexpectedPartId(other)),
        }
    }

    /// Sets MODE.RESET and polls MODE once per millisecond until the bit
    /// clears.
    ///
    /// All configuration, threshold and data registers return to their
    /// power-on state, which also leaves the device in an unusable mode
    /// (`000`) until [`Self::configure`]; [`Self::read_fifo`] returns
    /// [`Error::NotConfigured`] until then. The datasheet gives no reset
    /// duration (p. 19). A reset does not raise PWR_RDY.
    ///
    /// # Errors
    ///
    /// Returns [`Error::ResetTimeout`] if `MODE.RESET` has not cleared after
    /// 10 polls, or [`Error::Bus`] on I2C failure.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped after the MODE write, the reset still runs and the
    /// registers go back to their power-on state. The stored FIFO layout is already
    /// cleared, so [`Self::read_fifo`] returns [`Error::NotConfigured`]. The
    /// datasheet gives no reset time: poll MODE until RESET reads 0 (this method
    /// polls every millisecond, up to 10 times), then call [`Self::configure`].
    pub async fn reset<D>(&mut self, delay: &mut D) -> Result<(), I2C::Error>
    where
        D: DelayNs,
    {
        self.format = None;
        self.write_register(REG_MODE_CONFIG, MODE_RESET).await?;
        for _ in 0..RESET_POLL_ATTEMPTS {
            delay.delay_ms(RESET_POLL_MS).await;
            if self.read_register(REG_MODE_CONFIG).await? & MODE_RESET == 0 {
                return Ok(());
            }
        }
        Err(Error::ResetTimeout)
    }

    /// Resets the device and checks PART_ID.
    ///
    /// # Errors
    ///
    /// Returns [`Error::ResetTimeout`] if reset does not complete,
    /// [`Error::UnexpectedPartId`] if `PART_ID` is not `0x15`, or
    /// [`Error::Bus`] on I2C failure.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped during the reset it behaves like [`Self::reset`]:
    /// poll MODE until RESET reads 0, then call [`Self::configure`]. Dropped after
    /// that, nothing is left running; call `init` again.
    pub async fn init<D>(&mut self, delay: &mut D) -> Result<(), I2C::Error>
    where
        D: DelayNs,
    {
        self.reset(delay).await?;
        self.check_part_id().await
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
    /// After a bus error the stored layout is cleared.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidConfig`] without touching the bus unless
    /// [`Config::is_valid`], or [`Error::Bus`] if any register write fails.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. This is several writes. Dropped part way, the device holds a
    /// partial configuration and the stored FIFO layout is cleared, so
    /// [`Self::read_fifo`] returns [`Error::NotConfigured`]. If the MODE write
    /// already went out, the device is running and its FIFO is filling. Call
    /// `configure` again; it rewrites everything and clears the FIFO pointers.
    pub async fn configure(&mut self, config: &Config) -> Result<(), I2C::Error> {
        if !config.is_valid() {
            return Err(Error::InvalidConfig);
        }
        self.format = None;
        self.write_register(REG_FIFO_CONFIG, config.fifo.register())
            .await?;
        self.write_register(REG_SPO2_CONFIG, config.spo2.register())
            .await?;
        let leds = config.leds;
        self.write_bytes(&[
            REG_LED_PULSE_AMPLITUDE_1,
            leds.red,
            leds.ir,
            leds.green,
            leds.green,
        ])
        .await?;
        if let Mode::MultiLed(slots) = config.mode {
            let [slots12, slots34] = slots.registers();
            self.write_bytes(&[REG_MULTI_LED_SLOTS_1_2, slots12, slots34])
                .await?;
        }
        self.clear_fifo().await?;
        self.write_register(REG_MODE_CONFIG, config.mode.bits())
            .await?;
        self.format = Some(config.fifo_format());
        Ok(())
    }

    /// Enters shutdown by read-modify-write of MODE (SHDN = 1). Registers keep
    /// their values and all interrupts are cleared (p. 19).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if reading or writing `MODE_CONFIG` fails.
    pub async fn shutdown(&mut self) -> Result<(), I2C::Error> {
        self.update_register(REG_MODE_CONFIG, MODE_SHUTDOWN, MODE_SHUTDOWN)
            .await
    }

    /// Leaves shutdown by read-modify-write of MODE (SHDN = 0); the previous
    /// mode and configuration are still in place.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if reading or writing `MODE_CONFIG` fails.
    pub async fn wake(&mut self) -> Result<(), I2C::Error> {
        self.update_register(REG_MODE_CONFIG, MODE_SHUTDOWN, 0)
            .await
    }

    /// Writes the interrupt enable registers 0x02 and 0x03 in one transfer.
    /// Sources not set are disabled.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the register write fails.
    pub async fn set_interrupt_enable(
        &mut self,
        enable: InterruptEnable,
    ) -> Result<(), I2C::Error> {
        let [enable1, enable2] = enable.registers();
        self.write_bytes(&[REG_INTERRUPT_ENABLE_1, enable1, enable2])
            .await
    }

    /// Reads both interrupt status registers (0x00 and 0x01) in one transfer.
    ///
    /// **This clears the flags** and releases the INT pin (p. 13), so keep
    /// the returned value. Reading FIFO_DATA ([`Self::read_fifo`]) also clears
    /// all flags (p. 14), so call this first. Reading TFRAC
    /// ([`Self::read_die_temperature`]) clears DIE_TEMP_RDY.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the burst read fails.
    pub async fn interrupt_status(&mut self) -> Result<InterruptStatus, I2C::Error> {
        let mut data = [0u8; 2];
        self.read_registers(REG_INTERRUPT_STATUS_1, &mut data)
            .await?;
        Ok(InterruptStatus::from_registers(data[0], data[1]))
    }

    /// Reads the FIFO write pointer, overflow counter and read pointer
    /// (0x04 to 0x06) in one transfer.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the burst read fails.
    pub async fn fifo_status(&mut self) -> Result<FifoStatus, I2C::Error> {
        let mut data = [0u8; 3];
        self.read_registers(REG_FIFO_WRITE_POINTER, &mut data)
            .await?;
        Ok(FifoStatus::from_registers(data))
    }

    /// Clears the write pointer, overflow counter and read pointer to zero
    /// (one three-byte write), which empties the FIFO.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the register write fails.
    pub async fn clear_fifo(&mut self) -> Result<(), I2C::Error> {
        self.write_bytes(&[REG_FIFO_WRITE_POINTER, 0, 0, 0]).await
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
    /// The returned [`FifoRead::lost`] reports samples lost or overwritten on a
    /// full FIFO. Samples are decoded with the layout the last
    /// [`Self::configure`] set.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotConfigured`] without touching the bus if
    /// [`Self::configure`] has not succeeded since construction or reset, or
    /// [`Error::Bus`] if any I2C read fails.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. The device keeps sampling into its FIFO. Dropped after some
    /// FIFO_DATA transfers, the samples already read are gone, because the read
    /// pointer advances per sample, and the interrupt flags are cleared. Call
    /// [`Self::fifo_status`] to see what is left before reading again.
    pub async fn read_fifo(&mut self, samples: &mut [Sample]) -> Result<FifoRead, I2C::Error> {
        let format = self.format.ok_or(Error::NotConfigured)?;
        let status = self.fifo_status().await?;
        let count = usize::from(status.available()).min(samples.len());
        let mut buffer = [0u8; FIFO_CHUNK_LEN];
        for chunk in samples[..count].chunks_mut(FIFO_CHUNK_LEN / format.bytes_per_sample()) {
            let bytes = &mut buffer[..chunk.len() * format.bytes_per_sample()];
            self.read_registers(REG_FIFO_DATA, bytes).await?;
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
    /// flag only sets while DIE_TEMP_RDY_EN is on, so this enables it when not
    /// already set, reads interrupt status 2 once to clear any stale
    /// `DIE_TEMP_RDY` flag, starts the conversion, polls interrupt status 2
    /// every 5 ms (up to 100 ms; typical 29 ms, p. 4), reads TINT and TFRAC in
    /// one transfer, and restores interrupt enable 2 if it was modified.
    ///
    /// Only interrupt status 2 is read: each status register clears only its
    /// own flags, so a pending A_FULL or PPG_RDY in status 1 survives.
    ///
    /// # Errors
    ///
    /// Returns [`Error::TemperatureTimeout`] if `DIE_TEMP_RDY` does not set
    /// within 100 ms, or [`Error::Bus`] on I2C failure (preserving the primary
    /// conversion error if restoring `INTERRUPT_ENABLE_2` also fails).
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped after the conversion started, it keeps running
    /// (typically 29 ms, polled for up to 100 ms here) and the result is lost.
    /// If `DIE_TEMP_RDY_EN` was off beforehand, interrupt enable 2 is left with
    /// it enabled, so INT can assert when the conversion ends. Wait 100 ms,
    /// read interrupt status 2 to clear DIE_TEMP_RDY, and write interrupt
    /// enable 2 (register `0x03`) back to the value you want.
    pub async fn read_die_temperature<D>(
        &mut self,
        delay: &mut D,
    ) -> Result<DieTemperature, I2C::Error>
    where
        D: DelayNs,
    {
        let enable = self.read_register(REG_INTERRUPT_ENABLE_2).await?;
        let needs_enable = enable & INT2_DIE_TEMP_RDY == 0;
        if needs_enable {
            self.write_register(REG_INTERRUPT_ENABLE_2, enable | INT2_DIE_TEMP_RDY)
                .await?;
        }
        let result = self.convert_die_temperature(delay).await;
        if needs_enable {
            let restore = self.write_register(REG_INTERRUPT_ENABLE_2, enable).await;
            if result.is_ok() {
                restore?;
            }
        }
        result
    }

    /// Clears any stale DIE_TEMP_RDY flag, starts a conversion, and waits for
    /// DIE_TEMP_RDY; see [`Self::read_die_temperature`].
    async fn convert_die_temperature<D>(
        &mut self,
        delay: &mut D,
    ) -> Result<DieTemperature, I2C::Error>
    where
        D: DelayNs,
    {
        self.read_register(REG_INTERRUPT_STATUS_2).await?;
        self.write_register(REG_DIE_TEMP_CONFIG, DIE_TEMP_EN)
            .await?;
        for _ in 0..TEMPERATURE_POLL_ATTEMPTS {
            delay.delay_ms(TEMPERATURE_POLL_MS).await;
            if self.read_register(REG_INTERRUPT_STATUS_2).await? & INT2_DIE_TEMP_RDY != 0 {
                let mut data = [0u8; 2];
                self.read_registers(REG_DIE_TEMP_INTEGER, &mut data).await?;
                return Ok(DieTemperature::from_registers(data[0], data[1]));
            }
        }
        Err(Error::TemperatureTimeout)
    }

    /// Read-modify-write: `register = (register & !mask) | (value & mask)`.
    async fn update_register(
        &mut self,
        register: u8,
        mask: u8,
        value: u8,
    ) -> Result<(), I2C::Error> {
        let current = self.read_register(register).await?;
        self.write_register(register, (current & !mask) | (value & mask))
            .await
    }

    /// Raw escape hatch: reads one register.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C transfer fails.
    pub async fn read_register(&mut self, register: u8) -> Result<u8, I2C::Error> {
        let mut data = [0u8; 1];
        self.read_registers(register, &mut data).await?;
        Ok(data[0])
    }

    /// Raw escape hatch: reads registers starting at `register` in one
    /// transfer. The address auto-increments, except in FIFO_DATA (0x07),
    /// which is read repeatedly, and after 0xFF (p. 15).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C transfer fails.
    pub async fn read_registers(
        &mut self,
        register: u8,
        buffer: &mut [u8],
    ) -> Result<(), I2C::Error> {
        self.i2c
            .write_read(self.address, &[register], buffer)
            .await
            .map_err(Error::Bus)
    }

    /// Raw escape hatch: writes one register.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C write fails.
    pub async fn write_register(&mut self, register: u8, value: u8) -> Result<(), I2C::Error> {
        self.write_bytes(&[register, value]).await
    }

    /// Writes a register address followed by data bytes in one transfer; the
    /// address auto-increments for each byte (p. 30).
    async fn write_bytes(&mut self, bytes: &[u8]) -> Result<(), I2C::Error> {
        self.i2c
            .write(self.address, bytes)
            .await
            .map_err(Error::Bus)
    }
}
