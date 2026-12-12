use embedded_hal::digital::{InputPin, OutputPin};
use embedded_hal_async::delay::DelayNs;
use embedded_hal_async::spi::SpiDevice;

use crate::types::{DeepSleepMode, Error, FRAME_LEN, Pin, Result};

use super::{
    AUTO_FILL_WHITE, BORDER_FULL, BORDER_PARTIAL, CMD_AUTO_FILL_BW, CMD_AUTO_FILL_RED, CMD_BORDER,
    CMD_DEEP_SLEEP, CMD_DISPLAY_UPDATE_2, CMD_MASTER_ACTIVATION, CMD_RAM_X_COUNTER,
    CMD_RAM_Y_COUNTER, CMD_SW_RESET, CMD_WRITE_BW_RAM, CMD_WRITE_RED_RAM, CONFIG_SEQUENCE,
    RAM_X_COUNTER_START, RAM_Y_COUNTER_START, RESET_MS, SW_RESET_WAIT_MS, Ssd1681, UPDATE_FULL,
    UPDATE_LOAD_LUT, UPDATE_PARTIAL,
};

impl<SPI, DC, RST, BUSY, DELAY> Ssd1681<SPI, DC, RST, BUSY, DELAY>
where
    SPI: SpiDevice,
    DC: OutputPin,
    RST: OutputPin,
    BUSY: InputPin,
    DELAY: DelayNs,
{
    /// Pulses the hardware reset pin: low, wait, high, wait (panel datasheet
    /// p.31 step 2). This is also the only way out of deep sleep
    /// (SSD1681 p.23).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Pin`]`(`[`Pin::Reset`]`)` if driving the reset pin fails.
    ///
    /// # Cancellation
    ///
    /// A drop between `set_low` and `set_high` leaves RST low. Drive the pin high
    /// yourself, or call this again.
    pub async fn hardware_reset(&mut self) -> Result<(), SPI::Error> {
        self.rst.set_low().map_err(|_| Error::Pin(Pin::Reset))?;
        self.delay.delay_ms(RESET_MS).await;
        self.rst.set_high().map_err(|_| Error::Pin(Pin::Reset))?;
        self.delay.delay_ms(RESET_MS).await;
        Ok(())
    }

    /// Resets the controller and sends the panel's init sequence, including
    /// the white fill of both RAMs (panel datasheet p.31 steps 2 to 4).
    ///
    /// The RAM fill overwrites the "previous image" RAM. After a deep sleep
    /// that kept RAM, use [`wake`](Self::wake) instead.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] on SPI write failure, [`Error::Pin`] if driving
    /// RST/DC or reading BUSY fails, or [`Error::BusyTimeout`] if BUSY stays
    /// high past `Config::command_timeout_ms`.
    ///
    /// # Cancellation
    ///
    /// The reset, software reset, RAM fill and LUT load each start controller work
    /// that keeps BUSY high. A dropped call may leave one of them running. Wait for
    /// BUSY to go low (at most `Config::command_timeout_ms`), then call `init` again; it starts with a
    /// hardware reset. Whether a reset aborts running work is not stated in the
    /// datasheets.
    pub async fn init(&mut self) -> Result<(), SPI::Error> {
        self.reset_and_configure().await?;
        self.auto_fill_white().await?;
        self.load_lut().await
    }

    /// Resets the controller and sends the init sequence without touching RAM.
    ///
    /// Use after [`deep_sleep`](Self::deep_sleep) with
    /// [`DeepSleepMode::Mode1`] to keep the previous image. Whether a hardware
    /// reset itself leaves RAM intact is not stated in either datasheet.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] on SPI write failure, [`Error::Pin`] if driving
    /// RST/DC or reading BUSY fails, or [`Error::BusyTimeout`] if BUSY stays
    /// high past `Config::command_timeout_ms`.
    ///
    /// # Cancellation
    ///
    /// The reset, software reset and LUT load each start controller work that
    /// keeps BUSY high. A dropped call may leave one of them running. Wait for
    /// BUSY to go low (at most `Config::command_timeout_ms`), then call `wake`
    /// again; it starts with a hardware reset. Whether a reset aborts running
    /// work is not stated in the datasheets.
    pub async fn wake(&mut self) -> Result<(), SPI::Error> {
        self.reset_and_configure().await?;
        self.load_lut().await
    }

    /// Sets both RAMs to white and runs a full refresh.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] on SPI write failure, [`Error::Pin`] on DC/BUSY
    /// GPIO failure, or [`Error::BusyTimeout`] if a RAM fill or the full
    /// refresh exceeds its configured timeout.
    ///
    /// # Cancellation
    ///
    /// A drop during either RAM fill leaves the fill running (BUSY high); a drop
    /// after the refresh command leaves the refresh running. Wait for BUSY to go low:
    /// `Config::command_timeout_ms` for a fill, `Config::full_refresh_timeout_ms` for
    /// the refresh (typical 2 s). Then call `clear` again.
    pub async fn clear(&mut self) -> Result<(), SPI::Error> {
        self.auto_fill_white().await?;
        self.full_refresh().await
    }

    /// Writes a frame to the black/white RAM (`0x24`), the new image.
    ///
    /// Byte `y * 25 + x / 8` holds pixel `(x, y)` in bit `7 - x % 8`. A set
    /// bit is white, a clear bit is black (SSD1681 datasheet p.26, panel
    /// datasheet p.14).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] on SPI write failure, or
    /// [`Error::Pin`]`(`[`Pin::DataCommand`]`)` if driving D/C fails.
    pub async fn write_frame(&mut self, frame: &[u8; FRAME_LEN]) -> Result<(), SPI::Error> {
        self.write_ram(CMD_WRITE_BW_RAM, frame).await
    }

    /// Writes a frame to the `0x26` RAM, the "previous image" that a partial
    /// refresh compares against.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] on SPI write failure, or
    /// [`Error::Pin`]`(`[`Pin::DataCommand`]`)` if driving D/C fails.
    pub async fn write_previous_frame(
        &mut self,
        frame: &[u8; FRAME_LEN],
    ) -> Result<(), SPI::Error> {
        self.write_ram(CMD_WRITE_RED_RAM, frame).await
    }

    /// Refreshes the panel with the full waveform (about 2 s, flickers).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] on SPI write failure, [`Error::Pin`] on DC/BUSY
    /// GPIO failure, or [`Error::BusyTimeout`] if BUSY stays high past
    /// `Config::full_refresh_timeout_ms`.
    ///
    /// # Cancellation
    ///
    /// After the master activation command (`0x20`) the refresh runs on its own and
    /// BUSY stays high. A dropped call leaves it running, with the result not
    /// awaited. Wait for BUSY to go low, at most `Config::full_refresh_timeout_ms`
    /// (typical 2 s). A drop before `0x20` leaves only the border and update-mode
    /// commands sent; call `full_refresh` again.
    pub async fn full_refresh(&mut self) -> Result<(), SPI::Error> {
        self.refresh(
            BORDER_FULL,
            UPDATE_FULL,
            self.config.full_refresh_timeout_ms,
        )
        .await
    }

    /// Refreshes the panel with the partial waveform (about 0.26 s, no
    /// flicker).
    ///
    /// The new image must be in `0x24` and the image on the panel must be in
    /// `0x26`. After the refresh, write the new image to `0x26` as well
    /// ([`write_previous_frame`](Self::write_previous_frame)), or use
    /// [`display_partial`](Self::display_partial).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] on SPI write failure, [`Error::Pin`] on DC/BUSY
    /// GPIO failure, or [`Error::BusyTimeout`] if BUSY stays high past
    /// `Config::partial_refresh_timeout_ms`.
    ///
    /// # Cancellation
    ///
    /// After the master activation command (`0x20`) the refresh runs on its own and
    /// BUSY stays high. A dropped call leaves it running, with the result not
    /// awaited. Wait for BUSY to go low, at most `Config::partial_refresh_timeout_ms`
    /// (typical 0.26 s). The previous-image RAM is not updated; write it with
    /// `write_previous_frame` before the next partial refresh. A drop before `0x20`
    /// leaves only the border and update-mode commands sent; call `partial_refresh`
    /// again.
    pub async fn partial_refresh(&mut self) -> Result<(), SPI::Error> {
        self.refresh(
            BORDER_PARTIAL,
            UPDATE_PARTIAL,
            self.config.partial_refresh_timeout_ms,
        )
        .await
    }

    /// Writes `frame` to both RAMs and runs a full refresh. Afterwards a
    /// partial refresh has a valid previous image.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] on SPI write failure, [`Error::Pin`] on DC/BUSY
    /// GPIO failure, or [`Error::BusyTimeout`] if the refresh exceeds
    /// `Config::full_refresh_timeout_ms`.
    ///
    /// # Cancellation
    ///
    /// A drop during a RAM write leaves that RAM partly written. A drop after the
    /// refresh command leaves the refresh running; wait for BUSY to go low, at most
    /// `Config::full_refresh_timeout_ms`. Call `display_full` again.
    pub async fn display_full(&mut self, frame: &[u8; FRAME_LEN]) -> Result<(), SPI::Error> {
        self.write_frame(frame).await?;
        self.write_previous_frame(frame).await?;
        self.full_refresh().await
    }

    /// Writes `frame` as the new image, runs a partial refresh, then copies
    /// `frame` to the previous-image RAM for the next partial refresh.
    ///
    /// The panel datasheet recommends a full refresh after 5 consecutive
    /// partial refreshes (p.22, [`PARTIALS_BEFORE_FULL`](crate::PARTIALS_BEFORE_FULL)).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] on SPI write failure, [`Error::Pin`] on DC/BUSY
    /// GPIO failure, or [`Error::BusyTimeout`] if the refresh exceeds
    /// `Config::partial_refresh_timeout_ms`.
    ///
    /// # Cancellation
    ///
    /// A drop during the first RAM write leaves RAM `0x24` partly written. A drop
    /// after the refresh command leaves the refresh running; wait for BUSY to go low,
    /// at most `Config::partial_refresh_timeout_ms`. A drop before the final RAM write
    /// leaves the previous-image RAM `0x26` stale, so the next partial refresh would
    /// compare against the wrong image; call `write_previous_frame` with the same
    /// frame.
    pub async fn display_partial(&mut self, frame: &[u8; FRAME_LEN]) -> Result<(), SPI::Error> {
        self.write_frame(frame).await?;
        self.partial_refresh().await?;
        self.write_previous_frame(frame).await
    }

    /// Enters deep sleep (command `0x10`). BUSY stays high, so the driver does
    /// not wait. Leave with [`wake`](Self::wake) or [`init`](Self::init),
    /// which start with a hardware reset.
    ///
    /// Mode 1 retains RAM but RAM cannot be accessed; mode 2 does not retain
    /// RAM (SSD1681 datasheet p.36, panel datasheet p.21).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] on SPI write failure, or
    /// [`Error::Pin`]`(`[`Pin::DataCommand`]`)` if driving D/C fails.
    pub async fn deep_sleep(&mut self, mode: DeepSleepMode) -> Result<(), SPI::Error> {
        self.write_command(CMD_DEEP_SLEEP, &[mode.as_u8()]).await
    }

    /// Sends a raw command with its parameter or RAM data bytes.
    ///
    /// The command byte goes out with D/C low, the data (if any) with D/C
    /// high, as two SPI writes.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] on SPI write failure, or
    /// [`Error::Pin`]`(`[`Pin::DataCommand`]`)` if driving D/C fails.
    pub async fn write_command(&mut self, command: u8, data: &[u8]) -> Result<(), SPI::Error> {
        self.dc
            .set_low()
            .map_err(|_| Error::Pin(Pin::DataCommand))?;
        self.spi.write(&[command]).await.map_err(Error::Bus)?;
        if !data.is_empty() {
            self.dc
                .set_high()
                .map_err(|_| Error::Pin(Pin::DataCommand))?;
            self.spi.write(data).await.map_err(Error::Bus)?;
        }
        Ok(())
    }

    /// Waits until BUSY is low, polling every millisecond.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Pin`]`(`[`Pin::Busy`]`)` if reading BUSY fails, or
    /// [`Error::BusyTimeout`] after `timeout_ms`.
    pub async fn wait_until_idle(&mut self, timeout_ms: u32) -> Result<(), SPI::Error> {
        let mut waited_ms = 0;
        while self.busy.is_high().map_err(|_| Error::Pin(Pin::Busy))? {
            if waited_ms >= timeout_ms {
                return Err(Error::BusyTimeout);
            }
            self.delay.delay_ms(1).await;
            waited_ms += 1;
        }
        Ok(())
    }

    async fn reset_and_configure(&mut self) -> Result<(), SPI::Error> {
        self.hardware_reset().await?;
        self.wait_until_idle(self.config.command_timeout_ms).await?;
        self.write_command(CMD_SW_RESET, &[]).await?;
        self.delay.delay_ms(SW_RESET_WAIT_MS).await;
        self.wait_until_idle(self.config.command_timeout_ms).await?;
        for (command, data) in CONFIG_SEQUENCE {
            self.write_command(command, data).await?;
        }
        Ok(())
    }

    async fn auto_fill_white(&mut self) -> Result<(), SPI::Error> {
        for command in [CMD_AUTO_FILL_BW, CMD_AUTO_FILL_RED] {
            self.write_command(command, &[AUTO_FILL_WHITE]).await?;
            self.wait_until_idle(self.config.command_timeout_ms).await?;
        }
        Ok(())
    }

    async fn refresh(&mut self, border: u8, mode: u8, timeout_ms: u32) -> Result<(), SPI::Error> {
        self.write_command(CMD_BORDER, &[border]).await?;
        self.write_command(CMD_DISPLAY_UPDATE_2, &[mode]).await?;
        self.write_command(CMD_MASTER_ACTIVATION, &[]).await?;
        self.wait_until_idle(timeout_ms).await
    }

    async fn load_lut(&mut self) -> Result<(), SPI::Error> {
        self.write_command(CMD_DISPLAY_UPDATE_2, &[UPDATE_LOAD_LUT])
            .await?;
        self.write_command(CMD_MASTER_ACTIVATION, &[]).await?;
        self.wait_until_idle(self.config.command_timeout_ms).await
    }

    async fn write_ram(&mut self, command: u8, frame: &[u8; FRAME_LEN]) -> Result<(), SPI::Error> {
        self.write_command(CMD_RAM_X_COUNTER, &[RAM_X_COUNTER_START])
            .await?;
        self.write_command(CMD_RAM_Y_COUNTER, &RAM_Y_COUNTER_START)
            .await?;
        self.write_command(command, frame).await
    }
}
