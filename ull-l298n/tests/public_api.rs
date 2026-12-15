//! Public API smoke tests for `ull-l298n`.

use embedded_hal_mock::eh1::pwm::{Mock, Transaction as Tx};
use ull_l298n::{Channel, Speed};

#[test]
fn drive_brake_and_release() {
    let in1 = Mock::new(&[
        Tx::max_duty_cycle(1000),
        Tx::set_duty_cycle(600),
        Tx::set_duty_cycle(0),
        Tx::set_duty_cycle(7),
    ]);
    let in2 = Mock::new(&[
        Tx::set_duty_cycle(0),
        Tx::set_duty_cycle(0),
        Tx::set_duty_cycle(9),
    ]);
    let mut motor = Channel::new(in1, in2);

    motor.set_speed(Speed::new(600)).unwrap();
    motor.brake().unwrap();
    motor.set_raw(7, 9).unwrap();

    let (mut in1, mut in2) = motor.release();
    in1.done();
    in2.done();
}
