extern crate std;

use embassy_futures::block_on;
use embedded_hal_mock::eh1::delay::NoopDelay;
use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTx};
use std::vec;
use std::vec::Vec;

use crate::types::{format_extra, format_reset, image_mode};
use crate::*;

const A: u8 = 0x30;

fn w(reg: u8, value: u8) -> I2cTx {
    I2cTx::write(A, vec![reg, value])
}

fn r(reg: u8, value: u8) -> Vec<I2cTx> {
    vec![I2cTx::write(A, vec![reg]), I2cTx::read(A, vec![value])]
}

fn table(t: &[RegWrite]) -> Vec<I2cTx> {
    t.iter().map(|&(reg, value)| w(reg, value)).collect()
}

fn id(pid: u8) -> Vec<I2cTx> {
    let mut tx = vec![w(0xFF, 1)];
    for (reg, v) in [(0x0A, pid), (0x0B, 0x42), (0x1C, 0x7F), (0x1D, 0xA2)] {
        tx.extend(r(reg, v));
    }
    tx
}

/// Every write `apply_mode` makes, from DSP bank selected.
fn mode(format: PixelFormat, size: FrameSize, clock: Clock) -> Vec<I2cTx> {
    let mut tx = vec![w(0x05, 1)];
    tx.extend(table(sensor_mode_writes(size.sensor_mode())));
    tx.extend(table(&window_writes(size)));
    tx.extend([
        w(0xFF, 1),
        w(0x11, clock.clkrc()),
        w(0xFF, 0),
        w(0xD3, clock.dvp_sp()),
    ]);
    tx.extend([w(0x05, 0), w(0xE0, format_reset(format))]);
    tx.push(w(0xDA, image_mode(format)));
    tx.extend(table(format_extra(format)));
    tx.push(w(0xE0, 0));
    tx
}

#[test]
fn window_matches_reference_tables() {
    // AN 13.1.1 (SVGA): 0x51 C8, 0x52 96, 0x55 00, 0x5A C8, 0x5B 96, 0x5C 00.
    let svga = window_writes(FrameSize::Svga);
    for pair in [
        (0x51, 0xC8),
        (0x52, 0x96),
        (0x55, 0x00),
        (0x5A, 0xC8),
        (0x5B, 0x96),
        (0x5C, 0x00),
    ] {
        assert!(svga.contains(&pair), "{pair:02X?}");
    }
    // AN 13.1.2 (UXGA): 0x51 90, 0x52 2C, 0x55 88, 0x57 00, 0x5A 90, 0x5B 2C, 0x5C 05.
    let uxga = window_writes(FrameSize::Uxga);
    for pair in [
        (0x51, 0x90),
        (0x52, 0x2C),
        (0x55, 0x88),
        (0x57, 0x00),
        (0x5A, 0x90),
        (0x5B, 0x2C),
        (0x5C, 0x05),
    ] {
        assert!(uxga.contains(&pair), "{pair:02X?}");
    }
    // VGA from SVGA: output 640/4 = 0xA0, 480/4 = 0x78.
    let vga = window_writes(FrameSize::Vga);
    assert!(vga.contains(&(0x5A, 0xA0)) && vga.contains(&(0x5B, 0x78)));
}

#[test]
fn every_size_fits_its_window() {
    for size in FrameSize::ALL {
        let (w, h) = size.dimensions();
        let win = size.window();
        assert!(w <= win.width && h <= win.height, "{size:?}");
        assert_eq!((w % 4, h % 4, win.width % 4, win.height % 4), (0, 0, 0, 0));
    }
}

#[test]
fn init_checks_id_resets_and_configures() {
    let config = Config {
        size: FrameSize::Svga,
        quality: 99,
        ..Config::DEFAULT
    };
    let clock = Clock::default_for(PixelFormat::Jpeg, SensorMode::Svga);
    let mut tx = id(0x26);
    tx.push(w(0x12, 0x80));
    tx.extend(table(INIT));
    tx.extend(mode(PixelFormat::Jpeg, FrameSize::Svga, clock));
    tx.push(w(0x44, 63));
    tx.extend([w(0xFF, 1)]);
    tx.extend(r(0x04, 0x28));
    tx.push(w(0x04, 0x28));
    tx.extend(r(0x04, 0x28));
    tx.push(w(0x04, 0x28));
    let mut camera = Ov2640::new(I2cMock::new(&tx));
    block_on(camera.init(&mut NoopDelay::new(), &config)).unwrap();
    assert_eq!(camera.clock(), clock);
    camera.release().done();
}

#[test]
fn init_rejects_other_chips() {
    let mut camera = Ov2640::new(I2cMock::new(&id(0x77)));
    let error = block_on(camera.init(&mut NoopDelay::new(), &Config::DEFAULT)).unwrap_err();
    assert!(matches!(
        error,
        Error::WrongChip(SensorId {
            product_high: 0x77,
            ..
        })
    ));
    camera.release().done();
}

#[test]
fn frame_size_switches_read_out() {
    let clock = Clock::default_for(PixelFormat::Jpeg, SensorMode::Uxga);
    let mut tx = vec![w(0xFF, 0)];
    tx.extend(mode(PixelFormat::Jpeg, FrameSize::Uxga, clock));
    let mut camera = Ov2640::new(I2cMock::new(&tx));
    block_on(camera.set_frame_size(&mut NoopDelay::new(), FrameSize::Uxga)).unwrap();
    assert_eq!(camera.clock().pclk_divider, 12);
    camera.release().done();
}

#[test]
fn sde_settings_follow_app_note() {
    // AN 11.2 saturation +2, then AN 11.3 brightness -1 keeping saturation on.
    let tx = [
        w(0xFF, 0),
        w(0x7C, 0x00),
        w(0x7D, 0x02),
        w(0x7C, 0x03),
        w(0x7D, 0x68),
        w(0x7D, 0x68),
        w(0x7C, 0x00),
        w(0x7D, 0x06),
        w(0x7C, 0x09),
        w(0x7D, 0x10),
        w(0x7D, 0x00),
    ];
    let mut camera = Ov2640::new(I2cMock::new(&tx));
    block_on(camera.set_saturation(Level::Plus2)).unwrap();
    block_on(camera.set_brightness(Level::Minus1)).unwrap();
    camera.release().done();
}

#[test]
fn flip_and_white_balance() {
    let mut tx = vec![w(0xFF, 1)];
    tx.extend(r(0x04, 0x28));
    tx.push(w(0x04, 0x78));
    tx.extend([
        w(0xFF, 0),
        w(0xC7, 0x40),
        w(0xCC, 0x5E),
        w(0xCD, 0x41),
        w(0xCE, 0x54),
    ]);
    let mut camera = Ov2640::new(I2cMock::new(&tx));
    block_on(camera.set_flip(true)).unwrap();
    block_on(camera.set_white_balance(WhiteBalance::Sunny)).unwrap();
    camera.release().done();
}

#[test]
fn table_tracks_bank() {
    let tx = [
        w(0xFF, 1),
        w(0x11, 0x01),
        w(0xFF, 0),
        w(0x44, 0x08),
        w(0x44, 0x09),
    ];
    let mut camera = Ov2640::new(I2cMock::new(&tx));
    block_on(camera.write_table(&[(0xFF, 0x01), (0x11, 0x01)])).unwrap();
    block_on(camera.set_quality(8)).unwrap();
    block_on(camera.write_reg(Bank::Dsp, 0x44, 9)).unwrap();
    camera.release().done();
}

#[test]
fn driver_is_send() {
    fn assert_send<T: Send>() {}
    assert_send::<Ov2640<I2cMock>>();
}
