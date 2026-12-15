# ull-l298n

`no_std` Rust driver for the ST L298N dual H-bridge, the chip on the common red
DC motor modules, using the `embedded-hal` 1.0 `SetDutyCycle` trait.

A `Channel` is one bridge: IN1 and IN2, or IN3 and IN4. Use two for a whole
module.

## Features

- Signed speed, `-1000..=1000`, at any PWM resolution
- Brake
- Raw access to the two inputs
- `no_std`, optional `defmt`

## Installation

Not on crates.io yet:

```toml
[dependencies]
ull-l298n = { git = "https://github.com/ullnorse/ull-drivers-rs" }
```

## Usage

```rust
use embedded_hal::pwm::SetDutyCycle;
use ull_l298n::{Channel, Speed};

fn half_speed_back<IN1, IN2>(in1: IN1, in2: IN2) -> Result<(), IN1::Error>
where
    IN1: SetDutyCycle,
    IN2: SetDutyCycle<Error = IN1::Error>,
{
    let mut motor = Channel::new(in1, in2);
    motor.set_speed(Speed::new(-500))
}
```

## Optional Features

- `defmt`: derives `defmt::Format` for `Speed`.

## Hardware Notes

Written against the ST L298 datasheet (January 2000).

- The PWM goes to the IN pins, so the enable pin must be high: leave the
  module's ENA and ENB jumpers on. PWM on the enable pin is not supported.
- With the enable high, equal inputs are the datasheet's "fast motor stop". So
  speed 0 brakes, and the motor is also braked in the low part of every PWM
  period. Coasting needs the enable pin low, which this driver does not control.
- The inputs switch at up to 25 kHz (typical) at 2 A.
- The bridge drops 1.8 V to 3.2 V at 1 A, so the motor gets that much less than
  the supply.
- Both PWM outputs should share one timer. `set_speed` turns the idle input off
  before it drives the other one; if both are high for a moment the motor only
  brakes.
- The driver does not change the inputs until the first call: keep the PWM at
  zero duty while starting it.
