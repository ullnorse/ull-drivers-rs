//! Xbox Wireless Controller BLE HOGP input report parser, GATT Report Reference helpers,
//! and rumble output encoder.
//!
//! Targets the 16-byte (raw GATT notification) / 17-byte (Report-ID-prefixed) BLE HOGP report
//! layout used by Xbox Series X|S (Model 1914) and LESC-updated 5.x Xbox One S (Model 1708)
//! controllers. Older legacy-pairing 15-byte Model 1708 firmwares are out of scope.

use core::fmt;
use core::ops::{BitAnd, BitAndAssign, BitOr, BitOrAssign, Not};

/// HID Protocol Mode characteristic (`0x2A4E`) value selecting Report Protocol Mode (`0x01`).
pub const PROTOCOL_MODE_REPORT: u8 = 0x01;

/// BLE GATT Report Reference (`0x2908`) report type byte for an Input Report (`0x01`).
pub const REPORT_TYPE_INPUT: u8 = 0x01;

/// BLE GATT Report Reference (`0x2908`) report type byte for an Output Report (`0x02`).
pub const REPORT_TYPE_OUTPUT: u8 = 0x02;

/// BLE GATT Report Reference (`0x2908`) report type byte for a Feature Report (`0x03`).
pub const REPORT_TYPE_FEATURE: u8 = 0x03;

/// HID report direction/category encoded in byte 1 of a BLE GATT Report Reference descriptor (`0x2908`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[repr(u8)]
pub enum ReportType {
    /// Input report (`0x01`, controller to host).
    Input = REPORT_TYPE_INPUT,
    /// Output report (`0x02`, host to controller).
    Output = REPORT_TYPE_OUTPUT,
    /// Feature report (`0x03`, configuration/feature data).
    Feature = REPORT_TYPE_FEATURE,
}

/// Parsed 2-byte BLE GATT Report Reference descriptor (`0x2908`: `[report_id, report_type]`).
///
/// ```
/// use ull_xbox_ble::{ReportReference, ReportType};
///
/// let input_ref = ReportReference::parse(&[0x01, 0x01]).unwrap();
/// assert_eq!(input_ref.id, 1);
/// assert_eq!(input_ref.kind, ReportType::Input);
/// assert!(input_ref.is_gamepad_input());
///
/// let rumble_ref = ReportReference::parse(&[0x03, 0x02]).unwrap();
/// assert!(rumble_ref.is_rumble_output());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct ReportReference {
    /// HID Report ID (`bytes[0]`).
    pub id: u8,
    /// HID Report Type (`bytes[1]`).
    pub kind: ReportType,
}

impl ReportReference {
    /// Parses the 2-byte BLE GATT Report Reference descriptor (`0x2908`: `[report_id, report_type]`).
    ///
    /// Returns `None` if `bytes.len() != 2` or `bytes[1]` is not one of [`REPORT_TYPE_INPUT`] (`0x01`),
    /// [`REPORT_TYPE_OUTPUT`] (`0x02`), or [`REPORT_TYPE_FEATURE`] (`0x03`).
    #[must_use]
    pub const fn parse(bytes: &[u8]) -> Option<Self> {
        let [id, raw_kind] = *bytes else {
            return None;
        };
        let kind = match raw_kind {
            REPORT_TYPE_INPUT => ReportType::Input,
            REPORT_TYPE_OUTPUT => ReportType::Output,
            REPORT_TYPE_FEATURE => ReportType::Feature,
            _ => return None,
        };
        Some(Self { id, kind })
    }

    /// Returns `true` when this descriptor identifies the primary Xbox gamepad Input Report
    /// (`id == XboxReport::REPORT_ID` and `kind == ReportType::Input`).
    #[must_use]
    pub const fn is_gamepad_input(&self) -> bool {
        self.id == XboxReport::REPORT_ID && matches!(self.kind, ReportType::Input)
    }

    /// Returns `true` when this descriptor identifies the Xbox rumble Output Report
    /// (`id == Rumble::REPORT_ID` and `kind == ReportType::Output`).
    #[must_use]
    pub const fn is_rumble_output(&self) -> bool {
        self.id == Rumble::REPORT_ID && matches!(self.kind, ReportType::Output)
    }
}

/// Errors returned when parsing an Xbox BLE HID input report.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum ParseError {
    /// Input slice did not match the expected report length.
    InvalidLength {
        /// Expected byte length (`16` for body-only, `17` with Report ID).
        expected: usize,
        /// Actual slice length provided.
        actual: usize,
    },
    /// Leading Report ID byte did not match [`XboxReport::REPORT_ID`] (`0x01`).
    InvalidReportId(u8),
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLength { expected, actual } => {
                write!(
                    f,
                    "invalid Xbox HID report length: expected {expected} bytes, got {actual}"
                )
            }
            Self::InvalidReportId(id) => {
                write!(
                    f,
                    "invalid Xbox HID report ID: expected 0x01, got 0x{id:02X}"
                )
            }
        }
    }
}

impl core::error::Error for ParseError {}

/// 8-way D-pad / HID hat switch direction from report byte 12 (low nibble).
#[derive(Debug, Copy, Clone, Default, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[repr(u8)]
pub enum Dpad {
    /// Neutral / unpressed (`0`, or out-of-range hat values `9..=15`).
    #[default]
    Center = 0,
    /// Up (`1`).
    North = 1,
    /// Up-Right (`2`).
    NorthEast = 2,
    /// Right (`3`).
    East = 3,
    /// Down-Right (`4`).
    SouthEast = 4,
    /// Down (`5`).
    South = 5,
    /// Down-Left (`6`).
    SouthWest = 6,
    /// Left (`7`).
    West = 7,
    /// Up-Left (`8`).
    NorthWest = 8,
}

impl Dpad {
    /// Decodes a D-pad direction from raw report byte 12 (masking the low nibble).
    #[must_use]
    pub const fn from_raw(raw: u8) -> Self {
        match raw & 0x0F {
            1 => Self::North,
            2 => Self::NorthEast,
            3 => Self::East,
            4 => Self::SouthEast,
            5 => Self::South,
            6 => Self::SouthWest,
            7 => Self::West,
            8 => Self::NorthWest,
            _ => Self::Center,
        }
    }

    /// Returns `true` when the D-pad is centered.
    #[must_use]
    pub const fn is_centered(self) -> bool {
        matches!(self, Self::Center)
    }

    /// Returns `true` when Up (`North`, `NorthEast`, or `NorthWest`) is active.
    #[must_use]
    pub const fn is_up(self) -> bool {
        matches!(self, Self::North | Self::NorthEast | Self::NorthWest)
    }

    /// Returns `true` when Down (`South`, `SouthEast`, or `SouthWest`) is active.
    #[must_use]
    pub const fn is_down(self) -> bool {
        matches!(self, Self::South | Self::SouthEast | Self::SouthWest)
    }

    /// Returns `true` when Left (`West`, `NorthWest`, or `SouthWest`) is active.
    #[must_use]
    pub const fn is_left(self) -> bool {
        matches!(self, Self::West | Self::NorthWest | Self::SouthWest)
    }

    /// Returns `true` when Right (`East`, `NorthEast`, or `SouthEast`) is active.
    #[must_use]
    pub const fn is_right(self) -> bool {
        matches!(self, Self::East | Self::NorthEast | Self::SouthEast)
    }
}

/// Bitmask of pressed digital buttons in an Xbox BLE input report
/// (Xbox Series X|S Model 1914 and LESC-updated 5.x Xbox One S Model 1708).
///
/// Follows the standard Linux `hid-microsoft` / Xbox BLE HOGP bit layout across
/// report bytes 13, 14, and 15 (including the `0x04`/`0x20` padding gaps in byte 13
/// and the `0x01`/`0x02` gaps in byte 14). Older legacy-pairing 15-byte Model 1708
/// firmwares use a different layout and are out of scope.
#[derive(Debug, Copy, Clone, Default, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Buttons(u32);

impl Buttons {
    /// No buttons pressed.
    pub const NONE: Self = Self(0);
    /// `A` button (byte 13, `1 << 0`).
    pub const A: Self = Self(1 << 0);
    /// `B` button (byte 13, `1 << 1`).
    pub const B: Self = Self(1 << 1);
    /// `X` button (byte 13, `1 << 3`).
    pub const X: Self = Self(1 << 3);
    /// `Y` button (byte 13, `1 << 4`).
    pub const Y: Self = Self(1 << 4);
    /// Left bumper `LB` (byte 13, `1 << 6`).
    pub const LB: Self = Self(1 << 6);
    /// Right bumper `RB` (byte 13, `1 << 7`).
    pub const RB: Self = Self(1 << 7);

    /// `View` button (byte 14, `1 << 2`).
    pub const VIEW: Self = Self(1 << (8 + 2));
    /// `Menu` button (byte 14, `1 << 3`).
    pub const MENU: Self = Self(1 << (8 + 3));
    /// `Xbox` / Guide button (byte 14, `1 << 4`).
    pub const XBOX: Self = Self(1 << (8 + 4));
    /// Left thumbstick click (byte 14, `1 << 5`).
    pub const L_STICK: Self = Self(1 << (8 + 5));
    /// Right thumbstick click (byte 14, `1 << 6`).
    pub const R_STICK: Self = Self(1 << (8 + 6));

    /// `Share` button on Model 1914 Series X|S controllers (byte 15, `1 << 0`).
    pub const SHARE: Self = Self(1 << 16);

    /// Mask covering every defined button bit.
    pub const ALL: Self = Self(
        Self::A.0
            | Self::B.0
            | Self::X.0
            | Self::Y.0
            | Self::LB.0
            | Self::RB.0
            | Self::VIEW.0
            | Self::MENU.0
            | Self::XBOX.0
            | Self::L_STICK.0
            | Self::R_STICK.0
            | Self::SHARE.0,
    );

    /// Decodes buttons from report body bytes 13, 14, and 15, discarding reserved gap bits.
    #[must_use]
    pub const fn from_report_bytes(byte13: u8, byte14: u8, byte15: u8) -> Self {
        let raw = (byte13 as u32) | ((byte14 as u32) << 8) | ((byte15 as u32) << 16);
        Self(raw & Self::ALL.0)
    }

    /// Creates a [`Buttons`] value from packed bits, discarding any undefined bits.
    #[must_use]
    pub const fn from_bits_truncate(bits: u32) -> Self {
        Self(bits & Self::ALL.0)
    }

    /// Returns the packed underlying bit representation.
    #[must_use]
    pub const fn bits(self) -> u32 {
        self.0
    }

    /// Returns `true` if no buttons are pressed.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Returns `true` if all bits in `other` are set in `self`.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    /// Returns `true` if any bit in `other` is set in `self`.
    #[must_use]
    pub const fn intersects(self, other: Self) -> bool {
        (self.0 & other.0) != 0
    }

    /// Returns `true` when the `A` button is pressed.
    #[must_use]
    pub const fn a(self) -> bool {
        self.contains(Self::A)
    }

    /// Returns `true` when the `B` button is pressed.
    #[must_use]
    pub const fn b(self) -> bool {
        self.contains(Self::B)
    }

    /// Returns `true` when the `X` button is pressed.
    #[must_use]
    pub const fn x(self) -> bool {
        self.contains(Self::X)
    }

    /// Returns `true` when the `Y` button is pressed.
    #[must_use]
    pub const fn y(self) -> bool {
        self.contains(Self::Y)
    }

    /// Returns `true` when Left Bumper (`LB`) is pressed.
    #[must_use]
    pub const fn lb(self) -> bool {
        self.contains(Self::LB)
    }

    /// Returns `true` when Right Bumper (`RB`) is pressed.
    #[must_use]
    pub const fn rb(self) -> bool {
        self.contains(Self::RB)
    }

    /// Returns `true` when the `View` button is pressed.
    #[must_use]
    pub const fn view(self) -> bool {
        self.contains(Self::VIEW)
    }

    /// Returns `true` when the `Menu` button is pressed.
    #[must_use]
    pub const fn menu(self) -> bool {
        self.contains(Self::MENU)
    }

    /// Returns `true` when the `Xbox` / Guide button is pressed.
    #[must_use]
    pub const fn xbox(self) -> bool {
        self.contains(Self::XBOX)
    }

    /// Returns `true` when the left thumbstick click is pressed.
    #[must_use]
    pub const fn left_stick(self) -> bool {
        self.contains(Self::L_STICK)
    }

    /// Returns `true` when the right thumbstick click is pressed.
    #[must_use]
    pub const fn right_stick(self) -> bool {
        self.contains(Self::R_STICK)
    }

    /// Returns `true` when the `Share` button is pressed.
    #[must_use]
    pub const fn share(self) -> bool {
        self.contains(Self::SHARE)
    }
}

impl BitOr for Buttons {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}

impl BitOrAssign for Buttons {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl BitAnd for Buttons {
    type Output = Self;

    fn bitand(self, rhs: Self) -> Self::Output {
        Self(self.0 & rhs.0)
    }
}

impl BitAndAssign for Buttons {
    fn bitand_assign(&mut self, rhs: Self) {
        self.0 &= rhs.0;
    }
}

impl Not for Buttons {
    type Output = Self;

    fn not(self) -> Self::Output {
        Self(!self.0 & Self::ALL.0)
    }
}

/// Decoded 16/17-byte BLE GATT HID input report for Xbox Wireless Controllers
/// (Xbox Series X|S Model 1914 and LESC-updated 5.x Xbox One S Model 1708, Report ID `0x01`).
///
/// Older legacy-pairing 15-byte Model 1708 firmwares use a different report layout and are
/// out of scope.
///
/// GATT notifications on characteristic `0x2A4D` deliver the 16-byte report body
/// **without** the leading 1-byte Report ID prefix; pass those slices to
/// [`XboxReport::parse`]. If your BLE stack includes the leading `0x01` Report ID
/// (17 bytes total), use [`XboxReport::parse_with_id`], or use [`XboxReport::parse_auto`]
/// to accept either format transparently.
///
/// ```
/// use ull_xbox_ble::{Dpad, XboxReport};
///
/// let mut body = [0u8; 16];
/// body[0..2].copy_from_slice(&0x8000u16.to_le_bytes()); // left_x center
/// body[2..4].copy_from_slice(&0x8000u16.to_le_bytes()); // left_y center
/// body[4..6].copy_from_slice(&0x8000u16.to_le_bytes()); // right_x center
/// body[6..8].copy_from_slice(&0x8000u16.to_le_bytes()); // right_y center
/// body[12] = 1; // D-pad North
/// body[13] = 1 << 0; // A pressed
///
/// let report = XboxReport::parse(&body).unwrap();
/// assert_eq!(report.left_x_signed(), 0);
/// assert_eq!(report.dpad, Dpad::North);
/// assert!(report.buttons.a());
/// ```
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct XboxReport {
    /// Left stick X axis (`0..=65535`, center `0x8000`, right is larger).
    pub left_x: u16,
    /// Left stick Y axis (`0` = full up, `65535` = full down, center `0x8000`).
    pub left_y: u16,
    /// Right stick X axis (`0..=65535`, center `0x8000`, right is larger).
    pub right_x: u16,
    /// Right stick Y axis (`0` = full up, `65535` = full down, center `0x8000`).
    pub right_y: u16,
    /// Left trigger (`0..=1023`, 10-bit unsigned).
    pub left_trigger: u16,
    /// Right trigger (`0..=1023`, 10-bit unsigned).
    pub right_trigger: u16,
    /// 8-way D-pad direction.
    pub dpad: Dpad,
    /// Digital button bitmask.
    pub buttons: Buttons,
}

impl Default for XboxReport {
    fn default() -> Self {
        Self {
            left_x: 0x8000,
            left_y: 0x8000,
            right_x: 0x8000,
            right_y: 0x8000,
            left_trigger: 0,
            right_trigger: 0,
            dpad: Dpad::Center,
            buttons: Buttons::NONE,
        }
    }
}

impl XboxReport {
    /// Standard HID Input Report ID for Xbox BLE gamepad state (`0x01`).
    pub const REPORT_ID: u8 = 0x01;

    /// Length in bytes of the GATT notification report body (excluding Report ID).
    pub const REPORT_LEN: usize = 16;

    /// Parses a 16-byte GATT notification body (Report ID `0x01` stripped).
    ///
    /// # Errors
    ///
    /// Returns [`ParseError::InvalidLength`] if `data.len() != 16`.
    pub fn parse(data: &[u8]) -> Result<Self, ParseError> {
        if data.len() != Self::REPORT_LEN {
            return Err(ParseError::InvalidLength {
                expected: Self::REPORT_LEN,
                actual: data.len(),
            });
        }

        let left_x = u16::from_le_bytes([data[0], data[1]]);
        let left_y = u16::from_le_bytes([data[2], data[3]]);
        let right_x = u16::from_le_bytes([data[4], data[5]]);
        let right_y = u16::from_le_bytes([data[6], data[7]]);
        let left_trigger = u16::from_le_bytes([data[8], data[9]]) & 0x03FF;
        let right_trigger = u16::from_le_bytes([data[10], data[11]]) & 0x03FF;
        let dpad = Dpad::from_raw(data[12]);
        let buttons = Buttons::from_report_bytes(data[13], data[14], data[15]);

        Ok(Self {
            left_x,
            left_y,
            right_x,
            right_y,
            left_trigger,
            right_trigger,
            dpad,
            buttons,
        })
    }

    /// Parses a 17-byte HID input report starting with Report ID [`XboxReport::REPORT_ID`] (`0x01`).
    ///
    /// # Errors
    ///
    /// Returns [`ParseError::InvalidLength`] if `data.len() != 17`, or
    /// [`ParseError::InvalidReportId`] if `data[0] != 0x01`.
    pub fn parse_with_id(data: &[u8]) -> Result<Self, ParseError> {
        if data.len() != Self::REPORT_LEN + 1 {
            return Err(ParseError::InvalidLength {
                expected: Self::REPORT_LEN + 1,
                actual: data.len(),
            });
        }
        if data[0] != Self::REPORT_ID {
            return Err(ParseError::InvalidReportId(data[0]));
        }
        Self::parse(&data[1..])
    }

    /// Parses either a 16-byte raw GATT Input Report notification ([`XboxReport::parse`])
    /// or a 17-byte Report-ID-prefixed report ([`XboxReport::parse_with_id`]).
    ///
    /// Returns `None` for any other length (including 15-byte legacy packets or shorter Guide
    /// reports) or when a 17-byte slice does not start with [`XboxReport::REPORT_ID`] (`0x01`).
    #[must_use]
    pub fn parse_auto(bytes: &[u8]) -> Option<Self> {
        if bytes.len() == Self::REPORT_LEN {
            Self::parse(bytes).ok()
        } else if bytes.len() == Self::REPORT_LEN + 1 {
            Self::parse_with_id(bytes).ok()
        } else {
            None
        }
    }

    /// Left stick X centered around zero (`-32768..=32767`, `0x8000` -> `0`).
    #[must_use]
    pub const fn left_x_signed(&self) -> i16 {
        self.left_x.wrapping_sub(0x8000) as i16
    }

    /// Left stick Y centered around zero (`-32768..=32767`, `0x8000` -> `0`, up is negative).
    #[must_use]
    pub const fn left_y_signed(&self) -> i16 {
        self.left_y.wrapping_sub(0x8000) as i16
    }

    /// Right stick X centered around zero (`-32768..=32767`, `0x8000` -> `0`).
    #[must_use]
    pub const fn right_x_signed(&self) -> i16 {
        self.right_x.wrapping_sub(0x8000) as i16
    }

    /// Right stick Y centered around zero (`-32768..=32767`, `0x8000` -> `0`, up is negative).
    #[must_use]
    pub const fn right_y_signed(&self) -> i16 {
        self.right_y.wrapping_sub(0x8000) as i16
    }

    /// Left stick X normalized to `-1000..=1000` using integer arithmetic.
    #[must_use]
    pub const fn left_x_norm(&self) -> i16 {
        signed_to_thousandths(self.left_x_signed())
    }

    /// Left stick Y normalized to `-1000..=1000` (up is negative) using integer arithmetic.
    #[must_use]
    pub const fn left_y_norm(&self) -> i16 {
        signed_to_thousandths(self.left_y_signed())
    }

    /// Right stick X normalized to `-1000..=1000` using integer arithmetic.
    #[must_use]
    pub const fn right_x_norm(&self) -> i16 {
        signed_to_thousandths(self.right_x_signed())
    }

    /// Right stick Y normalized to `-1000..=1000` (up is negative) using integer arithmetic.
    #[must_use]
    pub const fn right_y_norm(&self) -> i16 {
        signed_to_thousandths(self.right_y_signed())
    }

    /// Left trigger normalized to `0..=1000` using integer arithmetic.
    #[must_use]
    pub const fn left_trigger_norm(&self) -> u16 {
        trigger_to_thousandths(self.left_trigger)
    }

    /// Right trigger normalized to `0..=1000` using integer arithmetic.
    #[must_use]
    pub const fn right_trigger_norm(&self) -> u16 {
        trigger_to_thousandths(self.right_trigger)
    }
}

const fn signed_to_thousandths(val: i16) -> i16 {
    let scaled = (val as i32 * 1000) / 32767;
    if scaled > 1000 {
        1000
    } else if scaled < -1000 {
        -1000
    } else {
        scaled as i16
    }
}

const fn trigger_to_thousandths(raw: u16) -> u16 {
    let clamped = if raw > 1023 { 1023 } else { raw };
    ((clamped as u32 * 1000) / 1023) as u16
}

/// 8-byte Xbox BLE HID rumble output report encoder (Report ID `0x03`).
///
/// Write [`Rumble::to_bytes`] to the GATT HID Output Report characteristic for
/// Report ID `0x03`, or [`Rumble::to_bytes_with_id`] if your transport expects
/// the leading Report ID byte.
///
/// ```
/// use ull_xbox_ble::Rumble;
///
/// let cmd = Rumble::pulse(200, 100, 25);
/// assert_eq!(cmd.to_bytes(), [Rumble::ENABLE_MAIN, 0, 0, 200, 100, 25, 0, 0]);
/// ```
#[derive(Debug, Copy, Clone, Default, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Rumble {
    /// Bitmask of enabled actuators (`ENABLE_WEAK`, `ENABLE_STRONG`, `ENABLE_RIGHT_TRIGGER`, `ENABLE_LEFT_TRIGGER`).
    pub enable_mask: u8,
    /// Left trigger impulse motor strength (`0..=255`).
    pub left_trigger: u8,
    /// Right trigger impulse motor strength (`0..=255`).
    pub right_trigger: u8,
    /// Heavy/low-frequency left grip motor strength (`0..=255`).
    pub strong_motor: u8,
    /// Light/high-frequency right grip motor strength (`0..=255`).
    pub weak_motor: u8,
    /// Active pulse duration in 10 ms steps (`0..=255`).
    pub duration_10ms: u8,
    /// Delay before starting the pulse in 10 ms steps (`0..=255`).
    pub delay_10ms: u8,
    /// Number of repeat cycles after the initial pulse (`0` = play once).
    pub loop_count: u8,
}

impl Rumble {
    /// HID Output Report ID for Xbox rumble commands (`0x03`).
    pub const REPORT_ID: u8 = 0x03;

    /// Length in bytes of the rumble report body (excluding Report ID).
    pub const REPORT_LEN: usize = 8;

    /// Enable bit for the weak (right grip) motor (`0x01`).
    pub const ENABLE_WEAK: u8 = 0x01;
    /// Enable bit for the strong (left grip) motor (`0x02`).
    pub const ENABLE_STRONG: u8 = 0x02;
    /// Enable bit for the right trigger impulse motor (`0x04`).
    pub const ENABLE_RIGHT_TRIGGER: u8 = 0x04;
    /// Enable bit for the left trigger impulse motor (`0x08`).
    pub const ENABLE_LEFT_TRIGGER: u8 = 0x08;
    /// Enable mask for both main grip motors (`0x03`).
    pub const ENABLE_MAIN: u8 = Self::ENABLE_WEAK | Self::ENABLE_STRONG;
    /// Enable mask for all four motors (`0x0F`).
    pub const ENABLE_ALL: u8 =
        Self::ENABLE_MAIN | Self::ENABLE_RIGHT_TRIGGER | Self::ENABLE_LEFT_TRIGGER;

    /// Command that stops all rumble actuators.
    pub const STOP: Self = Self {
        enable_mask: 0,
        left_trigger: 0,
        right_trigger: 0,
        strong_motor: 0,
        weak_motor: 0,
        duration_10ms: 0,
        delay_10ms: 0,
        loop_count: 0,
    };

    /// Creates a single rumble pulse on the main strong/weak grip motors.
    #[must_use]
    pub const fn pulse(strong_motor: u8, weak_motor: u8, duration_10ms: u8) -> Self {
        let mut enable_mask = 0u8;
        if weak_motor > 0 {
            enable_mask |= Self::ENABLE_WEAK;
        }
        if strong_motor > 0 {
            enable_mask |= Self::ENABLE_STRONG;
        }
        Self {
            enable_mask,
            left_trigger: 0,
            right_trigger: 0,
            strong_motor,
            weak_motor,
            duration_10ms,
            delay_10ms: 0,
            loop_count: 0,
        }
    }

    /// Short subtle haptic tick (60 ms on the weak grip motor) for gear shifts (`LB`/`RB`) or toggles.
    ///
    /// ```
    /// use ull_xbox_ble::Rumble;
    ///
    /// assert_eq!(Rumble::tick().to_bytes(), [Rumble::ENABLE_WEAK, 0, 0, 0, 55, 6, 0, 0]);
    /// ```
    #[must_use]
    pub const fn tick() -> Self {
        Self::pulse(0, 55, 6)
    }

    /// Sharp, distinct haptic kick (120 ms on both grip motors) for emergency stop (`B`).
    ///
    /// ```
    /// use ull_xbox_ble::Rumble;
    ///
    /// assert_eq!(Rumble::thump().to_bytes(), [Rumble::ENABLE_MAIN, 0, 0, 120, 60, 12, 0, 0]);
    /// ```
    #[must_use]
    pub const fn thump() -> Self {
        Self::pulse(120, 60, 12)
    }

    /// Encodes the 8-byte GATT Output Report body for Report ID `0x03`.
    #[must_use]
    pub const fn to_bytes(self) -> [u8; Self::REPORT_LEN] {
        [
            self.enable_mask,
            self.left_trigger,
            self.right_trigger,
            self.strong_motor,
            self.weak_motor,
            self.duration_10ms,
            self.delay_10ms,
            self.loop_count,
        ]
    }

    /// Encodes the 9-byte Output Report prefixed with Report ID [`Rumble::REPORT_ID`] (`0x03`).
    #[must_use]
    pub const fn to_bytes_with_id(self) -> [u8; Self::REPORT_LEN + 1] {
        [
            Self::REPORT_ID,
            self.enable_mask,
            self.left_trigger,
            self.right_trigger,
            self.strong_motor,
            self.weak_motor,
            self.duration_10ms,
            self.delay_10ms,
            self.loop_count,
        ]
    }
}
