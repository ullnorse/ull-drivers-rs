use embedded_hal_async::delay::DelayNs;
use embedded_hal_async::i2c::{I2c, SevenBitAddress};

use crate::types::{
    ADDRESS, AWB_CTRL, BANK_SELECT, BPADDR, BPDATA, Bank, CLKRC, COM2, COM2_STANDBY, COM7,
    COM7_COLOR_BAR, COM7_SRST, Clock, Config, Error, FrameSize, IMAGE_MODE, INIT, Level, MIDH,
    MIDL, MODE_SETTLE_MS, PIDH, PIDL, PixelFormat, QS, R_BYPASS, R_BYPASS_BYPASS, R_BYPASS_DSP,
    R_DVP_SP, REG04, REG04_FLIP, REG04_MIRROR, REG04_VREF0, RESET, RESET_SETTLE_MS, RegWrite,
    Result, SDE_BRIGHTNESS_CONTRAST, SDE_SATURATION, SensorId, WhiteBalance, brightness_data,
    contrast_data, format_extra, format_reset, image_mode, saturation_data, sensor_mode_writes,
    white_balance_gains, window_writes,
};

use super::Ov2640;

impl<I2C> Ov2640<I2C>
where
    I2C: I2c<SevenBitAddress>,
{
    /// Checks the ID, soft-resets the sensor and applies `config`.
    ///
    /// Writes the AN 13.1.1 reference table, then the format, size, clocks,
    /// JPEG quality and orientation. XVCLK must be running before this call.
    ///
    /// # Errors
    ///
    /// [`Error::WrongChip`] if the device at `0x30` is not an OV2640,
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe: a dropped call leaves the sensor half configured.
    /// Call it again to start over.
    pub async fn init<D: DelayNs>(
        &mut self,
        delay: &mut D,
        config: &Config,
    ) -> Result<(), I2C::Error> {
        let id = self.read_id().await?;
        if !id.is_ov2640() {
            return Err(Error::WrongChip(id));
        }
        self.write_reg(Bank::Sensor, COM7, COM7_SRST).await?;
        self.bank = None;
        delay.delay_ms(RESET_SETTLE_MS).await;
        self.write_table(INIT).await?;
        self.sde = 0;
        (self.format, self.size, self.clock) = (config.format, config.size, config.clock);
        self.apply_mode(delay).await?;
        self.set_quality(config.quality).await?;
        self.set_mirror(config.mirror).await?;
        self.set_flip(config.flip).await
    }

    /// Reads the product and manufacturer IDs (DS Table 13).
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Cancel-safe: reads only.
    pub async fn read_id(&mut self) -> Result<SensorId, I2C::Error> {
        let mut id = [0; 4];
        for (byte, reg) in id.iter_mut().zip([PIDH, PIDL, MIDH, MIDL]) {
            *byte = self.read_reg(Bank::Sensor, reg).await?;
        }
        Ok(SensorId {
            product_high: id[0],
            product_low: id[1],
            manufacturer: u16::from_be_bytes([id[2], id[3]]),
        })
    }

    /// Changes the output format, keeping size and clocks.
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe: a dropped call can leave the DSP bypassed. Call it
    /// again.
    pub async fn set_pixel_format<D: DelayNs>(
        &mut self,
        delay: &mut D,
        format: PixelFormat,
    ) -> Result<(), I2C::Error> {
        self.format = format;
        self.apply_mode(delay).await
    }

    /// Changes the output size, switching between the SVGA and UXGA
    /// read-outs as needed.
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe: a dropped call can leave the DSP bypassed. Call it
    /// again.
    pub async fn set_frame_size<D: DelayNs>(
        &mut self,
        delay: &mut D,
        size: FrameSize,
    ) -> Result<(), I2C::Error> {
        self.size = size;
        self.apply_mode(delay).await
    }

    /// Sets the clock prescalers, or `None` for [`Clock::default_for`].
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe: a dropped call can leave the DSP bypassed. Call it
    /// again.
    pub async fn set_clock<D: DelayNs>(
        &mut self,
        delay: &mut D,
        clock: Option<Clock>,
    ) -> Result<(), I2C::Error> {
        self.clock = clock;
        self.apply_mode(delay).await
    }

    /// Sets the JPEG quantization scale (DS Table 12 `Qs`); lower is better.
    /// Values above 63 are clamped.
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Cancel-safe: one register write.
    pub async fn set_quality(&mut self, quality: u8) -> Result<(), I2C::Error> {
        self.write_reg(Bank::Dsp, QS, quality.min(63)).await
    }

    /// Sets brightness (AN 11.3).
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe: the indirect SDE writes can be cut short. Call it
    /// again.
    pub async fn set_brightness(&mut self, level: Level) -> Result<(), I2C::Error> {
        self.sde |= SDE_BRIGHTNESS_CONTRAST;
        self.write_sde(0x09, &brightness_data(level)).await
    }

    /// Sets contrast (AN 11.4).
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe: the indirect SDE writes can be cut short. Call it
    /// again.
    pub async fn set_contrast(&mut self, level: Level) -> Result<(), I2C::Error> {
        self.sde |= SDE_BRIGHTNESS_CONTRAST;
        self.write_sde(0x07, &contrast_data(level)).await
    }

    /// Sets colour saturation (AN 11.2).
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe: the indirect SDE writes can be cut short. Call it
    /// again.
    pub async fn set_saturation(&mut self, level: Level) -> Result<(), I2C::Error> {
        self.sde |= SDE_SATURATION;
        self.write_sde(0x03, &saturation_data(level)).await
    }

    /// Sets white balance (AN 11.1).
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe: the gains can be half written. Call it again.
    pub async fn set_white_balance(&mut self, mode: WhiteBalance) -> Result<(), I2C::Error> {
        let Some(gains) = white_balance_gains(mode) else {
            return self.write_reg(Bank::Dsp, AWB_CTRL, 0x00).await;
        };
        self.write_reg(Bank::Dsp, AWB_CTRL, 0x40).await?;
        for (reg, gain) in (0xCC..).zip(gains) {
            self.write_reg(Bank::Dsp, reg, gain).await?;
        }
        Ok(())
    }

    /// Mirrors the image horizontally (DS Table 13 `REG04[7]`).
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Cancel-safe: one read-modify-write.
    pub async fn set_mirror(&mut self, on: bool) -> Result<(), I2C::Error> {
        self.update_reg(Bank::Sensor, REG04, REG04_MIRROR, on).await
    }

    /// Flips the image vertically (DS Table 13 `REG04[6]`, with `REG04[4]`).
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Cancel-safe: one read-modify-write.
    pub async fn set_flip(&mut self, on: bool) -> Result<(), I2C::Error> {
        self.update_reg(Bank::Sensor, REG04, REG04_FLIP | REG04_VREF0, on)
            .await
    }

    /// Replaces the image with the colour bar test pattern (DS Table 13
    /// `COM7[1]`).
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Cancel-safe: one read-modify-write.
    pub async fn set_color_bar(&mut self, on: bool) -> Result<(), I2C::Error> {
        self.update_reg(Bank::Sensor, COM7, COM7_COLOR_BAR, on)
            .await
    }

    /// Enters or leaves soft sleep (DS Table 13 `COM2[4]`). Registers keep
    /// their values; for the lowest power drive the PWDN pin instead.
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Cancel-safe: one read-modify-write.
    pub async fn set_standby(&mut self, on: bool) -> Result<(), I2C::Error> {
        self.update_reg(Bank::Sensor, COM2, COM2_STANDBY, on).await
    }

    /// Reads one register.
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Cancel-safe.
    pub async fn read_reg(&mut self, bank: Bank, reg: u8) -> Result<u8, I2C::Error> {
        self.select(bank).await?;
        let mut value = [0];
        self.i2c.write(ADDRESS, &[reg]).await.map_err(Error::Bus)?;
        self.i2c
            .read(ADDRESS, &mut value)
            .await
            .map_err(Error::Bus)?;
        Ok(value[0])
    }

    /// Writes one register.
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Cancel-safe.
    pub async fn write_reg(&mut self, bank: Bank, reg: u8, value: u8) -> Result<(), I2C::Error> {
        self.select(bank).await?;
        self.raw_write(reg, value).await
    }

    /// Writes a register table in order. A `0xFF` entry selects the bank.
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe: the table can be cut short.
    pub async fn write_table(&mut self, table: &[RegWrite]) -> Result<(), I2C::Error> {
        for &(reg, value) in table {
            if reg == BANK_SELECT {
                self.bank = None;
                self.select(if value & 1 == 0 {
                    Bank::Dsp
                } else {
                    Bank::Sensor
                })
                .await?;
            } else {
                self.raw_write(reg, value).await?;
            }
        }
        Ok(())
    }

    /// Read-out switch, window, clocks and format, after esp32-camera
    /// `set_window`: DSP bypassed while the sensor mode changes.
    async fn apply_mode<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), I2C::Error> {
        let clock = self.clock();
        self.write_reg(Bank::Dsp, R_BYPASS, R_BYPASS_BYPASS).await?;
        self.write_table(sensor_mode_writes(self.size.sensor_mode()))
            .await?;
        self.write_table(&window_writes(self.size)).await?;
        self.write_reg(Bank::Sensor, CLKRC, clock.clkrc()).await?;
        self.write_reg(Bank::Dsp, R_DVP_SP, clock.dvp_sp()).await?;
        self.write_reg(Bank::Dsp, R_BYPASS, R_BYPASS_DSP).await?;
        delay.delay_ms(MODE_SETTLE_MS).await;
        self.write_reg(Bank::Dsp, RESET, format_reset(self.format))
            .await?;
        self.raw_write(IMAGE_MODE, image_mode(self.format)).await?;
        self.write_table(format_extra(self.format)).await?;
        self.raw_write(RESET, 0).await?;
        delay.delay_ms(MODE_SETTLE_MS).await;
        Ok(())
    }

    /// Writes the SDE enable bits, then `data` at indirect address `addr`.
    async fn write_sde(&mut self, addr: u8, data: &[u8]) -> Result<(), I2C::Error> {
        self.write_reg(Bank::Dsp, BPADDR, 0x00).await?;
        self.raw_write(BPDATA, self.sde).await?;
        self.raw_write(BPADDR, addr).await?;
        for &byte in data {
            self.raw_write(BPDATA, byte).await?;
        }
        Ok(())
    }

    async fn update_reg(
        &mut self,
        bank: Bank,
        reg: u8,
        mask: u8,
        on: bool,
    ) -> Result<(), I2C::Error> {
        let value = self.read_reg(bank, reg).await?;
        let value = if on { value | mask } else { value & !mask };
        self.raw_write(reg, value).await
    }

    async fn select(&mut self, bank: Bank) -> Result<(), I2C::Error> {
        if self.bank != Some(bank) {
            self.raw_write(BANK_SELECT, bank as u8).await?;
            self.bank = Some(bank);
        }
        Ok(())
    }

    async fn raw_write(&mut self, reg: u8, value: u8) -> Result<(), I2C::Error> {
        self.i2c
            .write(ADDRESS, &[reg, value])
            .await
            .map_err(Error::Bus)
    }
}
