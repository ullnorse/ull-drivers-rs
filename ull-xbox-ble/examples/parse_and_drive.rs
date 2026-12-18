//! Example: match an Xbox BLE advertisement, decode a report, and compute drive commands.

use ull_xbox_ble::{Rumble, XboxDriveMapper, XboxReport, is_xbox_advertisement};

fn main() {
    let adv = [
        0x03, 0x03, 0x12, 0x18, // HID Service (0x1812)
        0x03, 0x19, 0xC4, 0x03, // Appearance: Gamepad (0x03C4)
    ];
    assert!(is_xbox_advertisement(&adv));

    let mut gatt_notification = [0u8; 16];
    gatt_notification[0..2].copy_from_slice(&0xC000u16.to_le_bytes()); // left_x right
    gatt_notification[2..4].copy_from_slice(&0x8000u16.to_le_bytes()); // left_y center
    gatt_notification[4..6].copy_from_slice(&0x8000u16.to_le_bytes()); // right_x center
    gatt_notification[6..8].copy_from_slice(&0x8000u16.to_le_bytes()); // right_y center
    gatt_notification[10..12].copy_from_slice(&1023u16.to_le_bytes()); // RT full

    let report = XboxReport::parse(&gatt_notification).unwrap();
    let mut mapper = XboxDriveMapper::new();
    let drive = mapper.update(&report);
    assert!(drive.throttle > 0 && drive.turn > 0);

    let _rumble_packet = Rumble::pulse(200, 100, 20).to_bytes();
}
