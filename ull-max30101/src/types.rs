// Datasheet: Maxim MAX30101, 19-8453 Rev 2, 9/18. Page numbers below are the
// printed page numbers ("Maxim Integrated | NN" in the footer).

/// 7-bit I2C address `0b1010111`, Table 17 (p. 30): write address 0xAE, read
/// address 0xAF. The address is fixed, the device has no address pins.
const DEFAULT_ADDRESS: u8 = 0x57;

/// PART_ID (0xFF) value, register map (p. 12).
pub(crate) const PART_ID: u8 = 0x15;

/// Depth of the circular FIFO, "FIFO Data Register" (p. 15). The read, write
/// pointers are 5 bits wide, so they wrap at 32.
pub(crate) const FIFO_DEPTH: u8 = 32;
const FIFO_POINTER_MASK: u8 = 0x1F;

/// Each active channel stores one 3-byte word in the FIFO (p. 15).
pub(crate) const BYTES_PER_CHANNEL: usize = 3;
/// Used multi-LED slots: one per LED, Table 9 (p. 22).
const MAX_SLOTS: usize = 3;

/// Mode config (0x09), `MODE[2:0]`, Table 4 (p. 19).
const MODE_HEART_RATE: u8 = 0b010;
const MODE_SPO2: u8 = 0b011;
const MODE_MULTI_LED: u8 = 0b111;

const FIFO_ROLLOVER: u8 = 1 << 4;
const FIFO_SMP_AVE_SHIFT: u8 = 5;

/// SpO2 config (0x0A): `SPO2_ADC_RGE[1:0]` bits 6:5, `SPO2_SR[2:0]` bits 4:2,
/// `LED_PW[1:0]` bits 1:0, bit 7 reserved (p. 19).
const SPO2_RANGE_SHIFT: u8 = 5;
const SPO2_RATE_SHIFT: u8 = 2;

/// Interrupt status 1 (0x00) bits, p. 13: A_FULL 7, PPG_RDY 6, ALC_OVF 5,
/// PWR_RDY 0. Interrupt status 2 (0x01): DIE_TEMP_RDY bit 1.
const INT1_A_FULL: u8 = 1 << 7;
const INT1_PPG_RDY: u8 = 1 << 6;
const INT1_ALC_OVF: u8 = 1 << 5;
const INT1_PWR_RDY: u8 = 1 << 0;
pub(crate) const INT2_DIE_TEMP_RDY: u8 = 1 << 1;

/// Driver result type.
pub type Result<T, E> = core::result::Result<T, Error<E>>;

/// MAX30101 I2C address.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Address(u8);

impl Address {
    /// `0x57`, the only address the device responds to.
    pub const DEFAULT: Self = Self(DEFAULT_ADDRESS);

    /// Creates an address from a supported 7-bit sensor address (`0x57`).
    #[must_use]
    pub const fn custom(address: u8) -> Option<Self> {
        if address == DEFAULT_ADDRESS {
            Some(Self(address))
        } else {
            None
        }
    }

    /// Returns the 7-bit I2C address.
    #[must_use]
    pub const fn as_u8(self) -> u8 {
        self.0
    }
}

impl Default for Address {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Driver errors.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum Error<BusError> {
    /// Bus error from the HAL.
    Bus(BusError),
    /// PART_ID did not read `0x15`.
    UnexpectedPartId(u8),
    /// FIFO read before [`crate::Max30101::configure`], or after a reset.
    NotConfigured,
    /// The requested configuration is not representable or not allowed.
    InvalidConfig,
    /// MODE.RESET did not clear after a reset.
    ResetTimeout,
    /// The die temperature conversion did not finish in time.
    TemperatureTimeout,
}

impl<BusError> core::fmt::Display for Error<BusError>
where
    BusError: core::fmt::Debug,
{
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Bus(error) => write!(f, "pulse oximeter bus error: {error:?}"),
            Self::UnexpectedPartId(id) => {
                write!(f, "unexpected part id 0x{id:02X}, expected 0x{PART_ID:02X}")
            }
            Self::NotConfigured => f.write_str("device not configured"),
            Self::InvalidConfig => f.write_str("invalid configuration"),
            Self::ResetTimeout => f.write_str("reset did not complete"),
            Self::TemperatureTimeout => f.write_str("die temperature conversion timed out"),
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
            _ => None,
        }
    }
}

/// One of the three LEDs. The green LED exists on the MAX30101 only (the
/// MAX30102 has no green LED).
///
/// LED1 is red, LED2 is IR; LED3 and LED4 both drive green, Table 9 (p. 22).
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Led {
    /// LED1, 660 nm.
    Red,
    /// LED2, 880 nm.
    Ir,
    /// LED3 and LED4, 537 nm.
    Green,
}

impl Led {
    /// SLOTx code, Table 9 (p. 22). Code 000 disables the slot.
    const fn slot_code(self) -> u8 {
        match self {
            Self::Red => 0b001,
            Self::Ir => 0b010,
            Self::Green => 0b011,
        }
    }
}

/// Multi-LED time slots, registers 0x11 and 0x12 (Table 9, p. 22).
///
/// Each FIFO sample holds one channel per used slot, in slot order. One to
/// three LEDs, each at most once, fill SLOT1 onwards; SLOT4 stays disabled.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Slots {
    /// The first `len` entries are used; the rest are always `Led::Red`.
    leds: [Led; MAX_SLOTS],
    len: u8,
}

impl Slots {
    /// Heart-rate mode layout: red only.
    const RED: Self = Self {
        leds: [Led::Red; MAX_SLOTS],
        len: 1,
    };
    /// SpO2 mode layout: red, then IR.
    const RED_IR: Self = Self {
        leds: [Led::Red, Led::Ir, Led::Red],
        len: 2,
    };

    /// Assigns `leds` to SLOT1 onwards. Returns `None` unless there are one
    /// to three LEDs and none repeats; [`Sample`] could not tell two
    /// channels of one LED apart.
    #[must_use]
    pub const fn new(leds: &[Led]) -> Option<Self> {
        if leds.is_empty() || leds.len() > MAX_SLOTS {
            return None;
        }
        let mut slots = [Led::Red; MAX_SLOTS];
        let mut seen = 0u8; // One bit per LED, indexed by its slot code.
        let mut i = 0;
        while i < leds.len() {
            let bit = 1 << leds[i].slot_code();
            if seen & bit != 0 {
                return None;
            }
            seen |= bit;
            slots[i] = leds[i];
            i += 1;
        }
        Some(Self {
            leds: slots,
            len: leds.len() as u8,
        })
    }

    /// The LED in each used slot, SLOT1 first.
    #[must_use]
    pub const fn leds(&self) -> &[Led] {
        self.leds.split_at(self.len as usize).0
    }

    /// Number of used slots, 1 to 3.
    #[must_use]
    pub const fn count(self) -> usize {
        self.len as usize
    }

    /// SLOT1/SLOT2 (0x11) and SLOT3/SLOT4 (0x12) register values, Table 9
    /// (p. 22): the odd slot in bits 2:0, the even slot in bits 6:4. Unused
    /// slots and SLOT4 are 000.
    pub(crate) const fn registers(self) -> [u8; 2] {
        [self.code(0) | (self.code(1) << 4), self.code(2)]
    }

    /// SLOTx code of slot index `slot`, 000 if unused.
    const fn code(self, slot: usize) -> u8 {
        if slot < self.len as usize {
            self.leds[slot].slot_code()
        } else {
            0
        }
    }
}

/// Operating mode, `MODE[2:0]` (Table 4, p. 19). Codes `000`, `001` and
/// `100`..`110` are "do not use" and are not modelled.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Mode {
    /// Heart-rate mode (code 010): red LED only.
    HeartRate,
    /// SpO2 mode (code 011): red, then IR.
    Spo2,
    /// Multi-LED mode (code 111): the LEDs in the given slots.
    MultiLed(Slots),
}

impl Mode {
    /// `MODE[2:0]` code.
    pub(crate) const fn bits(self) -> u8 {
        match self {
            Self::HeartRate => MODE_HEART_RATE,
            Self::Spo2 => MODE_SPO2,
            Self::MultiLed(_) => MODE_MULTI_LED,
        }
    }

    /// The LED of each FIFO channel in this mode.
    #[must_use]
    pub const fn slots(self) -> Slots {
        match self {
            Self::HeartRate => Slots::RED,
            Self::Spo2 => Slots::RED_IR,
            Self::MultiLed(slots) => slots,
        }
    }
}

/// SpO2 ADC full-scale range, `SPO2_ADC_RGE[1:0]` (Table 5, p. 19).
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum AdcRange {
    /// 2048 nA full scale (code 00).
    Na2048 = 0b00,
    /// 4096 nA (code 01).
    Na4096 = 0b01,
    /// 8192 nA (code 10).
    Na8192 = 0b10,
    /// 16384 nA (code 11).
    Na16384 = 0b11,
}

impl AdcRange {
    /// Full-scale input current in nA.
    #[must_use]
    pub const fn full_scale_na(self) -> u16 {
        2048 << (self as u16)
    }
}

/// Samples per second, `SPO2_SR[2:0]` (Table 6, p. 20). One sample is one pulse
/// of every active LED.
///
/// The allowed rate depends on the pulse width and mode (Tables 11 and 12,
/// p. 24); see [`Self::is_allowed`].
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum SampleRate {
    /// 50 samples per second (code 000).
    Hz50 = 0b000,
    /// 100 (code 001).
    Hz100 = 0b001,
    /// 200 (code 010).
    Hz200 = 0b010,
    /// 400 (code 011).
    Hz400 = 0b011,
    /// 800 (code 100).
    Hz800 = 0b100,
    /// 1000 (code 101).
    Hz1000 = 0b101,
    /// 1600 (code 110).
    Hz1600 = 0b110,
    /// 3200 (code 111).
    Hz3200 = 0b111,
}

impl SampleRate {
    /// Samples per second.
    #[must_use]
    pub const fn hz(self) -> u16 {
        match self {
            Self::Hz50 => 50,
            Self::Hz100 => 100,
            Self::Hz200 => 200,
            Self::Hz400 => 400,
            Self::Hz800 => 800,
            Self::Hz1000 => 1000,
            Self::Hz1600 => 1600,
            Self::Hz3200 => 3200,
        }
    }

    /// Whether the datasheet allows this rate with `pulse_width` in `mode`.
    ///
    /// If a combination is not allowed the device silently programs the
    /// highest possible rate instead (p. 20), so [`Config`] rejects it. The
    /// limit depends on how many LEDs pulse per sample (Tables 11 and 12,
    /// p. 24):
    ///
    /// - one LED (HR mode, or one multi-LED slot): Table 12;
    /// - two LEDs (SpO2 mode, or two slots): Table 11;
    /// - three slots: the datasheet has no table. Table 11 is checked at twice
    ///   the rate, i.e. as four pulses per sample period, which is a
    ///   conservative bound.
    #[must_use]
    pub const fn is_allowed(self, pulse_width: PulseWidth, mode: Mode) -> bool {
        let widest = match mode.slots().count() {
            1 => self.widest_with_one_led(),
            2 => self.widest_with_two_leds(),
            _ => self.doubled().widest_with_two_leds(),
        };
        match widest {
            Some(widest) => (pulse_width as u8) <= (widest as u8),
            None => false,
        }
    }

    /// Widest pulse width Table 12 (HR mode) allows at this rate.
    const fn widest_with_one_led(self) -> Option<PulseWidth> {
        match self {
            Self::Hz1600 => Some(PulseWidth::Us215),
            Self::Hz3200 => Some(PulseWidth::Us69),
            _ => Some(PulseWidth::Us411),
        }
    }

    /// Widest pulse width Table 11 (SpO2 mode) allows at this rate.
    const fn widest_with_two_leds(self) -> Option<PulseWidth> {
        match self {
            Self::Hz50 | Self::Hz100 | Self::Hz200 | Self::Hz400 => Some(PulseWidth::Us411),
            Self::Hz800 => Some(PulseWidth::Us215),
            Self::Hz1000 => Some(PulseWidth::Us118),
            Self::Hz1600 => Some(PulseWidth::Us69),
            Self::Hz3200 => None,
        }
    }

    /// The rate at twice this one, or the next listed rate above it (2000
    /// is not a rate, so 1000 doubles to 3200).
    const fn doubled(self) -> Self {
        match self {
            Self::Hz50 => Self::Hz100,
            Self::Hz100 => Self::Hz200,
            Self::Hz200 => Self::Hz400,
            Self::Hz400 => Self::Hz800,
            Self::Hz800 => Self::Hz1600,
            Self::Hz1000 | Self::Hz1600 | Self::Hz3200 => Self::Hz3200,
        }
    }
}

/// LED pulse width, `LED_PW[1:0]` (Table 7, p. 20). It also sets the ADC
/// resolution. Red, IR and green share one pulse width.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum PulseWidth {
    /// 69 us (68.95), 15-bit ADC (code 00).
    Us69 = 0b00,
    /// 118 us (117.78), 16-bit (code 01).
    Us118 = 0b01,
    /// 215 us (215.44), 17-bit (code 10).
    Us215 = 0b10,
    /// 411 us (410.75), 18-bit (code 11).
    Us411 = 0b11,
}

impl PulseWidth {
    /// Nominal pulse width in microseconds.
    #[must_use]
    pub const fn microseconds(self) -> u16 {
        match self {
            Self::Us69 => 69,
            Self::Us118 => 118,
            Self::Us215 => 215,
            Self::Us411 => 411,
        }
    }

    /// ADC resolution that goes with this pulse width.
    #[must_use]
    pub const fn resolution(self) -> AdcResolution {
        match self {
            Self::Us69 => AdcResolution::Bits15,
            Self::Us118 => AdcResolution::Bits16,
            Self::Us215 => AdcResolution::Bits17,
            Self::Us411 => AdcResolution::Bits18,
        }
    }
}

/// ADC resolution (Table 7, p. 20).
///
/// FIFO data is left-justified: the MSB is always in bit 17 of the 3-byte
/// word whatever the resolution (Tables 1 and 2, pp. 15-16).
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum AdcResolution {
    /// 15 bits.
    Bits15,
    /// 16 bits.
    Bits16,
    /// 17 bits.
    Bits17,
    /// 18 bits.
    Bits18,
}

impl AdcResolution {
    /// Number of significant bits.
    #[must_use]
    pub const fn bits(self) -> u8 {
        match self {
            Self::Bits15 => 15,
            Self::Bits16 => 16,
            Self::Bits17 => 17,
            Self::Bits18 => 18,
        }
    }

    /// Decodes one 3-byte FIFO word into a right-justified ADC code
    /// (`0..2^bits`).
    ///
    /// Bits 23:18 of the word are unused (p. 16) and are masked off; the
    /// remaining 18-bit left-justified value is shifted right by
    /// `18 - bits`.
    ///
    /// # Examples
    ///
    /// ```
    /// use ull_max30101::AdcResolution;
    ///
    /// assert_eq!(AdcResolution::Bits18.decode([0xFE, 0x34, 0x56]), 0x23456);
    /// assert_eq!(AdcResolution::Bits16.decode([0x02, 0x34, 0x56]), 0x8D15);
    /// ```
    #[must_use]
    pub const fn decode(self, bytes: [u8; 3]) -> u32 {
        let word = ((bytes[0] as u32) << 16) | ((bytes[1] as u32) << 8) | bytes[2] as u32;
        (word & 0x3_FFFF) >> (18 - self.bits() as u32)
    }
}

/// Sample averaging, `SMP_AVE[2:0]` (Table 3, p. 18): adjacent samples are
/// averaged on chip and decimated before they reach the FIFO.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum SampleAveraging {
    /// No averaging (code 000).
    X1 = 0b000,
    /// 2 samples (code 001).
    X2 = 0b001,
    /// 4 samples (code 010).
    X4 = 0b010,
    /// 8 samples (code 011).
    X8 = 0b011,
    /// 16 samples (code 100).
    X16 = 0b100,
    /// 32 samples (codes 101, 110 and 111 all mean 32; code 101 is written).
    X32 = 0b101,
}

impl SampleAveraging {
    /// Number of samples averaged into one FIFO sample.
    #[must_use]
    pub const fn samples(self) -> u8 {
        1 << (self as u8)
    }
}

/// FIFO almost-full threshold, FIFO_A_FULL (0x08 bits 3:0, p. 18), as the
/// number of unread samples at which the A_FULL interrupt fires.
///
/// The register stores `32 - unread`: code `0x0` fires at 32 unread samples,
/// `0xF` at 17. A threshold of 32 is not offered: a FIFO holding exactly 32
/// samples has equal pointers and a zero overflow counter, which reads as
/// empty (see [`FifoStatus::available`]).
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct AlmostFull(u8);

impl AlmostFull {
    /// Fires at 17 unread samples, the earliest point (code `0xF`).
    pub const MIN: Self = Self(0x0F);
    /// Fires at 31 unread samples, the latest usable point (code `0x1`).
    pub const MAX: Self = Self(0x01);

    /// Fires when `n` samples are unread. Returns `None` unless `n` is in
    /// `17..=31`.
    #[must_use]
    pub const fn unread(n: u8) -> Option<Self> {
        if n >= Self::MIN.unread_samples() && n <= Self::MAX.unread_samples() {
            Some(Self(FIFO_DEPTH - n))
        } else {
            None
        }
    }

    /// Number of unread samples at which A_FULL fires.
    #[must_use]
    pub const fn unread_samples(self) -> u8 {
        FIFO_DEPTH - self.0
    }

    /// FIFO_A_FULL code.
    const fn code(self) -> u8 {
        self.0
    }
}

impl Default for AlmostFull {
    /// 17 unread samples ([`Self::MIN`]).
    fn default() -> Self {
        Self::MIN
    }
}

/// FIFO configuration, register 0x08 (p. 18).
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct FifoConfig {
    /// SMP_AVE.
    pub averaging: SampleAveraging,
    /// FIFO_ROLLOVER_EN: when set the FIFO overwrites old data once full;
    /// when clear new samples are dropped (and counted in the overflow
    /// counter) until the FIFO is read or the pointers change.
    pub rollover: bool,
    /// A_FULL interrupt threshold.
    pub almost_full: AlmostFull,
}

impl FifoConfig {
    pub(crate) const fn register(self) -> u8 {
        ((self.averaging as u8) << FIFO_SMP_AVE_SHIFT)
            | if self.rollover { FIFO_ROLLOVER } else { 0 }
            | self.almost_full.code()
    }
}

impl Default for FifoConfig {
    /// Averaging of 4, rollover enabled, A_FULL at 17 unread samples.
    fn default() -> Self {
        Self {
            averaging: SampleAveraging::X4,
            rollover: true,
            almost_full: AlmostFull::default(),
        }
    }
}

/// SpO2 configuration, register 0x0A (p. 19).
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Spo2Config {
    /// ADC full-scale range.
    pub adc_range: AdcRange,
    /// Sample rate.
    pub sample_rate: SampleRate,
    /// Pulse width, which also selects the ADC resolution.
    pub pulse_width: PulseWidth,
}

impl Spo2Config {
    pub(crate) const fn register(self) -> u8 {
        ((self.adc_range as u8) << SPO2_RANGE_SHIFT)
            | ((self.sample_rate as u8) << SPO2_RATE_SHIFT)
            | self.pulse_width as u8
    }
}

impl Default for Spo2Config {
    /// 4096 nA range, 100 samples per second, 411 us (18-bit).
    fn default() -> Self {
        Self {
            adc_range: AdcRange::Na4096,
            sample_rate: SampleRate::Hz100,
            pulse_width: PulseWidth::Us411,
        }
    }
}

/// LED pulse amplitudes, registers 0x0C to 0x0F, Table 8 (p. 21).
///
/// The raw value is about 0.2 mA per step (`0x01` = 0.2 mA, `0x1F` = 6.2 mA,
/// `0x7F` = 25.4 mA, `0xFF` = 51.0 mA typical). The datasheet warns that the
/// real current varies significantly from part to part.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct LedAmplitudes {
    /// LED1_PA, red.
    pub red: u8,
    /// LED2_PA, IR.
    pub ir: u8,
    /// LED3_PA and LED4_PA, green: the value is written to both. Both drivers
    /// feed the green LED in a green slot (Table 9 footnote, p. 22), so its
    /// current is the sum of the two, about twice the Table 8 value.
    pub green: u8,
}

/// Complete configuration written by [`crate::Max30101::configure`].
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Config {
    /// Operating mode, including the multi-LED slots.
    pub mode: Mode,
    /// ADC range, sample rate and pulse width.
    pub spo2: Spo2Config,
    /// LED pulse amplitudes.
    pub leds: LedAmplitudes,
    /// FIFO settings.
    pub fifo: FifoConfig,
}

impl Default for Config {
    /// SpO2 mode with [`Spo2Config::default`], [`FifoConfig::default`] and
    /// red and IR at `0x1F` (6.2 mA typical).
    fn default() -> Self {
        Self {
            mode: Mode::Spo2,
            spo2: Spo2Config::default(),
            leds: LedAmplitudes {
                red: 0x1F,
                ir: 0x1F,
                green: 0,
            },
            fifo: FifoConfig::default(),
        }
    }
}

impl Config {
    /// Whether [`crate::Max30101::configure`] accepts this configuration:
    /// the sample rate is allowed for the pulse width and LED count
    /// ([`SampleRate::is_allowed`]).
    #[must_use]
    pub const fn is_valid(&self) -> bool {
        self.spo2
            .sample_rate
            .is_allowed(self.spo2.pulse_width, self.mode)
    }

    /// Layout of the FIFO samples this configuration produces.
    pub(crate) const fn fifo_format(&self) -> FifoFormat {
        FifoFormat {
            slots: self.mode.slots(),
            resolution: self.spo2.pulse_width.resolution(),
        }
    }
}

/// Layout of one FIFO sample: which LED each channel holds and the ADC
/// resolution. [`crate::Max30101::configure`] stores it for
/// [`crate::Max30101::read_fifo`].
#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub(crate) struct FifoFormat {
    pub(crate) slots: Slots,
    pub(crate) resolution: AdcResolution,
}

impl FifoFormat {
    /// Bytes per FIFO sample: 3, 6 or 9.
    pub(crate) const fn bytes_per_sample(self) -> usize {
        self.slots.count() * BYTES_PER_CHANNEL
    }

    /// Decodes one sample from `bytes`, which must hold at least
    /// [`Self::bytes_per_sample`] bytes.
    pub(crate) fn decode(self, bytes: &[u8]) -> Sample {
        let mut sample = Sample::default();
        let leds = self.slots.leds().iter().copied();
        for (led, word) in leds.zip(bytes.chunks_exact(BYTES_PER_CHANNEL)) {
            let value = Some(self.resolution.decode([word[0], word[1], word[2]]));
            match led {
                Led::Red => sample.red = value,
                Led::Ir => sample.ir = value,
                Led::Green => sample.green = value,
            }
        }
        sample
    }
}

/// Result of [`crate::Max30101::read_fifo`].
#[must_use]
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct FifoRead {
    /// Samples written to the front of the caller's buffer.
    pub samples: usize,
    /// OVF_COUNTER before the read: samples lost or overwritten because the
    /// FIFO was full (saturates at 31). The device resets the counter once
    /// a sample is read (p. 14), so this is the only report of the loss.
    pub lost: u8,
}

/// One decoded FIFO sample. Right-justified ADC codes (`0..2^bits`); a LED
/// that is not part of the configured layout is `None`.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Sample {
    /// Red channel.
    pub red: Option<u32>,
    /// IR channel.
    pub ir: Option<u32>,
    /// Green channel (MAX30101 only).
    pub green: Option<u32>,
}

/// FIFO pointers, registers 0x04 to 0x06 (p. 14).
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct FifoStatus {
    /// FIFO_WR_PTR, 5 bits: where the next sample is written.
    pub write_pointer: u8,
    /// OVF_COUNTER, 5 bits: samples lost to overflow (saturates at 31).
    pub overflow_count: u8,
    /// FIFO_RD_PTR, 5 bits: where the next sample is read.
    pub read_pointer: u8,
}

impl FifoStatus {
    pub(crate) const fn from_registers(bytes: [u8; 3]) -> Self {
        Self {
            write_pointer: bytes[0] & FIFO_POINTER_MASK,
            overflow_count: bytes[1] & FIFO_POINTER_MASK,
            read_pointer: bytes[2] & FIFO_POINTER_MASK,
        }
    }

    /// Samples waiting in the FIFO (`0..=32`).
    ///
    /// `OVF_COUNTER` only increments when a new sample arrives while the FIFO
    /// is already full (32 unread samples), whether rollover is enabled or
    /// disabled, and resets once the host reads `FIFO_DATA` (pp. 14, 18).
    /// Therefore any non-zero `overflow_count` means all 32 FIFO slots hold
    /// unread samples (even when `FIFO_ROLLOVER_EN = 1` advances
    /// `write_pointer` past `read_pointer`).
    ///
    /// When `overflow_count == 0`, returns `(write_pointer - read_pointer)`
    /// modulo 32 (p. 17). A FIFO holding exactly 32 samples with nothing lost
    /// yet has equal pointers and `overflow_count == 0`, which is
    /// indistinguishable from empty; drain on `A_FULL` (`17..=31`) before
    /// reaching 32.
    #[must_use]
    pub const fn available(self) -> u8 {
        if self.overflow_count != 0 {
            FIFO_DEPTH
        } else {
            self.write_pointer.wrapping_sub(self.read_pointer) & FIFO_POINTER_MASK
        }
    }
}

/// Interrupt sources that can be enabled, registers 0x02 and 0x03 (p. 14).
/// All are disabled at reset.
///
/// PWR_RDY cannot be disabled (p. 14), so it is not listed.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct InterruptEnable {
    /// A_FULL_EN: FIFO almost full.
    pub a_full: bool,
    /// PPG_RDY_EN: new FIFO data ready.
    pub ppg_ready: bool,
    /// ALC_OVF_EN: ambient light cancellation overflow.
    pub alc_overflow: bool,
    /// DIE_TEMP_RDY_EN: die temperature conversion finished.
    pub die_temp_ready: bool,
}

impl InterruptEnable {
    /// Registers 0x02 and 0x03 (p. 14): A_FULL_EN bit 7, PPG_RDY_EN bit 6,
    /// ALC_OVF_EN bit 5; DIE_TEMP_RDY_EN bit 1.
    pub(crate) const fn registers(self) -> [u8; 2] {
        [
            (if self.a_full { INT1_A_FULL } else { 0 })
                | (if self.ppg_ready { INT1_PPG_RDY } else { 0 })
                | (if self.alc_overflow { INT1_ALC_OVF } else { 0 }),
            if self.die_temp_ready {
                INT2_DIE_TEMP_RDY
            } else {
                0
            },
        ]
    }
}

/// Interrupt flags from registers 0x00 and 0x01 (p. 13).
///
/// Reading the status registers clears the flags and releases the INT pin
/// (p. 13), so a second read does not repeat them. Reading FIFO_DATA also
/// clears **all** flags, not only PPG_RDY (p. 14): read the status before
/// [`crate::Max30101::read_fifo`].
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct InterruptStatus {
    /// A_FULL: the FIFO reached the almost-full threshold.
    pub a_full: bool,
    /// PPG_RDY: a new sample is in the FIFO.
    pub ppg_ready: bool,
    /// ALC_OVF: ambient light cancellation reached its limit.
    pub alc_overflow: bool,
    /// PWR_RDY: set after power-up or a brownout. A [`crate::Max30101::reset`]
    /// does not set it (p. 19).
    pub power_ready: bool,
    /// DIE_TEMP_RDY: a die temperature conversion finished.
    pub die_temp_ready: bool,
}

impl InterruptStatus {
    pub(crate) const fn from_registers(status1: u8, status2: u8) -> Self {
        Self {
            a_full: status1 & INT1_A_FULL != 0,
            ppg_ready: status1 & INT1_PPG_RDY != 0,
            alc_overflow: status1 & INT1_ALC_OVF != 0,
            power_ready: status1 & INT1_PWR_RDY != 0,
            die_temp_ready: status2 & INT2_DIE_TEMP_RDY != 0,
        }
    }
}

/// Die temperature, registers 0x1F and 0x20 (p. 23).
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct DieTemperature {
    integer: i8,
    fraction: u8,
}

impl DieTemperature {
    pub(crate) const fn from_registers(integer: u8, fraction: u8) -> Self {
        Self {
            integer: integer as i8,
            fraction: fraction & 0x0F,
        }
    }

    /// TINT: whole degrees Celsius, two's complement (Table 10).
    #[must_use]
    pub const fn integer(self) -> i8 {
        self.integer
    }

    /// TFRAC `0..=15`: 0.0625 degC steps. Always added, even to a negative
    /// integer part (-128 + 0.5 = -127.5, p. 23).
    #[must_use]
    pub const fn fraction(self) -> u8 {
        self.fraction
    }

    /// Temperature in 1/16 degC.
    #[must_use]
    pub const fn sixteenths_celsius(self) -> i16 {
        self.integer as i16 * 16 + self.fraction as i16
    }

    /// Temperature in microdegrees Celsius (exact).
    #[must_use]
    pub const fn micro_celsius(self) -> i32 {
        self.sixteenths_celsius() as i32 * 62_500
    }

    /// Temperature in degrees Celsius.
    #[must_use]
    pub fn celsius(self) -> f32 {
        f32::from(self.sixteenths_celsius()) / 16.0
    }
}
