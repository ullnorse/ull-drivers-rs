mod io;

use crate::types::{Config, NoBacklight};

// Command bytes. Standard commands: GC9A01 Datasheet V1.0 (REV 1.0), section
// 6.1 command list and the sections cited per command. Page numbers are the
// "N / 192" page footers.

/// Enter Sleep Mode (6.2.3, p.101).
const CMD_SLPIN: u8 = 0x10;
/// Sleep Out Mode (6.2.4, p.103).
const CMD_SLPOUT: u8 = 0x11;
/// Display Inversion OFF (6.2.7, p.107).
const CMD_INVOFF: u8 = 0x20;
/// Display Inversion ON (6.2.8, p.108).
const CMD_INVON: u8 = 0x21;
/// Display OFF (6.2.9, p.109).
const CMD_DISPOFF: u8 = 0x28;
/// Display ON (6.2.10, p.110).
const CMD_DISPON: u8 = 0x29;
/// Column Address Set (6.2.11, p.111).
const CMD_CASET: u8 = 0x2A;
/// Row Address Set (6.2.12, p.113).
const CMD_RASET: u8 = 0x2B;
/// Memory Write (6.2.13, p.115).
const CMD_RAMWR: u8 = 0x2C;
/// Memory Access Control (6.2.18, p.127).
const CMD_MADCTL: u8 = 0x36;

/// Hardware reset: RST low time. The module maker's `LCD_RESET` holds RST
/// low for 20 ms. The datasheet's only reset figure asks for more than 10 us
/// (4.1.11, Figure 20, p.33); it gives no reset timing table.
const RESET_LOW_MS: u32 = 20;
/// Hardware reset: wait after RST goes high, before the first command. The
/// module maker's `LCD_RESET` waits 20 ms. The datasheet gives no value.
const RESET_RECOVERY_MS: u32 = 20;
/// Wait after Sleep Out. The datasheet asks for 5 ms before the next command
/// and 120 ms before a Sleep In (6.2.4, p.103); the module maker's init waits
/// 120 ms, which covers both.
const SLEEP_OUT_MS: u32 = 120;
/// Wait after Sleep In: entering sleep takes 120 ms (6.2.3, p.102), and a
/// Sleep Out needs 120 ms after a Sleep In (6.2.4, p.103).
const SLEEP_IN_MS: u32 = 120;

/// Bytes sent per SPI write when streaming pixels: 256 pixels.
///
/// Each chunk is its own `SpiDevice` transaction, so CS may go high between
/// chunks. The GC9A01 continues a memory write after such a pause (4.1.12
/// Data Transfer Pause, p.35); only a new command ends it (6.2.13, p.115).
const CHUNK_BYTES: usize = 512;

/// The module maker's init sequence, command by command, in order.
///
/// Source: lcdwiki MSP1281 sample code, "1.28inch_4-line-SPI_IPS_Module_
/// GC9A01_MSP1281_V1.0.zip", `Demo_STM32/.../HARDWARE/LCD/lcd.c`,
/// `LCD_Init()`, between `LCD_RESET()` and Sleep Out. Adafruit_GC9A01A
/// carries the same table, also from manufacturer code, with two
/// differences: `0xB6` second byte `0x00` with MADCTL `0x48`, and `0x70`
/// commented out. Most registers below `0xB0` and above `0xE0` are not
/// described in the datasheet; they are sent as the vendor does.
///
/// Two entries are replaced by [`Config`] when sent: MADCTL (`0x36`, vendor
/// `0x08`) by [`Config::madctl`], and Display Inversion ON (`0x21`) by
/// `0x20` when [`Config::inverted`] is false. The default `Config` sends the
/// vendor bytes unchanged.
const INIT_SEQUENCE: [(u8, &[u8]); 48] = [
    // Inter Register Enable 2 (6.4.9, p.173).
    (0xEF, &[]),
    (0xEB, &[0x14]),
    // Inter Register Enable 1 and 2 (6.4.8, p.172; 6.4.9, p.173).
    (0xFE, &[]),
    (0xEF, &[]),
    (0xEB, &[0x14]),
    (0x84, &[0x40]),
    (0x85, &[0xFF]),
    (0x86, &[0xFF]),
    (0x87, &[0xFF]),
    (0x88, &[0x0A]),
    (0x89, &[0x21]),
    (0x8A, &[0x00]),
    (0x8B, &[0x80]),
    (0x8C, &[0x01]),
    (0x8D, &[0x01]),
    (0x8E, &[0xFF]),
    (0x8F, &[0xFF]),
    // Display Function Control (6.3.3, p.158): SS = 1, source S360 -> S1.
    (0xB6, &[0x00, 0x20]),
    // Memory Access Control (6.2.18, p.127): BGR. Replaced by Config.
    (CMD_MADCTL, &[0x08]),
    // Pixel Format Set (6.2.22, p.135): DBI = 0b101, 16 bits per pixel.
    (0x3A, &[0x05]),
    (0x90, &[0x08, 0x08, 0x08, 0x08]),
    (0xBD, &[0x06]),
    (0xBC, &[0x00]),
    (0xFF, &[0x60, 0x01, 0x04]),
    // Power Control 2 and 3 (6.4.4, p.168; 6.4.5, p.169).
    (0xC3, &[0x13]),
    (0xC4, &[0x13]),
    // Power Control 4 (6.4.6, p.170).
    (0xC9, &[0x22]),
    (0xBE, &[0x11]),
    (0xE1, &[0x10, 0x0E]),
    (0xDF, &[0x21, 0x0C, 0x02]),
    // SET_GAMMA1 to SET_GAMMA4 (6.4.10 to 6.4.13, pp.174-180).
    (0xF0, &[0x45, 0x09, 0x08, 0x08, 0x26, 0x2A]),
    (0xF1, &[0x43, 0x70, 0x72, 0x36, 0x37, 0x6F]),
    (0xF2, &[0x45, 0x09, 0x08, 0x08, 0x26, 0x2A]),
    (0xF3, &[0x43, 0x70, 0x72, 0x36, 0x37, 0x6F]),
    (0xED, &[0x1B, 0x0B]),
    (0xAE, &[0x77]),
    (0xCD, &[0x63]),
    (
        0x70,
        &[0x07, 0x07, 0x04, 0x0E, 0x0F, 0x09, 0x07, 0x08, 0x03],
    ),
    // Frame Rate (6.4.1, p.164).
    (0xE8, &[0x34]),
    (
        0x62,
        &[
            0x18, 0x0D, 0x71, 0xED, 0x70, 0x70, 0x18, 0x0F, 0x71, 0xEF, 0x70, 0x70,
        ],
    ),
    (
        0x63,
        &[
            0x18, 0x11, 0x71, 0xF1, 0x70, 0x70, 0x18, 0x13, 0x71, 0xF3, 0x70, 0x70,
        ],
    ),
    (0x64, &[0x28, 0x29, 0xF1, 0x01, 0xF1, 0x00, 0x07]),
    (
        0x66,
        &[0x3C, 0x00, 0xCD, 0x67, 0x45, 0x45, 0x10, 0x00, 0x00, 0x00],
    ),
    (
        0x67,
        &[0x00, 0x3C, 0x00, 0x00, 0x00, 0x01, 0x54, 0x10, 0x32, 0x98],
    ),
    (0x74, &[0x10, 0x85, 0x80, 0x00, 0x00, 0x4E, 0x00]),
    (0x98, &[0x3E, 0x07]),
    // Tearing Effect Line ON (6.2.17, p.125).
    (0x35, &[]),
    // Display Inversion ON (6.2.8, p.108). Replaced by Config.
    (CMD_INVON, &[]),
];

/// GC9A01 display controller on a 240 x 240 round module.
///
/// The driver owns the SPI device (chip select is the `SpiDevice`'s job), the
/// data/command and reset output pins, a delay provider and an optional
/// backlight pin.
#[derive(Debug)]
pub struct Gc9a01<SPI, DC, RST, DELAY, BL = NoBacklight> {
    spi: SPI,
    dc: DC,
    rst: RST,
    delay: DELAY,
    backlight: BL,
    config: Config,
}

impl<SPI, DC, RST, DELAY> Gc9a01<SPI, DC, RST, DELAY> {
    /// Creates a driver with the default [`Config`] and no backlight pin. No
    /// bus traffic happens until [`init`](Self::init).
    #[must_use]
    pub const fn new(spi: SPI, dc: DC, rst: RST, delay: DELAY) -> Self {
        Self::with_config(spi, dc, rst, delay, Config::DEFAULT)
    }

    /// Creates a driver with an explicit [`Config`].
    #[must_use]
    pub const fn with_config(spi: SPI, dc: DC, rst: RST, delay: DELAY, config: Config) -> Self {
        Self {
            spi,
            dc,
            rst,
            delay,
            backlight: NoBacklight,
            config,
        }
    }
}

impl<SPI, DC, RST, DELAY, BL> Gc9a01<SPI, DC, RST, DELAY, BL> {
    /// Adds a backlight pin (BLK on the module, high = on). The driver does
    /// not change the pin until [`set_backlight`](Self::set_backlight).
    #[must_use]
    pub fn with_backlight<PIN>(self, backlight: PIN) -> Gc9a01<SPI, DC, RST, DELAY, PIN> {
        Gc9a01 {
            spi: self.spi,
            dc: self.dc,
            rst: self.rst,
            delay: self.delay,
            backlight,
            config: self.config,
        }
    }

    /// Returns the configuration in use, including changes made by
    /// [`set_orientation`](Self::set_orientation) and
    /// [`set_inversion`](Self::set_inversion).
    #[must_use]
    pub const fn config(&self) -> Config {
        self.config
    }

    /// Returns the owned peripherals.
    #[must_use]
    pub fn release(self) -> (SPI, DC, RST, DELAY, BL) {
        (self.spi, self.dc, self.rst, self.delay, self.backlight)
    }
}
