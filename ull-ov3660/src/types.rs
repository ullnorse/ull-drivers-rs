//! Register map, tables and value types.
//!
//! "DS" is the OV3660 datasheet, preliminary specification v1.3 (2011-05-13).
//! Tables marked UNVERIFIED come from espressif/esp32-camera
//! (`sensors/ov3660.c`, `ov3660_settings.h`, Apache-2.0 / MIT): the DS
//! documents the registers but not these values.

/// 7-bit SCCB address (DS §6.2; programmable through `0x3100`).
pub const ADDRESS: u8 = 0x3C;
/// Value of `CHIP_ID_HIGH`/`CHIP_ID_LOW` (DS table 7-1, `0x300A`-`0x300B`).
pub const CHIP_ID: u16 = 0x3660;

/// A register write: 16-bit address, 8-bit value.
pub type RegWrite = (u16, u8);

pub(crate) const CHIP_ID_HIGH: u16 = 0x300A;
/// `SYSTEM CTROL0`: bit 7 software reset (DS §2.5, table 7-1).
pub(crate) const SYSTEM_CTRL0: u16 = 0x3008;
pub(crate) const SYSTEM_RESET: u8 = 0x80;
/// Bit 6, software power down: registers kept, clock running (DS §2.6.2).
/// The driver configures in standby: on an AI-Thinker ESP32-CAM, SCCB
/// writes NACK while the sensor streams at its reset-default PLL (seen on
/// hardware, not in the DS).
pub(crate) const SYSTEM_STANDBY: u8 = 0x42;
pub(crate) const SYSTEM_RUN: u8 = 0x02;
/// `PAD CONTROL`: output drive in bits [7:6], 1x-4x (DS table 7-1).
pub(crate) const PAD_CONTROL: u16 = 0x302C;
/// The DS asks for ~2 ms after a software reset (DS §2.5); esp32-camera
/// waits 100 ms before loading [`INIT`]. UNVERIFIED margin.
pub(crate) const RESET_SETTLE_MS: u32 = 100;
/// Wait after leaving software standby before further SCCB writes. The DS
/// gives no figure. Measured on an AI-Thinker ESP32-CAM: a `QS` write
/// within a few ms of [`SYSTEM_RUN`] on a sensor that was streaming leaves
/// every other JPEG frame without EOI until the next reset; 10 ms was
/// enough. 20 ms, the DS's PWDN-to-SCCB wait (§2.4), for margin.
pub(crate) const WAKE_SETTLE_MS: u32 = 20;
/// `TIMING TC REG20`: bit 2 ISP vflip, bit 1 sensor vflip, bit 0 vertical
/// binning (DS table 7-8).
pub(crate) const TIMING_REG20: u16 = 0x3820;
/// `TIMING TC REG21`: bit 5 compression enable, bit 2 ISP mirror, bit 1
/// sensor mirror, bit 0 horizontal binning (DS table 7-8).
pub(crate) const TIMING_REG21: u16 = 0x3821;
/// `ISP CONTROL 01`: bit 7 SDE enable, bit 5 scale enable, bit 1 UV average,
/// bit 0 AWB enable (DS table 7-20).
pub(crate) const ISP_CONTROL1: u16 = 0x5001;
pub(crate) const ISP_SCALE: u8 = 0x20;
/// `COMPRESSION CTRL07` bits 5:0: JPEG quantization scale (DS table 7-16).
pub(crate) const QS: u16 = 0x4407;
/// `PRE ISP TEST SETTING 1`: bit 7 test (colour bar) enable (DS table 7-20).
pub(crate) const TEST_PATTERN: u16 = 0x503D;
pub(crate) const TEST_ENABLE: u8 = 0x80;
/// `AEC CTRL0F..1F`: auto-exposure target, stable, and fast zones (DS table 7-10).
pub(crate) const AEC_WPT: u16 = 0x3A0F;
pub(crate) const AEC_BPT: u16 = 0x3A10;
pub(crate) const AEC_VPT_HIGH: u16 = 0x3A11;
pub(crate) const AEC_WPT2: u16 = 0x3A1B;
pub(crate) const AEC_BPT2: u16 = 0x3A1E;
pub(crate) const AEC_VPT_LOW: u16 = 0x3A1F;
/// `CIP CTRL` (`0x5300`-`0x530C`): edge sharpness and de-noise (DS table 7-22).
pub(crate) const CIP_CTRL00: u16 = 0x5300;
pub(crate) const CIP_CTRL01: u16 = 0x5301;
pub(crate) const CIP_SHARPEN_MT1: u16 = 0x5302;
pub(crate) const CIP_SHARPEN_MT2: u16 = 0x5303;
pub(crate) const CIP_DNS_MAN: u16 = 0x5306;
pub(crate) const CIP_CTRL08: u16 = 0x5308;
pub(crate) const CIP_SHARPEN_AUTO: u8 = 0x40;
pub(crate) const CIP_DENOISE_MANUAL: u8 = 0x10;
pub(crate) const CIP_CTRL09: u16 = 0x5309;
pub(crate) const CIP_CTRL0A: u16 = 0x530A;
pub(crate) const CIP_CTRL0B: u16 = 0x530B;
pub(crate) const CIP_CTRL0C: u16 = 0x530C;
/// `SDE CTRL6`: Y gain for contrast (DS table 7-25, default `0x20`).
pub(crate) const SDE_CONTRAST: u16 = 0x5586;
/// `SDE CTRL7`: Y bright for contrast (DS table 7-25).
pub(crate) const SDE_BRIGHTNESS: u16 = 0x5587;
/// `SDE CTRL8`: bit 3 negative Y bright sign (DS table 7-25).
pub(crate) const SDE_SIGN: u16 = 0x5588;
pub(crate) const SDE_BRIGHTNESS_NEGATIVE: u8 = 0x08;
/// First colour matrix register (DS §7.23, `0x5381`-`0x538B`).
pub(crate) const CMX1: u16 = 0x5381;

/// Output pixel format.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum PixelFormat {
    /// Baseline JPEG from the on-chip compressor.
    #[default]
    Jpeg,
    /// YUYV 4:2:2, two bytes per pixel.
    Yuv422,
    /// RGB565, two bytes per pixel.
    Rgb565,
    /// Y only, one byte per pixel.
    Grayscale,
}

impl PixelFormat {
    /// Bytes per pixel of an uncompressed frame, `None` for JPEG.
    #[must_use]
    pub const fn bytes_per_pixel(self) -> Option<u32> {
        match self {
            Self::Jpeg => None,
            Self::Yuv422 | Self::Rgb565 => Some(2),
            Self::Grayscale => Some(1),
        }
    }

    /// `FORMAT MUX CONTROL` (`0x501F`, DS table 7-20) and `FORMAT CTRL 00`
    /// (`0x4300`, DS table 7-15) plus the JPEG-only DVP/clock writes.
    /// `0x3002`/`0x3006`/`0x471C` values: UNVERIFIED (DS table 7-1 names
    /// `0x3000`-`0x3007` block resets and clock enables without bits; esp32-camera
    /// `sensor_fmt_jpeg`; the non-JPEG ones restore its INIT values).
    pub(crate) const fn writes(self) -> [RegWrite; 5] {
        let (mux, format) = match self {
            Self::Jpeg | Self::Yuv422 => (0x00, 0x30),
            Self::Rgb565 => (0x01, 0x61),
            Self::Grayscale => (0x00, 0x10),
        };
        let (clock_enable, reset, dvp) = match self {
            Self::Jpeg => (0x00, 0xFF, 0x50),
            _ => (0x1C, 0xC3, 0xD0),
        };
        [
            (0x501F, mux),
            (0x4300, format),
            (0x3002, clock_enable),
            (0x3006, reset),
            (0x471C, dvp),
        ]
    }
}

/// Output size. All read out the full 4:3 array (or a 16:9 / 5:4 crop of it)
/// and scale or bin down.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum FrameSize {
    /// 160 x 120.
    Qqvga,
    /// 320 x 240.
    Qvga,
    /// 400 x 296.
    Cif,
    /// 640 x 480.
    #[default]
    Vga,
    /// 800 x 600.
    Svga,
    /// 1024 x 768.
    Xga,
    /// 1280 x 720.
    Hd,
    /// 1280 x 1024.
    Sxga,
    /// 1600 x 1200.
    Uxga,
    /// 2048 x 1536, the full array.
    Qxga,
}

/// Array window for one aspect ratio, as esp32-camera's `ratio_table`.
/// UNVERIFIED: the DS defines the registers (§7.8) but not these windows.
#[derive(Debug, Copy, Clone, Eq, PartialEq)]
struct Ratio {
    max: (u16, u16),
    start: (u16, u16),
    end: (u16, u16),
    total: (u16, u16),
}

const RATIO_4X3: Ratio = Ratio {
    max: (2048, 1536),
    start: (0, 0),
    end: (2079, 1547),
    total: (2300, 1564),
};
const RATIO_16X9: Ratio = Ratio {
    max: (1920, 1080),
    start: (64, 242),
    end: (2015, 1333),
    total: (2172, 1322),
};
const RATIO_5X4: Ratio = Ratio {
    max: (1920, 1536),
    start: (64, 0),
    end: (2015, 1547),
    total: (2172, 1564),
};

/// Lines added to half the full frame when binning; esp32-camera adds 1. Its
/// 783 lines are one fewer than the auto-exposure's longest, 8 bands of 98
/// (`0x3A0E`, `0x3A08`). Measured on an OV3660 with exposure at 784 lines:
/// unflipped the sensor still gives 28 fps, flipped it drops every second
/// frame until the frame is 789 lines or longer.
const BINNING_EXTRA_LINES: u16 = 10;

impl FrameSize {
    /// Every size, smallest first.
    pub const ALL: [Self; 10] = [
        Self::Qqvga,
        Self::Qvga,
        Self::Cif,
        Self::Vga,
        Self::Svga,
        Self::Xga,
        Self::Hd,
        Self::Sxga,
        Self::Uxga,
        Self::Qxga,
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
            Self::Qxga => (2048, 1536),
        }
    }

    /// Bytes of one uncompressed frame, `None` for JPEG.
    #[must_use]
    pub const fn frame_bytes(self, format: PixelFormat) -> Option<u32> {
        let (w, h) = self.dimensions();
        match format.bytes_per_pixel() {
            Some(bpp) => Some(w as u32 * h as u32 * bpp),
            None => None,
        }
    }

    const fn ratio(self) -> Ratio {
        match self {
            Self::Hd => RATIO_16X9,
            Self::Sxga => RATIO_5X4,
            _ => RATIO_4X3,
        }
    }

    /// Whether the sensor bins 2x2: the output fits in half the window.
    #[must_use]
    pub const fn binning(self) -> bool {
        let ((w, h), (mw, mh)) = (self.dimensions(), self.ratio().max);
        w <= mw / 2 && h <= mh / 2
    }

    /// Whether the ISP scaler runs: the output is neither the window nor
    /// exactly half of it.
    #[must_use]
    pub const fn scaled(self) -> bool {
        let ((w, h), (mw, mh)) = (self.dimensions(), self.ratio().max);
        !((w == mw && h == mh) || (w == mw / 2 && h == mh / 2))
    }

    /// Window, output size, total size and ISP offset writes (DS table 7-8,
    /// `0x3800`-`0x3813`), as esp32-camera `set_framesize`.
    pub(crate) const fn window_writes(self) -> [RegWrite; 20] {
        let ratio = self.ratio();
        let (width, height) = self.dimensions();
        let (total_y, offset) = if self.binning() {
            (ratio.total.1 / 2 + BINNING_EXTRA_LINES, (8, 2))
        } else {
            (ratio.total.1, (16, 6))
        };
        let v = [
            ratio.start.0,
            ratio.start.1,
            ratio.end.0,
            ratio.end.1,
            width,
            height,
            ratio.total.0,
            total_y,
            offset.0,
            offset.1,
        ];
        let mut out = [(0, 0); 20];
        let mut i = 0;
        while i < 10 {
            let [hi, lo] = v[i].to_be_bytes();
            #[allow(clippy::cast_possible_truncation, reason = "i < 10")]
            let reg = 0x3800 + 2 * i as u16;
            out[2 * i] = (reg, hi);
            out[2 * i + 1] = (reg + 1, lo);
            i += 1;
        }
        out
    }
}

/// PLL and pixel-clock settings (DS §2.9, figure 2-7, table 2-9).
///
/// `REFIN = XVCLK / pre_div`, 4-13.5 MHz; `VCO = REFIN x multiplier`,
/// 150-500 MHz; `PLL_CLK = VCO / sys_div / seld5`, at most 216 MHz;
/// `SYSCLK = PLL_CLK / 4`; `PCLK = PLL_CLK / 2 / pclk_div`, where the DS
/// leaves the divider's encoding open. Measured on an ESP32-CAM (PCNT on
/// PCLK, 10 MHz XVCLK): 8, 10 and 12 all divide by 8 and 16 by 16, so only
/// the highest set bit counts and [`Self::default_for`] uses powers of two.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Pll {
    /// `0x303B[4:0]`, 0..=31.
    pub multiplier: u8,
    /// `0x303C[3:0]` system divider, 1..=15.
    pub sys_div: u8,
    /// `0x303D[5:4]` pre-divider: 0 /1, 1 /1.5, 2 /2, 3 /3.
    pub pre_div: u8,
    /// `0x303D[1:0]` seld5: 0 or 1 /1, 2 /2, 3 /2.5.
    pub seld5: u8,
    /// `0x3824[4:0]` manual DVP PCLK divider, 1..=31.
    pub pclk_div: u8,
}

impl Pll {
    /// The PLL for `xclk_hz` of XVCLK.
    ///
    /// JPEG: a 200 MHz `PLL_CLK` (160 MHz at QXGA) through `pclk_div` 16 (8),
    /// so 50 MHz SYSCLK (40) and a 6.25 MHz PCLK (10), within the ESP32 I2S
    /// camera limit of 10 MHz (fI2S 80 MHz >= 8 x PCLK, TRM v5.9 §22.3).
    /// Measured: the 6.25 MHz PCLK keeps the frame rate of 12.5 MHz from VGA
    /// to UXGA (JPEG leaves the sensor in bursts). The
    /// largest pre-divider that keeps REFIN at 4-13.5 MHz and the multiplier
    /// at most 31 is used; at 20 MHz that is esp32-camera's `/3 x 30`.
    /// Raw formats: esp32-camera's fixed values, tuned for 16 MHz XVCLK.
    /// UNVERIFIED: at 20 MHz their `pre_div` /1 puts REFIN (20 MHz) and the
    /// VCO (80-160 MHz) outside the DS ranges.
    #[must_use]
    pub const fn default_for(xclk_hz: u32, format: PixelFormat, size: FrameSize) -> Self {
        let (multiplier, pre_div, seld5, pclk_div) = match (format, size) {
            (PixelFormat::Jpeg, FrameSize::Qxga) => jpeg_pll(xclk_hz, 160_000_000, 8),
            (PixelFormat::Jpeg, _) => jpeg_pll(xclk_hz, 200_000_000, 16),
            (_, FrameSize::Qqvga) => (8, 0, 0, 8),
            (_, FrameSize::Qvga | FrameSize::Cif) => (8, 0, 2, 4),
            _ => (4, 0, 2, 2),
        };
        Self {
            multiplier,
            sys_div: 1,
            pre_div,
            seld5,
            pclk_div,
        }
    }

    /// The six PLL writes: not bypassed, charge pump 1, PCLK divider manual
    /// (`0x460C[1]`).
    pub(crate) const fn writes(self) -> [RegWrite; 6] {
        [
            (0x303A, 0x00),
            (0x303B, self.multiplier & 0x1F),
            (0x303C, 0x10 | (self.sys_div & 0x0F)),
            (0x303D, ((self.pre_div & 3) << 4) | (self.seld5 & 3)),
            (0x3824, self.pclk_div & 0x1F),
            (0x460C, 0x22),
        ]
    }
}

/// `(multiplier, pre_div, seld5, pclk_div)` for a `vco_hz` `PLL_CLK`: the
/// largest pre-divider (DS table 2-9: /3, /2, /1.5, /1, in halves) with
/// REFIN at least 4 MHz and a multiplier of at most 31.
const fn jpeg_pll(xclk_hz: u32, vco_hz: u32, pclk_div: u8) -> (u8, u8, u8, u8) {
    let mut pre_div = 3;
    loop {
        let refin = xclk_hz as u64 * 2 / [2u64, 3, 4, 6][pre_div];
        let multiplier = (vco_hz as u64 + refin / 2) / refin;
        if pre_div == 0 || (refin >= 4_000_000 && refin <= 13_500_000 && multiplier <= 31) {
            #[allow(clippy::cast_possible_truncation, reason = "both are at most 31")]
            return (
                if multiplier > 31 {
                    31
                } else {
                    multiplier as u8
                },
                pre_div as u8,
                0,
                pclk_div,
            );
        }
        pre_div -= 1;
    }
}

/// Orientation and size-dependent timing writes, as esp32-camera
/// `set_image_options`. `0x4514`: DS table 3-1 notes give `0x88` for
/// full-size flip and `0xBB` for full-size mirror + flip and for binning +
/// mirror; `0xAA` and `0x4520` are not in the DS: UNVERIFIED.
pub(crate) const fn image_writes(
    size: FrameSize,
    jpeg: bool,
    mirror: bool,
    flip: bool,
) -> [RegWrite; 6] {
    let binning = size.binning();
    let reg20 = if binning { 0x01 } else { 0x40 } | if flip { 0x06 } else { 0 };
    let reg21 = if jpeg { 0x20 } else { 0 }
        | if binning { 0x01 } else { 0 }
        | if mirror { 0x06 } else { 0 };
    let r4514 = match (binning, mirror) {
        (false, false) => 0x88,
        (true, _) if flip == mirror => 0xAA,
        _ => 0xBB,
    };
    let (r4520, increment) = if binning { (0x0B, 0x31) } else { (0xB0, 0x11) };
    [
        (TIMING_REG20, reg20),
        (TIMING_REG21, reg21),
        (0x4514, r4514),
        (0x4520, r4520),
        (0x3814, increment),
        (0x3815, increment),
    ]
}

/// Colour matrix (`0x5381`-`0x538B`) for saturation -4..=4. UNVERIFIED
/// (esp32-camera `sensor_saturation_levels`); DS table 4-13 sets saturation
/// through `0x5583`/`0x5588` instead.
pub(crate) const SATURATION: [[u8; 11]; 9] = [
    [
        0x1d, 0x60, 0x03, 0x07, 0x48, 0x4f, 0x4b, 0x40, 0x0b, 0x01, 0x98,
    ],
    [
        0x1d, 0x60, 0x03, 0x08, 0x54, 0x5c, 0x58, 0x4b, 0x0d, 0x01, 0x98,
    ],
    [
        0x1d, 0x60, 0x03, 0x0a, 0x60, 0x6a, 0x64, 0x56, 0x0e, 0x01, 0x98,
    ],
    [
        0x1d, 0x60, 0x03, 0x0b, 0x6c, 0x77, 0x70, 0x60, 0x10, 0x01, 0x98,
    ],
    [
        0x1d, 0x60, 0x03, 0x0c, 0x78, 0x84, 0x7d, 0x6b, 0x12, 0x01, 0x98,
    ],
    [
        0x1d, 0x60, 0x03, 0x0d, 0x84, 0x91, 0x8a, 0x76, 0x14, 0x01, 0x98,
    ],
    [
        0x1d, 0x60, 0x03, 0x0e, 0x90, 0x9e, 0x96, 0x80, 0x16, 0x01, 0x98,
    ],
    [
        0x1d, 0x60, 0x03, 0x10, 0x9c, 0xac, 0xa2, 0x8b, 0x17, 0x01, 0x98,
    ],
    [
        0x1d, 0x60, 0x03, 0x11, 0xa8, 0xb9, 0xaf, 0x96, 0x19, 0x01, 0x98,
    ],
];

/// Settings applied by [`crate::Ov3660::init`].
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Config {
    /// Output format.
    pub format: PixelFormat,
    /// Output size.
    pub size: FrameSize,
    /// JPEG quantization scale (`0x4407[5:0]`), 0..=63; lower is better
    /// quality and larger frames.
    pub quality: u8,
    /// The XVCLK frequency the sensor is given, for [`Pll::default_for`].
    pub xclk_hz: u32,
    /// PLL, or `None` for [`Pll::default_for`].
    pub pll: Option<Pll>,
    /// Horizontal mirror.
    pub mirror: bool,
    /// Vertical flip.
    pub flip: bool,
}

impl Config {
    /// JPEG, VGA, quality 12 (the DS `QS` default `0x0C`), default PLL for
    /// esp32-camera's 20 MHz XVCLK.
    pub const DEFAULT: Self = Self {
        format: PixelFormat::Jpeg,
        size: FrameSize::Vga,
        quality: 12,
        xclk_hz: 20_000_000,
        pll: None,
        mirror: false,
        flip: false,
    };
}

impl Default for Config {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Driver error.
#[derive(Debug, Copy, Clone, Eq, PartialEq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Error<BusError> {
    /// Bus error from the HAL.
    Bus(BusError),
    /// The device at `0x3C` is not an OV3660; holds the chip ID read.
    WrongChip(u16),
}

impl<BusError: core::fmt::Debug> core::fmt::Display for Error<BusError> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Bus(error) => write!(f, "camera bus error: {error:?}"),
            Self::WrongChip(id) => write!(f, "not an OV3660: chip ID {id:04X}"),
        }
    }
}

impl<BusError: core::error::Error + 'static> core::error::Error for Error<BusError> {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Bus(error) => Some(error),
            Self::WrongChip(_) => None,
        }
    }
}

/// Driver result.
pub type Result<T, BusError> = core::result::Result<T, Error<BusError>>;

/// Reference initialisation written after the software reset: analog, AEC,
/// AWB, colour matrix, lens correction and DSP tuning. UNVERIFIED: esp32-camera
/// `sensor_default_regs` with the AE targets of its `set_ae_level(0)` and
/// without its mid-table wake (`0x3008 = 0x02`), so it leaves the sensor in
/// software standby. Most `0x36xx`/`0x37xx` registers are reserved in the DS.
pub const INIT: &[RegWrite] = &[
    (0x3103, 0x13),
    (0x3008, 0x42),
    (0x3017, 0xFF),
    (0x3018, 0xFF),
    (0x302C, 0xC3),
    (0x4740, 0x21),
    (0x3611, 0x01),
    (0x3612, 0x2D),
    (0x3032, 0x00),
    (0x3614, 0x80),
    (0x3618, 0x00),
    (0x3619, 0x75),
    (0x3622, 0x80),
    (0x3623, 0x00),
    (0x3624, 0x03),
    (0x3630, 0x52),
    (0x3632, 0x07),
    (0x3633, 0xD2),
    (0x3704, 0x80),
    (0x3708, 0x66),
    (0x3709, 0x12),
    (0x370B, 0x12),
    (0x3717, 0x00),
    (0x371B, 0x60),
    (0x371C, 0x00),
    (0x3901, 0x13),
    (0x3600, 0x08),
    (0x3620, 0x43),
    (0x3702, 0x20),
    (0x3739, 0x48),
    (0x3730, 0x20),
    (0x370C, 0x0C),
    (0x3A18, 0x00),
    (0x3A19, 0xF8),
    (0x3000, 0x10),
    (0x3004, 0xEF),
    (0x6700, 0x05),
    (0x6701, 0x19),
    (0x6702, 0xFD),
    (0x6703, 0xD1),
    (0x6704, 0xFF),
    (0x6705, 0xFF),
    (0x3C01, 0x80),
    (0x3C00, 0x04),
    (0x3A08, 0x00),
    (0x3A09, 0x62),
    (0x3A0E, 0x08),
    (0x3A0A, 0x00),
    (0x3A0B, 0x52),
    (0x3A0D, 0x09),
    (0x3A00, 0x3A),
    (0x3A14, 0x09),
    (0x3A15, 0x30),
    (0x3A02, 0x09),
    (0x3A03, 0x30),
    (0x440E, 0x08),
    (0x4520, 0x0B),
    (0x460B, 0x37),
    (0x4713, 0x02),
    (0x471C, 0xD0),
    (0x5086, 0x00),
    (0x5002, 0x00),
    (0x501F, 0x00),
    (0x5180, 0xFF),
    (0x5181, 0xF2),
    (0x5182, 0x00),
    (0x5183, 0x14),
    (0x5184, 0x25),
    (0x5185, 0x24),
    (0x5186, 0x16),
    (0x5187, 0x16),
    (0x5188, 0x16),
    (0x5189, 0x68),
    (0x518A, 0x60),
    (0x518B, 0xE0),
    (0x518C, 0xB2),
    (0x518D, 0x42),
    (0x518E, 0x35),
    (0x518F, 0x56),
    (0x5190, 0x56),
    (0x5191, 0xF8),
    (0x5192, 0x04),
    (0x5193, 0x70),
    (0x5194, 0xF0),
    (0x5195, 0xF0),
    (0x5196, 0x03),
    (0x5197, 0x01),
    (0x5198, 0x04),
    (0x5199, 0x12),
    (0x519A, 0x04),
    (0x519B, 0x00),
    (0x519C, 0x06),
    (0x519D, 0x82),
    (0x519E, 0x38),
    (0x5381, 0x1D),
    (0x5382, 0x60),
    (0x5383, 0x03),
    (0x5384, 0x0C),
    (0x5385, 0x78),
    (0x5386, 0x84),
    (0x5387, 0x7D),
    (0x5388, 0x6B),
    (0x5389, 0x12),
    (0x538A, 0x01),
    (0x538B, 0x98),
    (0x5480, 0x01),
    (0x5000, 0xA7),
    (0x5800, 0x0C),
    (0x5801, 0x09),
    (0x5802, 0x0C),
    (0x5803, 0x0C),
    (0x5804, 0x0D),
    (0x5805, 0x17),
    (0x5806, 0x06),
    (0x5807, 0x05),
    (0x5808, 0x04),
    (0x5809, 0x06),
    (0x580A, 0x09),
    (0x580B, 0x0E),
    (0x580C, 0x05),
    (0x580D, 0x01),
    (0x580E, 0x01),
    (0x580F, 0x01),
    (0x5810, 0x05),
    (0x5811, 0x0D),
    (0x5812, 0x05),
    (0x5813, 0x01),
    (0x5814, 0x01),
    (0x5815, 0x01),
    (0x5816, 0x05),
    (0x5817, 0x0D),
    (0x5818, 0x08),
    (0x5819, 0x06),
    (0x581A, 0x05),
    (0x581B, 0x07),
    (0x581C, 0x0B),
    (0x581D, 0x0D),
    (0x581E, 0x12),
    (0x581F, 0x0D),
    (0x5820, 0x0E),
    (0x5821, 0x10),
    (0x5822, 0x10),
    (0x5823, 0x1E),
    (0x5824, 0x53),
    (0x5825, 0x15),
    (0x5826, 0x05),
    (0x5827, 0x14),
    (0x5828, 0x54),
    (0x5829, 0x25),
    (0x582A, 0x33),
    (0x582B, 0x33),
    (0x582C, 0x34),
    (0x582D, 0x16),
    (0x582E, 0x24),
    (0x582F, 0x41),
    (0x5830, 0x50),
    (0x5831, 0x42),
    (0x5832, 0x15),
    (0x5833, 0x25),
    (0x5834, 0x34),
    (0x5835, 0x33),
    (0x5836, 0x24),
    (0x5837, 0x26),
    (0x5838, 0x54),
    (0x5839, 0x25),
    (0x583A, 0x15),
    (0x583B, 0x25),
    (0x583C, 0x53),
    (0x583D, 0xCF),
    (0x3A0F, 0x3B),
    (0x3A10, 0x32),
    (0x3A1B, 0x3B),
    (0x3A1E, 0x32),
    (0x3A11, 0x76),
    (0x3A1F, 0x19),
    (0x5302, 0x28),
    (0x5303, 0x20),
    (0x5306, 0x1C),
    (0x5307, 0x28),
    (0x4002, 0xC5),
    (0x4003, 0x81),
    (0x4005, 0x12),
    (0x5688, 0x11),
    (0x5689, 0x11),
    (0x568A, 0x11),
    (0x568B, 0x11),
    (0x568C, 0x11),
    (0x568D, 0x11),
    (0x568E, 0x11),
    (0x568F, 0x11),
    (0x5580, 0x06),
    (0x5588, 0x00),
    (0x5583, 0x40),
    (0x5584, 0x2C),
    (0x5001, 0x83),
];
