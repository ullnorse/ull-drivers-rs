use embedded_hal_async::{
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
    /// Async version of [`Self::part_id`].
    pub async fn part_id_async(&mut self) -> Result<u8, I2C::Error> {
        self.read_register_async(REG_PART_ID).await
    }

    /// Async version of [`Self::revision_id`].
    pub async fn revision_id_async(&mut self) -> Result<u8, I2C::Error> {
        self.read_register_async(REG_REVISION_ID).await
    }

    /// Async version of [`Self::check_part_id`].
    pub async fn check_part_id_async(&mut self) -> Result<(), I2C::Error> {
        verify_part_id(self.part_id_async().await?)
    }

    /// Async version of [`Self::reset`].
    pub async fn reset_async<D>(&mut self, delay: &mut D) -> Result<(), I2C::Error>
    where
        D: DelayNs,
    {
        self.format = None;
        self.write_register_async(REG_MODE_CONFIG, MODE_RESET)
            .await?;
        for _ in 0..RESET_POLL_ATTEMPTS {
            delay.delay_ms(RESET_POLL_MS).await;
            if self.read_register_async(REG_MODE_CONFIG).await? & MODE_RESET == 0 {
                return Ok(());
            }
        }
        Err(Error::ResetTimeout)
    }

    /// Async version of [`Self::init`].
    pub async fn init_async<D>(&mut self, delay: &mut D) -> Result<(), I2C::Error>
    where
        D: DelayNs,
    {
        self.reset_async(delay).await?;
        self.check_part_id_async().await
    }

    /// Async version of [`Self::configure`].
    pub async fn configure_async(&mut self, config: &Config) -> Result<(), I2C::Error> {
        if !config.is_valid() {
            return Err(Error::InvalidConfig);
        }
        self.format = None;
        self.write_register_async(REG_FIFO_CONFIG, config.fifo.register())
            .await?;
        self.write_register_async(REG_SPO2_CONFIG, config.spo2.register())
            .await?;
        let leds = config.leds;
        self.write_bytes_async(&[
            REG_LED_PULSE_AMPLITUDE_1,
            leds.red,
            leds.ir,
            leds.green,
            leds.green,
        ])
        .await?;
        if let Mode::MultiLed(slots) = config.mode {
            let [slots12, slots34] = slots.registers();
            self.write_bytes_async(&[REG_MULTI_LED_SLOTS_1_2, slots12, slots34])
                .await?;
        }
        self.clear_fifo_async().await?;
        self.write_register_async(REG_MODE_CONFIG, config.mode.bits())
            .await?;
        self.format = Some(config.fifo_format());
        Ok(())
    }

    /// Async version of [`Self::shutdown`].
    pub async fn shutdown_async(&mut self) -> Result<(), I2C::Error> {
        self.update_register_async(REG_MODE_CONFIG, MODE_SHUTDOWN, MODE_SHUTDOWN)
            .await
    }

    /// Async version of [`Self::wake`].
    pub async fn wake_async(&mut self) -> Result<(), I2C::Error> {
        self.update_register_async(REG_MODE_CONFIG, MODE_SHUTDOWN, 0)
            .await
    }

    /// Async version of [`Self::set_interrupt_enable`].
    pub async fn set_interrupt_enable_async(
        &mut self,
        enable: InterruptEnable,
    ) -> Result<(), I2C::Error> {
        let [enable1, enable2] = enable.registers();
        self.write_bytes_async(&[REG_INTERRUPT_ENABLE_1, enable1, enable2])
            .await
    }

    /// Async version of [`Self::interrupt_status`]. Reading clears the flags.
    pub async fn interrupt_status_async(&mut self) -> Result<InterruptStatus, I2C::Error> {
        let mut data = [0u8; 2];
        self.read_registers_async(REG_INTERRUPT_STATUS_1, &mut data)
            .await?;
        Ok(InterruptStatus::from_registers(data[0], data[1]))
    }

    /// Async version of [`Self::fifo_status`].
    pub async fn fifo_status_async(&mut self) -> Result<FifoStatus, I2C::Error> {
        let mut data = [0u8; 3];
        self.read_registers_async(REG_FIFO_WRITE_POINTER, &mut data)
            .await?;
        Ok(FifoStatus::from_registers(data))
    }

    /// Async version of [`Self::clear_fifo`].
    pub async fn clear_fifo_async(&mut self) -> Result<(), I2C::Error> {
        self.write_bytes_async(&[REG_FIFO_WRITE_POINTER, 0, 0, 0])
            .await
    }

    /// Async version of [`Self::read_fifo`].
    pub async fn read_fifo_async(
        &mut self,
        samples: &mut [Sample],
    ) -> Result<FifoRead, I2C::Error> {
        let format = self.format.ok_or(Error::NotConfigured)?;
        let status = self.fifo_status_async().await?;
        let count = fifo_read_count(status, samples.len());
        let mut buffer = [0u8; FIFO_CHUNK_LEN];
        for chunk in samples[..count].chunks_mut(samples_per_chunk(format)) {
            let bytes = &mut buffer[..chunk.len() * format.bytes_per_sample()];
            self.read_registers_async(REG_FIFO_DATA, bytes).await?;
            decode_samples(format, bytes, chunk);
        }
        Ok(FifoRead {
            samples: count,
            lost: status.overflow_count,
        })
    }

    /// Async version of [`Self::read_die_temperature`].
    pub async fn read_die_temperature_async<D>(
        &mut self,
        delay: &mut D,
    ) -> Result<DieTemperature, I2C::Error>
    where
        D: DelayNs,
    {
        let enable = self.read_register_async(REG_INTERRUPT_ENABLE_2).await?;
        self.write_register_async(REG_INTERRUPT_ENABLE_2, enable | INT2_DIE_TEMP_RDY)
            .await?;
        let temperature = self.convert_die_temperature_async(delay).await;
        self.write_register_async(REG_INTERRUPT_ENABLE_2, enable)
            .await?;
        temperature
    }

    async fn convert_die_temperature_async<D>(
        &mut self,
        delay: &mut D,
    ) -> Result<DieTemperature, I2C::Error>
    where
        D: DelayNs,
    {
        self.write_register_async(REG_DIE_TEMP_CONFIG, DIE_TEMP_EN)
            .await?;
        for _ in 0..TEMPERATURE_POLL_ATTEMPTS {
            delay.delay_ms(TEMPERATURE_POLL_MS).await;
            if self.read_register_async(REG_INTERRUPT_STATUS_2).await? & INT2_DIE_TEMP_RDY != 0 {
                let mut data = [0u8; 2];
                self.read_registers_async(REG_DIE_TEMP_INTEGER, &mut data)
                    .await?;
                return Ok(DieTemperature::from_registers(data[0], data[1]));
            }
        }
        Err(Error::TemperatureTimeout)
    }

    /// Read-modify-write: `register = (register & !mask) | (value & mask)`.
    async fn update_register_async(
        &mut self,
        register: u8,
        mask: u8,
        value: u8,
    ) -> Result<(), I2C::Error> {
        let current = self.read_register_async(register).await?;
        self.write_register_async(register, (current & !mask) | (value & mask))
            .await
    }

    /// Async version of [`Self::read_register`].
    pub async fn read_register_async(&mut self, register: u8) -> Result<u8, I2C::Error> {
        let mut data = [0u8; 1];
        self.read_registers_async(register, &mut data).await?;
        Ok(data[0])
    }

    /// Async version of [`Self::read_registers`].
    pub async fn read_registers_async(
        &mut self,
        register: u8,
        buffer: &mut [u8],
    ) -> Result<(), I2C::Error> {
        self.i2c
            .write_read(self.address, &[register], buffer)
            .await
            .map_err(Error::Bus)
    }

    /// Async version of [`Self::write_register`].
    pub async fn write_register_async(
        &mut self,
        register: u8,
        value: u8,
    ) -> Result<(), I2C::Error> {
        self.write_bytes_async(&[register, value]).await
    }

    async fn write_bytes_async(&mut self, bytes: &[u8]) -> Result<(), I2C::Error> {
        self.i2c
            .write(self.address, bytes)
            .await
            .map_err(Error::Bus)
    }
}
