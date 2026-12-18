//! Public API smoke tests for `ull-xbox-ble`.

use ull_xbox_ble::{
    AdvMatcherCache, Buttons, Dpad, GAP_APPEARANCE_GAMEPAD, HID_REPORT_UUID, HID_SERVICE_UUID,
    PROTOCOL_MODE_REPORT, REPORT_TYPE_FEATURE, REPORT_TYPE_INPUT, REPORT_TYPE_OUTPUT,
    ReportReference, ReportType, Rumble, XboxDriveMapper, XboxReport, is_xbox_advertisement,
    parse_adv_info,
};

#[test]
fn end_to_end_adv_report_mapper_and_rumble() {
    assert_eq!(HID_SERVICE_UUID, 0x1812);
    assert_eq!(HID_REPORT_UUID, 0x2A4D);
    assert_eq!(GAP_APPEARANCE_GAMEPAD, 0x03C4);

    let adv = [0x03, 0x03, 0x12, 0x18, 0x03, 0x19, 0xC4, 0x03];
    assert!(is_xbox_advertisement(&adv));
    assert!(parse_adv_info(&adv).is_xbox());

    let mut report_with_id = [0u8; 17];
    report_with_id[0] = XboxReport::REPORT_ID;
    report_with_id[1..3].copy_from_slice(&0x8000u16.to_le_bytes());
    report_with_id[3..5].copy_from_slice(&0x0000u16.to_le_bytes()); // left_y full up
    report_with_id[5..7].copy_from_slice(&0x8000u16.to_le_bytes());
    report_with_id[7..9].copy_from_slice(&0x8000u16.to_le_bytes());
    report_with_id[13] = 5; // D-pad South
    report_with_id[14] = 1 << 3; // X button
    report_with_id[16] = 1 << 0; // Share button

    let report = XboxReport::parse_with_id(&report_with_id).unwrap();
    assert_eq!(report.dpad, Dpad::South);
    assert!(report.buttons.contains(Buttons::X | Buttons::SHARE));

    let mut mapper = XboxDriveMapper::with_speed_percent(60);
    let drive = mapper.update(&report);
    assert_eq!(drive.throttle, 600);
    assert_eq!(drive.turn, 0);
    assert!(drive.toggle_aux);
    assert!(!drive.emergency_stop);

    let rumble = Rumble::pulse(128, 64, 15);
    assert_eq!(rumble.to_bytes()[0], Rumble::ENABLE_MAIN);

    // Round 2A public APIs: PROTOCOL_MODE_REPORT, ReportReference, XboxReport::parse_auto, AdvMatcherCache
    assert_eq!(PROTOCOL_MODE_REPORT, 0x01);
    assert_eq!(REPORT_TYPE_INPUT, 0x01);
    assert_eq!(REPORT_TYPE_OUTPUT, 0x02);
    assert_eq!(REPORT_TYPE_FEATURE, 0x03);

    let in_ref = ReportReference::parse(&[XboxReport::REPORT_ID, REPORT_TYPE_INPUT]).unwrap();
    assert_eq!(in_ref.kind, ReportType::Input);
    assert!(in_ref.is_gamepad_input());

    let out_ref = ReportReference::parse(&[Rumble::REPORT_ID, REPORT_TYPE_OUTPUT]).unwrap();
    assert_eq!(out_ref.kind, ReportType::Output);
    assert!(out_ref.is_rumble_output());

    assert_eq!(XboxReport::parse_auto(&report_with_id), Some(report));
    assert_eq!(XboxReport::parse_auto(&report_with_id[1..]), Some(report));

    let mut cache = AdvMatcherCache::<[u8; 6], 4>::new();
    let peer = [1, 2, 3, 4, 5, 6];
    assert!(!cache.record(peer, true, &[0x03, 0x03, 0x12, 0x18]));
    assert!(cache.record(peer, false, &[0x05, 0x09, b'X', b'b', b'o', b'x']));
}
