/// Motor speed in thousandths of full duty, positive is forward.
///
/// ```
/// use ull_l298n::Speed;
///
/// assert_eq!(Speed::new(250).as_i16(), 250);
/// assert_eq!(Speed::new(-2000), Speed::FULL_REVERSE);
/// ```
#[derive(Debug, Copy, Clone, Default, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Speed(i16);

impl Speed {
    /// Duty scale of [`Speed::new`].
    pub(crate) const SCALE: u16 = 1000;

    /// Not driven; the bridge brakes.
    pub const STOP: Self = Self(0);

    /// Full duty forward, 1000.
    pub const FULL_FORWARD: Self = Self(1000);

    /// Full duty in reverse, -1000.
    pub const FULL_REVERSE: Self = Self(-1000);

    /// Creates a speed, clamped to `-1000..=1000`.
    #[must_use]
    pub const fn new(thousandths: i16) -> Self {
        if thousandths > Self::FULL_FORWARD.0 {
            Self::FULL_FORWARD
        } else if thousandths < Self::FULL_REVERSE.0 {
            Self::FULL_REVERSE
        } else {
            Self(thousandths)
        }
    }

    /// Returns the speed in thousandths, `-1000..=1000`.
    #[must_use]
    pub const fn as_i16(self) -> i16 {
        self.0
    }
}
