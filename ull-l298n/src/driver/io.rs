use embedded_hal::pwm::SetDutyCycle;

use super::Channel;
use crate::Speed;

// ST L298 datasheet, January 2000, figure 6 (bidirectional DC motor control),
// enable high: C=H D=L forward, C=L D=H reverse, C=D fast motor stop.

impl<IN1, IN2> Channel<IN1, IN2>
where
    IN1: SetDutyCycle,
    IN2: SetDutyCycle<Error = IN1::Error>,
{
    /// Drives the motor; [`Speed::STOP`] brakes it.
    ///
    /// The idle input is turned off first.
    ///
    /// # Errors
    ///
    /// The PWM output's error. The motor may then be braked or still running.
    pub fn set_speed(&mut self, speed: Speed) -> Result<(), IN1::Error> {
        let duty = speed.as_i16().unsigned_abs();
        if speed.as_i16() >= 0 {
            self.in2.set_duty_cycle_fully_off()?;
            self.in1.set_duty_cycle_fraction(duty, Speed::SCALE)
        } else {
            self.in1.set_duty_cycle_fully_off()?;
            self.in2.set_duty_cycle_fraction(duty, Speed::SCALE)
        }
    }

    /// Brakes: both inputs low.
    ///
    /// # Errors
    ///
    /// The first PWM output error. Both inputs are tried.
    pub fn brake(&mut self) -> Result<(), IN1::Error> {
        let in1 = self.in1.set_duty_cycle_fully_off();
        let in2 = self.in2.set_duty_cycle_fully_off();
        in1.and(in2)
    }

    /// Sets the duty of IN1 and IN2 directly, in the PWM outputs' own steps.
    ///
    /// # Errors
    ///
    /// The first PWM output error; IN1 is set first.
    pub fn set_raw(&mut self, in1: u16, in2: u16) -> Result<(), IN1::Error> {
        self.in1.set_duty_cycle(in1)?;
        self.in2.set_duty_cycle(in2)
    }
}
