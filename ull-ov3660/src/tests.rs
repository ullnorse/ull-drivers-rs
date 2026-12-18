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

/// Every transaction of `apply_mode`, with `0x5001` reading back `isp`.
fn mode(size: FrameSize, format: PixelFormat, isp: u8) -> Vec<I2cTx> {
    let mut tx = vec![w(0x3008, 0x42)];
    tx.extend(table(&format.writes()));
    tx.extend(table(&size.window_writes()));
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
    tx.extend(table(&Pll::default_for(20_000_000, format, size).writes()));
    tx.push(w(0x3008, 0x02));
    tx
}

#[test]
fn init_resets_loads_and_applies_config() {
    let mut tx = vec![r(0x300A, 0x36), r(0x300B, 0x60), w(0x3008, 0x80)];
    tx.extend(table(INIT));
    tx.extend(mode(FrameSize::Svga, PixelFormat::Jpeg, 0x83));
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
fn init_leaves_standby_to_apply_mode() {
    assert_eq!(
        INIT.iter().filter(|w| w.0 == 0x3008).collect::<Vec<_>>(),
        [&(0x3008, 0x42)]
    );
}

#[test]
fn frame_size_change_runs_in_standby() {
    let tx = mode(FrameSize::Uxga, PixelFormat::Jpeg, 0xA3);
    let mut camera = Ov3660::new(I2cMock::new(&tx));
    block_on(camera.set_frame_size(&mut NoopDelay, FrameSize::Uxga)).unwrap();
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
            .all(|(i, &(reg, _))| usize::from(reg) == 0x3800 + i)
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
    assert_eq!((vga[14].1, vga[15].1), (0x03, 0x18)); // 1564 / 2 + 10 = 792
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
fn jpeg_pll_is_in_datasheet_range() {
    // DS figure 2-7: REFIN 4-13.5 MHz, VCO 150-500 MHz, PLL_CLK <= 216 MHz.
    for xclk in [10_000_000, 16_000_000, 20_000_000, 24_000_000] {
        for size in FrameSize::ALL {
            let pll = Pll::default_for(xclk, PixelFormat::Jpeg, size);
            let refin = xclk * 2 / [2, 3, 4, 6][pll.pre_div as usize];
            let vco = refin * u32::from(pll.multiplier);
            let pll_clk = vco / u32::from(pll.sys_div);
            let pclk = pll_clk / 2 / (1 << pll.pclk_div.ilog2());
            assert!((4_000_000..=13_500_000).contains(&refin), "{xclk} {size:?}");
            assert!(
                (150_000_000..=500_000_000).contains(&vco),
                "{xclk} {size:?}"
            );
            assert!(pll_clk <= 216_000_000, "{xclk} {size:?}");
            assert!(pll.pclk_div.is_power_of_two(), "{xclk} {size:?}");
            assert!((5_000_000..=10_000_010).contains(&pclk), "{xclk} {size:?}");
        }
    }
    // esp32-camera's 20 MHz values; 10 MHz takes /1.5.
    let pll = |xclk| Pll::default_for(xclk, PixelFormat::Jpeg, FrameSize::Svga);
    assert_eq!(
        (pll(20_000_000).multiplier, pll(20_000_000).pre_div),
        (30, 3)
    );
    assert_eq!(
        (pll(10_000_000).multiplier, pll(10_000_000).pre_div),
        (30, 1)
    );
}

#[test]
fn output_drive() {
    let tx = [
        r(0x302C, 0xC3),
        w(0x302C, 0x03),
        r(0x302C, 0x03),
        w(0x302C, 0xC3),
    ];
    let mut camera = Ov3660::new(I2cMock::new(&tx));
    block_on(camera.set_output_drive(0)).unwrap();
    block_on(camera.set_output_drive(9)).unwrap();
    camera.release().done();
}

#[test]
fn sde_controls() {
    let tx = [
        // set_brightness(-2)
        w(0x5587, 0x20),
        r(0x5588, 0x01),
        w(0x5588, 0x09),
        // set_brightness(0) clears negative sign bit while preserving bit 0
        w(0x5587, 0x00),
        r(0x5588, 0x09),
        w(0x5588, 0x01),
        // set_brightness(10) clamps to +3 (0x30), sign bit cleared
        w(0x5587, 0x30),
        r(0x5588, 0x01),
        w(0x5588, 0x01),
        // set_brightness(-10) clamps to -3 (0x30), sign bit set
        w(0x5587, 0x30),
        r(0x5588, 0x01),
        w(0x5588, 0x09),
        // set_contrast(9) clamps to +3 (0x38), 0 -> 0x20, -9 clamps to -3 (0x08)
        w(0x5586, 0x38),
        w(0x5586, 0x20),
        w(0x5586, 0x08),
        // set_quality(200) clamps to 63
        w(0x4407, 63),
    ];
    let mut camera = Ov3660::new(I2cMock::new(&tx));
    block_on(async {
        camera.set_brightness(-2).await.unwrap();
        camera.set_brightness(0).await.unwrap();
        camera.set_brightness(10).await.unwrap();
        camera.set_brightness(-10).await.unwrap();
        camera.set_contrast(9).await.unwrap();
        camera.set_contrast(0).await.unwrap();
        camera.set_contrast(-9).await.unwrap();
        camera.set_quality(200).await.unwrap();
    });
    camera.release().done();
}

#[test]
fn init_enables_sde_brightness_and_contrast_and_mode_preserves_sde() {
    let isp = INIT.iter().rfind(|w| w.0 == 0x5001).unwrap().1;
    let sde = INIT.iter().rfind(|w| w.0 == 0x5580).unwrap().1;
    assert_ne!(isp & 0x80, 0, "0x5001[7] SDE enable must be set in INIT");
    assert_ne!(
        sde & 0x04,
        0,
        "0x5580[2] brightness/contrast enable must be set in INIT"
    );

    // apply_mode only toggles bit 5 (scale) on 0x5001, keeping bit 7 (SDE) intact
    let tx = mode(FrameSize::Xga, PixelFormat::Jpeg, isp);
    assert!(tx.contains(&w(0x5001, isp & !0x20)));
    let mut camera = Ov3660::new(I2cMock::new(&tx));
    block_on(camera.set_frame_size(&mut NoopDelay, FrameSize::Xga)).unwrap();
    camera.release().done();
}

#[test]
fn saturation_writes_cmx_matrix_and_clamps() {
    use crate::types::SATURATION;

    let mut tx = Vec::new();
    for row in [SATURATION[0], SATURATION[4], SATURATION[8]] {
        for (reg, &val) in (0x5381..).zip(row.iter()) {
            tx.push(w(reg, val));
        }
    }
    let mut camera = Ov3660::new(I2cMock::new(&tx));
    block_on(async {
        camera.set_saturation(-9).await.unwrap();
        camera.set_saturation(0).await.unwrap();
        camera.set_saturation(9).await.unwrap();
    });
    camera.release().done();
}

#[test]
fn ae_level_sharpness_and_denoise() {
    let tx = [
        // set_ae_level(0) matches INIT's 0x3A0F..=0x3A1F target values
        w(0x3A0F, 0x3B),
        w(0x3A10, 0x32),
        w(0x3A1B, 0x3B),
        w(0x3A1E, 0x32),
        w(0x3A11, 0x76),
        w(0x3A1F, 0x19),
        // set_ae_level(-9) clamps to -5 (target = 5)
        w(0x3A0F, 5),
        w(0x3A10, 4),
        w(0x3A1B, 5),
        w(0x3A1E, 4),
        w(0x3A11, 10),
        w(0x3A1F, 2),
        // set_ae_level(9) clamps to +5 (target = 105)
        w(0x3A0F, 113),
        w(0x3A10, 96),
        w(0x3A1B, 113),
        w(0x3A1E, 96),
        w(0x3A11, 226),
        w(0x3A1F, 48),
        // set_sharpness(1): clears 0x5308[6], writes mt1=0x21, mt2=0x20
        r(0x5308, 0x50),
        w(0x5308, 0x10),
        w(0x5300, 0x10),
        w(0x5301, 0x10),
        w(0x5302, 0x21),
        w(0x5303, 0x20),
        w(0x5309, 0x10),
        w(0x530A, 0x10),
        w(0x530B, 0x04),
        w(0x530C, 0x06),
        // set_denoise(0): clears 0x5308[4]
        r(0x5308, 0x10),
        w(0x5308, 0x00),
        // set_denoise(12) clamps to 8: sets 0x5308[4] and writes 0x5306 = 0x1C
        r(0x5308, 0x00),
        w(0x5308, 0x10),
        w(0x5306, 0x1C),
    ];
    let mut camera = Ov3660::new(I2cMock::new(&tx));
    block_on(async {
        camera.set_ae_level(0).await.unwrap();
        camera.set_ae_level(-9).await.unwrap();
        camera.set_ae_level(9).await.unwrap();
        camera.set_sharpness(1).await.unwrap();
        camera.set_denoise(0).await.unwrap();
        camera.set_denoise(12).await.unwrap();
    });
    camera.release().done();
}
