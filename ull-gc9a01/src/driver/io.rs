use embedded_hal::digital::OutputPin;
use embedded_hal_async::delay::DelayNs;
use embedded_hal_async::spi::SpiDevice;

use crate::framebuffer::Framebuffer;
use crate::types::{Area, Error, Orientation, Pin, Result};

use super::{
    CHUNK_BYTES, CMD_CASET, CMD_DISPOFF, CMD_DISPON, CMD_INVOFF, CMD_INVON, CMD_MADCTL, CMD_RAMWR,
    CMD_RASET, CMD_SLPIN, CMD_SLPOUT, Gc9a01, INIT_SEQUENCE, RESET_LOW_MS, RESET_RECOVERY_MS,
    SLEEP_IN_MS, SLEEP_OUT_MS,
};

impl<SPI, DC, RST, DELAY, BL> Gc9a01<SPI, DC, RST, DELAY, BL>
where
    SPI: SpiDevice,
    DC: OutputPin,
    RST: OutputPin,
    DELAY: DelayNs,
    BL: OutputPin,
{
    /// Pulses the reset pin: low for 20 ms, then high and a 20 ms wait, as
    /// the module maker's `LCD_RESET`. After a reset the controller is in
    /// Sleep In with the display off and MADCTL, COLMOD and inversion at
    /// their reset values (datasheet pp.101, 107, 109, 128, 135).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Pin`]`(`[`Pin::Reset`]`)` if driving the reset pin fails.
    ///
    /// # Cancellation
    ///
    /// A drop between `set_low` and `set_high` leaves RST low and the controller
    /// held in reset. Drive the pin high yourself, or call this again.
    pub async fn hardware_reset(&mut self) -> Result<(), SPI::Error> {
        self.rst.set_low().map_err(|_| Error::Pin(Pin::Reset))?;
        self.delay.delay_ms(RESET_LOW_MS).await;
        self.rst.set_high().map_err(|_| Error::Pin(Pin::Reset))?;
        self.delay.delay_ms(RESET_RECOVERY_MS).await;
        Ok(())
    }

    /// Resets the controller, sends the module maker's init sequence with
    /// the [`Config`](crate::Config) applied, leaves sleep and turns the
    /// display on.
    ///
    /// Frame memory is not cleared: call [`clear`](Self::clear) before
    /// turning the backlight on to avoid showing noise.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] on SPI write failure, or [`Error::Pin`] if
    /// driving the reset or D/C pin fails.
    ///
    /// # Cancellation
    ///
    /// A drop during the reset leaves RST low (see
    /// [`hardware_reset`](Self::hardware_reset)). A drop during the 120 ms wait
    /// after Sleep Out leaves the controller waking up; it accepts commands 5 ms
    /// after Sleep Out (datasheet p.103) but must not get Sleep In within
    /// 120 ms. In every case call `init` again; it starts with a reset.
    pub async fn init(&mut self) -> Result<(), SPI::Error> {
        self.hardware_reset().await?;
        let madctl = [self.config.madctl()];
        for (command, data) in INIT_SEQUENCE {
            match command {
                CMD_MADCTL => self.write_command(CMD_MADCTL, &madctl).await?,
                CMD_INVON if !self.config.inverted => self.write_command(CMD_INVOFF, &[]).await?,
                _ => self.write_command(command, data).await?,
            }
        }
        self.sleep_out().await?;
        self.display_on().await
    }

    /// Sets the window that following pixel data fills: Column Address Set
    /// (`0x2A`) and Row Address Set (`0x2B`), both inclusive (datasheet
    /// pp.111, 113).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] on SPI write failure, or
    /// [`Error::Pin`]`(`[`Pin::DataCommand`]`)` if driving D/C fails.
    pub async fn set_address_window(&mut self, area: Area) -> Result<(), SPI::Error> {
        self.write_command(CMD_CASET, &area.caset_data()).await?;
        self.write_command(CMD_RASET, &area.raset_data()).await
    }

    /// Starts a Memory Write (`0x2C`) into the current window and streams
    /// RGB565 pixels, each sent high byte first (datasheet p.49, Figure 45).
    ///
    /// Pixels are packed into 512-byte chunks, one SPI write per chunk. The
    /// controller fills the window left to right, top to bottom, and wraps
    /// to the window start when more pixels than the window holds are sent.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] on SPI write failure, or
    /// [`Error::Pin`]`(`[`Pin::DataCommand`]`)` if driving D/C fails.
    pub async fn write_pixels<I>(&mut self, pixels: I) -> Result<(), SPI::Error>
    where
        I: IntoIterator<Item = u16>,
    {
        self.start_memory_write().await?;
        let mut chunk = [0u8; CHUNK_BYTES];
        let mut len = 0;
        for pixel in pixels {
            chunk[len..len + 2].copy_from_slice(&pixel.to_be_bytes());
            len += 2;
            if len == CHUNK_BYTES {
                self.spi.write(&chunk).await.map_err(Error::Bus)?;
                len = 0;
            }
        }
        if len > 0 {
            self.spi.write(&chunk[..len]).await.map_err(Error::Bus)?;
        }
        Ok(())
    }

    /// Starts a Memory Write (`0x2C`) into the current window and sends
    /// `bytes` as one SPI write.
    ///
    /// `bytes` should have an even length (two bytes per RGB565 pixel, high
    /// byte first). If `bytes` is empty, this method returns `Ok(())` without
    /// touching D/C or the SPI bus.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] on SPI write failure, or
    /// [`Error::Pin`]`(`[`Pin::DataCommand`]`)` if driving D/C fails.
    pub async fn write_pixel_bytes(&mut self, bytes: &[u8]) -> Result<(), SPI::Error> {
        if bytes.is_empty() {
            return Ok(());
        }
        self.start_memory_write().await?;
        self.spi.write(bytes).await.map_err(Error::Bus)
    }

    /// Sets the window to `area` and writes `pixels` into it.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] on SPI write failure, or
    /// [`Error::Pin`]`(`[`Pin::DataCommand`]`)` if driving D/C fails.
    pub async fn draw_pixels<I>(&mut self, area: Area, pixels: I) -> Result<(), SPI::Error>
    where
        I: IntoIterator<Item = u16>,
    {
        self.set_address_window(area).await?;
        self.write_pixels(pixels).await
    }

    /// Fills `area` with one RGB565 colour.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] on SPI write failure, or
    /// [`Error::Pin`]`(`[`Pin::DataCommand`]`)` if driving D/C fails.
    pub async fn fill_rect(&mut self, area: Area, color: u16) -> Result<(), SPI::Error> {
        self.set_address_window(area).await?;
        self.start_memory_write().await?;
        let color_bytes = color.to_be_bytes();
        let mut chunk = [0u8; CHUNK_BYTES];
        for pixel in chunk.chunks_exact_mut(2) {
            pixel.copy_from_slice(&color_bytes);
        }
        let mut remaining = area.pixel_count() * 2;
        while remaining > 0 {
            let len = remaining.min(CHUNK_BYTES);
            self.spi.write(&chunk[..len]).await.map_err(Error::Bus)?;
            remaining -= len;
        }
        Ok(())
    }

    /// Fills the whole 240 x 240 frame memory, corners included, with one
    /// RGB565 colour.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] on SPI write failure, or
    /// [`Error::Pin`]`(`[`Pin::DataCommand`]`)` if driving D/C fails.
    pub async fn clear(&mut self, color: u16) -> Result<(), SPI::Error> {
        self.fill_rect(Area::FULL, color).await
    }

    /// Writes one pixel at `(x, y)`. Coordinates outside the 240 x 240 frame
    /// are silently ignored without touching the bus.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] on SPI write failure, or
    /// [`Error::Pin`]`(`[`Pin::DataCommand`]`)` if driving D/C fails.
    pub async fn set_pixel(&mut self, x: u16, y: u16, color: u16) -> Result<(), SPI::Error> {
        let Some(area) = Area::new(x, y, 1, 1) else {
            return Ok(());
        };
        self.set_address_window(area).await?;
        self.write_pixel_bytes(&color.to_be_bytes()).await
    }

    /// Sends a [`Framebuffer`] to its area of the display, as one SPI write.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] on SPI write failure, or
    /// [`Error::Pin`]`(`[`Pin::DataCommand`]`)` if driving D/C fails.
    pub async fn flush(&mut self, framebuffer: &Framebuffer<'_>) -> Result<(), SPI::Error> {
        self.set_address_window(framebuffer.area()).await?;
        self.write_pixel_bytes(framebuffer.as_bytes()).await
    }

    /// Sets the rotation with Memory Access Control (`0x36`, datasheet
    /// p.127), keeping the configured colour order. Frame memory is not
    /// rewritten: the new direction applies to the next pixel writes.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] on SPI write failure, or
    /// [`Error::Pin`]`(`[`Pin::DataCommand`]`)` if driving D/C fails.
    pub async fn set_orientation(&mut self, orientation: Orientation) -> Result<(), SPI::Error> {
        let mut config = self.config;
        config.orientation = orientation;
        self.write_command(CMD_MADCTL, &[config.madctl()]).await?;
        self.config = config;
        Ok(())
    }

    /// Turns display inversion on (`0x21`) or off (`0x20`) (datasheet
    /// pp.107-108).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] on SPI write failure, or
    /// [`Error::Pin`]`(`[`Pin::DataCommand`]`)` if driving D/C fails.
    pub async fn set_inversion(&mut self, inverted: bool) -> Result<(), SPI::Error> {
        let command = if inverted { CMD_INVON } else { CMD_INVOFF };
        self.write_command(command, &[]).await?;
        self.config.inverted = inverted;
        Ok(())
    }

    /// Display ON (`0x29`, datasheet p.110): shows frame memory.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] on SPI write failure, or
    /// [`Error::Pin`]`(`[`Pin::DataCommand`]`)` if driving D/C fails.
    pub async fn display_on(&mut self) -> Result<(), SPI::Error> {
        self.write_command(CMD_DISPON, &[]).await
    }

    /// Display OFF (`0x28`, datasheet p.109): blank output, frame memory
    /// kept and still writable.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] on SPI write failure, or
    /// [`Error::Pin`]`(`[`Pin::DataCommand`]`)` if driving D/C fails.
    pub async fn display_off(&mut self) -> Result<(), SPI::Error> {
        self.write_command(CMD_DISPOFF, &[]).await
    }

    /// Enter Sleep Mode (`0x10`) and wait 120 ms, the time the controller
    /// takes to enter sleep (datasheet p.102). Frame memory is kept and still
    /// writable (p.101).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] on SPI write failure, or
    /// [`Error::Pin`]`(`[`Pin::DataCommand`]`)` if driving D/C fails.
    ///
    /// # Cancellation
    ///
    /// A drop during the wait leaves the controller entering sleep. Wait 120 ms
    /// from the command before [`sleep_out`](Self::sleep_out) (datasheet p.103).
    pub async fn sleep_in(&mut self) -> Result<(), SPI::Error> {
        self.write_command(CMD_SLPIN, &[]).await?;
        self.delay.delay_ms(SLEEP_IN_MS).await;
        Ok(())
    }

    /// Sleep Out (`0x11`) and wait 120 ms (datasheet p.103: 5 ms before the
    /// next command, 120 ms before Sleep In).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] on SPI write failure, or
    /// [`Error::Pin`]`(`[`Pin::DataCommand`]`)` if driving D/C fails.
    ///
    /// # Cancellation
    ///
    /// A drop during the wait leaves the controller waking up. Wait 5 ms from the
    /// command before the next command, and 120 ms before
    /// [`sleep_in`](Self::sleep_in) (datasheet p.103).
    pub async fn sleep_out(&mut self) -> Result<(), SPI::Error> {
        self.write_command(CMD_SLPOUT, &[]).await?;
        self.delay.delay_ms(SLEEP_OUT_MS).await;
        Ok(())
    }

    /// Drives the backlight pin: high for on. Does nothing without a
    /// backlight pin ([`NoBacklight`](crate::NoBacklight)).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Pin`]`(`[`Pin::Backlight`]`)` if driving the backlight
    /// pin fails.
    pub fn set_backlight(&mut self, on: bool) -> Result<(), SPI::Error> {
        let result = if on {
            self.backlight.set_high()
        } else {
            self.backlight.set_low()
        };
        result.map_err(|_| Error::Pin(Pin::Backlight))
    }

    /// Sends a raw command with its parameter bytes.
    ///
    /// The command byte goes out with D/C low, the parameters (if any) with
    /// D/C high, as two SPI writes.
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
            self.set_data_mode()?;
            self.spi.write(data).await.map_err(Error::Bus)?;
        }
        Ok(())
    }

    async fn start_memory_write(&mut self) -> Result<(), SPI::Error> {
        self.write_command(CMD_RAMWR, &[]).await?;
        self.set_data_mode()
    }

    fn set_data_mode(&mut self) -> Result<(), SPI::Error> {
        self.dc.set_high().map_err(|_| Error::Pin(Pin::DataCommand))
    }
}
