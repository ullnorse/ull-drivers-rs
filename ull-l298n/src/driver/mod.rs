mod io;

/// One H-bridge of an L298N: IN1 and IN2, or IN3 and IN4, with the enable pin
/// held high.
#[derive(Debug)]
pub struct Channel<IN1, IN2> {
    in1: IN1,
    in2: IN2,
}

impl<IN1, IN2> Channel<IN1, IN2> {
    /// Takes the PWM outputs of the two inputs without changing them.
    ///
    /// Forward drives `in1`. If the motor turns the wrong way, swap the two.
    pub const fn new(in1: IN1, in2: IN2) -> Self {
        Self { in1, in2 }
    }

    /// Returns the two PWM outputs as they are, so a running motor keeps
    /// running.
    pub fn release(self) -> (IN1, IN2) {
        (self.in1, self.in2)
    }
}
