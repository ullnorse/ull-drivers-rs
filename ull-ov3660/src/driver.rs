use embedded_hal_async::delay::DelayNs;
use embedded_hal_async::i2c::{I2c, SevenBitAddress};

use crate::types::{
    ADDRESS, AEC_BPT, AEC_BPT2, AEC_VPT_HIGH, AEC_VPT_LOW, AEC_WPT, AEC_WPT2, CHIP_ID,
    CHIP_ID_HIGH, CIP_CTRL00, CIP_CTRL0A, CIP_CTRL0B, CIP_CTRL0C, CIP_CTRL01, CIP_CTRL08,
    CIP_CTRL09, CIP_DENOISE_MANUAL, CIP_DNS_MAN, CIP_SHARPEN_AUTO, CIP_SHARPEN_MT1,
    CIP_SHARPEN_MT2, CMX1, Config, Error, FrameSize, INIT, ISP_CONTROL1, ISP_SCALE, PAD_CONTROL,
    PixelFormat, Pll, QS, RESET_SETTLE_MS, RegWrite, Result, SATURATION, SDE_BRIGHTNESS,
    SDE_BRIGHTNESS_NEGATIVE, SDE_CONTRAST, SDE_SIGN, SYSTEM_CTRL0, SYSTEM_RESET, SYSTEM_RUN,
    SYSTEM_STANDBY, TEST_ENABLE, TEST_PATTERN, WAKE_SETTLE_MS, image_writes,
};

/// OmniVision OV3660 embedded-hal-async 1.0 SCCB driver.
///
/// SCCB here is I2C with 16-bit register addresses: a write is
/// `[reg_hi, reg_lo, value]`, a read is a `[reg_hi, reg_lo]` write followed
/// by a one-byte read with a repeated start (DS §6.2, figures 6-3/6-4).
///
/// Start with [`Self::init`]. The driver remembers format, size, PLL and
/// orientation, because the size-dependent registers (`0x3820`/`0x3821`,
/// PLL) also carry those bits. Mode changes pause output in software
/// standby while they are written; a dropped call can leave it paused.
///
/// The parallel pixel bus and XVCLK belong to the capture peripheral.
#[derive(Debug)]
pub struct Ov3660<I2C> {
    i2c: I2C,
    format: PixelFormat,
    size: FrameSize,
    xclk_hz: u32,
    pll: Option<Pll>,
    mirror: bool,
    flip: bool,
}

impl<I2C> Ov3660<I2C> {
    /// Creates a driver at the default `0x3C` address. No bus traffic.
    #[must_use]
    pub const fn new(i2c: I2C) -> Self {
        let c = Config::DEFAULT;
        Self {
            i2c,
            format: c.format,
            size: c.size,
            xclk_hz: c.xclk_hz,
            pll: c.pll,
            mirror: c.mirror,
            flip: c.flip,
        }
    }

    /// The 7-bit SCCB address, `0x3C`.
    #[must_use]
    pub const fn address(&self) -> u8 {
        ADDRESS
    }

    /// The output format last applied.
    #[must_use]
    pub const fn pixel_format(&self) -> PixelFormat {
        self.format
    }

    /// The output size last applied.
    #[must_use]
    pub const fn frame_size(&self) -> FrameSize {
        self.size
    }

    /// The PLL last applied.
    #[must_use]
    pub const fn pll(&self) -> Pll {
        match self.pll {
            Some(pll) => pll,
            None => Pll::default_for(self.xclk_hz, self.format, self.size),
        }
    }

    /// Releases the underlying bus.
    #[must_use]
    pub fn release(self) -> I2C {
        self.i2c
    }
}

impl<I2C: I2c<SevenBitAddress>> Ov3660<I2C> {
    /// Checks the chip ID, soft-resets the sensor and applies `config`.
    /// XVCLK must be running and PWDN low for 20 ms (DS §2.4) first.
    ///
    /// # Errors
    ///
    /// [`Error::WrongChip`] if the device at `0x3C` is not an OV3660,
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
        if id != CHIP_ID {
            return Err(Error::WrongChip(id));
        }
        self.write_reg(SYSTEM_CTRL0, SYSTEM_RESET).await?;
        delay.delay_ms(RESET_SETTLE_MS).await;
        self.write_table(INIT).await?;
        (self.format, self.size) = (config.format, config.size);
        (self.xclk_hz, self.pll) = (config.xclk_hz, config.pll);
        (self.mirror, self.flip) = (config.mirror, config.flip);
        self.apply_mode(delay).await?;
        self.set_quality(config.quality).await
    }

    /// Reads the 16-bit chip ID (DS table 7-1), `0x3660` for an OV3660.
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Cancel-safe: reads only.
    pub async fn read_id(&mut self) -> Result<u16, I2C::Error> {
        let high = self.read_reg(CHIP_ID_HIGH).await?;
        let low = self.read_reg(CHIP_ID_HIGH + 1).await?;
        Ok(u16::from_be_bytes([high, low]))
    }

    /// Changes the output format, keeping size and orientation.
    /// Returns 20 ms after the sensor resumes, timed by `delay`: a JPEG
    /// setting written sooner can break the following frames.
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe: call it again after a drop.
    pub async fn set_pixel_format<D: DelayNs>(
        &mut self,
        delay: &mut D,
        format: PixelFormat,
    ) -> Result<(), I2C::Error> {
        self.format = format;
        self.apply_mode(delay).await
    }

    /// Changes the output size: window, binning, scaler and PLL.
    /// Returns 20 ms after the sensor resumes, timed by `delay`: a JPEG
    /// setting written sooner can break the following frames.
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe: call it again after a drop.
    pub async fn set_frame_size<D: DelayNs>(
        &mut self,
        delay: &mut D,
        size: FrameSize,
    ) -> Result<(), I2C::Error> {
        self.size = size;
        self.apply_mode(delay).await
    }

    /// Sets the PLL, or `None` for [`Pll::default_for`].
    /// Returns 20 ms after the sensor resumes, timed by `delay`: a JPEG
    /// setting written sooner can break the following frames.
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe: call it again after a drop.
    pub async fn set_pll<D: DelayNs>(
        &mut self,
        delay: &mut D,
        pll: Option<Pll>,
    ) -> Result<(), I2C::Error> {
        self.pll = pll;
        self.apply_mode(delay).await
    }

    /// Sets the JPEG quantization scale, clamped to 0..=63 (DS table 7-16).
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Cancel-safe: one register write.
    pub async fn set_quality(&mut self, quality: u8) -> Result<(), I2C::Error> {
        self.write_reg(QS, quality.min(63)).await
    }

    /// Sets brightness, clamped to -3..=3: magnitude in `SDE CTRL7`, sign
    /// in `CTRL8` bit 3, as DS table 4-13. The DS lists only ±2 (`0x20`,
    /// `0x30`); the steps of `0x10` over ±3 are esp32-camera's, UNVERIFIED.
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe: call it again after a drop.
    pub async fn set_brightness(&mut self, level: i8) -> Result<(), I2C::Error> {
        let level = level.clamp(-3, 3);
        self.write_reg(SDE_BRIGHTNESS, level.unsigned_abs() << 4)
            .await?;
        self.update_reg(SDE_SIGN, SDE_BRIGHTNESS_NEGATIVE, level < 0)
            .await
    }

    /// Sets contrast, clamped to -3..=3: Y gain `(level + 4) x 8`, so 0 is
    /// the DS default `0x20` (`SDE CTRL6`, DS table 7-25).
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Cancel-safe: one register write.
    pub async fn set_contrast(&mut self, level: i8) -> Result<(), I2C::Error> {
        let gain = (level.clamp(-3, 3) + 4).unsigned_abs() * 8;
        self.write_reg(SDE_CONTRAST, gain).await
    }

    /// Sets saturation, clamped to -4..=4, through the colour matrix.
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe: call it again after a drop.
    pub async fn set_saturation(&mut self, level: i8) -> Result<(), I2C::Error> {
        let row = SATURATION[usize::from((level.clamp(-4, 4) + 4).unsigned_abs())];
        for (reg, value) in (CMX1..).zip(row) {
            self.write_reg(reg, value).await?;
        }
        Ok(())
    }

    /// Sets the auto-exposure luminance target level, clamped to `-5..=5`
    /// (`0` matches [`INIT`]; DS table 7-10, `0x3A0F`-`0x3A1F`).
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe: call it again after a drop.
    pub async fn set_ae_level(&mut self, level: i8) -> Result<(), I2C::Error> {
        let level = i16::from(level.clamp(-5, 5));
        let target = (level + 5) * 10 + 5;
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "target in 5..=105"
        )]
        let low = (target * 23 / 25) as u8;
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "target in 5..=105"
        )]
        let high = (target * 27 / 25) as u8;
        let fast_low = low >> 1;
        let fast_high = high.saturating_mul(2);
        self.write_table(&[
            (AEC_WPT, high),
            (AEC_BPT, low),
            (AEC_WPT2, high),
            (AEC_BPT2, low),
            (AEC_VPT_HIGH, fast_high),
            (AEC_VPT_LOW, fast_low),
        ])
        .await
    }

    /// Sets manual edge sharpness, clamped to `-3..=3` (esp32-camera
    /// `set_sharpness`, UNVERIFIED: clears `0x5308[6]` and writes
    /// `0x5300`-`0x5303` / `0x5309`-`0x530C`, DS table 7-22).
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe: call it again after a drop.
    pub async fn set_sharpness(&mut self, level: i8) -> Result<(), I2C::Error> {
        let mt2 = (level.clamp(-3, 3) + 3).unsigned_abs() * 8;
        let mt1 = mt2 + 1;
        self.update_reg(CIP_CTRL08, CIP_SHARPEN_AUTO, false).await?;
        self.write_table(&[
            (CIP_CTRL00, 0x10),
            (CIP_CTRL01, 0x10),
            (CIP_SHARPEN_MT1, mt1),
            (CIP_SHARPEN_MT2, mt2),
            (CIP_CTRL09, 0x10),
            (CIP_CTRL0A, 0x10),
            (CIP_CTRL0B, 0x04),
            (CIP_CTRL0C, 0x06),
        ])
        .await
    }

    /// Sets de-noise level, clamped to `0..=8`: `0` disables manual de-noise
    /// (`0x5308[4] = 0`, returning to auto), `1..=8` enables manual de-noise
    /// and writes `(level - 1) * 4` to `0x5306` (DS table 7-22).
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe: call it again after a drop.
    pub async fn set_denoise(&mut self, level: u8) -> Result<(), I2C::Error> {
        let level = level.min(8);
        self.update_reg(CIP_CTRL08, CIP_DENOISE_MANUAL, level > 0)
            .await?;
        if level > 0 {
            self.write_reg(CIP_DNS_MAN, (level - 1) * 4).await?;
        }
        Ok(())
    }

    /// Mirrors the image horizontally.
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe: call it again after a drop.
    pub async fn set_mirror(&mut self, mirror: bool) -> Result<(), I2C::Error> {
        self.mirror = mirror;
        self.write_image().await
    }

    /// Flips the image vertically.
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe: call it again after a drop.
    pub async fn set_flip(&mut self, flip: bool) -> Result<(), I2C::Error> {
        self.flip = flip;
        self.write_image().await
    }

    /// Replaces the image with the 8-bar colour test pattern (DS table 7-20).
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Cancel-safe: one register read-modify-write.
    pub async fn set_color_bar(&mut self, enable: bool) -> Result<(), I2C::Error> {
        self.update_reg(TEST_PATTERN, TEST_ENABLE, enable).await
    }

    /// Sets the output drive of the pixel-bus pads, clamped to 1..=4 times
    /// (`0x302C[7:6]`, DS table 7-1). [`Self::init`] leaves esp32-camera's
    /// 4x; a lower drive cuts the edges that disturb a nearby radio.
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Cancel-safe: one read and one write of the same register.
    pub async fn set_output_drive(&mut self, times: u8) -> Result<(), I2C::Error> {
        let value = self.read_reg(PAD_CONTROL).await? & 0x3F;
        let drive = (times.clamp(1, 4) - 1) << 6;
        self.write_reg(PAD_CONTROL, value | drive).await
    }

    /// Reads one register.
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on any bus error.
    ///
    /// # Cancellation
    ///
    /// Cancel-safe: reads only.
    pub async fn read_reg(&mut self, reg: u16) -> Result<u8, I2C::Error> {
        let mut value = [0];
        self.i2c
            .write_read(ADDRESS, &reg.to_be_bytes(), &mut value)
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
    /// Cancel-safe: one bus transaction.
    pub async fn write_reg(&mut self, reg: u16, value: u8) -> Result<(), I2C::Error> {
        let [high, low] = reg.to_be_bytes();
        self.i2c
            .write(ADDRESS, &[high, low, value])
            .await
            .map_err(Error::Bus)
    }

    /// Writes `table` in order.
    ///
    /// # Errors
    ///
    /// [`Error::Bus`] on the first failed write.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe: a drop leaves part of the table written.
    pub async fn write_table(&mut self, table: &[RegWrite]) -> Result<(), I2C::Error> {
        for &(reg, value) in table {
            self.write_reg(reg, value).await?;
        }
        Ok(())
    }

    /// Format, window, scaler, orientation and PLL, written in software
    /// standby so no half-configured frame goes out.
    /// Configures in standby, then runs and waits `WAKE_SETTLE_MS`.
    async fn apply_mode<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), I2C::Error> {
        self.write_reg(SYSTEM_CTRL0, SYSTEM_STANDBY).await?;
        self.write_table(&self.format.writes()).await?;
        self.write_table(&self.size.window_writes()).await?;
        self.update_reg(ISP_CONTROL1, ISP_SCALE, self.size.scaled())
            .await?;
        self.write_image().await?;
        self.write_table(&self.pll().writes()).await?;
        self.write_reg(SYSTEM_CTRL0, SYSTEM_RUN).await?;
        delay.delay_ms(WAKE_SETTLE_MS).await;
        Ok(())
    }

    async fn write_image(&mut self) -> Result<(), I2C::Error> {
        let jpeg = self.format == PixelFormat::Jpeg;
        self.write_table(&image_writes(self.size, jpeg, self.mirror, self.flip))
            .await
    }

    async fn update_reg(&mut self, reg: u16, mask: u8, set: bool) -> Result<(), I2C::Error> {
        let value = self.read_reg(reg).await?;
        self.write_reg(reg, if set { value | mask } else { value & !mask })
            .await
    }
}
