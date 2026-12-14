//! Public value types, register tables and pure helpers.
//!
//! Sources, cited at each item:
//!
//! - **DS**: OmniVision *OV2640 Color CMOS UXGA CAMERACHIP datasheet*, version 1.6
//!   (2006-02-28). Table 12 is the DSP bank (`0xFF = 0`), Table 13 the sensor
//!   bank (`0xFF = 1`), Table 7 the settling times.
//! - **AN**: OmniVision *OV2640 Camera Module Software Application Notes*,
//!   revision 1.04 (2008-01-11), sections 11 (functions) and 13 (reference
//!   settings).
//!
//! Most writes in the reference tables go to registers both documents call
//! reserved. Their values are OmniVision's; nothing but the reference tables
//! explains them. Values taken from neither document are marked `UNVERIFIED`.

/// 7-bit SCCB address. DS "Register Set": "slave addresses are 60 for write
/// and 61 for read", i.e. `0x30` shifted left with the R/W bit.
pub(crate) const ADDRESS: u8 = 0x30;

/// Driver result type.
pub type Result<T, E> = core::result::Result<T, Error<E>>;

/// One register write: `(register, value)`. Register `0xFF` selects the bank.
pub type RegWrite = (u8, u8);

/// The register bank select register, `RA_DLMT` (DS Table 12, `0xFF`).
pub const BANK_SELECT: u8 = 0xFF;

/// Register bank (DS Table 12, `RA_DLMT` bit 0).
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Bank {
    /// DSP registers, DS Table 12.
    Dsp = 0,
    /// Sensor registers, DS Table 13.
    Sensor = 1,
}

// DSP bank, DS Table 12.
pub(crate) const R_BYPASS: u8 = 0x05;
pub(crate) const QS: u8 = 0x44;
pub(crate) const BPADDR: u8 = 0x7C;
pub(crate) const BPDATA: u8 = 0x7D;
pub(crate) const R_DVP_SP: u8 = 0xD3;
pub(crate) const IMAGE_MODE: u8 = 0xDA;
pub(crate) const RESET: u8 = 0xE0;
pub(crate) const AWB_CTRL: u8 = 0xC7; // AN 11.1; reserved in DS
// Sensor bank, DS Table 13.
pub(crate) const COM2: u8 = 0x09;
pub(crate) const PIDH: u8 = 0x0A;
pub(crate) const PIDL: u8 = 0x0B;
pub(crate) const MIDH: u8 = 0x1C;
pub(crate) const MIDL: u8 = 0x1D;
pub(crate) const REG04: u8 = 0x04;
pub(crate) const CLKRC: u8 = 0x11;
pub(crate) const COM7: u8 = 0x12;

/// DS Table 13 `PIDH` read-only value.
pub const PRODUCT_ID_HIGH: u8 = 0x26;
/// DS Table 13 `MIDH`/`MIDL` read-only manufacturer ID, `0x7FA2`.
pub const MANUFACTURER_ID: u16 = 0x7FA2;

pub(crate) const COM7_SRST: u8 = 1 << 7; // DS Table 13 COM7[7]
pub(crate) const COM7_COLOR_BAR: u8 = 1 << 1; // DS Table 13 COM7[1]
pub(crate) const COM2_STANDBY: u8 = 1 << 4; // DS Table 13 COM2[4]
pub(crate) const REG04_MIRROR: u8 = 1 << 7; // DS Table 13 REG04[7]
pub(crate) const REG04_FLIP: u8 = 1 << 6; // DS Table 13 REG04[6]
/// REG04[4] is VREF bit 0 (DS Table 13). UNVERIFIED: setting it together with
/// the flip keeps the Bayer phase, so colours stay right; this comes from
/// espressif/esp32-camera `set_vflip_sensor`, not from DS or AN.
pub(crate) const REG04_VREF0: u8 = 1 << 4;
pub(crate) const R_BYPASS_DSP: u8 = 0x00; // DS Table 12: 0 = DSP
pub(crate) const R_BYPASS_BYPASS: u8 = 0x01; // DS Table 12: 1 = bypass

/// Datasheet Table 7: software reset settles in under 1 ms.
pub(crate) const RESET_SETTLE_MS: u32 = 1;
/// Wait after a read-out or format change. DS Table 7 gives under 1 ms for
/// an UXGA/SVGA mode change; esp32-camera `set_window` waits 10 ms, which
/// this driver follows as margin.
pub(crate) const MODE_SETTLE_MS: u32 = 10;

/// Output pixel format, selected by `IMAGE_MODE` (DS Table 12, `0xDA`).
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum PixelFormat {
    /// Baseline JPEG, one byte per PCLK, PCLK only while data is valid.
    #[default]
    Jpeg,
    /// RGB565, two bytes per pixel, high byte first.
    Rgb565,
    /// YUV422 as YUYV, two bytes per pixel.
    Yuv422,
}

impl PixelFormat {
    /// Bytes per pixel on the bus, or `None` for compressed output.
    #[must_use]
    pub const fn bytes_per_pixel(self) -> Option<u8> {
        match self {
            Self::Jpeg => None,
            Self::Rgb565 | Self::Yuv422 => Some(2),
        }
    }
}

/// The sensor read-out mode under the DSP scaler.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum SensorMode {
    /// 800×600 read-out (`COM7[6:4] = 100`), up to 30 fps (DS key specs).
    Svga,
    /// 1600×1200 read-out (`COM7[6:4] = 000`), up to 15 fps (DS key specs).
    Uxga,
}

/// Output frame size. Sizes up to SVGA scale down from the SVGA read-out,
/// larger ones from the UXGA read-out. The CIF read-out is not used: DS
/// Table 13 gives `COM7[6:4] = 001` for it, reference code uses `010`.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum FrameSize {
    /// 160×120.
    Qqvga,
    /// 320×240.
    Qvga,
    /// 400×296.
    Cif,
    /// 640×480.
    #[default]
    Vga,
    /// 800×600.
    Svga,
    /// 1024×768.
    Xga,
    /// 1280×720, cropped 16:9 from the UXGA read-out.
    Hd,
    /// 1280×1024, cropped 5:4 from the UXGA read-out.
    Sxga,
    /// 1600×1200.
    Uxga,
}

/// A DSP input window on the sensor read-out, in read-out pixels.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Window {
    /// Left edge.
    pub x: u16,
    /// Top edge.
    pub y: u16,
    /// Width, a multiple of 4.
    pub width: u16,
    /// Height, a multiple of 4.
    pub height: u16,
}

impl FrameSize {
    /// Every frame size, smallest first.
    pub const ALL: [Self; 9] = [
        Self::Qqvga,
        Self::Qvga,
        Self::Cif,
        Self::Vga,
        Self::Svga,
        Self::Xga,
        Self::Hd,
        Self::Sxga,
        Self::Uxga,
    ];

    /// Output `(width, height)` in pixels.
    #[must_use]
    pub const fn dimensions(self) -> (u16, u16) {
        match self {
            Self::Qqvga => (160, 120),
            Self::Qvga => (320, 240),
            Self::Cif => (400, 296),
            Self::Vga => (640, 480),
            Self::Svga => (800, 600),
            Self::Xga => (1024, 768),
            Self::Hd => (1280, 720),
            Self::Sxga => (1280, 1024),
            Self::Uxga => (1600, 1200),
        }
    }

    /// The read-out this size scales from.
    #[must_use]
    pub const fn sensor_mode(self) -> SensorMode {
        match self {
            Self::Qqvga | Self::Qvga | Self::Cif | Self::Vga | Self::Svga => SensorMode::Svga,
            Self::Xga | Self::Hd | Self::Sxga | Self::Uxga => SensorMode::Uxga,
        }
    }

    /// The DSP input window: the whole read-out, or a centred crop that
    /// keeps the output aspect ratio for HD (16:9) and SXGA (5:4).
    #[must_use]
    pub const fn window(self) -> Window {
        match self {
            Self::Hd => Window {
                x: 0,
                y: 150,
                width: 1600,
                height: 900,
            },
            Self::Sxga => Window {
                x: 50,
                y: 0,
                width: 1500,
                height: 1200,
            },
            _ => match self.sensor_mode() {
                SensorMode::Svga => Window {
                    x: 0,
                    y: 0,
                    width: 800,
                    height: 600,
                },
                SensorMode::Uxga => Window {
                    x: 0,
                    y: 0,
                    width: 1600,
                    height: 1200,
                },
            },
        }
    }

    /// Bytes of one uncompressed frame in `format`, or `None` for JPEG.
    ///
    /// ```
    /// use ull_ov2640::{FrameSize, PixelFormat};
    ///
    /// assert_eq!(FrameSize::Qvga.frame_bytes(PixelFormat::Rgb565), Some(153_600));
    /// assert_eq!(FrameSize::Qvga.frame_bytes(PixelFormat::Jpeg), None);
    /// ```
    #[must_use]
    pub const fn frame_bytes(self, format: PixelFormat) -> Option<usize> {
        let (w, h) = self.dimensions();
        match format.bytes_per_pixel() {
            Some(bpp) => Some(w as usize * h as usize * bpp as usize),
            None => None,
        }
    }
}

/// Five-step level for brightness, contrast and saturation (AN 11.2-11.4).
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Level {
    /// -2.
    Minus2,
    /// -1.
    Minus1,
    /// 0, the reference setting.
    #[default]
    Zero,
    /// +1.
    Plus1,
    /// +2.
    Plus2,
}

impl Level {
    pub(crate) const fn index(self) -> usize {
        self as usize
    }
}

/// White balance (AN 11.1, "Light Mode").
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum WhiteBalance {
    /// Automatic white balance.
    #[default]
    Auto,
    /// Fixed gains for sunlight.
    Sunny,
    /// Fixed gains for overcast light.
    Cloudy,
    /// Fixed gains for fluorescent office light.
    Office,
    /// Fixed gains for incandescent home light.
    Home,
}

/// Sensor and output clock.
///
/// `CLK = XVCLK / (divider + 1)`, doubled when `doubler` is set (DS Table 13,
/// `CLKRC` `0x11`). The DVP pixel clock is the system clock divided by
/// `pclk_divider` (DS Table 12, `R_DVP_SP` `0xD3`), or chosen by the sensor
/// when `pclk_auto` is set.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Clock {
    /// `CLKRC[7]`, internal frequency doubler.
    pub doubler: bool,
    /// `CLKRC[5:0]`, 0..=63.
    pub divider: u8,
    /// `R_DVP_SP[7]`, automatic PCLK.
    pub pclk_auto: bool,
    /// `R_DVP_SP[6:0]`, 1..=127.
    pub pclk_divider: u8,
}

impl Clock {
    /// Default clocks for a format and read-out at a 20 MHz XVCLK.
    ///
    /// UNVERIFIED: these values come from espressif/esp32-camera
    /// `ov2640.c` `set_window`, which runs them on ESP32 boards at 20 MHz
    /// XCLK; DS and AN give only the register layout and 24 MHz settings.
    /// JPEG: no divider and PCLK = sysclk / 8 (SVGA) or / 12 (UXGA).
    /// RGB565 and YUV: CLK = XVCLK / 8 with automatic PCLK, slow enough for
    /// a two-byte-per-pixel parallel bus without a FIFO overrun.
    #[must_use]
    pub const fn default_for(format: PixelFormat, mode: SensorMode) -> Self {
        let pclk_divider = match mode {
            SensorMode::Svga => 8,
            SensorMode::Uxga => 12,
        };
        match format {
            PixelFormat::Jpeg => Self {
                doubler: false,
                divider: 0,
                pclk_auto: false,
                pclk_divider,
            },
            PixelFormat::Rgb565 | PixelFormat::Yuv422 => Self {
                doubler: false,
                divider: 7,
                pclk_auto: true,
                pclk_divider,
            },
        }
    }

    pub(crate) const fn clkrc(self) -> u8 {
        ((self.doubler as u8) << 7) | (self.divider & 0x3F)
    }

    pub(crate) const fn dvp_sp(self) -> u8 {
        ((self.pclk_auto as u8) << 7) | (self.pclk_divider & 0x7F)
    }
}

/// Settings applied by [`crate::Ov2640::init`].
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Config {
    /// Output format.
    pub format: PixelFormat,
    /// Output size.
    pub size: FrameSize,
    /// JPEG quantization scale (`Qs`, DS Table 12 `0x44`); lower is better
    /// quality and larger frames. Clamped to 0..=63 (UNVERIFIED range: DS
    /// gives only the default `0x0C`; 63 is the limit esp32-camera uses).
    pub quality: u8,
    /// Clocks, or `None` for [`Clock::default_for`].
    pub clock: Option<Clock>,
    /// Horizontal mirror.
    pub mirror: bool,
    /// Vertical flip.
    pub flip: bool,
}

impl Config {
    /// JPEG, VGA, quality 12 (the DS `Qs` default), default clocks, no
    /// mirror or flip.
    pub const DEFAULT: Self = Self {
        format: PixelFormat::Jpeg,
        size: FrameSize::Vga,
        quality: 12,
        clock: None,
        mirror: false,
        flip: false,
    };
}

impl Default for Config {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Identification registers (DS Table 13).
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct SensorId {
    /// `PIDH`, `0x26` on an OV2640.
    pub product_high: u8,
    /// `PIDL`, the silicon version (`0x41` in DS; `0x42` parts exist).
    pub product_low: u8,
    /// `MIDH:MIDL`, `0x7FA2` for OmniVision.
    pub manufacturer: u16,
}

impl SensorId {
    /// `true` for an OmniVision OV2640.
    #[must_use]
    pub const fn is_ov2640(self) -> bool {
        self.product_high == PRODUCT_ID_HIGH && self.manufacturer == MANUFACTURER_ID
    }
}

/// Driver errors.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum Error<BusError> {
    /// Bus error from the HAL.
    Bus(BusError),
    /// The device at `0x30` is not an OV2640.
    WrongChip(SensorId),
}

impl<BusError> core::fmt::Display for Error<BusError>
where
    BusError: core::fmt::Debug,
{
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Bus(error) => write!(f, "camera bus error: {error:?}"),
            Self::WrongChip(id) => write!(
                f,
                "not an OV2640: PID {:02X}{:02X}, MID {:04X}",
                id.product_high, id.product_low, id.manufacturer
            ),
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
            Self::WrongChip(_) => None,
        }
    }
}

/// Window and output-size writes for `size` (DS Table 12, `0x51`-`0x5C`).
///
/// `HSIZE`/`VSIZE` and `ZMOW`/`ZMOH` hold sizes / 4; the high bits sit in
/// `VHYX` (`V_SIZE[8]`, `OFFSET_Y[10:8]`, `H_SIZE[8]`, `OFFSET_X[10:8]`),
/// `TEST[7]` (`H_SIZE[9]`) and `ZMHH` (`OUTH[8]`, `OUTW[9:8]`).
///
/// ```
/// use ull_ov2640::{FrameSize, window_writes};
///
/// // UXGA: matches AN 13.1.2 (`0x51 0x90`, `0x52 0x2C`, `0x5C 0x05`).
/// let writes = window_writes(FrameSize::Uxga);
/// assert!(writes.contains(&(0x51, 0x90)) && writes.contains(&(0x5C, 0x05)));
/// ```
#[must_use]
#[allow(
    clippy::cast_possible_truncation,
    reason = "each register takes the low byte of its field"
)]
pub const fn window_writes(size: FrameSize) -> [RegWrite; 10] {
    let win = size.window();
    let (out_w, out_h) = size.dimensions();
    let (h, v) = (win.width / 4, win.height / 4);
    let (w4, h4) = (out_w / 4, out_h / 4);
    let vhyx = (((v >> 8) & 1) << 7) as u8
        | (((win.y >> 8) & 7) << 4) as u8
        | (((h >> 8) & 1) << 3) as u8
        | ((win.x >> 8) & 7) as u8;
    [
        (BANK_SELECT, Bank::Dsp as u8),
        (0x51, h as u8),
        (0x52, v as u8),
        (0x53, win.x as u8),
        (0x54, win.y as u8),
        (0x55, vhyx),
        (0x57, (((h >> 9) & 1) << 7) as u8),
        (0x5A, w4 as u8),
        (0x5B, h4 as u8),
        (0x5C, ((((h4 >> 8) & 1) << 2) | ((w4 >> 8) & 3)) as u8),
    ]
}

/// Brightness through the SDE indirect registers (AN 11.3): `BPADDR` 0x09,
/// two data bytes.
pub(crate) const BRIGHTNESS: [u8; 5] = [0x00, 0x10, 0x20, 0x30, 0x40];
/// Contrast (AN 11.4): `BPADDR` 0x07, four data bytes.
pub(crate) const CONTRAST: [[u8; 4]; 5] = [
    [0x20, 0x18, 0x34, 0x06],
    [0x20, 0x1C, 0x2A, 0x06],
    [0x20, 0x20, 0x20, 0x06],
    [0x20, 0x24, 0x16, 0x06],
    [0x20, 0x28, 0x0C, 0x06],
];
/// Saturation (AN 11.2): `BPADDR` 0x03, the same byte twice.
pub(crate) const SATURATION: [u8; 5] = [0x28, 0x38, 0x48, 0x58, 0x68];
/// SDE enable bits written at `BPADDR` 0: AN 11.3/11.4 write `0x04` before
/// brightness and contrast, AN 11.2 writes `0x02` before saturation.
/// UNVERIFIED: AN shows each alone; the driver ORs them so one setting does
/// not switch the other off.
pub(crate) const SDE_BRIGHTNESS_CONTRAST: u8 = 0x04;
pub(crate) const SDE_SATURATION: u8 = 0x02;

pub(crate) fn brightness_data(level: Level) -> [u8; 2] {
    [BRIGHTNESS[level.index()], 0x00]
}

pub(crate) fn contrast_data(level: Level) -> [u8; 4] {
    CONTRAST[level.index()]
}

pub(crate) fn saturation_data(level: Level) -> [u8; 2] {
    let value = SATURATION[level.index()];
    [value, value]
}

/// AWB control and fixed gains (AN 11.1): `0xC7` = `0x00` (AWB on) or `0x40`
/// (AWB off) with R/G/B gains in `0xCC`-`0xCE`.
pub(crate) const fn white_balance_gains(mode: WhiteBalance) -> Option<[u8; 3]> {
    match mode {
        WhiteBalance::Auto => None,
        WhiteBalance::Sunny => Some([0x5E, 0x41, 0x54]),
        WhiteBalance::Cloudy => Some([0x65, 0x41, 0x4F]),
        WhiteBalance::Office => Some([0x52, 0x41, 0x66]),
        WhiteBalance::Home => Some([0x42, 0x3F, 0x71]),
    }
}

/// `IMAGE_MODE` (DS Table 12, `0xDA`): bit 4 JPEG, bits 3:2 DVP format
/// (`00` YUV422, `10` RGB565), bit 1 HREF = VSYNC in JPEG mode.
pub(crate) const fn image_mode(format: PixelFormat) -> u8 {
    match format {
        PixelFormat::Jpeg => (1 << 4) | (1 << 1),
        PixelFormat::Rgb565 => 0b10 << 2,
        PixelFormat::Yuv422 => 0x00,
    }
}

/// Writes after `IMAGE_MODE` for each format, in the DSP bank, wrapped in a
/// DVP (and JPEG) reset (`RESET` DS Table 12 `0xE0`: bit 4 JPEG, bit 2 DVP).
///
/// - YUV422 and RGB565: `0xD7 = 0x03`, `0xE1 = 0x67` from AN 13.1.1/13.2.
/// - JPEG: UNVERIFIED, AN has no JPEG table. These reserved-register values
///   are espressif/esp32-camera `ov2640_settings_jpeg3`, which works on
///   ESP32-CAM boards.
pub(crate) const fn format_extra(format: PixelFormat) -> &'static [RegWrite] {
    match format {
        PixelFormat::Jpeg => &[
            (0xD7, 0x03),
            (0xE1, 0x77),
            (0xE5, 0x1F),
            (0xD9, 0x10),
            (0xDF, 0x80),
            (0x33, 0x80),
            (0x3C, 0x10),
            (0xEB, 0x30),
            (0xDD, 0x7F),
        ],
        PixelFormat::Rgb565 | PixelFormat::Yuv422 => &[(0xD7, 0x03), (0xE1, 0x67)],
    }
}

pub(crate) const fn format_reset(format: PixelFormat) -> u8 {
    match format {
        PixelFormat::Jpeg => (1 << 4) | (1 << 2),
        PixelFormat::Rgb565 | PixelFormat::Yuv422 => 1 << 2,
    }
}

/// Sensor read-out switch, sensor bank then DSP sizes.
///
/// The sequence is espressif/esp32-camera `ov2640_settings_to_svga` and
/// `ov2640_settings_to_uxga` (Apache-2.0); its values are the sensor-window
/// part of AN 13.2 (SVGA) and AN 13.1.2 (UXGA). `HSIZE8`/`VSIZE8`
/// (`0xC0`/`0xC1`) are the read-out size / 8, `SIZEL` (`0x8C`) its low bits,
/// `CTRL2` (`0x86`) `0x3D` enables DCW, SDE, `UV_ADJ`, `UV_AVG` and CMX, `CTRLI`
/// (`0x50`) bit 7 is `LP_DP` (DS Table 12). UNVERIFIED for UXGA: AN 13.1.2
/// writes `0x86 = 0x1D`, without DCW; esp32-camera turns DCW on so the zoom
/// scaler works in both read-outs.
#[must_use]
pub const fn sensor_mode_writes(mode: SensorMode) -> &'static [RegWrite] {
    match mode {
        SensorMode::Svga => &[
            (BANK_SELECT, Bank::Sensor as u8),
            (COM7, 0x40),
            (0x03, 0x0A),
            (0x32, 0x09),
            (0x17, 0x11),
            (0x18, 0x43),
            (0x19, 0x00),
            (0x1A, 0x4B),
            (0x37, 0xC0),
            (0x4F, 0xCA),
            (0x50, 0xA8),
            (0x5A, 0x23),
            (0x6D, 0x00),
            (0x3D, 0x38),
            (0x39, 0x92),
            (0x35, 0xDA),
            (0x22, 0x1A),
            (0x37, 0xC3),
            (0x23, 0x00),
            (0x34, 0xC0),
            (0x06, 0x88),
            (0x07, 0xC0),
            (0x0D, 0x87),
            (0x0E, 0x41),
            (0x42, 0x03),
            (0x4C, 0x00),
            (BANK_SELECT, Bank::Dsp as u8),
            (RESET, 1 << 2),
            (0xC0, 0x64),
            (0xC1, 0x4B),
            (0x8C, 0x00),
            (0x86, 0x3D),
            (0x50, 0x80),
        ],
        SensorMode::Uxga => &[
            (BANK_SELECT, Bank::Sensor as u8),
            (COM7, 0x00),
            (0x03, 0x0F),
            (0x32, 0x36),
            (0x17, 0x11),
            (0x18, 0x75),
            (0x19, 0x01),
            (0x1A, 0x97),
            (0x3D, 0x34),
            (0x4F, 0xBB),
            (0x50, 0x9C),
            (0x5A, 0x57),
            (0x6D, 0x80),
            (0x39, 0x82),
            (0x23, 0x00),
            (0x07, 0xC0),
            (0x4C, 0x00),
            (0x35, 0x88),
            (0x22, 0x0A),
            (0x37, 0x40),
            (0x34, 0xA0),
            (0x06, 0x02),
            (0x0D, 0xB7),
            (0x0E, 0x01),
            (0x42, 0x83),
            (BANK_SELECT, Bank::Dsp as u8),
            (RESET, 1 << 2),
            (0xC0, 0xC8),
            (0xC1, 0x96),
            (0x8C, 0x00),
            (0x86, 0x3D),
            (0x50, 0x00),
        ],
    }
}

/// Reference initialisation after a soft reset: AN 13.1.1 "SVGA Preview"
/// (YCbCr), without its leading reset, which [`crate::Ov2640::init`] does
/// itself. It leaves the DSP enabled, YUV422 output and all SDE features
/// off at level 0.
pub const INIT: &[RegWrite] = &[
    (BANK_SELECT, 0x00),
    (0x2C, 0xFF),
    (0x2E, 0xDF),
    (BANK_SELECT, 0x01),
    (0x3C, 0x32),
    (0x11, 0x01),
    (0x09, 0x02),
    (0x04, 0x28),
    (0x13, 0xE5),
    (0x14, 0x48),
    (0x2C, 0x0C),
    (0x33, 0x78),
    (0x3A, 0x33),
    (0x3B, 0xFB),
    (0x3E, 0x00),
    (0x43, 0x11),
    (0x16, 0x10),
    (0x39, 0x92),
    (0x35, 0xDA),
    (0x22, 0x1A),
    (0x37, 0xC3),
    (0x23, 0x00),
    (0x34, 0xC0),
    (0x36, 0x1A),
    (0x06, 0x88),
    (0x07, 0xC0),
    (0x0D, 0x87),
    (0x0E, 0x41),
    (0x4C, 0x00),
    (0x48, 0x00),
    (0x5B, 0x00),
    (0x42, 0x03),
    (0x4A, 0x81),
    (0x21, 0x99),
    (0x24, 0x40),
    (0x25, 0x38),
    (0x26, 0x82),
    (0x5C, 0x00),
    (0x63, 0x00),
    (0x61, 0x70),
    (0x62, 0x80),
    (0x7C, 0x05),
    (0x20, 0x80),
    (0x28, 0x30),
    (0x6C, 0x00),
    (0x6D, 0x80),
    (0x6E, 0x00),
    (0x70, 0x02),
    (0x71, 0x94),
    (0x73, 0xC1),
    (0x12, 0x40),
    (0x17, 0x11),
    (0x18, 0x43),
    (0x19, 0x00),
    (0x1A, 0x4B),
    (0x32, 0x09),
    (0x37, 0xC0),
    (0x4F, 0x60),
    (0x50, 0xA8),
    (0x6D, 0x00),
    (0x3D, 0x38),
    (0x46, 0x3F),
    (0x4F, 0x60),
    (0x0C, 0x3C),
    (BANK_SELECT, 0x00),
    (0xE5, 0x7F),
    (0xF9, 0xC0),
    (0x41, 0x24),
    (0xE0, 0x14),
    (0x76, 0xFF),
    (0x33, 0xA0),
    (0x42, 0x20),
    (0x43, 0x18),
    (0x4C, 0x00),
    (0x87, 0xD5),
    (0x88, 0x3F),
    (0xD7, 0x03),
    (0xD9, 0x10),
    (0xD3, 0x82),
    (0xC8, 0x08),
    (0xC9, 0x80),
    (0x7C, 0x00),
    (0x7D, 0x00),
    (0x7C, 0x03),
    (0x7D, 0x48),
    (0x7D, 0x48),
    (0x7C, 0x08),
    (0x7D, 0x20),
    (0x7D, 0x10),
    (0x7D, 0x0E),
    (0x90, 0x00),
    (0x91, 0x0E),
    (0x91, 0x1A),
    (0x91, 0x31),
    (0x91, 0x5A),
    (0x91, 0x69),
    (0x91, 0x75),
    (0x91, 0x7E),
    (0x91, 0x88),
    (0x91, 0x8F),
    (0x91, 0x96),
    (0x91, 0xA3),
    (0x91, 0xAF),
    (0x91, 0xC4),
    (0x91, 0xD7),
    (0x91, 0xE8),
    (0x91, 0x20),
    (0x92, 0x00),
    (0x93, 0x06),
    (0x93, 0xE3),
    (0x93, 0x05),
    (0x93, 0x05),
    (0x93, 0x00),
    (0x93, 0x04),
    (0x93, 0x00),
    (0x93, 0x00),
    (0x93, 0x00),
    (0x93, 0x00),
    (0x93, 0x00),
    (0x93, 0x00),
    (0x93, 0x00),
    (0x96, 0x00),
    (0x97, 0x08),
    (0x97, 0x19),
    (0x97, 0x02),
    (0x97, 0x0C),
    (0x97, 0x24),
    (0x97, 0x30),
    (0x97, 0x28),
    (0x97, 0x26),
    (0x97, 0x02),
    (0x97, 0x98),
    (0x97, 0x80),
    (0x97, 0x00),
    (0x97, 0x00),
    (0xC3, 0xED),
    (0xA4, 0x00),
    (0xA8, 0x00),
    (0xC5, 0x11),
    (0xC6, 0x51),
    (0xBF, 0x80),
    (0xC7, 0x10),
    (0xB6, 0x66),
    (0xB8, 0xA5),
    (0xB7, 0x64),
    (0xB9, 0x7C),
    (0xB3, 0xAF),
    (0xB4, 0x97),
    (0xB5, 0xFF),
    (0xB0, 0xC5),
    (0xB1, 0x94),
    (0xB2, 0x0F),
    (0xC4, 0x5C),
    (0xC0, 0x64),
    (0xC1, 0x4B),
    (0x8C, 0x00),
    (0x86, 0x3D),
    (0x50, 0x00),
    (0x51, 0xC8),
    (0x52, 0x96),
    (0x53, 0x00),
    (0x54, 0x00),
    (0x55, 0x00),
    (0x5A, 0xC8),
    (0x5B, 0x96),
    (0x5C, 0x00),
    (0xD3, 0x82),
    (0xC3, 0xED),
    (0x7F, 0x00),
    (0xDA, 0x00),
    (0xE5, 0x1F),
    (0xE1, 0x67),
    (0xE0, 0x00),
    (0xDD, 0x7F),
    (0x05, 0x00),
];
