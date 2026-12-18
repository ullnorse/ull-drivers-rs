//! Stateful integer drive mapper from [`XboxReport`] to differential-drive commands.

use crate::report::{Buttons, XboxReport};

/// Minimum allowed speed limit percentage (`30%`).
pub const MIN_SPEED_PERCENT: u8 = 30;

/// Maximum allowed speed limit percentage (`100%`).
pub const MAX_SPEED_PERCENT: u8 = 100;

/// Default initial speed limit percentage (`50%`).
pub const DEFAULT_SPEED_PERCENT: u8 = 50;

/// Step applied to `speed_percent` on `LB` / `RB` rising edges (`10%`).
pub const SPEED_STEP: u8 = 10;

/// Stick deadzone in raw signed units (`~12%` of `32767`).
const STICK_DEADZONE: i32 = 3932;

/// Trigger deadzone in 10-bit units (`~5%` of `1023`).
const TRIGGER_DEADZONE: u16 = 51;

/// Drive command and edge-triggered control events produced by [`XboxDriveMapper::update`].
#[derive(Debug, Copy, Clone, Default, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct MappedInput {
    /// Forward/reverse throttle in thousandths (`-1000..=1000`), scaled by `speed_percent`.
    /// Forced to `0` while `emergency_stop` is `true`.
    pub throttle: i16,
    /// Left/right steering turn in thousandths (`-1000..=1000`, right is positive), scaled by `speed_percent`.
    /// Forced to `0` while `emergency_stop` is `true`.
    pub turn: i16,
    /// `true` while the `B` button is held; forces `(throttle, turn)` to `(0, 0)`.
    pub emergency_stop: bool,
    /// Rising-edge event when `B` transitions from unpressed to pressed.
    pub estop_pressed: bool,
    /// Rising-edge event when either `X` or `Y` transitions from unpressed to pressed.
    pub toggle_aux: bool,
    /// `true` while the `A` button is held (momentary headlight flash).
    pub flash_momentary: bool,
    /// Active speed limit percentage (`30..=100`) after any `LB`/`RB` step.
    pub speed_percent: u8,
    /// `true` if `speed_percent` changed on this update.
    pub speed_changed: bool,
}

/// Stateful pure-integer mapper converting [`XboxReport`] packets into rover drive commands.
///
/// Features:
/// - `~12%` stick deadzone and `~5%` trigger deadzone
/// - Gentle `(u + u^3) / 2` integer curve for fine low-speed control
/// - Trigger throttle (`RT - LT`) overriding left-stick Y (`-left_y`) when either trigger
///   exceeds deadzone
/// - Rising-edge `LB` / `RB` speed limit stepping (`30..=100%`, step `10%`)
/// - Rising-edge `X` / `Y` auxiliary toggle, held-`A` momentary flash, held-`B` emergency stop,
///   and rising-edge `B` E-stop press event (`estop_pressed`)
///
/// ```
/// use ull_xbox_ble::{Buttons, XboxDriveMapper, XboxReport};
///
/// let mut mapper = XboxDriveMapper::new();
/// let mut report = XboxReport::default();
/// report.right_trigger = 1023; // full forward
/// report.buttons = Buttons::RB | Buttons::A; // step 50% -> 60% and flash
///
/// let out = mapper.update(&report);
/// assert_eq!(out.speed_percent, 60);
/// assert!(out.speed_changed);
/// assert!(out.flash_momentary);
/// assert_eq!(out.throttle, 600);
///
/// report.buttons = Buttons::B; // E-stop rising edge
/// let estop = mapper.update(&report);
/// assert!(estop.emergency_stop);
/// assert!(estop.estop_pressed);
/// assert!(!estop.flash_momentary);
/// assert_eq!(estop.throttle, 0);
/// ```
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct XboxDriveMapper {
    speed_percent: u8,
    prev_buttons: Buttons,
}

impl Default for XboxDriveMapper {
    fn default() -> Self {
        Self::new()
    }
}

impl XboxDriveMapper {
    /// Creates a new mapper with the default [`DEFAULT_SPEED_PERCENT`] (`50%`) limit.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            speed_percent: DEFAULT_SPEED_PERCENT,
            prev_buttons: Buttons::NONE,
        }
    }

    /// Creates a new mapper with `speed_percent` clamped to `30..=100`.
    #[must_use]
    pub const fn with_speed_percent(speed_percent: u8) -> Self {
        Self {
            speed_percent: clamp_speed(speed_percent),
            prev_buttons: Buttons::NONE,
        }
    }

    /// Returns the active speed limit percentage (`30..=100`).
    #[must_use]
    pub const fn speed_percent(&self) -> u8 {
        self.speed_percent
    }

    /// Sets the active speed limit percentage, clamped to `30..=100`.
    pub const fn set_speed_percent(&mut self, speed_percent: u8) {
        self.speed_percent = clamp_speed(speed_percent);
    }

    /// Clears tracked previous button states (for example after a BLE disconnect/reconnect)
    /// while preserving `speed_percent`.
    pub const fn reset_edges(&mut self) {
        self.prev_buttons = Buttons::NONE;
    }

    /// Processes a new [`XboxReport`] and returns the mapped drive command and edge events.
    #[must_use]
    pub fn update(&mut self, report: &XboxReport) -> MappedInput {
        let b = report.buttons;
        let prev = self.prev_buttons;

        let lb_rising = b.lb() && !prev.lb();
        let rb_rising = b.rb() && !prev.rb();
        let toggle_aux = (b.x() && !prev.x()) || (b.y() && !prev.y());
        let estop_pressed = b.b() && !prev.b();
        let flash_momentary = b.a();
        self.prev_buttons = b;

        let old_speed = self.speed_percent;
        if lb_rising && !rb_rising {
            self.speed_percent = self
                .speed_percent
                .saturating_sub(SPEED_STEP)
                .max(MIN_SPEED_PERCENT);
        } else if rb_rising && !lb_rising {
            self.speed_percent = self
                .speed_percent
                .saturating_add(SPEED_STEP)
                .min(MAX_SPEED_PERCENT);
        }
        let speed_changed = self.speed_percent != old_speed;

        let emergency_stop = b.b();
        if emergency_stop {
            return MappedInput {
                throttle: 0,
                turn: 0,
                emergency_stop: true,
                estop_pressed,
                toggle_aux,
                flash_momentary,
                speed_percent: self.speed_percent,
                speed_changed,
            };
        }

        let raw_throttle =
            if report.right_trigger > TRIGGER_DEADZONE || report.left_trigger > TRIGGER_DEADZONE {
                trigger_curve(report.right_trigger) - trigger_curve(report.left_trigger)
            } else {
                // Up on left_y is raw 0 (signed -32768), so negate for positive forward throttle.
                stick_curve(-i32::from(report.left_y_signed()))
            };

        let raw_turn = stick_curve(i32::from(report.left_x_signed()));

        let scale = i32::from(self.speed_percent);
        let throttle = ((raw_throttle * scale) / 100).clamp(-1000, 1000) as i16;
        let turn = ((raw_turn * scale) / 100).clamp(-1000, 1000) as i16;

        MappedInput {
            throttle,
            turn,
            emergency_stop: false,
            estop_pressed: false,
            toggle_aux,
            flash_momentary,
            speed_percent: self.speed_percent,
            speed_changed,
        }
    }
}

const fn clamp_speed(speed_percent: u8) -> u8 {
    if speed_percent < MIN_SPEED_PERCENT {
        MIN_SPEED_PERCENT
    } else if speed_percent > MAX_SPEED_PERCENT {
        MAX_SPEED_PERCENT
    } else {
        speed_percent
    }
}

/// Maps signed stick deflection (`-32768..=32768`) with deadzone and `(u + u^3) / 2` curve
/// to `-1000..=1000`.
fn stick_curve(signed: i32) -> i32 {
    let abs = signed.abs();
    if abs <= STICK_DEADZONE {
        return 0;
    }
    let span = 32767 - STICK_DEADZONE;
    let active = (abs - STICK_DEADZONE).min(span);
    let u = (active * 1000) / span;
    let curved = cubic_blend(u);
    if signed < 0 { -curved } else { curved }
}

/// Maps 10-bit trigger (`0..=1023`) with deadzone and `(u + u^3) / 2` curve to `0..=1000`.
fn trigger_curve(raw: u16) -> i32 {
    if raw <= TRIGGER_DEADZONE {
        return 0;
    }
    let clamped = i32::from(raw.min(1023));
    let span = 1023 - i32::from(TRIGGER_DEADZONE);
    let active = clamped - i32::from(TRIGGER_DEADZONE);
    let u = (active * 1000) / span;
    cubic_blend(u)
}

/// Fixed-point `(u + u^3) / 2` for `u` in `0..=1000` (where `1000` represents `1.0`).
const fn cubic_blend(u: i32) -> i32 {
    let u64 = u as i64;
    let cubed = (u64 * u64 * u64) / 1_000_000;
    ((u64 + cubed) / 2) as i32
}
