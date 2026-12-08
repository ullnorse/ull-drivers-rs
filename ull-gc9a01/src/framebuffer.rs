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
#[derive(Debug)]
pub struct Framebuffer<'a> {
    buffer: &'a mut [u8],
    area: Area,
}

impl<'a> Framebuffer<'a> {
    /// Uses `buffer` for `area`. Returns `None` unless the buffer holds
    /// exactly two bytes per pixel of the area.
    #[must_use]
    pub fn new(buffer: &'a mut [u8], area: Area) -> Option<Self> {
        (buffer.len() == area.pixel_count() * 2).then_some(Self { buffer, area })
    }

    /// Uses a full-frame buffer for the whole display.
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
            let area = area.intersection(&self.bounding_box());
            let Some(bottom_right) = area.bottom_right() else {
                return Ok(());
            };
            let color = raw(color);
            // The intersection lies inside the buffer's area, so every
            // coordinate fits in u16.
            for y in area.top_left.y..=bottom_right.y {
                for x in area.top_left.x..=bottom_right.x {
                    self.set_pixel(x as u16, y as u16, color);
                }
            }
            Ok(())
        }

        fn clear(&mut self, color: Self::Color) -> Result<(), Self::Error> {
            self.fill(raw(color));
            Ok(())
        }
    }
}
