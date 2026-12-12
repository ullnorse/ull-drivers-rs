use embedded_hal_async::delay::DelayNs;
use embedded_hal_async::i2c::{I2c, SevenBitAddress};

use crate::types::{
    Error, HeaterDuration, HeaterPower, Measurement, RawMeasurement, Repeatability, Result,
    heater_command, parse_raw_measurement, parse_serial_number,
};

use super::{CMD_READ_SERIAL, CMD_SOFT_RESET, SOFT_RESET_DELAY_MS, Sht4x};

impl<I2C> Sht4x<I2C>
where
    I2C: I2c<SevenBitAddress>,
{
    /// Runs one measurement and returns `f32` units.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the command write or result read fails, or
    /// [`Error::Crc`] if either data word fails CRC validation.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped after the command write, the conversion keeps
    /// running and its result is lost; the sensor NACKs reads until it is done.
    /// Wait [`Repeatability::delay_ms`] before the next command.
    pub async fn measure<D>(
        &mut self,
        delay: &mut D,
        repeatability: Repeatability,
    ) -> Result<Measurement, I2C::Error>
    where
        D: DelayNs,
    {
        self.measure_raw(delay, repeatability)
            .await
            .map(RawMeasurement::to_measurement)
    }

    /// Runs one measurement and returns raw ticks. Use
    /// [`RawMeasurement::to_fixed_point`] for integer-only conversion.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the command write or result read fails, or
    /// [`Error::Crc`] if either data word fails CRC validation.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped after the command write, the conversion keeps
    /// running and its result is lost; the sensor NACKs reads until it is done.
    /// Wait [`Repeatability::delay_ms`] before the next command.
    pub async fn measure_raw<D>(
        &mut self,
        delay: &mut D,
        repeatability: Repeatability,
    ) -> Result<RawMeasurement, I2C::Error>
    where
        D: DelayNs,
    {
        self.write_command(repeatability.command()).await?;
        delay.delay_ms(repeatability.delay_ms()).await;
        self.read_measurement().await
    }

    /// Reads the 32-bit serial number (two CRC-checked words).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the command write or response read fails, or
    /// [`Error::Crc`] if either serial word fails CRC validation.
    pub async fn serial_number(&mut self) -> Result<u32, I2C::Error> {
        self.write_command(CMD_READ_SERIAL).await?;
        let data = self.read_response_raw().await?;
        parse_serial_number(data)
    }

    /// Soft reset, then waits the 1 ms soft reset time.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the command write fails.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped during the wait, the reset still runs; wait
    /// 1 ms before the next command.
    pub async fn soft_reset<D>(&mut self, delay: &mut D) -> Result<(), I2C::Error>
    where
        D: DelayNs,
    {
        self.write_command(CMD_SOFT_RESET).await?;
        delay.delay_ms(SOFT_RESET_DELAY_MS).await;
        Ok(())
    }

    /// Raw escape hatch: runs a heater command and returns the high-precision
    /// measurement taken just before the heater switches off.
    ///
    /// The heater is rated for a duty cycle below 5 % and sensor
    /// specifications are not valid while it runs (section 4.8, p. 11).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the command write or result read fails, or
    /// [`Error::Crc`] if either data word fails CRC validation.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped after the command write, the heater pulse and
    /// the measurement still run to the end and the heater then switches off;
    /// the result is lost. Wait [`HeaterDuration::delay_ms`] before the next
    /// command, and count the pulse toward the 5 % duty cycle.
    pub async fn measure_with_heater_raw<D>(
        &mut self,
        delay: &mut D,
        power: HeaterPower,
        duration: HeaterDuration,
    ) -> Result<RawMeasurement, I2C::Error>
    where
        D: DelayNs,
    {
        self.write_command(heater_command(power, duration)).await?;
        delay.delay_ms(duration.delay_ms()).await;
        self.read_measurement().await
    }

    /// Raw escape hatch: writes one command byte.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C write fails.
    pub async fn write_command(&mut self, command: u8) -> Result<(), I2C::Error> {
        self.i2c
            .write(self.address, &[command])
            .await
            .map_err(Error::Bus)
    }

    /// Raw escape hatch: reads six bytes (two data words with CRC) without
    /// CRC checking.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C read fails.
    pub async fn read_response_raw(&mut self) -> Result<[u8; 6], I2C::Error> {
        let mut data = [0u8; 6];
        self.i2c
            .read(self.address, &mut data)
            .await
            .map_err(Error::Bus)?;
        Ok(data)
    }

    async fn read_measurement(&mut self) -> Result<RawMeasurement, I2C::Error> {
        let data = self.read_response_raw().await?;
        parse_raw_measurement(data)
    }
}
