extern crate std;

use embassy_futures::block_on;
use embedded_hal_mock::eh1::delay::NoopDelay;
use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTx};
use std::vec;
use std::vec::Vec;

use crate::types::image_writes;
use crate::*;

const A: u8 = 0x3C;

fn w(reg: u16, value: u8) -> I2cTx {
    let [h, l] = reg.to_be_bytes();
    I2cTx::write(A, vec![h, l, value])
}

fn r(reg: u16, value: u8) -> I2cTx {
    I2cTx::write_read(A, reg.to_be_bytes().to_vec(), vec![value])
}

fn table(t: &[RegWrite]) -> Vec<I2cTx> {
    t.iter().map(|&(reg, value)| w(reg, value)).collect()
}

/// Every transaction of `apply_size`, with `0x5001` reading back `isp`.
fn size(size: FrameSize, format: PixelFormat, isp: u8) -> Vec<I2cTx> {
    let mut tx = table(&size.window_writes());
    let scaled = if size.scaled() {
        isp | 0x20
    } else {
        isp & !0x20
    };
    tx.extend([r(0x5001, isp), w(0x5001, scaled)]);
    tx.extend(table(&image_writes(
        size,
        format == PixelFormat::Jpeg,
        false,
        false,
    )));
    tx.extend(table(&Pll::default_for(format, size).writes()));
    tx
}

#[test]
fn init_resets_loads_and_applies_config() {
    let mut tx = vec![r(0x300A, 0x36), r(0x300B, 0x60), w(0x3008, 0x80)];
    tx.extend(table(INIT));
    tx.extend(table(&PixelFormat::Jpeg.writes()));
    tx.extend(size(FrameSize::Svga, PixelFormat::Jpeg, 0x83));
    tx.push(w(0x4407, 10));
    let mut camera = Ov3660::new(I2cMock::new(&tx));
    let config = Config {
        size: FrameSize::Svga,
        quality: 10,
        ..Config::DEFAULT
    };
    block_on(camera.init(&mut NoopDelay, &config)).unwrap();
    assert_eq!(camera.frame_size(), FrameSize::Svga);
    camera.release().done();
}

#[test]
fn wrong_chip_is_rejected() {
    let tx = [r(0x300A, 0x56), r(0x300B, 0x40)];
    let mut camera = Ov3660::new(I2cMock::new(&tx));
    assert_eq!(
        block_on(camera.init(&mut NoopDelay, &Config::DEFAULT)),
        Err(Error::WrongChip(0x5640))
    );
    camera.release().done();
}

#[test]
fn window_matches_esp32_camera_for_uxga() {
    // 4:3 window 0,0-2079,1547; output 1600x1200; total 2300x1564; offset 16,6.
    let expected: [u8; 20] = [
        0, 0, 0, 0, 0x08, 0x1F, 0x06, 0x0B, 0x06, 0x40, 0x04, 0xB0, 0x08, 0xFC, 0x06, 0x1C, 0, 16,
        0, 6,
    ];
    let writes = FrameSize::Uxga.window_writes();
    assert!(
        writes
            .iter()
            .enumerate()
            .all(|(i, &(reg, _))| reg == 0x3800 + i as u16)
    );
    assert_eq!(writes.map(|(_, v)| v), expected);
}

#[test]
fn binning_and_scaling() {
    assert!(FrameSize::Vga.binning() && FrameSize::Vga.scaled());
    assert!(FrameSize::Xga.binning() && !FrameSize::Xga.scaled());
    assert!(FrameSize::Svga.binning() && FrameSize::Svga.scaled());
    assert!(!FrameSize::Uxga.binning() && FrameSize::Uxga.scaled());
    assert!(!FrameSize::Qxga.binning() && !FrameSize::Qxga.scaled());
    // Binned output halves the vertical total and uses offset 8,2.
    let vga = FrameSize::Vga.window_writes();
    assert_eq!((vga[14].1, vga[15].1), (0x03, 0x0F)); // 1564 / 2 + 1 = 783
    assert_eq!((vga[17].1, vga[19].1), (8, 2));
}

#[test]
fn orientation_bits() {
    let [r20, r21, r4514, ..] = image_writes(FrameSize::Uxga, true, true, true);
    assert_eq!((r20.1, r21.1, r4514.1), (0x46, 0x26, 0xBB));
    let [r20, r21, r4514, ..] = image_writes(FrameSize::Vga, false, false, false);
    assert_eq!((r20.1, r21.1, r4514.1), (0x01, 0x01, 0xAA));
}

#[test]
fn jpeg_pll_is_in_datasheet_range_at_20_mhz() {
    // DS figure 2-7: REFIN 4-13.5 MHz, VCO 150-500 MHz, PLL_CLK <= 216 MHz.
    for size in FrameSize::ALL {
        let pll = Pll::default_for(PixelFormat::Jpeg, size);
        let refin = 20_000_000 * 2 / [2, 3, 4, 6][pll.pre_div as usize];
        let vco = refin * pll.multiplier as u32;
        let pll_clk = vco / pll.sys_div as u32;
        let pclk = pll_clk / 2 / pll.pclk_div as u32;
        assert!((4_000_000..=13_500_000).contains(&refin), "{size:?}");
        assert!((150_000_000..=500_000_000).contains(&vco), "{size:?}");
        assert!(
            pll_clk <= 216_000_000 && pclk.abs_diff(10_000_000) < 10,
            "{size:?}"
        );
    }
}

#[test]
fn sde_controls() {
    let tx = [
        w(0x5587, 0x20),
        r(0x5588, 0x01),
        w(0x5588, 0x09),
        w(0x5586, 0x38),
        w(0x4407, 63),
    ];
    let mut camera = Ov3660::new(I2cMock::new(&tx));
    block_on(async {
        camera.set_brightness(-2).await.unwrap();
        camera.set_contrast(9).await.unwrap();
        camera.set_quality(200).await.unwrap();
    });
    camera.release().done();
}
