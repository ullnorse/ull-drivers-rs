use embedded_hal_async::delay::DelayNs;
use embedded_hal_async::i2c::{Error as _, ErrorKind, I2c, NoAcknowledgeSource, SevenBitAddress};

use crate::types::{
    CHIP_ID, Config, Error, IirFilter, InterruptConfig, InterruptStatus, PWR_MODE_MASK, PowerMode,
    RawMeasurement, Result, forced_measurement_delay_ms, nvm_ok,
};

use super::{
    Bmp580, CMD_SOFT_RESET, DSP_CONFIG_IIR_MASK, INT_SOURCE_DRDY, OSR_EFF_ODR_VALID, REG_CHIP_ID,
    REG_CMD, REG_DATA_START, REG_DSP_CONFIG, REG_DSP_IIR, REG_INT_CONFIG, REG_INT_SOURCE,
    REG_INT_STATUS, REG_ODR_CONFIG, REG_OSR_CONFIG, REG_OSR_EFF, REG_STATUS, SOFT_RESET_DELAY_MS,
    STANDBY_DELAY_MS,
};

impl<I2C> Bmp580<I2C>
where
    I2C: I2c<SevenBitAddress>,
{
    /// Reads CHIP_ID (`0x50` on the BMP580).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C read fails.
    pub async fn chip_id(&mut self) -> Result<u8, I2C::Error> {
        self.read_register(REG_CHIP_ID).await
    }

    /// Reads CHIP_ID and returns [`Error::UnexpectedChipId`] if it is not `0x50`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::UnexpectedChipId`] if `CHIP_ID` is not `0x50`, or
    /// [`Error::Bus`] if the I2C read fails.
    pub async fn check_chip_id(&mut self) -> Result<(), I2C::Error> {
        match self.chip_id().await? {
            CHIP_ID => Ok(()),
            other => Err(Error::UnexpectedChipId(other)),
        }
    }

    /// Soft reset: writes `0xB6` to CMD and waits the 2 ms reset time.
    ///
    /// The sensor does not acknowledge the command byte (p. 66), so a data or
    /// unspecified NACK on that write is treated as success; an address NACK is
    /// propagated as [`Error::Bus`]. All user configuration returns to defaults.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C write fails with an address NACK or
    /// other bus error.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped during the wait, the reset still runs and the sensor
    /// is back at its defaults; wait 2 ms (the reset time this method uses) before the
    /// next command.
    pub async fn soft_reset<D>(&mut self, delay: &mut D) -> Result<(), I2C::Error>
    where
        D: DelayNs,
    {
        match self
            .i2c
            .write(self.address, &[REG_CMD, CMD_SOFT_RESET])
            .await
        {
            Ok(()) => {}
            Err(error)
                if matches!(
                    error.kind(),
                    ErrorKind::NoAcknowledge(
                        NoAcknowledgeSource::Data | NoAcknowledgeSource::Unknown
                    )
                ) => {}
            Err(error) => return Err(Error::Bus(error)),
        }
        delay.delay_ms(SOFT_RESET_DELAY_MS).await;
        Ok(())
    }

    /// Resets the sensor and runs the post-power-up checks from section 4.3.9
    /// (p. 18): soft reset, CHIP_ID is `0x50`, STATUS shows the NVM ready
    /// without error, then INT_STATUS is read to clear the reset flag.
    ///
    /// Wait 2 ms after power-up before calling this (`t_powup`, p. 10).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] on I2C failure, [`Error::UnexpectedChipId`] if
    /// `CHIP_ID` is not `0x50`, or [`Error::Nvm`] if `STATUS` reports the NVM
    /// not ready or in error.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped during the reset wait, the reset still runs; wait 2 ms.
    /// Dropped later, the reset is done but the final INT_STATUS read may not have
    /// happened, so the reset flag can still be set. Call `init` again; it resets the
    /// sensor once more and repeats the checks.
    pub async fn init<D>(&mut self, delay: &mut D) -> Result<(), I2C::Error>
    where
        D: DelayNs,
    {
        self.soft_reset(delay).await?;
        self.check_chip_id().await?;
        if !nvm_ok(self.read_register(REG_STATUS).await?) {
            return Err(Error::Nvm);
        }
        self.interrupt_status().await?;
        Ok(())
    }

    /// Reads the current power mode (ODR_CONFIG.pwr_mode returns the actual mode).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C read fails.
    pub async fn power_mode(&mut self) -> Result<PowerMode, I2C::Error> {
        self.read_register(REG_ODR_CONFIG)
            .await
            .map(PowerMode::from_bits)
    }

    /// Requests a power mode by read-modify-write of ODR_CONFIG.
    ///
    /// Modes can only be entered from standby (Figure 2, p. 17). Switching to
    /// standby takes up to 2.5 ms; use [`Self::set_standby`] to wait for it.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if reading or writing `ODR_CONFIG` fails.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped after the ODR_CONFIG write, the sensor still switches
    /// to the requested mode. Switching to standby takes up to 2.5 ms; wait 3 ms
    /// before writing configuration registers, which only take effect in standby.
    pub async fn set_power_mode(&mut self, mode: PowerMode) -> Result<(), I2C::Error> {
        let odr = self.read_register(REG_ODR_CONFIG).await?;
        self.write_register(REG_ODR_CONFIG, (odr & !PWR_MODE_MASK) | mode as u8)
            .await
    }

    /// Switches to standby and waits the 2.5 ms transition time (rounded up to 3 ms).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if reading or writing `ODR_CONFIG` fails.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped during the wait, the sensor still reaches standby;
    /// wait 3 ms before the next command.
    pub async fn set_standby<D>(&mut self, delay: &mut D) -> Result<(), I2C::Error>
    where
        D: DelayNs,
    {
        self.set_power_mode(PowerMode::Standby).await?;
        delay.delay_ms(STANDBY_DELAY_MS).await;
        Ok(())
    }

    async fn ensure_standby<D>(&mut self, delay: &mut D, odr_reg: u8) -> Result<u8, I2C::Error>
    where
        D: DelayNs,
    {
        let standby = odr_reg & !PWR_MODE_MASK;
        if PowerMode::from_bits(odr_reg) != PowerMode::Standby {
            self.write_register(REG_ODR_CONFIG, standby).await?;
            delay.delay_ms(STANDBY_DELAY_MS).await;
        }
        Ok(standby)
    }

    /// Applies a measurement configuration and leaves the sensor in standby.
    ///
    /// Goes to standby first if needed (configuration writes are lost in other
    /// modes, p. 18), routes data registers through or around the IIR filter in
    /// `DSP_CONFIG` (`shdw_sel_iir_t` and `shdw_sel_iir_p`), then writes
    /// `DSP_IIR`, `OSR_CONFIG` and `ODR_CONFIG`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if any register read or write fails.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. This is a mode check, an optional standby switch, a
    /// read-modify-write of `DSP_CONFIG`, and writes to `DSP_IIR`, `OSR_CONFIG`
    /// and `ODR_CONFIG`. Dropped during the standby wait, the sensor still
    /// reaches standby; wait 3 ms. Dropped partway through the register writes,
    /// the sensor holds a partial configuration. Call `configure` again; it
    /// rewrites all four configuration registers.
    pub async fn configure<D>(&mut self, delay: &mut D, config: &Config) -> Result<(), I2C::Error>
    where
        D: DelayNs,
    {
        let odr = self.read_register(REG_ODR_CONFIG).await?;
        self.ensure_standby(delay, odr).await?;

        let dsp_config = self.read_register(REG_DSP_CONFIG).await?;
        let dsp_config = if config.iir == IirFilter::Bypass {
            dsp_config & !DSP_CONFIG_IIR_MASK
        } else {
            dsp_config | DSP_CONFIG_IIR_MASK
        };
        self.write_register(REG_DSP_CONFIG, dsp_config).await?;
        self.write_register(REG_DSP_IIR, config.iir_register())
            .await?;
        self.write_register(REG_OSR_CONFIG, config.osr_register())
            .await?;
        self.write_register(REG_ODR_CONFIG, config.odr_register(PowerMode::Standby))
            .await
    }

    /// Returns `true` if the configured ODR/OSR combination is valid
    /// (OSR_EFF.odr_is_valid). Only checked by the sensor in normal mode.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C read fails.
    pub async fn odr_osr_valid(&mut self) -> Result<bool, I2C::Error> {
        self.read_register(REG_OSR_EFF)
            .await
            .map(|value| value & OSR_EFF_ODR_VALID != 0)
    }

    /// Runs one forced measurement and returns the raw result.
    ///
    /// Reads OSR_CONFIG and ODR_CONFIG, goes to standby first if the sensor is
    /// in another mode, triggers forced mode, waits start-up plus conversion
    /// time for the configured oversampling, then burst-reads the data
    /// registers. The sensor returns to standby by itself.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if any register read or write fails.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped after forced mode was triggered, the conversion keeps
    /// running, the sensor returns to standby by itself and the result is lost. Wait
    /// the conversion time this method uses (9 ms at the default oversampling, see the
    /// README) before the next command, or longer for higher oversampling. Dropped
    /// during the first standby wait, the sensor still reaches standby; wait 3 ms.
    pub async fn measure_forced<D>(&mut self, delay: &mut D) -> Result<RawMeasurement, I2C::Error>
    where
        D: DelayNs,
    {
        let mut regs = [0u8; 2];
        self.read_registers(REG_OSR_CONFIG, &mut regs).await?;
        let [osr, odr] = regs;
        let standby = self.ensure_standby(delay, odr).await?;
        self.write_register(REG_ODR_CONFIG, standby | PowerMode::Forced as u8)
            .await?;
        delay.delay_ms(forced_measurement_delay_ms(osr)).await;
        self.read_measurement().await
    }

    /// Burst-reads temperature and pressure (six bytes from 0x1D).
    ///
    /// Use a single burst so the values come from the same measurement
    /// (data shadowing, section 4.5.1, p. 22). Pressure is only valid when
    /// pressure measurement is enabled.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the burst read fails.
    pub async fn read_measurement(&mut self) -> Result<RawMeasurement, I2C::Error> {
        let mut data = [0u8; 6];
        self.read_registers(REG_DATA_START, &mut data).await?;
        Ok(RawMeasurement::from_bytes(data))
    }

    /// Burst-reads only the temperature (three bytes from 0x1D). Raw value is
    /// 1/65536 degC per LSb.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the burst read fails.
    pub async fn read_temperature_raw(&mut self) -> Result<i32, I2C::Error> {
        let mut data = [0u8; 3];
        self.read_registers(REG_DATA_START, &mut data).await?;
        Ok(crate::types::sign_extend_24(data[0], data[1], data[2]))
    }

    /// Reads INT_STATUS. The register clears on read (p. 58); in latched mode
    /// this is also what releases the INT pin for data ready.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C read fails.
    pub async fn interrupt_status(&mut self) -> Result<InterruptStatus, I2C::Error> {
        self.read_register(REG_INT_STATUS)
            .await
            .map(InterruptStatus)
    }

    /// Reads INT_CONFIG as a configuration plus the pin-enable bit.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidConfig`] if `INT_CONFIG` encodes an invalid
    /// push-pull drive strength (`8..=15`), or [`Error::Bus`] if the I2C read
    /// fails.
    pub async fn interrupt_config(&mut self) -> Result<(InterruptConfig, bool), I2C::Error> {
        let raw = self.read_register(REG_INT_CONFIG).await?;
        InterruptConfig::from_register(raw).ok_or(Error::InvalidConfig)
    }

    /// Writes INT_CONFIG only. Switching between latched and pulsed while
    /// interrupts are enabled is not allowed (p. 29); use
    /// [`Self::configure_data_ready_interrupt`] for a safe sequence.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidConfig`] for an invalid drive strength, or
    /// [`Error::Bus`] if the register write fails.
    pub async fn set_interrupt_config(
        &mut self,
        config: &InterruptConfig,
        enabled: bool,
    ) -> Result<(), I2C::Error> {
        let value = config.to_register(enabled).ok_or(Error::InvalidConfig)?;
        self.write_register(REG_INT_CONFIG, value).await
    }

    /// Enables the data-ready interrupt on the INT pin with `config`.
    ///
    /// Follows the mode-switch sequence from p. 29: INT_SOURCE = 0, read
    /// INT_STATUS to clear it, write INT_CONFIG (pin enabled), then set
    /// INT_SOURCE.drdy_data_reg_en. Pass [`InterruptConfig::default`] to keep
    /// the reset pin behaviour (latched, active low, open drain); nothing is
    /// changed to push-pull unless `config.output` says so.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidConfig`] for an invalid drive strength, or
    /// [`Error::Bus`] if any register read or write fails.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. This is four steps (INT_SOURCE = 0, read INT_STATUS, write
    /// INT_CONFIG, set INT_SOURCE.drdy_data_reg_en). Dropped before the last write,
    /// the data-ready interrupt stays disabled, with INT_CONFIG possibly already
    /// written. Call it again; the sequence can be repeated.
    pub async fn configure_data_ready_interrupt(
        &mut self,
        config: &InterruptConfig,
    ) -> Result<(), I2C::Error> {
        let value = config.to_register(true).ok_or(Error::InvalidConfig)?;
        self.write_register(REG_INT_SOURCE, 0x00).await?;
        self.interrupt_status().await?;
        self.write_register(REG_INT_CONFIG, value).await?;
        self.write_register(REG_INT_SOURCE, INT_SOURCE_DRDY).await
    }

    /// Disables all interrupt sources (INT_SOURCE = 0). The INT_CONFIG pin
    /// settings are left unchanged.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the register write fails.
    pub async fn disable_interrupts(&mut self) -> Result<(), I2C::Error> {
        self.write_register(REG_INT_SOURCE, 0x00).await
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

    /// Raw escape hatch: burst-reads registers starting at `register`
    /// (address auto-increments, section 5.6, p. 38-41).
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
        self.i2c
            .write(self.address, &[register, value])
            .await
            .map_err(Error::Bus)
    }
}
