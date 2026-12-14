//! Public API smoke tests for `ull-ov2640`.

use embassy_futures::block_on;
use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTx};
use ull_ov2640::{Bank, FrameSize, Ov2640, PixelFormat, SensorId};

#[test]
fn reads_id_and_registers() {
    let mut tx = vec![I2cTx::write(0x30, vec![0xFF, 0x01])];
    for (reg, value) in [(0x0A, 0x26), (0x0B, 0x42), (0x1C, 0x7F), (0x1D, 0xA2)] {
        tx.extend([
            I2cTx::write(0x30, vec![reg]),
            I2cTx::read(0x30, vec![value]),
        ]);
    }
    let mut camera = Ov2640::new(I2cMock::new(&tx));
    let id = block_on(camera.read_id()).unwrap();
    assert_eq!(
        id,
        SensorId {
            product_high: 0x26,
            product_low: 0x42,
            manufacturer: 0x7FA2
        }
    );
    assert!(id.is_ov2640());
    camera.release().done();
}

#[test]
fn sizes_and_formats() {
    assert_eq!(FrameSize::Uxga.dimensions(), (1600, 1200));
    assert_eq!(
        FrameSize::Vga.frame_bytes(PixelFormat::Yuv422),
        Some(614_400)
    );
    let camera = Ov2640::new(I2cMock::new(&[]));
    assert_eq!(
        (camera.address(), camera.pixel_format()),
        (0x30, PixelFormat::Jpeg)
    );
    assert_eq!(Bank::Sensor as u8, 1);
    camera.release().done();
}
