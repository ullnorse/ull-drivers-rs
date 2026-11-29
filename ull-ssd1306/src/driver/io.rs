use embedded_hal::digital::OutputPin;

use crate::size::DisplaySize;
use crate::types::{
    Config, DiagonalScroll, DisplayLine, DisplayOffset, Error, InitError, Orientation, PageRange,
    Result, Rotation, ScrollDirection, ScrollFrameInterval, SegmentRemap, VerticalScrollArea,
};

use super::{
    BufferedGraphicsMode, CONTROL_COMMAND, CONTROL_DATA, ComScanDirection, DrawArea,
    DriverStateChangeResult, RawMode, ScrollActive, ScrollInactive, ScrollRestoreRequired, Ssd1306,
    StateChangeError, diagonal_scroll_setup, horizontal_scroll_setup, init_prefix, init_suffix,
    map_init_error, orientation_commands, vertical_scroll_area_setup,
};

impl<DI, SIZE, MODE> Ssd1306<DI, SIZE, MODE, ScrollInactive>
where
    DI: embedded_hal_async::i2c::I2c<embedded_hal_async::i2c::SevenBitAddress>,
    SIZE: DisplaySize,
{
    /// Updates the display rotation.
    pub async fn set_rotation(&mut self, rotation: Rotation) -> Result<(), DI::Error> {
        self.set_orientation(rotation.into()).await
    }

    /// Updates the full display orientation.
    pub async fn set_orientation(&mut self, orientation: Orientation) -> Result<(), DI::Error> {
        self.apply_orientation(orientation).await?;
        self.config.orientation = orientation;
        Ok(())
    }

    /// Updates only the segment remap configuration.
    pub async fn set_segment_remap(
        &mut self,
        segment_remap: SegmentRemap,
    ) -> Result<(), DI::Error> {
        let mut orientation = self.config.orientation;
        orientation.segment_remap = segment_remap;
        self.set_orientation(orientation).await
    }

    /// Updates only the COM scan direction.
    pub async fn set_com_scan_direction(
        &mut self,
        com_scan_direction: ComScanDirection,
    ) -> Result<(), DI::Error> {
        let mut orientation = self.config.orientation;
        orientation.com_scan_direction = com_scan_direction;
        self.set_orientation(orientation).await
    }

    /// Initializes the controller using panel geometry defaults and the SSD1306
    /// datasheet/app-note default contrast (`0x7F`).
    ///
    /// # Cancellation
    ///
    /// A dropped call may have sent only some of the three init frames (power-up
    /// setup, orientation, power-dependent setup). The display is left partly
    /// configured and the driver's stored config is unchanged. Call `init` again.
    pub async fn init(&mut self) -> Result<(), DI::Error> {
        let config = Config {
            orientation: self.config.orientation,
            ..Config::default()
        };
        self.init_with_config(config).await
    }

    /// Pulses the hardware reset pin, waits the datasheet minimum delay, then
    /// initializes using panel geometry defaults and contrast `0x7F`.
    ///
    /// # Cancellation
    ///
    /// A drop between `set_low` and `set_high` leaves RES# asserted and the display
    /// in reset; drive the pin high yourself or call `init_with_reset` again. A drop
    /// after the pulse may have sent only some of the init frames; call `init_with_reset`
    /// again.
    pub async fn init_with_reset<RST, DELAY>(
        &mut self,
        reset: &mut RST,
        delay: &mut DELAY,
    ) -> core::result::Result<(), InitError<DI::Error, RST::Error>>
    where
        RST: OutputPin,
        DELAY: embedded_hal_async::delay::DelayNs,
    {
        let config = Config {
            orientation: self.config.orientation,
            ..Config::default()
        };
        self.init_with_config_and_reset(config, reset, delay).await
    }

    /// Initializes the controller with an explicit configuration.
    ///
    /// # Cancellation
    ///
    /// A dropped call may have sent only some of the three init frames (power-up
    /// setup, orientation, power-dependent setup). The display is left partly
    /// configured and the driver's stored config is unchanged. Call `init_with_config`
    /// again.
    pub async fn init_with_config(&mut self, config: Config) -> Result<(), DI::Error> {
        self.send_commands(&init_prefix::<SIZE>(config)).await?;
        self.apply_orientation(config.orientation).await?;
        self.send_commands(&init_suffix::<SIZE>(config)).await?;
        self.config = config;
        Ok(())
    }

    /// Pulses the hardware reset pin, waits the datasheet minimum delay, then
    /// initializes the controller with an explicit configuration.
    ///
    /// # Cancellation
    ///
    /// A drop between `set_low` and `set_high` leaves RES# asserted and the display
    /// in reset; drive the pin high yourself or call `init_with_config_and_reset` again. A drop
    /// after the pulse may have sent only some of the init frames; call `init_with_config_and_reset`
    /// again.
    pub async fn init_with_config_and_reset<RST, DELAY>(
        &mut self,
        config: Config,
        reset: &mut RST,
        delay: &mut DELAY,
    ) -> core::result::Result<(), InitError<DI::Error, RST::Error>>
    where
        RST: OutputPin,
        DELAY: embedded_hal_async::delay::DelayNs,
    {
        reset.set_low().map_err(InitError::ResetPin)?;
        delay.delay_us(3).await;
        reset.set_high().map_err(InitError::ResetPin)?;
        delay.delay_us(3).await;
        self.init_with_config(config).await.map_err(map_init_error)
    }

    /// Configures a hardware horizontal scroll operation.
    pub async fn configure_horizontal_scroll(
        &mut self,
        direction: ScrollDirection,
        pages: PageRange<SIZE>,
        interval: ScrollFrameInterval,
    ) -> Result<(), DI::Error> {
        self.send_command(0x2E).await?;
        self.send_commands(&horizontal_scroll_setup(direction, pages, interval))
            .await
    }

    /// Programs the vertical scroll area used by continuous diagonal scrolling.
    pub async fn set_vertical_scroll_area(
        &mut self,
        area: VerticalScrollArea<SIZE>,
    ) -> Result<(), DI::Error> {
        self.send_command(0x2E).await?;
        self.set_vertical_scroll_area_inner(area).await
    }

    /// Configures a hardware diagonal scroll operation, including the vertical scroll area.
    pub async fn configure_diagonal_scroll(
        &mut self,
        direction: ScrollDirection,
        pages: PageRange<SIZE>,
        interval: ScrollFrameInterval,
        scroll: DiagonalScroll<SIZE>,
    ) -> Result<(), DI::Error> {
        self.send_command(0x2E).await?;
        self.set_vertical_scroll_area_inner(scroll.area()).await?;
        self.send_commands(&diagonal_scroll_setup(direction, pages, interval, scroll))
            .await
    }

    /// Activates the previously configured hardware scroll operation.
    ///
    /// # Cancellation
    ///
    /// The driver is consumed. A drop after the write leaves the display scrolling
    /// with no driver to stop it. Build a new driver on the bus, send `stop_scroll`'s
    /// command (`0x2E`) with `write_command`, then rewrite display RAM.
    pub async fn start_scroll(
        mut self,
    ) -> DriverStateChangeResult<DI, SIZE, MODE, ScrollInactive, ScrollActive, DI::Error> {
        if let Err(error) = self.send_command(0x2F).await {
            return Err(StateChangeError::new(self, error));
        }

        Ok(self.into_scroll_state())
    }
}

impl<DI, SIZE> Ssd1306<DI, SIZE, RawMode, ScrollInactive>
where
    DI: embedded_hal_async::i2c::I2c<embedded_hal_async::i2c::SevenBitAddress>,
    SIZE: DisplaySize,
{
    /// Sends a single raw SSD1306 command byte.
    pub async fn write_command(&mut self, command: u8) -> Result<(), DI::Error> {
        self.send_commands(&[command]).await
    }

    /// Sends one or more raw SSD1306 command bytes.
    pub async fn write_commands(&mut self, commands: &[u8]) -> Result<(), DI::Error> {
        self.send_commands(commands).await
    }

    /// Sends raw display RAM bytes using the current controller addressing mode.
    pub async fn write_data(&mut self, data: &[u8]) -> Result<(), DI::Error> {
        self.send_data(data).await
    }
}

impl<DI, SIZE, SCROLL> Ssd1306<DI, SIZE, BufferedGraphicsMode<SIZE>, SCROLL>
where
    DI: embedded_hal_async::i2c::I2c<embedded_hal_async::i2c::SevenBitAddress>,
    SIZE: DisplaySize,
{
    async fn flush_buffer_area(&mut self, area: DrawArea) -> Result<(), DI::Error> {
        self.set_horizontal_addressing_mode().await?;
        self.set_draw_area(area).await?;

        let address = self.address;
        let i2c = &mut self.i2c;
        let buffer = self.mode.buffer.as_ref();

        if let Some(range) = area.contiguous_range::<SIZE>() {
            return send_frame(i2c, address, CONTROL_DATA, &buffer[range]).await;
        }

        let page_width = usize::from(SIZE::WIDTH);
        let (start_column, end_column) = area.column_range();

        for page in area.start_page..=area.end_page {
            let page_offset = usize::from(page) * page_width;
            send_frame(
                i2c,
                address,
                CONTROL_DATA,
                &buffer[page_offset + start_column..page_offset + end_column],
            )
            .await?;
        }

        Ok(())
    }
}

impl<DI, SIZE> Ssd1306<DI, SIZE, BufferedGraphicsMode<SIZE>, ScrollInactive>
where
    DI: embedded_hal_async::i2c::I2c<embedded_hal_async::i2c::SevenBitAddress>,
    SIZE: DisplaySize,
{
    /// Uploads the full framebuffer to display RAM.
    ///
    /// # Cancellation
    ///
    /// A drop may leave part of the frame in display RAM. Call `flush` again.
    pub async fn flush(&mut self) -> Result<(), DI::Error> {
        self.flush_buffer_area(DrawArea::full::<SIZE>()).await
    }

    /// Uploads a framebuffer sub-area to display RAM.
    ///
    /// SSD1306 RAM is page-oriented, so the vertical range is rounded out to the
    /// affected 8-pixel pages.
    ///
    /// # Cancellation
    ///
    /// A drop may leave part of the area in display RAM. Call `flush_area` again with
    /// the same area.
    pub async fn flush_area(
        &mut self,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    ) -> Result<(), DI::Error> {
        let Some(area) = DrawArea::clipped::<SIZE>(x, y, width, height) else {
            return Ok(());
        };

        self.flush_buffer_area(area).await
    }
}

impl<DI, SIZE> Ssd1306<DI, SIZE, BufferedGraphicsMode<SIZE>, ScrollRestoreRequired>
where
    DI: embedded_hal_async::i2c::I2c<embedded_hal_async::i2c::SevenBitAddress>,
    SIZE: DisplaySize,
{
    /// Rewrites the framebuffer after stopping hardware scroll, then returns to the inactive state.
    ///
    /// # Cancellation
    ///
    /// The driver is consumed. A drop leaves scrolling stopped and display RAM
    /// partly rewritten. Build a new driver and flush the whole framebuffer.
    pub async fn restore_display(
        mut self,
    ) -> DriverStateChangeResult<
        DI,
        SIZE,
        BufferedGraphicsMode<SIZE>,
        ScrollRestoreRequired,
        ScrollInactive,
        DI::Error,
    > {
        if let Err(error) = self.flush_buffer_area(DrawArea::full::<SIZE>()).await {
            return Err(StateChangeError::new(self, error));
        }

        Ok(self.into_scroll_state())
    }
}

impl<DI, SIZE, MODE> Ssd1306<DI, SIZE, MODE, ScrollActive>
where
    DI: embedded_hal_async::i2c::I2c<embedded_hal_async::i2c::SevenBitAddress>,
    SIZE: DisplaySize,
{
    /// Deactivates hardware scrolling and enters a state that requires a RAM rewrite.
    ///
    /// # Cancellation
    ///
    /// The driver is consumed. A drop after the write leaves scrolling stopped, but
    /// RAM must be rewritten before normal updates (see the README design notes).
    /// Build a new driver, then flush the whole framebuffer.
    pub async fn stop_scroll(
        mut self,
    ) -> DriverStateChangeResult<DI, SIZE, MODE, ScrollActive, ScrollRestoreRequired, DI::Error>
    {
        if let Err(error) = self.send_command(0x2E).await {
            return Err(StateChangeError::new(self, error));
        }

        Ok(self.into_scroll_state())
    }
}

impl<DI, SIZE, MODE, SCROLL> Ssd1306<DI, SIZE, MODE, SCROLL>
where
    DI: embedded_hal_async::i2c::I2c<embedded_hal_async::i2c::SevenBitAddress>,
    SIZE: DisplaySize,
{
    /// Enables or disables display output.
    pub async fn set_display_on(&mut self, on: bool) -> Result<(), DI::Error> {
        self.send_command(if on { 0xAF } else { 0xAE }).await
    }

    /// Enables or disables the entire display output, ignoring GDDRAM while enabled.
    pub async fn set_entire_display_on(&mut self, enabled: bool) -> Result<(), DI::Error> {
        self.send_command(if enabled { 0xA5 } else { 0xA4 }).await
    }

    /// Enables or disables display inversion.
    pub async fn set_invert(&mut self, inverted: bool) -> Result<(), DI::Error> {
        self.send_command(if inverted { 0xA7 } else { 0xA6 }).await
    }

    /// Sets display contrast.
    pub async fn set_contrast(&mut self, contrast: u8) -> Result<(), DI::Error> {
        self.send_commands(&[0x81, contrast]).await
    }

    /// Sets the display start line within the configured panel line range (`40h..=7Fh`).
    pub async fn set_display_start_line(
        &mut self,
        line: DisplayLine<SIZE>,
    ) -> Result<(), DI::Error> {
        self.send_command(0x40 | line.as_u8()).await
    }

    /// Sets the vertical display offset (`D3h`).
    pub async fn set_display_offset(&mut self, offset: DisplayOffset) -> Result<(), DI::Error> {
        self.send_commands(&[0xD3, offset.as_u8()]).await
    }

    async fn send_command(&mut self, command: u8) -> Result<(), DI::Error> {
        self.send_commands(&[command]).await
    }

    async fn send_commands(&mut self, commands: &[u8]) -> Result<(), DI::Error> {
        send_frame(&mut self.i2c, self.address, CONTROL_COMMAND, commands).await
    }

    async fn send_data(&mut self, data: &[u8]) -> Result<(), DI::Error> {
        send_frame(&mut self.i2c, self.address, CONTROL_DATA, data).await
    }

    async fn apply_orientation(&mut self, orientation: Orientation) -> Result<(), DI::Error> {
        self.send_commands(&orientation_commands(orientation)).await
    }

    async fn set_horizontal_addressing_mode(&mut self) -> Result<(), DI::Error> {
        self.send_commands(&[0x20, 0x00]).await
    }

    async fn set_draw_area(&mut self, area: DrawArea) -> Result<(), DI::Error> {
        self.send_commands(&area.commands()).await
    }

    async fn set_vertical_scroll_area_inner(
        &mut self,
        area: VerticalScrollArea<SIZE>,
    ) -> Result<(), DI::Error> {
        self.send_commands(&vertical_scroll_area_setup(area)).await
    }
}

async fn send_frame<I2C>(
    i2c: &mut I2C,
    address: u8,
    control: u8,
    bytes: &[u8],
) -> Result<(), I2C::Error>
where
    I2C: embedded_hal_async::i2c::I2c<embedded_hal_async::i2c::SevenBitAddress>,
{
    if bytes.is_empty() {
        return Ok(());
    }

    // Adjacent write operations go out back to back with no restart, so the
    // control byte and payload form one I2C write without a copy.
    i2c.transaction(
        address,
        &mut [
            embedded_hal_async::i2c::Operation::Write(&[control]),
            embedded_hal_async::i2c::Operation::Write(bytes),
        ],
    )
    .await
    .map_err(Error::Bus)
}
