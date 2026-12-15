extern crate std;

use embedded_hal_mock::eh1::MockError;
use embedded_hal_mock::eh1::pwm::{Mock, Transaction as Tx};
use std::io::ErrorKind;

use crate::{Channel, Speed};

const MAX: u16 = 255;

fn check(speed: i16, in1: &[Tx], in2: &[Tx]) {
    let mut motor = Channel::new(Mock::new(in1), Mock::new(in2));
    motor.set_speed(Speed::new(speed)).unwrap();
    let (mut in1, mut in2) = motor.release();
    in1.done();
    in2.done();
}

fn driven(duty: u16) -> [Tx; 2] {
    [Tx::max_duty_cycle(MAX), Tx::set_duty_cycle(duty)]
}

#[test]
fn speed_scales_to_the_pwm_resolution() {
    let off = [Tx::set_duty_cycle(0)];
    check(1000, &driven(255), &off);
    check(500, &driven(127), &off);
    check(0, &driven(0), &off);
    check(-500, &off, &driven(127));
    check(-1000, &off, &driven(255));
}

#[test]
fn speed_is_clamped() {
    assert_eq!(Speed::new(i16::MAX), Speed::FULL_FORWARD);
    assert_eq!(Speed::new(i16::MIN), Speed::FULL_REVERSE);
    assert_eq!(Speed::default(), Speed::STOP);
}

#[test]
fn reversing_stops_when_the_idle_input_cannot_be_turned_off() {
    let error = MockError::Io(ErrorKind::Other);
    let in1 = Mock::new(&[Tx::set_duty_cycle(0).with_error(error.clone())]);
    let mut motor = Channel::new(in1, Mock::new(&[]));
    assert_eq!(motor.set_speed(Speed::FULL_REVERSE), Err(error));
    let (mut in1, mut in2) = motor.release();
    in1.done();
    in2.done();
}

#[test]
fn brake_tries_both_inputs() {
    let error = MockError::Io(ErrorKind::Other);
    let in1 = Mock::new(&[Tx::set_duty_cycle(0).with_error(error.clone())]);
    let mut motor = Channel::new(in1, Mock::new(&[Tx::set_duty_cycle(0)]));
    assert_eq!(motor.brake(), Err(error));
    let (mut in1, mut in2) = motor.release();
    in1.done();
    in2.done();
}

#[test]
fn driver_is_send() {
    fn is_send<T: Send>() {}
    is_send::<Channel<Mock, Mock>>();
}

#[cfg(feature = "defmt")]
#[test]
fn speed_is_defmt_format() {
    fn is_format<T: defmt::Format>() {}
    is_format::<Speed>();
}
