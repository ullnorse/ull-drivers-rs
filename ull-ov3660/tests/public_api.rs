//! Public API smoke tests for `ull-ov3660`.

use embassy_futures::block_on;
use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTx};
use ull_ov3660::{CHIP_ID, FrameSize, Ov3660, PixelFormat};

#[test]
fn reads_chip_id() {
    let tx = [
        I2cTx::write_read(0x3C, vec![0x30, 0x0A], vec![0x36]),
        I2cTx::write_read(0x3C, vec![0x30, 0x0B], vec![0x60]),
    ];
    let mut camera = Ov3660::new(I2cMock::new(&tx));
    assert_eq!(block_on(camera.read_id()).unwrap(), CHIP_ID);
    camera.release().done();
}

#[test]
fn sizes_and_formats() {
    assert_eq!(FrameSize::Qxga.dimensions(), (2048, 1536));
    assert_eq!(
        FrameSize::Vga.frame_bytes(PixelFormat::Rgb565),
        Some(614_400)
    );
    assert_eq!(FrameSize::Vga.frame_bytes(PixelFormat::Jpeg), None);
    let camera = Ov3660::new(I2cMock::new(&[]));
    assert_eq!(
        (camera.address(), camera.pixel_format()),
        (0x3C, PixelFormat::Jpeg)
    );
    camera.release().done();
}
