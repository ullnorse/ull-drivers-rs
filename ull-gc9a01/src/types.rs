// Datasheet: GalaxyCore GC9A01 Datasheet V1.0 Preliminary (LCD-DST-3014,
// REV 1.0, 2019-07-02), the copy linked from the module maker's page
// (lcdwiki MSP1281). Page numbers are the "N / 192" page footers.

/// Driver result type.
pub type Result<T, E> = core::result::Result<T, Error<E>>;

/// Display width in pixels (datasheet p.7: resolution 240xRGB x 240).
pub const WIDTH: u16 = 240;

/// Display height in pixels.
pub const HEIGHT: u16 = 240;

/// Number of pixels in a full frame.
pub const PIXEL_COUNT: usize = WIDTH as usize * HEIGHT as usize;

/// Bytes in a full RGB565 frame: two bytes per pixel.
pub const FRAME_LEN: usize = PIXEL_COUNT * 2;

/// Rectangle on the display, in pixels.
///
/// Coordinates are those of the current [`Orientation`]. The display is
/// square, so every orientation has the same bounds.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Area {
    x: u16,
    y: u16,
    width: u16,
    height: u16,
}

impl Area {
    /// The whole 240 x 240 frame.
    pub const FULL: Self = Self {
        x: 0,
        y: 0,
        width: WIDTH,
        height: HEIGHT,
    };

    /// Creates an area. Returns `None` when it is empty or does not fit in
    /// the 240 x 240 frame.
    ///
    /// # Examples
    ///
    /// ```
    /// use ull_gc9a01::Area;
    ///
    /// let strip = Area::new(0, 120, 240, 20).unwrap();
    /// assert_eq!((strip.x_end(), strip.y_end()), (239, 139));
    /// assert_eq!(strip.pixel_count(), 4_800);
    /// assert!(Area::new(200, 0, 41, 10).is_none());
    /// ```
    #[must_use]
    pub const fn new(x: u16, y: u16, width: u16, height: u16) -> Option<Self> {
        if width == 0
            || height == 0
            || x >= WIDTH
            || y >= HEIGHT
            || width > WIDTH - x
            || height > HEIGHT - y
        {
            return None;
        }
        Some(Self {
            x,
            y,
            width,
            height,
        })
    }

    /// Left column.
    #[must_use]
    pub const fn x(self) -> u16 {
        self.x
    }

    /// Top row.
    #[must_use]
    pub const fn y(self) -> u16 {
        self.y
    }

    /// Width in pixels.
    #[must_use]
    pub const fn width(self) -> u16 {
        self.width
    }

    /// Height in pixels.
    #[must_use]
    pub const fn height(self) -> u16 {
        self.height
    }

    /// Last column, inclusive (the CASET end column).
    #[must_use]
    pub const fn x_end(self) -> u16 {
        self.x + self.width - 1
    }

    /// Last row, inclusive (the RASET end row).
    #[must_use]
    pub const fn y_end(self) -> u16 {
        self.y + self.height - 1
    }

    /// Number of pixels in the area.
    #[must_use]
    pub const fn pixel_count(self) -> usize {
        self.width as usize * self.height as usize
    }

    /// Returns true when `(x, y)` lies inside the area.
    #[must_use]
    pub const fn contains(self, x: u16, y: u16) -> bool {
        x >= self.x && x <= self.x_end() && y >= self.y && y <= self.y_end()
    }

    /// Parameter bytes of Column Address Set (`0x2A`): start column high,
    /// low, end column high, low (datasheet p.111).
    #[must_use]
    pub const fn caset_data(self) -> [u8; 4] {
        range_bytes(self.x, self.x_end())
    }

    /// Parameter bytes of Row Address Set (`0x2B`): start row high, low, end
    /// row high, low (datasheet p.113).
    #[must_use]
    pub const fn raset_data(self) -> [u8; 4] {
        range_bytes(self.y, self.y_end())
    }
}

const fn range_bytes(start: u16, end: u16) -> [u8; 4] {
    let [start_high, start_low] = start.to_be_bytes();
    let [end_high, end_low] = end.to_be_bytes();
    [start_high, start_low, end_high, end_low]
}

/// Display rotation, set with Memory Access Control (`0x36`).
///
/// The angles are clockwise, as in the module maker's sample code
/// (`LCD_direction` in the lcdwiki MSP1281 V1.0 demo, `lcd.c`), which uses
/// the same MADCTL bits. Which physical edge is "up" depends on how the
/// module is mounted.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Orientation {
    /// No rotation: MY = 0, MX = 0, MV = 0.
    #[default]
    Rotate0,
    /// 90 degrees: MX = 1, MV = 1.
    Rotate90,
    /// 180 degrees: MY = 1, MX = 1.
    Rotate180,
    /// 270 degrees: MY = 1, MV = 1.
    Rotate270,
}

/// Order of the colour filter on the panel, the MADCTL BGR bit
/// (datasheet p.127: 0 = RGB, 1 = BGR colour filter panel).
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum ColorOrder {
    /// BGR = 0.
    Rgb,
    /// BGR = 1, the value of the module maker's init code.
    #[default]
    Bgr,
}

/// MADCTL bit MY, row address order (datasheet p.127).
const MADCTL_MY: u8 = 0x80;
/// MADCTL bit MX, column address order.
const MADCTL_MX: u8 = 0x40;
/// MADCTL bit MV, row/column exchange.
const MADCTL_MV: u8 = 0x20;
/// MADCTL bit BGR, colour filter order.
const MADCTL_BGR: u8 = 0x08;

/// Returns the Memory Access Control (`0x36`) parameter for a rotation and
/// colour order (datasheet p.127; values match the module maker's
/// `LCD_direction`: `0x08`, `0x68`, `0xC8`, `0xA8` with BGR).
#[must_use]
pub const fn madctl(orientation: Orientation, color_order: ColorOrder) -> u8 {
    let rotation = match orientation {
        Orientation::Rotate0 => 0,
        Orientation::Rotate90 => MADCTL_MX | MADCTL_MV,
        Orientation::Rotate180 => MADCTL_MY | MADCTL_MX,
        Orientation::Rotate270 => MADCTL_MY | MADCTL_MV,
    };
    match color_order {
        ColorOrder::Rgb => rotation,
        ColorOrder::Bgr => rotation | MADCTL_BGR,
    }
}

/// Settings applied by `init`.
///
/// The default reproduces the module maker's init code: no rotation, BGR,
/// inversion on.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Config {
    /// Rotation.
    pub orientation: Orientation,
    /// Colour filter order.
    pub color_order: ColorOrder,
    /// Display inversion. The module maker's init sends Display Inversion ON
    /// (`0x21`): the IPS panel shows correct colours with inversion on.
    pub inverted: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl Config {
    /// Default configuration matching the module maker's init sequence.
    pub const DEFAULT: Self = Self {
        orientation: Orientation::Rotate0,
        color_order: ColorOrder::Bgr,
        inverted: true,
    };

    /// The MADCTL parameter for this configuration.
    #[must_use]
    pub const fn madctl(&self) -> u8 {
        madctl(self.orientation, self.color_order)
    }
}

/// Packs 8-bit red, green and blue into an RGB565 pixel (R in bits 15..11,
/// G in bits 10..5, B in bits 4..0; datasheet p.49, Figure 45).
#[must_use]
pub const fn rgb565(red: u8, green: u8, blue: u8) -> u16 {
    ((red as u16 >> 3) << 11) | ((green as u16 >> 2) << 5) | (blue as u16 >> 3)
}

/// Twice the panel radius, squared: the visible circle has diameter 240.
const DIAMETER_SQUARED: u32 = WIDTH as u32 * WIDTH as u32;

/// Returns true when pixel `(x, y)` lies on the round glass.
///
/// The panel is a 240 px circle inscribed in the square frame memory; corner
/// pixels exist in RAM but are not visible. A pixel counts as visible when
/// its centre is inside the circle of diameter 240 around the frame centre
/// `(119.5, 119.5)`. The test is exact integer arithmetic.
#[must_use]
pub const fn is_visible(x: u16, y: u16) -> bool {
    if x >= WIDTH || y >= HEIGHT {
        return false;
    }
    let dx = doubled_offset(x);
    let dy = doubled_offset(y);
    dx * dx + dy * dy <= DIAMETER_SQUARED
}

/// `|2 * v - 239|`: twice the distance of a pixel centre from the centre line.
const fn doubled_offset(v: u16) -> u32 {
    (2 * v as i32 - (WIDTH as i32 - 1)).unsigned_abs()
}

/// Visible columns of row `y`, as an inclusive `(first, last)` range.
///
/// Returns `None` when `y` is outside the frame. Every row of the frame has
/// at least two visible pixels. Use it to skip invisible corners when
/// filling rows.
///
/// # Examples
///
/// ```
/// use ull_gc9a01::{is_visible, visible_span};
///
/// assert!(!is_visible(0, 0));
/// assert!(is_visible(120, 120));
/// assert_eq!(visible_span(0), Some((109, 130)));
/// assert_eq!(visible_span(120), Some((0, 239)));
/// ```
#[must_use]
pub const fn visible_span(y: u16) -> Option<(u16, u16)> {
    if y >= HEIGHT {
        return None;
    }
    let dy = doubled_offset(y);
    let remaining = DIAMETER_SQUARED - dy * dy;
    // The largest odd dx with dx^2 <= remaining: pixel offsets from the
    // centre line are always odd because the width is even.
    let root = remaining.isqrt();
    let dx = if root % 2 == 1 { root } else { root - 1 };
    let first = ((WIDTH as u32 - 1 - dx) / 2) as u16;
    Some((first, WIDTH - 1 - first))
}

/// Pin that failed.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum Pin {
    /// Data/command select pin.
    DataCommand,
    /// Reset pin.
    Reset,
    /// Backlight pin.
    Backlight,
}

/// Errors returned by the driver.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum Error<BusError> {
    /// SPI transport error.
    Bus(BusError),
    /// A GPIO pin returned an error.
    Pin(Pin),
}

impl<BusError> core::fmt::Display for Error<BusError>
where
    BusError: core::fmt::Debug,
{
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Bus(error) => write!(f, "display bus error: {error:?}"),
            Self::Pin(pin) => write!(f, "display pin error: {pin:?}"),
        }
    }
}

impl<BusError> core::error::Error for Error<BusError>
where
    BusError: core::error::Error + 'static,
{
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Bus(error) => Some(error),
            Self::Pin(_) => None,
        }
    }
}

/// Placeholder for a module whose backlight pin is not driven by the MCU
/// (for example tied to 3.3 V). Setting it does nothing.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct NoBacklight;

impl embedded_hal::digital::ErrorType for NoBacklight {
    type Error = core::convert::Infallible;
}

impl embedded_hal::digital::OutputPin for NoBacklight {
    fn set_low(&mut self) -> core::result::Result<(), Self::Error> {
        Ok(())
    }

    fn set_high(&mut self) -> core::result::Result<(), Self::Error> {
        Ok(())
    }
}
