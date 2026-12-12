extern crate std;

use super::*;
use embassy_futures::block_on;
use embedded_hal_async::i2c::{ErrorKind, ErrorType, Operation};
use embedded_hal_mock::eh1::MockError as PinError;
use embedded_hal_mock::eh1::{
    delay::{CheckedDelay, Transaction as DelayTx},
    digital::{Mock as PinMock, State, Transaction as PinTx},
    i2c::{Mock as I2cMock, Transaction as I2cTx},
};
use std::vec::Vec;

const ADDR: u8 = 0x3C;

/// One display write: control byte and payload, as two operations in one bus transaction.
fn frame(address: u8, control: u8, payload: &[u8]) -> Vec<I2cTx> {
    std::vec![
        I2cTx::transaction_start(address),
        I2cTx::write(address, std::vec![control]),
        I2cTx::write(address, payload.to_vec()),
        I2cTx::transaction_end(address),
    ]
}

fn cmd_at(address: u8, bytes: &[u8]) -> Vec<I2cTx> {
    frame(address, 0x00, bytes)
}

fn cmd(bytes: &[u8]) -> Vec<I2cTx> {
    cmd_at(ADDR, bytes)
}

fn data_at(address: u8, bytes: &[u8]) -> Vec<I2cTx> {
    frame(address, 0x40, bytes)
}

fn data(bytes: &[u8]) -> Vec<I2cTx> {
    data_at(ADDR, bytes)
}

fn bus(parts: &[Vec<I2cTx>]) -> I2cMock {
    I2cMock::new(&parts.concat())
}

fn empty_bus() -> I2cMock {
    I2cMock::new(&[])
}

/// The three init frames for one panel/config.
fn init_frames(
    address: u8,
    mux: u8,
    com_pins: u8,
    orientation: [u8; 2],
    contrast: u8,
    external_vcc: bool,
    height: u8,
) -> Vec<Vec<I2cTx>> {
    let charge_pump = if external_vcc { 0x10 } else { 0x14 };
    let precharge = if external_vcc { 0x22 } else { 0xF1 };
    std::vec![
        cmd_at(
            address,
            &[
                0xAE,
                0xD5,
                0x80,
                0xA8,
                mux,
                0xD3,
                0x00,
                0x40,
                0x8D,
                charge_pump,
                0x20,
                0x00,
            ],
        ),
        cmd_at(address, &orientation),
        cmd_at(
            address,
            &[
                0xDA, com_pins, 0x81, contrast, 0xD9, precharge, 0xA3, 0x00, height, 0xDB, 0x40,
                0xA4, 0xA6, 0x2E, 0xAF,
            ],
        ),
    ]
}

/// The combined addressing command frame that precedes a framebuffer upload.
fn window(address: u8, cols: (u8, u8), pages: (u8, u8)) -> Vec<Vec<I2cTx>> {
    std::vec![cmd_at(
        address,
        &[0x20, 0x00, 0x21, cols.0, cols.1, 0x22, pages.0, pages.1],
    )]
}

/// Fails bus call number `fail_at` (0-based) with `ErrorKind::Other` without consulting the
/// inner mock. embedded-hal-mock's `transaction` panics on injected errors, so error paths
/// need this thin wrapper; every other call goes to the mock.
#[derive(Debug)]
struct FailAt {
    fail_at: usize,
    calls: usize,
    inner: I2cMock,
}

impl FailAt {
    fn new(fail_at: usize, expected: &[Vec<I2cTx>]) -> Self {
        Self {
            fail_at,
            calls: 0,
            inner: bus(expected),
        }
    }
}

impl ErrorType for FailAt {
    type Error = ErrorKind;
}

impl embedded_hal_async::i2c::I2c for FailAt {
    async fn transaction(
        &mut self,
        address: u8,
        operations: &mut [Operation<'_>],
    ) -> core::result::Result<(), ErrorKind> {
        let call = self.calls;
        self.calls += 1;
        if call == self.fail_at {
            return Err(ErrorKind::Other);
        }
        embedded_hal_async::i2c::I2c::transaction(&mut self.inner, address, operations).await
    }
}

fn reset_pin(txs: &[PinTx]) -> PinMock {
    PinMock::new(txs)
}

#[test]
fn custom_address_accepts_only_supported_display_addresses() {
    assert_eq!(Address::custom(0x3C), Some(Address::DEFAULT));
    assert_eq!(Address::custom(0x3D), Some(Address::ALTERNATE));
    assert_eq!(Address::custom(0x00), None);
    assert_eq!(Address::custom(0x3B), None);
    assert_eq!(Address::custom(0x3E), None);
    assert_eq!(Address::custom(0x7F), None);
}

#[test]
fn typed_page_and_line_values_reject_out_of_range_inputs() {
    assert_eq!(Page::<DisplaySize128x64>::new(7).unwrap().as_u8(), 7);
    assert_eq!(Page::<DisplaySize128x64>::new(8), None);
    assert_eq!(Page::<DisplaySize128x32>::new(3).unwrap().as_u8(), 3);
    assert_eq!(Page::<DisplaySize128x32>::new(4), None);
    assert_eq!(
        DisplayLine::<DisplaySize128x64>::new(63).unwrap().as_u8(),
        63
    );
    assert_eq!(DisplayLine::<DisplaySize128x64>::new(64), None);
    assert_eq!(
        DisplayLine::<DisplaySize96x16>::new(15).unwrap().as_u8(),
        15
    );
    assert_eq!(DisplayLine::<DisplaySize96x16>::new(16), None);
    assert_eq!(DisplayOffset::new(63).unwrap().as_u8(), 63);
    assert_eq!(DisplayOffset::new(64), None);
}

#[test]
fn page_range_requires_start_before_end() {
    let start = Page::<DisplaySize128x64>::new(1).unwrap();
    let end = Page::<DisplaySize128x64>::new(3).unwrap();

    assert_eq!(PageRange::new(start, end).unwrap().start(), start);
    assert_eq!(PageRange::new(start, end).unwrap().end(), end);
    assert_eq!(PageRange::new(end, start), None);
}

#[test]
fn vertical_scroll_area_respects_mux_constraints() {
    let whole = VerticalScrollArea::<DisplaySize128x32>::whole_display();
    assert_eq!(whole.top_fixed_rows().as_u8(), 0);
    assert_eq!(whole.scroll_rows().as_u8(), 32);

    let area = VerticalScrollArea::<DisplaySize128x32>::new(
        RowCount::new(8).unwrap(),
        RowCount::new(24).unwrap(),
    )
    .unwrap();
    assert!(DiagonalScroll::new(area, DisplayLine::new(23).unwrap()).is_some());
    assert!(DiagonalScroll::new(area, DisplayLine::new(24).unwrap()).is_none());
    assert!(
        VerticalScrollArea::<DisplaySize128x32>::new(
            RowCount::new(9).unwrap(),
            RowCount::new(24).unwrap(),
        )
        .is_none()
    );
}

#[test]
fn new_uses_default_i2c_address() {
    let display = Ssd1306::new(empty_bus(), DisplaySize128x64, Rotation::Rotate0);
    assert_eq!(display.address(), 0x3C);
    display.release().done();
}

#[test]
fn init_writes_expected_sequence_for_128x64_internal_vcc() {
    block_on(async {
        let mut display = Ssd1306::new(
            bus(&init_frames(
                ADDR,
                0x3F,
                0x12,
                [0xA0, 0xC0],
                0x7F,
                false,
                0x40,
            )),
            DisplaySize128x64,
            Rotation::Rotate0,
        )
        .into_buffered_graphics_mode();

        display.init().await.unwrap();
        display.release().done();
    })
}

#[test]
fn init_uses_datasheet_default_contrast() {
    block_on(async {
        let mut display = Ssd1306::new(
            bus(&init_frames(
                ADDR,
                0x0F,
                0x02,
                [0xA0, 0xC0],
                0x7F,
                false,
                0x10,
            )),
            DisplaySize96x16,
            Rotation::Rotate0,
        );

        display.init().await.unwrap();
        display.release().done();
    })
}

#[test]
fn init_with_reset_pulses_reset_pin_before_commands() {
    block_on(async {
        let mut display = Ssd1306::new(
            bus(&init_frames(
                ADDR,
                0x3F,
                0x12,
                [0xA0, 0xC0],
                0x7F,
                false,
                0x40,
            )),
            DisplaySize128x64,
            Rotation::Rotate0,
        );
        let mut reset = reset_pin(&[PinTx::set(State::Low), PinTx::set(State::High)]);
        let mut delay = CheckedDelay::new(&[DelayTx::delay_us(3), DelayTx::delay_us(3)]);

        display
            .init_with_reset(&mut reset, &mut delay)
            .await
            .unwrap();
        display.release().done();
        reset.done();
        delay.done();
    })
}

#[test]
fn init_with_reset_propagates_pin_errors() {
    block_on(async {
        let mut display = Ssd1306::new(empty_bus(), DisplaySize128x64, Rotation::Rotate0);
        let error = PinError::Io(std::io::ErrorKind::Other);
        let mut reset = reset_pin(&[
            PinTx::set(State::Low),
            PinTx::set(State::High).with_error(error.clone()),
        ]);
        let mut delay = CheckedDelay::new(&[DelayTx::delay_us(3)]);

        assert_eq!(
            display.init_with_reset(&mut reset, &mut delay).await,
            Err(InitError::ResetPin(error))
        );
        display.release().done();
        reset.done();
        delay.done();
    })
}

#[test]
fn init_uses_external_vcc_values_and_rotation_180() {
    block_on(async {
        let mut display = Ssd1306::with_address(
            bus(&init_frames(
                0x3D,
                0x1F,
                0x02,
                [0xA1, 0xC8],
                0xCF,
                true,
                0x20,
            )),
            DisplaySize128x32,
            Rotation::Rotate0,
            Address::ALTERNATE,
        );

        display
            .init_with_config(Config {
                orientation: Orientation::from(Rotation::Rotate180),
                power_source: PowerSource::External,
                contrast: 0xCF,
            })
            .await
            .unwrap();
        display.release().done();
    })
}

#[test]
fn set_pixel_uses_page_layout() {
    let mut display = Ssd1306::new(empty_bus(), DisplaySize128x64, Rotation::Rotate0)
        .into_buffered_graphics_mode();

    display.set_pixel(0, 0, true);
    display.set_pixel(1, 9, true);
    display.set_pixel(1, 9, false);
    display.set_pixel(127, 63, true);

    assert_eq!(display.buffer()[0], 0x01);
    assert_eq!(display.buffer()[128 + 1], 0x00);
    assert_eq!(display.buffer()[1023], 0x80);
    display.release().done();
}

#[test]
fn set_pixel_ignores_out_of_bounds_coordinates() {
    let mut display = Ssd1306::new(empty_bus(), DisplaySize128x32, Rotation::Rotate0)
        .into_buffered_graphics_mode();

    display.set_pixel(128, 0, true);
    display.set_pixel(0, 32, true);

    assert!(display.buffer().iter().all(|&byte| byte == 0));
    display.release().done();
}

#[test]
fn rotation_180_keeps_framebuffer_coordinates_canonical() {
    let mut display = Ssd1306::new(empty_bus(), DisplaySize128x64, Rotation::Rotate180)
        .into_buffered_graphics_mode();

    display.set_pixel(0, 0, true);

    assert_eq!(display.buffer()[0], 0x01);
    display.release().done();
}

#[test]
fn set_rotation_preserves_existing_buffered_pixels() {
    block_on(async {
        let mut display = Ssd1306::new(
            bus(&[cmd(&[0xA1, 0xC8])]),
            DisplaySize128x64,
            Rotation::Rotate0,
        )
        .into_buffered_graphics_mode();

        display.set_pixel(0, 0, true);
        display.set_pixel(4, 10, true);
        display.set_rotation(Rotation::Rotate180).await.unwrap();

        assert_eq!(display.buffer()[0], 0x01);
        assert_eq!(display.buffer()[128 + 4], 0x04);
        display.release().done();
    })
}

#[test]
fn flush_sets_address_window_then_sends_full_framebuffer() {
    block_on(async {
        let mut framebuffer = std::vec![0u8; 512];
        framebuffer[0] = 0xAA;
        framebuffer[1] = 0x55;
        let mut expected = window(ADDR, (0x00, 0x7F), (0x00, 0x03));
        expected.push(data(&framebuffer));
        let mut display = Ssd1306::new(bus(&expected), DisplaySize128x32, Rotation::Rotate0)
            .into_buffered_graphics_mode();
        display.buffer_mut()[0] = 0xAA;
        display.buffer_mut()[1] = 0x55;

        display.flush().await.unwrap();
        display.release().done();
    })
}

#[test]
fn flush_area_spanning_full_width_sends_one_contiguous_write() {
    block_on(async {
        let mut payload = std::vec![0u8; 2 * 128];
        payload[0] = 0x11;
        payload[2 * 128 - 1] = 0x22;
        let mut expected = window(ADDR, (0x00, 0x7F), (0x01, 0x02));
        expected.push(data(&payload));
        let mut display = Ssd1306::new(bus(&expected), DisplaySize128x64, Rotation::Rotate0)
            .into_buffered_graphics_mode();
        display.buffer_mut()[128] = 0x11;
        display.buffer_mut()[3 * 128 - 1] = 0x22;

        // Rows 8..24 cover pages 1 and 2 across every column.
        display.flush_area(0, 8, 128, 16).await.unwrap();
        display.release().done();
    })
}

#[test]
fn flush_area_only_sends_selected_columns_and_pages() {
    block_on(async {
        let mut expected = window(ADDR, (0x01, 0x02), (0x01, 0x01));
        expected.push(data(&[0x12, 0x34]));
        let mut display = Ssd1306::new(bus(&expected), DisplaySize128x32, Rotation::Rotate0)
            .into_buffered_graphics_mode();

        display.buffer_mut()[128 + 1] = 0x12;
        display.buffer_mut()[128 + 2] = 0x34;

        display.flush_area(1, 9, 2, 2).await.unwrap();
        display.release().done();
    })
}

#[test]
fn flush_area_rounds_vertical_range_to_whole_pages() {
    block_on(async {
        let mut expected = window(ADDR, (0x00, 0x00), (0x00, 0x01));
        expected.push(data(&[0xAA]));
        expected.push(data(&[0x55]));
        let mut display = Ssd1306::new(bus(&expected), DisplaySize128x32, Rotation::Rotate0)
            .into_buffered_graphics_mode();

        display.buffer_mut()[0] = 0xAA;
        display.buffer_mut()[128] = 0x55;

        display.flush_area(0, 7, 1, 2).await.unwrap();
        display.release().done();
    })
}

#[test]
fn start_line_and_offset_write_expected_commands() {
    block_on(async {
        let mut display = Ssd1306::new(
            bus(&[cmd(&[0x4C]), cmd(&[0xD3, 0x07])]),
            DisplaySize128x64,
            Rotation::Rotate0,
        );

        display
            .set_display_start_line(DisplayLine::<DisplaySize128x64>::new(12).unwrap())
            .await
            .unwrap();
        display
            .set_display_offset(DisplayOffset::new(7).unwrap())
            .await
            .unwrap();

        display.release().done();
    })
}

#[test]
fn display_offset_uses_full_controller_range() {
    block_on(async {
        let mut display = Ssd1306::new(
            bus(&[cmd(&[0xD3, 0x28])]),
            DisplaySize128x32,
            Rotation::Rotate0,
        );

        display
            .set_display_offset(DisplayOffset::new(40).unwrap())
            .await
            .unwrap();

        display.release().done();
    })
}

#[test]
fn configure_horizontal_scroll_stops_scroll_then_programs_sequence() {
    block_on(async {
        let mut display = Ssd1306::new(
            bus(&[
                cmd(&[0x2E]),
                cmd(&[0x27, 0x00, 0x01, 0x06, 0x03, 0x00, 0xFF]),
            ]),
            DisplaySize128x64,
            Rotation::Rotate0,
        );

        display
            .configure_horizontal_scroll(
                ScrollDirection::Left,
                PageRange::new(
                    Page::<DisplaySize128x64>::new(1).unwrap(),
                    Page::<DisplaySize128x64>::new(3).unwrap(),
                )
                .unwrap(),
                ScrollFrameInterval::Frames25,
            )
            .await
            .unwrap();

        display.release().done();
    })
}

#[test]
fn configure_diagonal_scroll_stops_scroll_then_programs_sequence() {
    block_on(async {
        let mut display = Ssd1306::new(
            bus(&[
                cmd(&[0x2E]),
                cmd(&[0xA3, 0x00, 0x40]),
                cmd(&[0x29, 0x00, 0x00, 0x07, 0x07, 0x01]),
            ]),
            DisplaySize128x64,
            Rotation::Rotate0,
        );

        display
            .configure_diagonal_scroll(
                ScrollDirection::Right,
                PageRange::new(
                    Page::<DisplaySize128x64>::new(0).unwrap(),
                    Page::<DisplaySize128x64>::new(7).unwrap(),
                )
                .unwrap(),
                ScrollFrameInterval::Frames2,
                DiagonalScroll::new(
                    VerticalScrollArea::<DisplaySize128x64>::whole_display(),
                    DisplayLine::new(1).unwrap(),
                )
                .unwrap(),
            )
            .await
            .unwrap();

        display.release().done();
    })
}

#[test]
fn start_and_stop_scroll_emit_single_commands() {
    block_on(async {
        let display = Ssd1306::new(
            bus(&[cmd(&[0x2F]), cmd(&[0x2E])]),
            DisplaySize128x64,
            Rotation::Rotate0,
        );

        let display = display.start_scroll().await.unwrap();
        let display = display.stop_scroll().await.unwrap().finish_scroll_rewrite();

        display.release().done();
    })
}

#[test]
fn restore_display_rewrites_framebuffer_after_stopping_scroll() {
    block_on(async {
        let mut framebuffer = std::vec![0u8; 512];
        framebuffer[0] = 0xAA;
        framebuffer[1] = 0x55;
        let mut expected = std::vec![cmd(&[0x2F]), cmd(&[0x2E])];
        expected.extend(window(ADDR, (0x00, 0x7F), (0x00, 0x03)));
        expected.push(data(&framebuffer));
        let mut display = Ssd1306::new(bus(&expected), DisplaySize128x32, Rotation::Rotate0)
            .into_buffered_graphics_mode();
        display.buffer_mut()[0] = 0xAA;
        display.buffer_mut()[1] = 0x55;

        let display = display.start_scroll().await.unwrap();
        let display = display.stop_scroll().await.unwrap();
        let display = display.restore_display().await.unwrap();

        display.release().done();
    })
}

#[test]
fn start_scroll_failure_preserves_driver() {
    block_on(async {
        let display = Ssd1306::new(FailAt::new(0, &[]), DisplaySize128x64, Rotation::Rotate0);

        let error = display.start_scroll().await.unwrap_err();
        let (display, error) = error.into_parts();

        assert_eq!(error, Error::Bus(ErrorKind::Other));
        display.release().inner.done();
    })
}

#[test]
fn stop_scroll_failure_preserves_driver() {
    block_on(async {
        let display = Ssd1306::new(
            FailAt::new(1, &[cmd(&[0x2F])]),
            DisplaySize128x64,
            Rotation::Rotate0,
        );
        let display = display.start_scroll().await.unwrap();

        let error = display.stop_scroll().await.unwrap_err();
        let (display, error) = error.into_parts();

        assert_eq!(error, Error::Bus(ErrorKind::Other));
        let mut failing = display.release();
        assert_eq!(failing.calls, 2);
        failing.inner.done();
    })
}

#[test]
fn set_orientation_supports_all_segment_and_com_combinations() {
    block_on(async {
        let mut display = Ssd1306::new(
            bus(&[cmd(&[0xA1, 0xC0]), cmd(&[0xA0, 0xC8])]),
            DisplaySize128x64,
            Rotation::Rotate0,
        )
        .into_buffered_graphics_mode();

        display
            .set_orientation(Orientation {
                segment_remap: SegmentRemap::Remapped,
                com_scan_direction: ComScanDirection::Normal,
            })
            .await
            .unwrap();
        display
            .set_orientation(Orientation {
                segment_remap: SegmentRemap::Normal,
                com_scan_direction: ComScanDirection::Remapped,
            })
            .await
            .unwrap();

        display.release().done();
    })
}

#[test]
fn set_orientation_preserves_existing_buffered_pixels() {
    block_on(async {
        let mut display = Ssd1306::new(
            bus(&[cmd(&[0xA1, 0xC0])]),
            DisplaySize128x64,
            Rotation::Rotate0,
        )
        .into_buffered_graphics_mode();

        display.set_pixel(0, 0, true);
        display
            .set_orientation(Orientation {
                segment_remap: SegmentRemap::Remapped,
                com_scan_direction: ComScanDirection::Normal,
            })
            .await
            .unwrap();

        assert_eq!(display.buffer()[0], 0x01);
        display.release().done();
    })
}

#[test]
fn bus_errors_are_propagated() {
    block_on(async {
        let mut display = Ssd1306::new(FailAt::new(0, &[]), DisplaySize128x64, Rotation::Rotate0);

        assert_eq!(
            display.set_rotation(Rotation::Rotate0).await,
            Err(Error::Bus(ErrorKind::Other))
        );
        display.release().inner.done();
    })
}

#[test]
fn set_orientation_failure_preserves_previous_orientation() {
    block_on(async {
        let mut display = Ssd1306::new(FailAt::new(0, &[]), DisplaySize128x64, Rotation::Rotate0);

        assert_eq!(display.orientation(), Orientation::ROTATE_0);
        assert_eq!(
            display.set_orientation(Orientation::ROTATE_180).await,
            Err(Error::Bus(ErrorKind::Other))
        );
        assert_eq!(display.orientation(), Orientation::ROTATE_0);
        assert_eq!(display.rotation(), Some(Rotation::Rotate0));
        display.release().inner.done();
    })
}

#[test]
fn init_with_config_failure_preserves_previous_config() {
    block_on(async {
        let frames = init_frames(ADDR, 0x3F, 0x12, [0xA1, 0xC8], 0xCF, true, 0x40);
        let mut display = Ssd1306::new(
            FailAt::new(2, &frames[..2]),
            DisplaySize128x64,
            Rotation::Rotate0,
        );

        let initial_orientation = display.orientation();
        assert_eq!(initial_orientation, Orientation::ROTATE_0);
        assert_eq!(display.rotation(), Some(Rotation::Rotate0));

        assert_eq!(
            display
                .init_with_config(Config {
                    orientation: Orientation::ROTATE_180,
                    power_source: PowerSource::External,
                    contrast: 0xCF,
                })
                .await,
            Err(Error::Bus(ErrorKind::Other))
        );

        assert_eq!(display.orientation(), initial_orientation);
        assert_eq!(display.rotation(), Some(Rotation::Rotate0));
        let mut failing = display.release();
        assert_eq!(failing.calls, 3);
        failing.inner.done();
    })
}

#[test]
fn clear_zeros_buffer() {
    let mut display = Ssd1306::new(empty_bus(), DisplaySize96x16, Rotation::Rotate0)
        .into_buffered_graphics_mode();
    display.buffer_mut().fill(0xFF);

    display.clear();

    assert!(display.buffer().iter().all(|&byte| byte == 0));
    display.release().done();
}

#[test]
fn raw_mode_exposes_direct_command_and_data_writes() {
    block_on(async {
        let mut display = Ssd1306::new(
            bus(&[cmd(&[0xAE]), cmd(&[0xA6, 0xAF]), data(&[0x12, 0x34])]),
            DisplaySize128x64,
            Rotation::Rotate0,
        );

        display.write_command(0xAE).await.unwrap();
        display.write_commands(&[0xA6, 0xAF]).await.unwrap();
        display.write_data(&[0x12, 0x34]).await.unwrap();

        display.release().done();
    })
}

#[test]
fn raw_mode_scroll_restore_allows_raw_writes_before_finish_scroll_rewrite() {
    block_on(async {
        let display = Ssd1306::new(
            bus(&[
                cmd(&[0x2F]),
                cmd(&[0x2E]),
                cmd(&[0xAE]),
                cmd(&[0x20, 0x00, 0x21, 0x00, 0x7F, 0x22, 0x00, 0x07]),
                data(&[0xAA, 0x55]),
                cmd(&[0xAF]),
            ]),
            DisplaySize128x64,
            Rotation::Rotate0,
        );

        let display = display.start_scroll().await.unwrap();
        let mut display = display.stop_scroll().await.unwrap();
        display.write_command(0xAE).await.unwrap();
        display
            .write_commands(&[0x20, 0x00, 0x21, 0x00, 0x7F, 0x22, 0x00, 0x07])
            .await
            .unwrap();
        display.write_data(&[0xAA, 0x55]).await.unwrap();
        let mut display = display.finish_scroll_rewrite();
        display.write_command(0xAF).await.unwrap();

        display.release().done();
    })
}

#[test]
fn display_size_96x16_offsets_columns_by_32_when_segment_remapped() {
    block_on(async {
        let payload = std::vec![0xCCu8; 192];

        // Rotate0 (SegmentRemap::Normal): columns 0..=95 (0x00..=0x5F).
        let mut expected_rot0 = window(ADDR, (0, 95), (0, 1));
        expected_rot0.push(data(&payload));
        let mut display = Ssd1306::new(bus(&expected_rot0), DisplaySize96x16, Rotation::Rotate0)
            .into_buffered_graphics_mode();
        display.buffer_mut().fill(0xCC);
        display.flush().await.unwrap();
        display.release().done();

        // Rotate180 (SegmentRemap::Remapped): columns 32..=127 (0x20..=0x7F),
        // plus partial flush of logical columns 10..=14 -> controller 42..=46.
        let mut expected_rot180 = window(ADDR, (32, 127), (0, 1));
        expected_rot180.push(data(&payload));
        expected_rot180.extend(window(ADDR, (42, 46), (0, 0)));
        expected_rot180.push(data(&[1, 2, 3, 4, 5]));

        let mut display =
            Ssd1306::new(bus(&expected_rot180), DisplaySize96x16, Rotation::Rotate180)
                .into_buffered_graphics_mode();
        display.buffer_mut().fill(0xCC);
        display.flush().await.unwrap();
        display.buffer_mut()[10..15].copy_from_slice(&[1, 2, 3, 4, 5]);
        display.flush_area(10, 0, 5, 8).await.unwrap();
        display.release().done();
    })
}

#[test]
fn config_tracks_contrast_and_init_reuses_stored_config() {
    block_on(async {
        let custom = Config {
            orientation: Orientation::ROTATE_180,
            power_source: PowerSource::External,
            contrast: 0xCF,
        };
        let mut expected = init_frames(ADDR, 0x3F, 0x12, [0xA1, 0xC8], 0xCF, true, 0x40);
        expected.push(cmd(&[0x81, 0x90]));
        expected.extend(init_frames(
            ADDR,
            0x3F,
            0x12,
            [0xA1, 0xC8],
            0x90,
            true,
            0x40,
        ));

        let mut display = Ssd1306::new(bus(&expected), DisplaySize128x64, Rotation::Rotate0);
        assert_eq!(display.config(), Config::DEFAULT);

        display.init_with_config(custom).await.unwrap();
        assert_eq!(display.config(), custom);

        display.set_contrast(0x90).await.unwrap();
        assert_eq!(display.config().contrast, 0x90);

        display.init().await.unwrap();
        assert_eq!(
            display.config(),
            Config {
                contrast: 0x90,
                ..custom
            }
        );
        display.release().done();

        // Failed set_contrast leaves stored contrast untouched.
        let mut failing_display =
            Ssd1306::new(FailAt::new(0, &[]), DisplaySize128x64, Rotation::Rotate0);
        assert_eq!(
            failing_display.set_contrast(0x10).await,
            Err(Error::Bus(ErrorKind::Other))
        );
        assert_eq!(failing_display.config().contrast, 0x7F);
        failing_display.release().inner.done();
    })
}

#[test]
fn buffered_graphics_mode_debug_is_concise() {
    assert_eq!(
        std::format!("{:?}", BufferedGraphicsMode::<DisplaySize128x64>::default()),
        "BufferedGraphicsMode { buffer_len: 1024 }"
    );
    let display = Ssd1306::new(empty_bus(), DisplaySize128x64, Rotation::Rotate0)
        .into_buffered_graphics_mode();
    let formatted = std::format!("{display:?}");
    assert!(formatted.contains("BufferedGraphicsMode { buffer_len: 1024 }"));
    assert!(formatted.len() < 600, "{formatted}");
    display.release().done();
}

fn assert_send<T: Send>() {}

#[test]
fn driver_is_send_when_bus_is_send() {
    assert_send::<Ssd1306<I2cMock, DisplaySize128x64, RawMode, ScrollInactive>>();
    assert_send::<Ssd1306<I2cMock, DisplaySize128x64, RawMode, ScrollActive>>();
    assert_send::<Ssd1306<I2cMock, DisplaySize128x64, RawMode, ScrollRestoreRequired>>();
    assert_send::<
        Ssd1306<
            I2cMock,
            DisplaySize128x64,
            BufferedGraphicsMode<DisplaySize128x64>,
            ScrollInactive,
        >,
    >();
}

#[cfg(feature = "graphics")]
#[test]
fn draw_target_updates_framebuffer_without_flushing() {
    use embedded_graphics_core::{
        Pixel, draw_target::DrawTarget, pixelcolor::BinaryColor, prelude::Point,
    };

    let mut display = Ssd1306::new(empty_bus(), DisplaySize128x64, Rotation::Rotate0)
        .into_buffered_graphics_mode();

    display
        .draw_iter([Pixel(Point::new(2, 3), BinaryColor::On)])
        .unwrap();

    assert_eq!(display.buffer()[2], 0x08);
    display.release().done();
}

/// Compile-time check that public value, marker, and error types implement `defmt::Format`.
#[cfg(feature = "defmt")]
#[test]
fn public_types_implement_defmt_format() {
    fn assert_format<T: defmt::Format>() {}
    assert_format::<Address>();
    assert_format::<DisplaySize128x64>();
    assert_format::<DisplaySize128x32>();
    assert_format::<DisplaySize96x16>();
    assert_format::<RawMode>();
    assert_format::<ScrollInactive>();
    assert_format::<ScrollActive>();
    assert_format::<ScrollRestoreRequired>();
    assert_format::<StateChangeError<RawMode, u8>>();
    assert_format::<Page<DisplaySize128x64>>();
    assert_format::<PageRange<DisplaySize128x32>>();
    assert_format::<DisplayLine<DisplaySize96x16>>();
    assert_format::<DisplayOffset>();
    assert_format::<RowCount<DisplaySize128x64>>();
    assert_format::<VerticalScrollArea<DisplaySize128x64>>();
    assert_format::<DiagonalScroll<DisplaySize128x64>>();
    assert_format::<Rotation>();
    assert_format::<SegmentRemap>();
    assert_format::<ComScanDirection>();
    assert_format::<Orientation>();
    assert_format::<PowerSource>();
    assert_format::<ScrollDirection>();
    assert_format::<ScrollFrameInterval>();
    assert_format::<Config>();
    assert_format::<Error<u8>>();
    assert_format::<InitError<u8, u8>>();
}
