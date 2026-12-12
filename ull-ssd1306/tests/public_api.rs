//! Public API smoke tests for `ull-ssd1306`.

use embassy_futures::block_on;
use embedded_hal_mock::eh1::{
    delay::{CheckedDelay, Transaction as DelayTx},
    digital::{Mock as PinMock, State, Transaction as PinTx},
    i2c::{Mock as I2cMock, Transaction as I2cTx},
};
use ull_ssd1306::{
    Address, DisplaySize128x32, PageRange, Rotation, ScrollDirection, ScrollFrameInterval, Ssd1306,
};

/// One display write: control byte and payload, as two operations in one bus transaction.
fn frame(address: u8, control: u8, payload: &[u8]) -> Vec<I2cTx> {
    vec![
        I2cTx::transaction_start(address),
        I2cTx::write(address, vec![control]),
        I2cTx::write(address, payload.to_vec()),
        I2cTx::transaction_end(address),
    ]
}

fn bus(parts: &[Vec<I2cTx>]) -> I2cMock {
    I2cMock::new(&parts.concat())
}

#[test]
fn buffered_flow_supports_init_draw_and_partial_flush() {
    block_on(async {
        let a = 0x3D;
        let mut display = Ssd1306::with_address(
            bus(&[
                frame(
                    a,
                    0x00,
                    &[
                        0xAE, 0xD5, 0x80, 0xA8, 0x1F, 0xD3, 0x00, 0x40, 0x8D, 0x14, 0x20, 0x00,
                    ],
                ),
                frame(a, 0x00, &[0xA1, 0xC8]),
                frame(
                    a,
                    0x00,
                    &[
                        0xDA, 0x02, 0x81, 0x7F, 0xD9, 0xF1, 0xA3, 0x00, 0x20, 0xDB, 0x40, 0xA4,
                        0xA6, 0x2E, 0xAF,
                    ],
                ),
                frame(a, 0x00, &[0x20, 0x00, 0x21, 0x01, 0x02, 0x22, 0x01, 0x01]),
                frame(a, 0x40, &[0x02, 0x02]),
            ]),
            DisplaySize128x32,
            Rotation::Rotate180,
            Address::ALTERNATE,
        )
        .into_buffered_graphics_mode();
        let mut delay = CheckedDelay::new(&[DelayTx::delay_us(3), DelayTx::delay_us(3)]);
        let mut reset = PinMock::new(&[PinTx::set(State::Low), PinTx::set(State::High)]);

        assert_eq!(display.width(), 128);
        assert_eq!(display.height(), 32);
        assert_eq!(display.address(), 0x3D);
        assert_eq!(display.rotation(), Some(Rotation::Rotate180));

        display
            .init_with_reset(&mut reset, &mut delay)
            .await
            .unwrap();
        display.clear();
        display.set_pixel(1, 9, true);
        display.set_pixel(2, 9, true);
        display.flush_area(1, 9, 2, 1).await.unwrap();

        display.release().done();
        reset.done();
        delay.done();
    })
}

#[test]
fn scroll_restore_flow_rewrites_buffer_from_outside_the_crate() {
    block_on(async {
        let mut framebuffer = vec![0u8; 512];
        framebuffer[0] = 0x01;
        let mut display = Ssd1306::new(
            bus(&[
                frame(0x3C, 0x00, &[0x2E]),
                frame(0x3C, 0x00, &[0x27, 0x00, 0x00, 0x06, 0x03, 0x00, 0xFF]),
                frame(0x3C, 0x00, &[0x2F]),
                frame(0x3C, 0x00, &[0x2E]),
                frame(
                    0x3C,
                    0x00,
                    &[0x20, 0x00, 0x21, 0x00, 0x7F, 0x22, 0x00, 0x03],
                ),
                frame(0x3C, 0x40, &framebuffer),
            ]),
            DisplaySize128x32,
            Rotation::Rotate0,
        )
        .into_buffered_graphics_mode();

        display.set_pixel(0, 0, true);
        display
            .configure_horizontal_scroll(
                ScrollDirection::Left,
                PageRange::<DisplaySize128x32>::whole_display(),
                ScrollFrameInterval::Frames25,
            )
            .await
            .unwrap();

        let display = display.start_scroll().await.unwrap();
        let display = display.stop_scroll().await.unwrap();
        let display = display.restore_display().await.unwrap();

        assert_eq!(display.buffer()[0], 0x01);

        display.release().done();
    })
}

#[test]
fn buffered_mode_smoke_test() {
    block_on(async {
        let mut framebuffer = vec![0u8; 512];
        framebuffer[3] = 0x10;
        let mut display = Ssd1306::new(
            bus(&[
                frame(
                    0x3C,
                    0x00,
                    &[
                        0xAE, 0xD5, 0x80, 0xA8, 0x1F, 0xD3, 0x00, 0x40, 0x8D, 0x14, 0x20, 0x00,
                    ],
                ),
                frame(0x3C, 0x00, &[0xA0, 0xC0]),
                frame(
                    0x3C,
                    0x00,
                    &[
                        0xDA, 0x02, 0x81, 0x7F, 0xD9, 0xF1, 0xA3, 0x00, 0x20, 0xDB, 0x40, 0xA4,
                        0xA6, 0x2E, 0xAF,
                    ],
                ),
                frame(
                    0x3C,
                    0x00,
                    &[0x20, 0x00, 0x21, 0x00, 0x7F, 0x22, 0x00, 0x03],
                ),
                frame(0x3C, 0x40, &framebuffer),
            ]),
            DisplaySize128x32,
            Rotation::Rotate0,
        )
        .into_buffered_graphics_mode();

        display.init().await.unwrap();
        display.set_pixel(3, 4, true);
        display.flush().await.unwrap();

        display.release().done();
    })
}
