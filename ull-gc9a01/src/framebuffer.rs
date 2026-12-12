use crate::types::{Area, FRAME_LEN};

/// RGB565 pixels for one [`Area`] of the display, in a caller-owned buffer,
/// laid out as the controller expects them: rows top to bottom, pixels left
/// to right, each pixel high byte first.
///
/// Coordinates are display coordinates, not offsets into the area, so the
/// same drawing code works for a full frame and for a strip. Pixels outside
/// the area are ignored. Drawing never touches the bus; send the buffer
/// with [`Gc9a01::flush`](crate::Gc9a01::flush).
///
/// A full frame needs [`FRAME_LEN`] (115 200) bytes. On small targets, draw
/// the frame as several strips that reuse one smaller buffer.
///
/// With the `graphics` feature it implements `embedded-graphics-core`'s
/// `DrawTarget<Color = Rgb565>`.
pub struct Framebuffer<'a> {
    buffer: &'a mut [u8],
    area: Area,
}

impl core::fmt::Debug for Framebuffer<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Framebuffer")
            .field("area", &self.area)
            .field("buffer_len", &self.buffer.len())
            .finish()
    }
}

impl<'a> Framebuffer<'a> {
    /// Uses `buffer` for `area`. Returns `None` unless the buffer holds
    /// exactly two bytes per pixel of the area.
    #[must_use]
    pub fn new(buffer: &'a mut [u8], area: Area) -> Option<Self> {
        (buffer.len() == area.pixel_count() * 2).then_some(Self { buffer, area })
    }

    /// Uses a full-frame buffer for the whole display without clearing the
    /// caller's bytes.
    #[must_use]
    pub fn full(buffer: &'a mut [u8; FRAME_LEN]) -> Self {
        Self {
            buffer,
            area: Area::FULL,
        }
    }

    /// The display area this buffer covers.
    #[must_use]
    pub const fn area(&self) -> Area {
        self.area
    }

    /// Moves the buffer to another area of the same size, for drawing the
    /// next strip. Returns `false` and keeps the old area when the sizes
    /// differ. The pixels are kept.
    #[must_use]
    pub fn set_area(&mut self, area: Area) -> bool {
        if area.pixel_count() != self.area.pixel_count() {
            return false;
        }
        self.area = area;
        true
    }

    /// The pixel bytes, ready for a Memory Write.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        self.buffer
    }

    /// Sets the pixel at display coordinates `(x, y)` if it lies in the
    /// area.
    pub fn set_pixel(&mut self, x: u16, y: u16, color: u16) {
        if let Some(index) = self.byte_index(x, y) {
            self.buffer[index..index + 2].copy_from_slice(&color.to_be_bytes());
        }
    }

    /// Returns the pixel at display coordinates `(x, y)`, or `None` outside
    /// the area.
    #[must_use]
    pub fn pixel(&self, x: u16, y: u16) -> Option<u16> {
        self.byte_index(x, y)
            .map(|index| u16::from_be_bytes([self.buffer[index], self.buffer[index + 1]]))
    }

    /// Fills the whole buffer with one colour.
    pub fn fill(&mut self, color: u16) {
        let bytes = color.to_be_bytes();
        for pixel in self.buffer.chunks_exact_mut(2) {
            pixel.copy_from_slice(&bytes);
        }
    }

    fn byte_index(&self, x: u16, y: u16) -> Option<usize> {
        if !self.area.contains(x, y) {
            return None;
        }
        let column = usize::from(x - self.area.x());
        let row = usize::from(y - self.area.y());
        Some((row * usize::from(self.area.width()) + column) * 2)
    }
}

#[cfg(feature = "graphics")]
mod graphics {
    use core::convert::Infallible;

    use embedded_graphics_core::Pixel;
    use embedded_graphics_core::draw_target::DrawTarget;
    use embedded_graphics_core::geometry::{Dimensions, Point, Size};
    use embedded_graphics_core::pixelcolor::Rgb565;
    use embedded_graphics_core::pixelcolor::raw::{RawData, RawU16};
    use embedded_graphics_core::primitives::Rectangle;

    use super::Framebuffer;

    fn raw(color: Rgb565) -> u16 {
        RawU16::from(color).into_inner()
    }

    /// The bounding box is the buffer's area in display coordinates, so a
    /// strip is not at the origin. That is why this implements `Dimensions`
    /// directly rather than `OriginDimensions`; for a full frame the box is
    /// `(0, 0)`, 240 x 240.
    impl Dimensions for Framebuffer<'_> {
        fn bounding_box(&self) -> Rectangle {
            let area = self.area();
            Rectangle::new(
                Point::new(i32::from(area.x()), i32::from(area.y())),
                Size::new(u32::from(area.width()), u32::from(area.height())),
            )
        }
    }

    impl DrawTarget for Framebuffer<'_> {
        type Color = Rgb565;
        type Error = Infallible;

        fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
        where
            I: IntoIterator<Item = Pixel<Self::Color>>,
        {
            for Pixel(point, color) in pixels {
                if let (Ok(x), Ok(y)) = (u16::try_from(point.x), u16::try_from(point.y)) {
                    self.set_pixel(x, y, raw(color));
                }
            }
            Ok(())
        }

        fn fill_solid(&mut self, area: &Rectangle, color: Self::Color) -> Result<(), Self::Error> {
            let clipped = area.intersection(&self.bounding_box());
            let Some(bottom_right) = clipped.bottom_right() else {
                return Ok(());
            };
            let bytes = raw(color).to_be_bytes();
            let fb_x = usize::from(self.area.x());
            let fb_y = usize::from(self.area.y());
            let stride = usize::from(self.area.width()) * 2;
            // `clipped` lies inside `self.bounding_box()`, so every coordinate
            // is >= fb_x / fb_y and fits within `self.buffer`.
            let col_start = clipped.top_left.x as usize - fb_x;
            let row_bytes = (bottom_right.x - clipped.top_left.x + 1) as usize * 2;
            let row_start = clipped.top_left.y as usize - fb_y;
            let row_count = (bottom_right.y - clipped.top_left.y + 1) as usize;
            let first_offset = row_start * stride + col_start * 2;

            for pixel in self.buffer[first_offset..first_offset + row_bytes].chunks_exact_mut(2) {
                pixel.copy_from_slice(&bytes);
            }
            for row in 1..row_count {
                self.buffer.copy_within(
                    first_offset..first_offset + row_bytes,
                    first_offset + row * stride,
                );
            }
            Ok(())
        }

        fn clear(&mut self, color: Self::Color) -> Result<(), Self::Error> {
            self.fill(raw(color));
            Ok(())
        }
    }
}
