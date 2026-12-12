use crate::types::{BYTES_PER_ROW, Color, FRAME_LEN, HEIGHT, Orientation, WIDTH};

/// 1-bit 200 x 200 e-paper frame in a caller-owned `[u8; FRAME_LEN]` buffer,
/// laid out as the SSD1681 expects with data entry mode `0x03`: rows top to
/// bottom, 25 bytes per row left to right, leftmost pixel in bit 7.
///
/// A set bit (`1`) is [`Color::White`] (light paper) and a clear bit (`0`) is
/// [`Color::Black`] (dark ink). Drawing never touches the SPI bus; pass
/// [`as_bytes`](Self::as_bytes) to [`Ssd1681::display_full`](crate::Ssd1681::display_full),
/// [`Ssd1681::display_partial`](crate::Ssd1681::display_partial), or
/// [`Ssd1681::write_frame`](crate::Ssd1681::write_frame).
///
/// With the `graphics` Cargo feature enabled, `Framebuffer` implements
/// `embedded-graphics-core`'s `OriginDimensions` and
/// `DrawTarget<Color = BinaryColor>`, where **`BinaryColor::On` draws
/// [`Color::Black`] ink (bit `0`)** and **`BinaryColor::Off` draws
/// [`Color::White`] paper (bit `1`)**.
///
/// # Examples
///
/// ```
/// use ull_ssd1681::{Color, FRAME_LEN, Framebuffer, Orientation};
///
/// let mut storage = [0u8; FRAME_LEN];
/// let mut fb = Framebuffer::new(&mut storage).with_orientation(Orientation::Rotate0);
/// fb.clear(Color::White);
/// fb.set_pixel(0, 0, Color::Black);
///
/// assert_eq!(fb.pixel(0, 0), Some(Color::Black));
/// assert_eq!(fb.pixel(1, 0), Some(Color::White));
/// assert_eq!(fb.as_bytes()[0], 0x7F);
/// ```
pub struct Framebuffer<'a> {
    buffer: &'a mut [u8; FRAME_LEN],
    orientation: Orientation,
}

impl core::fmt::Debug for Framebuffer<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Framebuffer")
            .field("orientation", &self.orientation)
            .field("buffer_len", &self.buffer.len())
            .finish()
    }
}

impl<'a> Framebuffer<'a> {
    /// Wraps `buffer` with [`Orientation::Rotate0`] without clearing or
    /// modifying the caller's bytes.
    ///
    /// Call [`clear`](Self::clear) before drawing if `buffer` has not already
    /// been initialized.
    #[must_use]
    pub fn new(buffer: &'a mut [u8; FRAME_LEN]) -> Self {
        Self {
            buffer,
            orientation: Orientation::Rotate0,
        }
    }

    /// Returns this framebuffer with `orientation` selected for subsequent
    /// [`set_pixel`](Self::set_pixel) and [`pixel`](Self::pixel) calls.
    #[must_use]
    pub fn with_orientation(mut self, orientation: Orientation) -> Self {
        self.orientation = orientation;
        self
    }

    /// Returns the active drawing orientation.
    #[must_use]
    pub const fn orientation(&self) -> Orientation {
        self.orientation
    }

    /// Updates the drawing orientation without modifying existing buffer bytes.
    pub fn set_orientation(&mut self, orientation: Orientation) {
        self.orientation = orientation;
    }

    /// Fills the entire 200 x 200 buffer with `color` (`0xFF` for
    /// [`Color::White`], `0x00` for [`Color::Black`]).
    pub fn clear(&mut self, color: Color) {
        let fill = match color {
            Color::White => 0xFF,
            Color::Black => 0x00,
        };
        self.buffer.fill(fill);
    }

    /// Sets pixel `(x, y)` in the current [`Orientation`]. Coordinates outside
    /// `0..200` are silently ignored.
    pub fn set_pixel(&mut self, x: u16, y: u16, color: Color) {
        let Some((byte, mask)) = self.locate(x, y) else {
            return;
        };
        match color {
            Color::White => self.buffer[byte] |= mask,
            Color::Black => self.buffer[byte] &= !mask,
        }
    }

    /// Returns the colour of pixel `(x, y)` in the current [`Orientation`], or
    /// `None` if `(x, y)` lies outside `0..200`.
    #[must_use]
    pub fn pixel(&self, x: u16, y: u16) -> Option<Color> {
        let (byte, mask) = self.locate(x, y)?;
        if self.buffer[byte] & mask != 0 {
            Some(Color::White)
        } else {
            Some(Color::Black)
        }
    }

    /// Returns the underlying 5,000-byte RAM buffer ready for
    /// [`Ssd1681::write_frame`](crate::Ssd1681::write_frame),
    /// [`Ssd1681::display_full`](crate::Ssd1681::display_full), or
    /// [`Ssd1681::display_partial`](crate::Ssd1681::display_partial).
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; FRAME_LEN] {
        self.buffer
    }

    /// Returns mutable access to the underlying 5,000-byte RAM buffer.
    #[must_use]
    pub fn as_bytes_mut(&mut self) -> &mut [u8; FRAME_LEN] {
        self.buffer
    }

    const fn locate(&self, x: u16, y: u16) -> Option<(usize, u8)> {
        let x = x as usize;
        let y = y as usize;
        if x >= WIDTH || y >= HEIGHT {
            return None;
        }
        let (px, py) = match self.orientation {
            Orientation::Rotate0 => (x, y),
            Orientation::Rotate90 => (HEIGHT - 1 - y, x),
            Orientation::Rotate180 => (WIDTH - 1 - x, HEIGHT - 1 - y),
            Orientation::Rotate270 => (y, WIDTH - 1 - x),
        };
        let byte = py * BYTES_PER_ROW + (px / 8);
        let mask = 0x80 >> (px & 7);
        Some((byte, mask))
    }
}

#[cfg(feature = "graphics")]
mod graphics {
    use core::convert::Infallible;

    use embedded_graphics_core::Pixel;
    use embedded_graphics_core::draw_target::DrawTarget;
    use embedded_graphics_core::geometry::{OriginDimensions, Size};
    use embedded_graphics_core::pixelcolor::BinaryColor;

    use super::Framebuffer;
    use crate::types::{Color, HEIGHT, WIDTH};

    const fn map_binary(color: BinaryColor) -> Color {
        match color {
            BinaryColor::On => Color::Black,
            BinaryColor::Off => Color::White,
        }
    }

    impl OriginDimensions for Framebuffer<'_> {
        fn size(&self) -> Size {
            Size::new(WIDTH as u32, HEIGHT as u32)
        }
    }

    /// E-paper polarity: [`BinaryColor::On`] draws [`Color::Black`] ink
    /// (RAM bit `0`) and [`BinaryColor::Off`] draws [`Color::White`] paper
    /// background (RAM bit `1`), the opposite bit polarity of an emissive OLED
    /// such as `ull-ssd1306`.
    impl DrawTarget for Framebuffer<'_> {
        type Color = BinaryColor;
        type Error = Infallible;

        fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
        where
            I: IntoIterator<Item = Pixel<Self::Color>>,
        {
            for Pixel(point, color) in pixels {
                if let (Ok(x), Ok(y)) = (u16::try_from(point.x), u16::try_from(point.y)) {
                    self.set_pixel(x, y, map_binary(color));
                }
            }
            Ok(())
        }

        fn clear(&mut self, color: Self::Color) -> Result<(), Self::Error> {
            self.clear(map_binary(color));
            Ok(())
        }
    }
}
