use embedded_hal_async::i2c::{I2c, SevenBitAddress};

use crate::types::{
    CONFIG_ALRT, CONFIG_ALSC, CONFIG_ATHD_MASK, CONFIG_SLEEP, Config, Error, Result,
    STATUS_ALERT_FLAGS, STATUS_RI, Status, VoltageAlert, charge_rate_milli_percent_per_hour,
    soc_hundredths, vcell_microvolts,
};

use super::{
    HIBRT_ALWAYS, HIBRT_DEFAULT, HIBRT_DISABLE, MODE_ENSLEEP, MODE_HIBSTAT, Max17048, REG_CONFIG,
    REG_CRATE, REG_HIBRT, REG_MODE, REG_SOC, REG_STATUS, REG_VALRT, REG_VCELL, REG_VERSION,
};

impl<I2C> Max17048<I2C>
where
    I2C: I2c<SevenBitAddress>,
{
    /// Reads the raw VCELL register (78.125 uV per LSb).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C read fails.
    pub async fn vcell_raw(&mut self) -> Result<u16, I2C::Error> {
        self.read_register(REG_VCELL).await
    }

    /// Reads the cell voltage in microvolts.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C read fails.
    pub async fn vcell_microvolts(&mut self) -> Result<u32, I2C::Error> {
        self.vcell_raw().await.map(vcell_microvolts)
    }

    /// Reads the cell voltage in millivolts (floored).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C read fails.
    pub async fn vcell_millivolts(&mut self) -> Result<u16, I2C::Error> {
        self.vcell_microvolts().await.map(|uv| (uv / 1000) as u16)
    }

    /// Reads the cell voltage in volts.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C read fails.
    pub async fn vcell_volts(&mut self) -> Result<f32, I2C::Error> {
        self.vcell_raw().await.map(|raw| raw as f32 * 78.125e-6)
    }

    /// Reads the raw SOC register (1 %/256 per LSb).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C read fails.
    pub async fn soc_raw(&mut self) -> Result<u16, I2C::Error> {
        self.read_register(REG_SOC).await
    }

    /// Reads the state of charge in hundredths of a percent (`5000` = 50.00 %).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C read fails.
    pub async fn soc_hundredths(&mut self) -> Result<u16, I2C::Error> {
        self.soc_raw().await.map(soc_hundredths)
    }

    /// Reads the state of charge in percent.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C read fails.
    pub async fn soc_percent(&mut self) -> Result<f32, I2C::Error> {
        self.soc_raw().await.map(|raw| raw as f32 / 256.0)
    }

    /// Reads the raw CRATE register as a signed value (0.208 %/hr per LSb).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C read fails.
    pub async fn charge_rate_raw(&mut self) -> Result<i16, I2C::Error> {
        self.read_register(REG_CRATE).await.map(|raw| raw as i16)
    }

    /// Reads the charge rate in thousandths of a percent per hour. Negative
    /// while discharging.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C read fails.
    pub async fn charge_rate_milli_percent_per_hour(&mut self) -> Result<i32, I2C::Error> {
        self.charge_rate_raw()
            .await
            .map(charge_rate_milli_percent_per_hour)
    }

    /// Reads the charge rate in percent per hour. Negative while discharging.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C read fails.
    pub async fn charge_rate_percent_per_hour(&mut self) -> Result<f32, I2C::Error> {
        self.charge_rate_raw().await.map(|raw| raw as f32 * 0.208)
    }

    /// Reads the production version register.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C read fails.
    pub async fn version(&mut self) -> Result<u16, I2C::Error> {
        self.read_register(REG_VERSION).await
    }

    /// Reads the CONFIG register.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C read fails.
    pub async fn config(&mut self) -> Result<Config, I2C::Error> {
        self.read_register(REG_CONFIG).await.map(Config)
    }

    /// Sets the low-SOC alert threshold (`CONFIG.ATHD`) to `percent`, 1..=32.
    ///
    /// The alert fires on a falling edge past the threshold. Other CONFIG bits
    /// (RCOMP, SLEEP, ALSC, ALRT) are preserved.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidThreshold`] if `percent` is outside `1..=32`,
    /// or [`Error::Bus`] if reading or writing `CONFIG` fails.
    pub async fn set_low_soc_threshold(&mut self, percent: u8) -> Result<(), I2C::Error> {
        if !(1..=32).contains(&percent) {
            return Err(Error::InvalidThreshold);
        }
        self.update_config(CONFIG_ATHD_MASK, u16::from(32 - percent))
            .await
    }

    /// Enables or disables the alert on every 1 % SOC change (`CONFIG.ALSC`).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if reading or writing `CONFIG` fails.
    pub async fn set_soc_change_alert(&mut self, enabled: bool) -> Result<(), I2C::Error> {
        self.update_config(CONFIG_ALSC, if enabled { CONFIG_ALSC } else { 0 })
            .await
    }

    /// Sets the voltage alert window (`VALRT.MIN` and `VALRT.MAX`).
    ///
    /// If `alert.min_mv > alert.max_mv` (after 20 mV flooring), the IC alerts
    /// continuously because every cell voltage is either below `VALRT.MIN` or
    /// above `VALRT.MAX`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidThreshold`] if either bound exceeds `5100` mV,
    /// or [`Error::Bus`] if the register write fails.
    pub async fn set_voltage_alert(&mut self, alert: VoltageAlert) -> Result<(), I2C::Error> {
        let raw = alert.to_register().ok_or(Error::InvalidThreshold)?;
        self.write_register(REG_VALRT, raw).await
    }

    /// Reads the voltage alert window.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C read fails.
    pub async fn voltage_alert(&mut self) -> Result<VoltageAlert, I2C::Error> {
        self.read_register(REG_VALRT)
            .await
            .map(VoltageAlert::from_register)
    }

    /// Reads the STATUS register (alert indicators).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C read fails.
    pub async fn status(&mut self) -> Result<Status, I2C::Error> {
        self.read_register(REG_STATUS).await.map(Status)
    }

    /// Returns `true` while `CONFIG.ALRT` is set, which is when the ALRT pin
    /// is held low.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C read fails.
    pub async fn alert_asserted(&mut self) -> Result<bool, I2C::Error> {
        self.config().await.map(Config::alert)
    }

    /// Clears the alert and deasserts the ALRT pin, returning the STATUS that
    /// was pending.
    ///
    /// Clears the alert indicators in STATUS (VH, VL, VR, HD, SC; EnVr and RI
    /// are preserved), then writes `CONFIG.ALRT = 0` with the rest of CONFIG
    /// unchanged. The pin only releases when `CONFIG.ALRT` is cleared; clearing
    /// STATUS alone is not enough.
    ///
    /// If the alert condition still holds (for example VCELL is still below
    /// `VALRT.MIN`), the IC may assert ALRT again on a later sample.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if reading or writing `STATUS` or `CONFIG` fails.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. This is four transfers (read STATUS, write STATUS, read
    /// CONFIG, write CONFIG). Dropped after the STATUS write but before the
    /// CONFIG write, the alert flags are cleared and `CONFIG.ALRT` is still set,
    /// so the ALRT pin stays low and the pending STATUS is lost. Call
    /// `clear_alert` again; it clears `CONFIG.ALRT` even when STATUS is empty.
    pub async fn clear_alert(&mut self) -> Result<Status, I2C::Error> {
        let status = self.clear_status_bits(STATUS_ALERT_FLAGS).await?;
        self.update_config(CONFIG_ALRT, 0).await?;
        Ok(status)
    }

    /// Clears the reset indicator (RI) after the device has been configured.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if reading or writing `STATUS` fails.
    pub async fn clear_reset_indicator(&mut self) -> Result<(), I2C::Error> {
        self.clear_status_bits(STATUS_RI).await?;
        Ok(())
    }

    async fn clear_status_bits(&mut self, mask: u16) -> Result<Status, I2C::Error> {
        let status = self.status().await?;
        self.write_register(REG_STATUS, status.0 & !mask & 0xFF00)
            .await?;
        Ok(status)
    }

    /// Returns `true` if the IC is currently in hibernate mode (`MODE.HibStat`).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C read fails.
    pub async fn is_hibernating(&mut self) -> Result<bool, I2C::Error> {
        self.read_register(REG_MODE)
            .await
            .map(|mode| mode & MODE_HIBSTAT != 0)
    }

    /// Forces hibernate mode (`HIBRT = 0xFFFF`). ADC and SOC update every 45 s.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the register write fails.
    pub async fn enter_hibernate(&mut self) -> Result<(), I2C::Error> {
        self.write_register(REG_HIBRT, HIBRT_ALWAYS).await
    }

    /// Forces active mode by disabling hibernate (`HIBRT = 0x0000`).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the register write fails.
    pub async fn exit_hibernate(&mut self) -> Result<(), I2C::Error> {
        self.write_register(REG_HIBRT, HIBRT_DISABLE).await
    }

    /// Restores automatic hibernate control (`HIBRT = 0x8030`, power-on value).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the register write fails.
    pub async fn set_auto_hibernate(&mut self) -> Result<(), I2C::Error> {
        self.write_register(REG_HIBRT, HIBRT_DEFAULT).await
    }

    /// Enters sleep mode: sets `MODE.EnSleep`, then `CONFIG.SLEEP = 1`.
    ///
    /// The IC halts and cannot track self-discharge while asleep. Sleep does
    /// not clear alerts. Only `CONFIG.SLEEP = 0` wakes it (see [`Self::wake`]).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if writing `MODE` or updating `CONFIG` fails.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. This is three I2C transfers (write `MODE`, read
    /// `CONFIG`, write `CONFIG`). Dropped after the `MODE.EnSleep` write but
    /// before the `CONFIG.SLEEP` write, the IC is not asleep, but it may sleep
    /// by itself when SDA and SCL stay low for 2.5 s (see the README). Call
    /// `enter_sleep` again (or [`Self::wake`] to clear `MODE.EnSleep`).
    pub async fn enter_sleep(&mut self) -> Result<(), I2C::Error> {
        self.write_register(REG_MODE, MODE_ENSLEEP).await?;
        self.update_config(CONFIG_SLEEP, CONFIG_SLEEP).await
    }

    /// Wakes the IC from sleep mode (`CONFIG.SLEEP = 0`) and clears
    /// `MODE.EnSleep` (`MODE = 0x0000`) so holding SDA and SCL low for 2.5 s
    /// cannot put the IC back to sleep unintentionally.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if updating `CONFIG` or writing `MODE` fails.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. This is three I2C transfers (read `CONFIG`, write
    /// `CONFIG`, write `MODE`). Dropped after `CONFIG.SLEEP` is cleared but
    /// before `MODE` is written, the IC is awake with `MODE.EnSleep` still set;
    /// call `wake` again.
    pub async fn wake(&mut self) -> Result<(), I2C::Error> {
        self.update_config(CONFIG_SLEEP, 0).await?;
        self.write_register(REG_MODE, 0x0000).await
    }

    /// Raw escape hatch: reads one 16-bit register in a single transaction
    /// (write address, repeated start, read two bytes, MSB first).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C transfer fails.
    pub async fn read_register(&mut self, register: u8) -> Result<u16, I2C::Error> {
        let mut data = [0u8; 2];
        self.i2c
            .write_read(self.address, &[register], &mut data)
            .await
            .map_err(Error::Bus)?;
        Ok(u16::from_be_bytes(data))
    }

    /// Raw escape hatch: writes one 16-bit register in a single transaction.
    ///
    /// The IC only accepts whole-word writes. Bits documented as read-only or
    /// don't-care are ignored by the IC.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C write fails.
    pub async fn write_register(&mut self, register: u8, value: u16) -> Result<(), I2C::Error> {
        let [msb, lsb] = value.to_be_bytes();
        self.i2c
            .write(self.address, &[register, msb, lsb])
            .await
            .map_err(Error::Bus)
    }

    /// Read-modify-write on CONFIG: `new = (old & !mask) | (value & mask)`.
    async fn update_config(&mut self, mask: u16, value: u16) -> Result<(), I2C::Error> {
        let config = self.read_register(REG_CONFIG).await?;
        self.write_register(REG_CONFIG, (config & !mask) | (value & mask))
            .await
    }
}
