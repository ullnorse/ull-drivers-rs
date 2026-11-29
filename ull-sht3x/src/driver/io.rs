use crate::types::{
    Measurement, PeriodicRate, RawMeasurement, Repeatability, Result, Status, map_fetch_error,
    parse_raw_measurement, parse_raw_temperature, temperature_celsius_from_raw,
    temperature_millicelsius_from_raw,
};

use super::{
    ArtMode, CMD_ART, CMD_BREAK, CMD_CLEAR_STATUS, CMD_FETCH_DATA, CMD_READ_STATUS, CMD_SOFT_RESET,
    COMMAND_DELAY_MS, GENERAL_CALL_ADDRESS, PeriodicMode, Sht3x, SingleShotMode, heater_command,
    parse_status,
};

impl<I2C> Sht3x<I2C, SingleShotMode>
where
    I2C: embedded_hal_async::i2c::I2c<embedded_hal_async::i2c::SevenBitAddress>,
{
    /// Triggers one measurement without clock stretching and waits for it.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped after the command write, the conversion keeps
    /// running and its result is lost. Wait [`Repeatability::delay_ms`] before the
    /// next command.
    pub async fn measure<D>(
        &mut self,
        delay: &mut D,
        repeatability: Repeatability,
    ) -> Result<Measurement, I2C::Error>
    where
        D: embedded_hal_async::delay::DelayNs,
    {
        self.measure_raw(delay, repeatability)
            .await
            .map(RawMeasurement::to_measurement)
    }

    /// Triggers one measurement without clock stretching and waits for it.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped after the command write, the conversion keeps
    /// running and its result is lost. Wait [`Repeatability::delay_ms`] before the
    /// next command.
    pub async fn measure_raw<D>(
        &mut self,
        delay: &mut D,
        repeatability: Repeatability,
    ) -> Result<RawMeasurement, I2C::Error>
    where
        D: embedded_hal_async::delay::DelayNs,
    {
        self.measure_raw_after_delay(delay, repeatability, repeatability.delay_ms())
            .await
    }

    /// Triggers one measurement and reads only the temperature word.
    ///
    /// The read transfer requests only the first three bytes
    /// `(temperature MSB, temperature LSB, CRC)`, aborting before humidity to
    /// reduce I2C bus traffic.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped after the command write, the conversion keeps
    /// running and its result is lost. Wait [`Repeatability::delay_ms`] before the
    /// next command.
    pub async fn measure_temperature<D>(
        &mut self,
        delay: &mut D,
        repeatability: Repeatability,
    ) -> Result<f32, I2C::Error>
    where
        D: embedded_hal_async::delay::DelayNs,
    {
        self.measure_temperature_raw(delay, repeatability)
            .await
            .map(temperature_celsius_from_raw)
    }

    /// Triggers one measurement and reads only temperature in millidegrees Celsius.
    ///
    /// This is an integer-only alternative to [`Self::measure_temperature`].
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped after the command write, the conversion keeps
    /// running and its result is lost. Wait [`Repeatability::delay_ms`] before the
    /// next command.
    pub async fn measure_temperature_millicelsius<D>(
        &mut self,
        delay: &mut D,
        repeatability: Repeatability,
    ) -> Result<i32, I2C::Error>
    where
        D: embedded_hal_async::delay::DelayNs,
    {
        self.measure_temperature_raw(delay, repeatability)
            .await
            .map(temperature_millicelsius_from_raw)
    }

    /// Triggers one measurement and reads only the raw temperature word.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped after the command write, the conversion keeps
    /// running and its result is lost. Wait [`Repeatability::delay_ms`] before the
    /// next command.
    pub async fn measure_temperature_raw<D>(
        &mut self,
        delay: &mut D,
        repeatability: Repeatability,
    ) -> Result<u16, I2C::Error>
    where
        D: embedded_hal_async::delay::DelayNs,
    {
        self.measure_temperature_raw_after_delay(delay, repeatability, repeatability.delay_ms())
            .await
    }

    /// Triggers one measurement with clock stretching enabled.
    ///
    /// The I2C implementation must support clock stretching. ESP HAL I2C does.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped after the command write, the conversion keeps
    /// running and its result is lost. The crate has no datasheet figure for this
    /// case, so wait [`Repeatability::delay_ms`] before the next command.
    pub async fn measure_with_clock_stretching(
        &mut self,
        repeatability: Repeatability,
    ) -> Result<Measurement, I2C::Error> {
        self.measure_raw_with_clock_stretching(repeatability)
            .await
            .map(RawMeasurement::to_measurement)
    }

    /// Triggers one raw measurement with clock stretching enabled.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped after the command write, the conversion keeps
    /// running and its result is lost. The crate has no datasheet figure for this
    /// case, so wait [`Repeatability::delay_ms`] before the next command.
    pub async fn measure_raw_with_clock_stretching(
        &mut self,
        repeatability: Repeatability,
    ) -> Result<RawMeasurement, I2C::Error> {
        self.write_command(repeatability.single_shot_command(true))
            .await?;
        self.read_raw_measurement().await
    }

    /// Triggers one clock-stretched measurement and reads only the temperature word.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped after the command write, the conversion keeps
    /// running and its result is lost. The crate has no datasheet figure for this
    /// case, so wait [`Repeatability::delay_ms`] before the next command.
    pub async fn measure_temperature_raw_with_clock_stretching(
        &mut self,
        repeatability: Repeatability,
    ) -> Result<u16, I2C::Error> {
        self.write_command(repeatability.single_shot_command(true))
            .await?;
        self.read_raw_temperature().await
    }

    /// Starts periodic acquisition.
    ///
    /// The SHT3x-DIS needs a 1 ms gap before it can receive the next command.
    /// Use [`Self::start_periodic_and_wait`] if the driver should enforce it.
    pub async fn start_periodic(
        mut self,
        repeatability: Repeatability,
        rate: PeriodicRate,
    ) -> Result<Sht3x<I2C, PeriodicMode>, I2C::Error> {
        self.write_command(rate.command(repeatability)).await?;
        Ok(self.into_mode())
    }

    /// Starts periodic acquisition, waits for the required command gap, and returns the periodic-mode driver.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped after the command write, the sensor is already in
    /// periodic (or ART) acquisition but the driver, which this method consumes,
    /// is gone. Create a new driver, reset the sensor with [`Self::soft_reset`]
    /// (waits 2 ms) and only then send other commands.
    pub async fn start_periodic_and_wait<D>(
        mut self,
        delay: &mut D,
        repeatability: Repeatability,
        rate: PeriodicRate,
    ) -> Result<Sht3x<I2C, PeriodicMode>, I2C::Error>
    where
        D: embedded_hal_async::delay::DelayNs,
    {
        self.write_command_and_wait(rate.command(repeatability), delay)
            .await?;
        Ok(self.into_mode())
    }

    /// Starts periodic acquisition with accelerated response time.
    ///
    /// The SHT3x-DIS needs a 1 ms gap before it can receive the next command.
    /// Use [`Self::start_art_and_wait`] if the driver should enforce it.
    pub async fn start_art(mut self) -> Result<Sht3x<I2C, ArtMode>, I2C::Error> {
        self.write_command(CMD_ART).await?;
        Ok(self.into_mode())
    }

    /// Starts ART mode, waits for the required command gap, and returns the ART-mode driver.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped after the command write, the sensor is already in
    /// periodic (or ART) acquisition but the driver, which this method consumes,
    /// is gone. Create a new driver, reset the sensor with [`Self::soft_reset`]
    /// (waits 2 ms) and only then send other commands.
    pub async fn start_art_and_wait<D>(
        mut self,
        delay: &mut D,
    ) -> Result<Sht3x<I2C, ArtMode>, I2C::Error>
    where
        D: embedded_hal_async::delay::DelayNs,
    {
        self.write_command_and_wait(CMD_ART, delay).await?;
        Ok(self.into_mode())
    }

    /// Performs a device-specific soft reset.
    ///
    /// The SHT3x-DIS soft reset time has a 1.5 ms maximum, so this waits 2 ms.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped during the wait, the reset still runs; wait 2 ms
    /// before the next command.
    pub async fn soft_reset<D>(&mut self, delay: &mut D) -> Result<(), I2C::Error>
    where
        D: embedded_hal_async::delay::DelayNs,
    {
        self.write_command(CMD_SOFT_RESET).await?;
        delay.delay_ms(2).await;
        Ok(())
    }

    /// Performs an I2C general-call reset.
    ///
    /// This can reset every compatible device on the shared bus segment that
    /// responds to the general-call reset sequence. The reset is functionally
    /// identical to the dedicated reset pin, so this waits 2 ms to cover the
    /// worst-case power-up time.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped during the wait, the reset still runs on every
    /// device that answers the general call; wait 2 ms before the next command.
    pub async fn general_call_reset<D>(&mut self, delay: &mut D) -> Result<(), I2C::Error>
    where
        D: embedded_hal_async::delay::DelayNs,
    {
        self.i2c
            .write(GENERAL_CALL_ADDRESS, &[0x06])
            .await
            .map_err(crate::Error::Bus)?;
        delay.delay_ms(2).await;
        Ok(())
    }

    /// Enables or disables the internal heater.
    ///
    /// The SHT3x-DIS needs a 1 ms gap before it can receive the next command.
    /// Use [`Self::set_heater_and_wait`] if the driver should enforce it.
    pub async fn set_heater(&mut self, enabled: bool) -> Result<(), I2C::Error> {
        self.write_command(heater_command(enabled)).await
    }

    /// Enables or disables the internal heater and waits for the required command gap.
    ///
    /// # Cancellation
    ///
    /// Dropped during the wait, the command still takes effect; wait 1 ms before the
    /// next command.
    pub async fn set_heater_and_wait<D>(
        &mut self,
        delay: &mut D,
        enabled: bool,
    ) -> Result<(), I2C::Error>
    where
        D: embedded_hal_async::delay::DelayNs,
    {
        self.write_command_and_wait(heater_command(enabled), delay)
            .await
    }

    /// Reads the status register.
    pub async fn status(&mut self) -> Result<Status, I2C::Error> {
        let mut data = [0; 3];
        self.write_command(CMD_READ_STATUS).await?;
        self.i2c
            .read(self.address, &mut data)
            .await
            .map_err(crate::Error::Bus)?;

        parse_status(data)
    }

    /// Clears status register flags.
    ///
    /// The SHT3x-DIS needs a 1 ms gap before it can receive the next command.
    /// Use [`Self::clear_status_and_wait`] if the driver should enforce it.
    pub async fn clear_status(&mut self) -> Result<(), I2C::Error> {
        self.write_command(CMD_CLEAR_STATUS).await
    }

    /// Clears status register flags and waits for the required command gap.
    ///
    /// # Cancellation
    ///
    /// Dropped during the wait, the command still takes effect; wait 1 ms before the
    /// next command.
    pub async fn clear_status_and_wait<D>(&mut self, delay: &mut D) -> Result<(), I2C::Error>
    where
        D: embedded_hal_async::delay::DelayNs,
    {
        self.write_command_and_wait(CMD_CLEAR_STATUS, delay).await
    }
}

impl<I2C> Sht3x<I2C, PeriodicMode>
where
    I2C: embedded_hal_async::i2c::I2c<embedded_hal_async::i2c::SevenBitAddress>,
{
    /// Fetches one data pair from periodic or ART acquisition.
    ///
    /// If no sample is ready yet, the sensor responds to the read header with
    /// NACK and this returns [`crate::Error::NotReady`]. Other I2C failures are
    /// still returned as [`crate::Error::Bus`].
    pub async fn fetch(&mut self) -> Result<Measurement, I2C::Error> {
        self.fetch_raw().await.map(RawMeasurement::to_measurement)
    }

    /// Fetches one raw data pair from periodic or ART acquisition.
    ///
    /// If no sample is ready yet, the sensor responds to the read header with
    /// NACK and this returns [`crate::Error::NotReady`]. Other I2C failures are
    /// still returned as [`crate::Error::Bus`].
    pub async fn fetch_raw(&mut self) -> Result<RawMeasurement, I2C::Error> {
        self.fetch_raw_inner().await
    }

    /// Stops periodic or ART acquisition and returns the single-shot driver.
    ///
    /// The break command returns the sensor to single-shot mode in 1 ms.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped after the break command write, the sensor still
    /// returns to single-shot mode, but the driver is gone. Wait 1 ms, then create a
    /// new driver; the sensor is in single-shot mode.
    pub async fn stop_periodic<D>(
        self,
        delay: &mut D,
    ) -> Result<Sht3x<I2C, SingleShotMode>, I2C::Error>
    where
        D: embedded_hal_async::delay::DelayNs,
    {
        self.stop_periodic_inner(delay).await
    }
}

impl<I2C> Sht3x<I2C, ArtMode>
where
    I2C: embedded_hal_async::i2c::I2c<embedded_hal_async::i2c::SevenBitAddress>,
{
    /// Fetches one data pair from periodic or ART acquisition.
    ///
    /// If no sample is ready yet, the sensor responds to the read header with
    /// NACK and this returns [`crate::Error::NotReady`]. Other I2C failures are
    /// still returned as [`crate::Error::Bus`].
    pub async fn fetch(&mut self) -> Result<Measurement, I2C::Error> {
        self.fetch_raw().await.map(RawMeasurement::to_measurement)
    }

    /// Fetches one raw data pair from periodic or ART acquisition.
    ///
    /// If no sample is ready yet, the sensor responds to the read header with
    /// NACK and this returns [`crate::Error::NotReady`]. Other I2C failures are
    /// still returned as [`crate::Error::Bus`].
    pub async fn fetch_raw(&mut self) -> Result<RawMeasurement, I2C::Error> {
        self.fetch_raw_inner().await
    }

    /// Stops periodic or ART acquisition and returns the single-shot driver.
    ///
    /// The break command returns the sensor to single-shot mode in 1 ms.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped after the break command write, the sensor still
    /// returns to single-shot mode, but the driver is gone. Wait 1 ms, then create a
    /// new driver; the sensor is in single-shot mode.
    pub async fn stop_periodic<D>(
        self,
        delay: &mut D,
    ) -> Result<Sht3x<I2C, SingleShotMode>, I2C::Error>
    where
        D: embedded_hal_async::delay::DelayNs,
    {
        self.stop_periodic_inner(delay).await
    }
}

impl<I2C, MODE> Sht3x<I2C, MODE>
where
    I2C: embedded_hal_async::i2c::I2c<embedded_hal_async::i2c::SevenBitAddress>,
{
    async fn fetch_raw_inner(&mut self) -> Result<RawMeasurement, I2C::Error> {
        self.write_command(CMD_FETCH_DATA).await?;
        self.read_raw_measurement().await.map_err(map_fetch_error)
    }

    async fn stop_periodic_inner<D>(
        mut self,
        delay: &mut D,
    ) -> Result<Sht3x<I2C, SingleShotMode>, I2C::Error>
    where
        D: embedded_hal_async::delay::DelayNs,
    {
        self.write_command(CMD_BREAK).await?;
        delay.delay_ms(COMMAND_DELAY_MS).await;
        Ok(self.into_mode())
    }

    async fn write_command(&mut self, command: u16) -> Result<(), I2C::Error> {
        self.i2c
            .write(self.address, &command.to_be_bytes())
            .await
            .map_err(crate::Error::Bus)
    }

    async fn write_command_and_wait<D>(
        &mut self,
        command: u16,
        delay: &mut D,
    ) -> Result<(), I2C::Error>
    where
        D: embedded_hal_async::delay::DelayNs,
    {
        self.write_command(command).await?;
        delay.delay_ms(COMMAND_DELAY_MS).await;
        Ok(())
    }

    async fn measure_raw_after_delay<D>(
        &mut self,
        delay: &mut D,
        repeatability: Repeatability,
        delay_ms: u32,
    ) -> Result<RawMeasurement, I2C::Error>
    where
        D: embedded_hal_async::delay::DelayNs,
    {
        self.write_command(repeatability.single_shot_command(false))
            .await?;
        delay.delay_ms(delay_ms).await;
        self.read_raw_measurement().await
    }

    async fn measure_temperature_raw_after_delay<D>(
        &mut self,
        delay: &mut D,
        repeatability: Repeatability,
        delay_ms: u32,
    ) -> Result<u16, I2C::Error>
    where
        D: embedded_hal_async::delay::DelayNs,
    {
        self.write_command(repeatability.single_shot_command(false))
            .await?;
        delay.delay_ms(delay_ms).await;
        self.read_raw_temperature().await
    }

    async fn read_raw_measurement(&mut self) -> Result<RawMeasurement, I2C::Error> {
        let mut data = [0; 6];
        self.i2c
            .read(self.address, &mut data)
            .await
            .map_err(crate::Error::Bus)?;
        parse_raw_measurement(data)
    }

    async fn read_raw_temperature(&mut self) -> Result<u16, I2C::Error> {
        let mut data = [0; 3];
        self.i2c
            .read(self.address, &mut data)
            .await
            .map_err(crate::Error::Bus)?;
        parse_raw_temperature(data)
    }
}
