use embedded_hal_async::delay::DelayNs;
use embedded_hal_async::i2c::{I2c, SevenBitAddress};

use crate::types::{
    Error, Measurement, PeriodicRate, RawMeasurement, Repeatability, Result, Status,
    map_fetch_error, parse_raw_measurement, parse_raw_temperature, temperature_celsius_from_raw,
    temperature_millicelsius_from_raw,
};

use super::{
    ArtMode, CMD_ART, CMD_BREAK, CMD_CLEAR_STATUS, CMD_FETCH_DATA, CMD_READ_STATUS, CMD_SOFT_RESET,
    COMMAND_DELAY_MS, GENERAL_CALL_ADDRESS, PeriodicMode, Sht3x, SingleShotMode, StateChangeError,
    StateChangeResult, heater_command, parse_status, private,
};

impl<I2C> Sht3x<I2C, SingleShotMode>
where
    I2C: I2c<SevenBitAddress>,
{
    /// Triggers one measurement without clock stretching and waits for it.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the command write or result read fails, or
    /// [`Error::Crc`] if either data word fails CRC validation.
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
        D: DelayNs,
    {
        self.measure_raw(delay, repeatability)
            .await
            .map(RawMeasurement::to_measurement)
    }

    /// Triggers one measurement without clock stretching and waits for it.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the command write or result read fails, or
    /// [`Error::Crc`] if either data word fails CRC validation.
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
        D: DelayNs,
    {
        self.write_raw_command(repeatability.single_shot_command(false))
            .await?;
        delay.delay_ms(repeatability.delay_ms()).await;
        self.read_raw_measurement().await
    }

    /// Triggers one measurement and reads only the temperature word.
    ///
    /// The read transfer requests only the first three bytes
    /// `(temperature MSB, temperature LSB, CRC)`, aborting before humidity to
    /// reduce I2C bus traffic.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the command write or temperature read fails,
    /// or [`Error::Crc`] if the temperature word fails CRC validation.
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
        D: DelayNs,
    {
        self.measure_temperature_raw(delay, repeatability)
            .await
            .map(temperature_celsius_from_raw)
    }

    /// Triggers one measurement and reads only temperature in millidegrees Celsius.
    ///
    /// This is an integer-only alternative to [`Self::measure_temperature`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the command write or temperature read fails,
    /// or [`Error::Crc`] if the temperature word fails CRC validation.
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
        D: DelayNs,
    {
        self.measure_temperature_raw(delay, repeatability)
            .await
            .map(temperature_millicelsius_from_raw)
    }

    /// Triggers one measurement and reads only the raw temperature word.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the command write or temperature read fails,
    /// or [`Error::Crc`] if the temperature word fails CRC validation.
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
        D: DelayNs,
    {
        self.write_raw_command(repeatability.single_shot_command(false))
            .await?;
        delay.delay_ms(repeatability.delay_ms()).await;
        self.read_raw_temperature().await
    }

    /// Triggers one measurement with clock stretching enabled.
    ///
    /// The I2C implementation must support clock stretching. ESP HAL I2C does.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the command write or result read fails, or
    /// [`Error::Crc`] if either data word fails CRC validation.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped after the command write, the conversion keeps
    /// running and its result is lost. The datasheet gives no figure for this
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
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the command write or result read fails, or
    /// [`Error::Crc`] if either data word fails CRC validation.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped after the command write, the conversion keeps
    /// running and its result is lost. The datasheet gives no figure for this
    /// case, so wait [`Repeatability::delay_ms`] before the next command.
    pub async fn measure_raw_with_clock_stretching(
        &mut self,
        repeatability: Repeatability,
    ) -> Result<RawMeasurement, I2C::Error> {
        self.write_raw_command(repeatability.single_shot_command(true))
            .await?;
        self.read_raw_measurement().await
    }

    /// Triggers one clock-stretched measurement and reads only the temperature word.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the command write or temperature read fails,
    /// or [`Error::Crc`] if the temperature word fails CRC validation.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped after the command write, the conversion keeps
    /// running and its result is lost. The datasheet gives no figure for this
    /// case, so wait [`Repeatability::delay_ms`] before the next command.
    pub async fn measure_temperature_raw_with_clock_stretching(
        &mut self,
        repeatability: Repeatability,
    ) -> Result<u16, I2C::Error> {
        self.write_raw_command(repeatability.single_shot_command(true))
            .await?;
        self.read_raw_temperature().await
    }

    /// Starts periodic acquisition.
    ///
    /// The SHT3x-DIS needs a 1 ms gap before it can receive the next command.
    /// Use [`Self::start_periodic_and_wait`] if the driver should enforce it.
    ///
    /// # Errors
    ///
    /// Returns [`StateChangeError`] containing the preserved driver and
    /// [`Error::Bus`] if the command write fails.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped after the command write completes on the bus, the
    /// sensor is in periodic acquisition while the consumed driver is gone. Create
    /// a new driver, send Break (`0x3093`) via [`Self::break_acquisition`], wait
    /// 1 ms, and then call [`Self::soft_reset`] (or [`Self::general_call_reset`]).
    pub async fn start_periodic(
        mut self,
        repeatability: Repeatability,
        rate: PeriodicRate,
    ) -> StateChangeResult<Sht3x<I2C, PeriodicMode>, Self, I2C::Error> {
        match self.write_raw_command(rate.command(repeatability)).await {
            Ok(()) => Ok(self.into_mode()),
            Err(error) => Err(StateChangeError::new(self, error)),
        }
    }

    /// Starts periodic acquisition, waits for the required command gap, and returns the periodic-mode driver.
    ///
    /// # Errors
    ///
    /// Returns [`StateChangeError`] containing the preserved driver and
    /// [`Error::Bus`] if the command write fails.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped after the command write, the sensor is already in
    /// periodic acquisition while the consumed driver is gone, and SHT3x-DIS §4.9
    /// only accepts soft reset from idle (single-shot) state. Create a new driver,
    /// send Break (`0x3093`) via [`Self::break_acquisition`], wait 1 ms, and then
    /// call [`Self::soft_reset`] (or [`Self::general_call_reset`]).
    pub async fn start_periodic_and_wait<D>(
        mut self,
        delay: &mut D,
        repeatability: Repeatability,
        rate: PeriodicRate,
    ) -> StateChangeResult<Sht3x<I2C, PeriodicMode>, Self, I2C::Error>
    where
        D: DelayNs,
    {
        match self
            .write_command_and_wait(rate.command(repeatability), delay)
            .await
        {
            Ok(()) => Ok(self.into_mode()),
            Err(error) => Err(StateChangeError::new(self, error)),
        }
    }

    /// Starts periodic acquisition with accelerated response time (ART, 4 Hz).
    ///
    /// The SHT3x-DIS needs a 1 ms gap before it can receive the next command.
    /// Use [`Self::start_art_and_wait`] if the driver should enforce it.
    ///
    /// # Errors
    ///
    /// Returns [`StateChangeError`] containing the preserved driver and
    /// [`Error::Bus`] if the command write fails.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped after the command write completes on the bus, the
    /// sensor is in ART acquisition while the consumed driver is gone. Create a new
    /// driver, send Break (`0x3093`) via [`Self::break_acquisition`], wait 1 ms,
    /// and then call [`Self::soft_reset`] (or [`Self::general_call_reset`]).
    pub async fn start_art(mut self) -> StateChangeResult<Sht3x<I2C, ArtMode>, Self, I2C::Error> {
        match self.write_raw_command(CMD_ART).await {
            Ok(()) => Ok(self.into_mode()),
            Err(error) => Err(StateChangeError::new(self, error)),
        }
    }

    /// Starts ART mode, waits for the required command gap, and returns the ART-mode driver.
    ///
    /// # Errors
    ///
    /// Returns [`StateChangeError`] containing the preserved driver and
    /// [`Error::Bus`] if the command write fails.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped after the command write, the sensor is already in
    /// ART acquisition while the consumed driver is gone, and SHT3x-DIS §4.9 only
    /// accepts soft reset from idle (single-shot) state. Create a new driver, send
    /// Break (`0x3093`) via [`Self::break_acquisition`], wait 1 ms, and then call
    /// [`Self::soft_reset`] (or [`Self::general_call_reset`]).
    pub async fn start_art_and_wait<D>(
        mut self,
        delay: &mut D,
    ) -> StateChangeResult<Sht3x<I2C, ArtMode>, Self, I2C::Error>
    where
        D: DelayNs,
    {
        match self.write_command_and_wait(CMD_ART, delay).await {
            Ok(()) => Ok(self.into_mode()),
            Err(error) => Err(StateChangeError::new(self, error)),
        }
    }

    /// Performs a device-specific soft reset.
    ///
    /// SHT3x-DIS §4.9 notes soft reset is accepted when the sensor is in idle
    /// (single-shot) state; if the sensor may be in periodic or ART mode, call
    /// [`Self::break_acquisition`] and wait 1 ms first. The soft reset time has
    /// a 1.5 ms maximum, so this waits 2 ms.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the command write fails.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped during the wait, the reset still runs; wait 2 ms
    /// before the next command.
    pub async fn soft_reset<D>(&mut self, delay: &mut D) -> Result<(), I2C::Error>
    where
        D: DelayNs,
    {
        self.write_raw_command(CMD_SOFT_RESET).await?;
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
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the general-call write fails.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped during the wait, the reset still runs on every
    /// device that answers the general call; wait 2 ms before the next command.
    pub async fn general_call_reset<D>(&mut self, delay: &mut D) -> Result<(), I2C::Error>
    where
        D: DelayNs,
    {
        self.i2c
            .write(GENERAL_CALL_ADDRESS, &[0x06])
            .await
            .map_err(Error::Bus)?;
        delay.delay_ms(2).await;
        Ok(())
    }

    /// Enables or disables the internal heater.
    ///
    /// The SHT3x-DIS needs a 1 ms gap before it can receive the next command.
    /// Use [`Self::set_heater_and_wait`] if the driver should enforce it.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the command write fails.
    pub async fn set_heater(&mut self, enabled: bool) -> Result<(), I2C::Error> {
        self.write_raw_command(heater_command(enabled)).await
    }

    /// Enables or disables the internal heater and waits for the required command gap.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the command write fails.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped during the wait, the command still takes effect;
    /// wait 1 ms before the next command.
    pub async fn set_heater_and_wait<D>(
        &mut self,
        delay: &mut D,
        enabled: bool,
    ) -> Result<(), I2C::Error>
    where
        D: DelayNs,
    {
        self.write_command_and_wait(heater_command(enabled), delay)
            .await
    }

    /// Reads the status register in a single write-then-read (Repeated Start)
    /// I2C transaction (SHT3x-DIS §4.11 Table 17).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C transfer fails, or [`Error::Crc`] if
    /// the status word fails CRC validation.
    pub async fn status(&mut self) -> Result<Status, I2C::Error> {
        let mut data = [0; 3];
        self.i2c
            .write_read(self.address, &CMD_READ_STATUS.to_be_bytes(), &mut data)
            .await
            .map_err(Error::Bus)?;

        parse_status(data)
    }

    /// Clears status register flags.
    ///
    /// The SHT3x-DIS needs a 1 ms gap before it can receive the next command.
    /// Use [`Self::clear_status_and_wait`] if the driver should enforce it.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the command write fails.
    pub async fn clear_status(&mut self) -> Result<(), I2C::Error> {
        self.write_raw_command(CMD_CLEAR_STATUS).await
    }

    /// Clears status register flags and waits for the required command gap.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the command write fails.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped during the wait, the command still takes effect;
    /// wait 1 ms before the next command.
    pub async fn clear_status_and_wait<D>(&mut self, delay: &mut D) -> Result<(), I2C::Error>
    where
        D: DelayNs,
    {
        self.write_command_and_wait(CMD_CLEAR_STATUS, delay).await
    }
}

impl<I2C, MODE> Sht3x<I2C, MODE>
where
    I2C: I2c<SevenBitAddress>,
    MODE: private::AcquisitionMode,
{
    /// Fetches one data pair from periodic or ART acquisition.
    ///
    /// If no sample is ready yet, the sensor responds to the read header with
    /// NACK and this returns [`Error::NotReady`]. Other I2C failures are still
    /// returned as [`Error::Bus`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotReady`] if no sample is available yet,
    /// [`Error::Crc`] on checksum failure, or [`Error::Bus`] on other I2C
    /// errors.
    pub async fn fetch(&mut self) -> Result<Measurement, I2C::Error> {
        self.fetch_raw().await.map(RawMeasurement::to_measurement)
    }

    /// Fetches one raw data pair from periodic or ART acquisition.
    ///
    /// If no sample is ready yet, the sensor responds to the read header with
    /// NACK and this returns [`Error::NotReady`]. Other I2C failures are still
    /// returned as [`Error::Bus`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotReady`] if no sample is available yet,
    /// [`Error::Crc`] on checksum failure, or [`Error::Bus`] on other I2C
    /// errors.
    pub async fn fetch_raw(&mut self) -> Result<RawMeasurement, I2C::Error> {
        self.fetch_raw_inner().await
    }

    /// Stops periodic or ART acquisition and returns the single-shot driver.
    ///
    /// The break command returns the sensor to single-shot mode in 1 ms.
    ///
    /// # Errors
    ///
    /// Returns [`StateChangeError`] containing the preserved driver and
    /// [`Error::Bus`] if the break command write fails.
    ///
    /// # Cancellation
    ///
    /// Not cancel-safe. Dropped after the break command write, the sensor still
    /// returns to single-shot mode, but the driver is gone. Wait 1 ms, then create a
    /// new driver; the sensor is in single-shot mode.
    pub async fn stop_periodic<D>(
        mut self,
        delay: &mut D,
    ) -> StateChangeResult<Sht3x<I2C, SingleShotMode>, Self, I2C::Error>
    where
        D: DelayNs,
    {
        match self.write_command_and_wait(CMD_BREAK, delay).await {
            Ok(()) => Ok(self.into_mode()),
            Err(error) => Err(StateChangeError::new(self, error)),
        }
    }
}

impl<I2C, MODE> Sht3x<I2C, MODE>
where
    I2C: I2c<SevenBitAddress>,
{
    /// Raw escape hatch: sends the Break command (`0x3093`) without changing
    /// typestate or waiting.
    ///
    /// Aborts any ongoing periodic or ART acquisition and returns the sensor to
    /// single-shot mode after 1 ms (SHT3x-DIS §4.8). Wait 1 ms before sending
    /// another command such as [`Sht3x::soft_reset`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C write fails.
    pub async fn break_acquisition(&mut self) -> Result<(), I2C::Error> {
        self.write_raw_command(CMD_BREAK).await
    }

    /// Raw escape hatch: writes a 16-bit big-endian command word directly to
    /// the sensor.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C write fails.
    pub async fn write_raw_command(&mut self, command: u16) -> Result<(), I2C::Error> {
        self.i2c
            .write(self.address, &command.to_be_bytes())
            .await
            .map_err(Error::Bus)
    }

    /// Raw escape hatch: reads raw bytes from the sensor without CRC checking.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the I2C read fails.
    pub async fn read_raw_bytes(&mut self, buffer: &mut [u8]) -> Result<(), I2C::Error> {
        self.i2c
            .read(self.address, buffer)
            .await
            .map_err(Error::Bus)
    }

    /// Sends `CMD_FETCH_DATA` (`0xE000`) and reads the 6-byte measurement in
    /// two separate I2C transfers.
    ///
    /// Separating the write from the read allows distinguishing an address NACK
    /// on the `0xE000` command write (unwired/unresponsive sensor ->
    /// [`Error::Bus`]) from an address NACK on the follow-up read header (sensor
    /// present, no sample ready yet -> [`Error::NotReady`], SHT3x-DIS §4.6).
    async fn fetch_raw_inner(&mut self) -> Result<RawMeasurement, I2C::Error> {
        self.write_raw_command(CMD_FETCH_DATA).await?;
        self.read_raw_measurement().await.map_err(map_fetch_error)
    }

    async fn write_command_and_wait<D>(
        &mut self,
        command: u16,
        delay: &mut D,
    ) -> Result<(), I2C::Error>
    where
        D: DelayNs,
    {
        self.write_raw_command(command).await?;
        delay.delay_ms(COMMAND_DELAY_MS).await;
        Ok(())
    }

    async fn read_raw_measurement(&mut self) -> Result<RawMeasurement, I2C::Error> {
        let mut data = [0; 6];
        self.read_raw_bytes(&mut data).await?;
        parse_raw_measurement(data)
    }

    async fn read_raw_temperature(&mut self) -> Result<u16, I2C::Error> {
        let mut data = [0; 3];
        self.read_raw_bytes(&mut data).await?;
        parse_raw_temperature(data)
    }
}
