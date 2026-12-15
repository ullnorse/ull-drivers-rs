//! HAL-agnostic compile-checked example: both channels of one module.

use embedded_hal::pwm::SetDutyCycle;
use ull_l298n::{Channel, Speed};

#[allow(dead_code)]
fn spin_in_place<PWM: SetDutyCycle>(
    left: &mut Channel<PWM, PWM>,
    right: &mut Channel<PWM, PWM>,
) -> Result<(), PWM::Error> {
    left.set_speed(Speed::new(600))?;
    right.set_speed(Speed::new(-600))
}

fn main() {}
