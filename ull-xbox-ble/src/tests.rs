extern crate std;

use crate::{
    AdvInfo, AdvMatcherCache, BATTERY_LEVEL_UUID, BATTERY_SERVICE_UUID, Buttons, CCCD_UUID,
    DEFAULT_SPEED_PERCENT, Dpad, GAP_APPEARANCE_GAMEPAD, HID_CONTROL_POINT_UUID,
    HID_INFORMATION_UUID, HID_PROTOCOL_MODE_UUID, HID_REPORT_MAP_UUID, HID_REPORT_UUID,
    HID_SERVICE_UUID, MAX_SPEED_PERCENT, MICROSOFT_COMPANY_ID, MIN_SPEED_PERCENT, MappedInput,
    PROTOCOL_MODE_REPORT, ParseError, REPORT_REFERENCE_UUID, REPORT_TYPE_FEATURE,
    REPORT_TYPE_INPUT, REPORT_TYPE_OUTPUT, ReportReference, ReportType, Rumble, XboxDriveMapper,
    XboxReport, is_xbox_advertisement, parse_adv_info,
};

fn centered_body() -> [u8; 16] {
    let mut b = [0u8; 16];
    b[0..2].copy_from_slice(&0x8000u16.to_le_bytes());
    b[2..4].copy_from_slice(&0x8000u16.to_le_bytes());
    b[4..6].copy_from_slice(&0x8000u16.to_le_bytes());
    b[6..8].copy_from_slice(&0x8000u16.to_le_bytes());
    b
}

#[test]
fn hogp_uuid_constants_match_spec() {
    assert_eq!(HID_SERVICE_UUID, 0x1812);
    assert_eq!(HID_INFORMATION_UUID, 0x2A4A);
    assert_eq!(HID_REPORT_MAP_UUID, 0x2A4B);
    assert_eq!(HID_CONTROL_POINT_UUID, 0x2A4C);
    assert_eq!(HID_REPORT_UUID, 0x2A4D);
    assert_eq!(HID_PROTOCOL_MODE_UUID, 0x2A4E);
    assert_eq!(CCCD_UUID, 0x2902);
    assert_eq!(REPORT_REFERENCE_UUID, 0x2908);
    assert_eq!(BATTERY_SERVICE_UUID, 0x180F);
    assert_eq!(BATTERY_LEVEL_UUID, 0x2A19);
    assert_eq!(GAP_APPEARANCE_GAMEPAD, 0x03C4);
    assert_eq!(MICROSOFT_COMPANY_ID, 0x0006);
}

#[test]
fn adv_matches_hid_plus_appearance_or_microsoft_or_name() {
    // HID + Gamepad Appearance (standard initial ADV)
    let adv_hid_gamepad = [
        0x02, 0x01, 0x06, // Flags
        0x03, 0x03, 0x12, 0x18, // Complete UUID16: 0x1812
        0x03, 0x19, 0xC4, 0x03, // Appearance: 0x03C4
    ];
    assert!(is_xbox_advertisement(&adv_hid_gamepad));

    // Incomplete HID UUID16 + Microsoft Manufacturer Data
    let adv_hid_ms = [
        0x05, 0x02, 0x0F, 0x18, 0x12, 0x18, // Incomplete UUID16: 0x180F, 0x1812
        0x05, 0xFF, 0x06, 0x00, 0x03, 0x00, // Manufacturer: Microsoft 0x0006
    ];
    assert!(is_xbox_advertisement(&adv_hid_ms));

    // Gamepad Appearance + case-insensitive Shortened Local Name containing "Xbox"
    let adv_appearance_name = [
        0x03, 0x19, 0xC4, 0x03, // Appearance: 0x03C4
        0x09, 0x08, b'm', b'y', b' ', b'x', b'B', b'o', b'X', b'!',
    ];
    assert!(is_xbox_advertisement(&adv_appearance_name));
}

#[test]
fn adv_scan_response_split_and_non_xbox_rejection() {
    // Initial ADV has only HID service UUID
    let adv_only_hid = [0x03, 0x03, 0x12, 0x18];
    assert!(!is_xbox_advertisement(&adv_only_hid));

    // Scan response has Complete Local Name "Xbox Wireless Controller"
    let mut scan_rsp = [0u8; 26];
    let name = b"Xbox Wireless Controller";
    scan_rsp[0] = (name.len() + 1) as u8;
    scan_rsp[1] = 0x09;
    scan_rsp[2..].copy_from_slice(name);
    assert!(!is_xbox_advertisement(&scan_rsp));

    let combined = parse_adv_info(&adv_only_hid).merge(parse_adv_info(&scan_rsp));
    assert_eq!(
        combined,
        AdvInfo {
            has_hid_service: true,
            is_gamepad_appearance: false,
            is_microsoft: false,
            is_xbox_name: true,
        }
    );
    assert!(combined.is_xbox());

    // Generic HID keyboard (not gamepad, not Microsoft, not Xbox)
    let keyboard = [
        0x03, 0x03, 0x12, 0x18, // HID
        0x03, 0x19, 0xC1, 0x03, // Keyboard appearance 0x03C1
        0x09, 0x09, b'K', b'e', b'y', b'b', b'o', b'a', b'r', b'd',
    ];
    assert!(!is_xbox_advertisement(&keyboard));

    // Non-Microsoft vendor with Gamepad appearance and non-Xbox name
    let other_pad = [
        0x03, 0x19, 0xC4, 0x03, // Gamepad
        0x05, 0xFF, 0x4C, 0x00, 0x01, 0x02, // Apple 0x004C
        0x07, 0x09, b'8', b'B', b'i', b't', b'D', b'o',
    ];
    assert!(!is_xbox_advertisement(&other_pad));
}

#[test]
fn adv_parser_handles_malformed_and_truncated_buffers_safely() {
    assert_eq!(parse_adv_info(&[]), AdvInfo::default());
    assert_eq!(
        parse_adv_info(&[0x00, 0x03, 0x12, 0x18]),
        AdvInfo::default()
    );
    assert_eq!(parse_adv_info(&[0xFF]), AdvInfo::default());
    assert_eq!(
        parse_adv_info(&[0x05, 0x03, 0x12, 0x18]),
        AdvInfo::default()
    );
    assert_eq!(parse_adv_info(&[0x02, 0x19, 0xC4]), AdvInfo::default()); // truncated appearance
    assert_eq!(parse_adv_info(&[0x02, 0xFF, 0x06]), AdvInfo::default()); // truncated msd
    // Odd-length UUID list before valid Appearance + Name
    let odd_uuid_then_valid = [
        0x04, 0x03, 0x12, 0x18,
        0xAA, // 3 bytes payload -> 0x1812 parsed, trailing 0xAA ignored
        0x03, 0x19, 0xC4, 0x03, // Gamepad appearance
        0x00, // early padding terminator
        0x05, 0x09, b'X', b'b', b'o', b'x', // ignored after 0x00 terminator
    ];
    let info = parse_adv_info(&odd_uuid_then_valid);
    assert!(info.has_hid_service);
    assert!(info.is_gamepad_appearance);
    assert!(!info.is_xbox_name);
    assert!(info.is_xbox());
}

#[test]
fn report_parse_rejects_invalid_lengths_and_ids() {
    assert_eq!(
        XboxReport::parse(&[0u8; 15]),
        Err(ParseError::InvalidLength {
            expected: 16,
            actual: 15
        })
    );
    assert_eq!(
        XboxReport::parse(&[0u8; 17]),
        Err(ParseError::InvalidLength {
            expected: 16,
            actual: 17
        })
    );
    assert_eq!(
        XboxReport::parse_with_id(&[0u8; 16]),
        Err(ParseError::InvalidLength {
            expected: 17,
            actual: 16
        })
    );
    let mut bad_id = [0u8; 17];
    bad_id[0] = 0x02;
    assert_eq!(
        XboxReport::parse_with_id(&bad_id),
        Err(ParseError::InvalidReportId(0x02))
    );
}

#[test]
fn report_parse_axes_triggers_and_with_id() {
    let mut body = [0u8; 16];
    body[0..2].copy_from_slice(&0x0000u16.to_le_bytes()); // left_x full left
    body[2..4].copy_from_slice(&0xFFFFu16.to_le_bytes()); // left_y full down
    body[4..6].copy_from_slice(&0x8000u16.to_le_bytes()); // right_x center
    body[6..8].copy_from_slice(&0x4000u16.to_le_bytes()); // right_y half up
    body[8..10].copy_from_slice(&0xFC00u16.to_le_bytes()); // upper 6 bits ignored -> 0
    body[10..12].copy_from_slice(&0xFFFFu16.to_le_bytes()); // masked -> 1023

    let r1 = XboxReport::parse(&body).unwrap();
    assert_eq!(r1.left_x_signed(), -32768);
    assert_eq!(r1.left_x_norm(), -1000);
    assert_eq!(r1.left_y_signed(), 32767);
    assert_eq!(r1.left_y_norm(), 1000);
    assert_eq!(r1.right_x_signed(), 0);
    assert_eq!(r1.right_x_norm(), 0);
    assert_eq!(r1.right_y_signed(), -16384);
    assert_eq!(r1.left_trigger, 0);
    assert_eq!(r1.left_trigger_norm(), 0);
    assert_eq!(r1.right_trigger, 1023);
    assert_eq!(r1.right_trigger_norm(), 1000);

    let mut with_id = [0u8; 17];
    with_id[0] = XboxReport::REPORT_ID;
    with_id[1..].copy_from_slice(&body);
    assert_eq!(XboxReport::parse_with_id(&with_id).unwrap(), r1);
}

#[test]
fn report_parse_every_dpad_and_button_bitmask() {
    let expected_dpads = [
        (0u8, Dpad::Center),
        (1, Dpad::North),
        (2, Dpad::NorthEast),
        (3, Dpad::East),
        (4, Dpad::SouthEast),
        (5, Dpad::South),
        (6, Dpad::SouthWest),
        (7, Dpad::West),
        (8, Dpad::NorthWest),
        (9, Dpad::Center),
        (0xF5, Dpad::South), // high nibble ignored
    ];
    for (raw, expected) in expected_dpads {
        let mut body = centered_body();
        body[12] = raw;
        assert_eq!(XboxReport::parse(&body).unwrap().dpad, expected);
    }

    assert!(Dpad::NorthEast.is_up() && Dpad::NorthEast.is_right());
    assert!(Dpad::SouthWest.is_down() && Dpad::SouthWest.is_left());
    assert!(Dpad::Center.is_centered());

    // Byte 13: A=0, B=1, X=3, Y=4, LB=6, RB=7 (gaps at 2 and 5)
    // Byte 14: VIEW=2, MENU=3, XBOX=4, L_STICK=5, R_STICK=6 (gaps at 0, 1, 7)
    // Byte 15: SHARE=0
    type ButtonCheck = (usize, u8, fn(Buttons) -> bool, Buttons);
    let checks: &[ButtonCheck] = &[
        (13, 1 << 0, Buttons::a, Buttons::A),
        (13, 1 << 1, Buttons::b, Buttons::B),
        (13, 1 << 3, Buttons::x, Buttons::X),
        (13, 1 << 4, Buttons::y, Buttons::Y),
        (13, 1 << 6, Buttons::lb, Buttons::LB),
        (13, 1 << 7, Buttons::rb, Buttons::RB),
        (14, 1 << 2, Buttons::view, Buttons::VIEW),
        (14, 1 << 3, Buttons::menu, Buttons::MENU),
        (14, 1 << 4, Buttons::xbox, Buttons::XBOX),
        (14, 1 << 5, Buttons::left_stick, Buttons::L_STICK),
        (14, 1 << 6, Buttons::right_stick, Buttons::R_STICK),
        (15, 1 << 0, Buttons::share, Buttons::SHARE),
    ];

    for &(byte_idx, mask, pred, flag) in checks {
        let mut body = centered_body();
        body[byte_idx] = mask;
        let report = XboxReport::parse(&body).unwrap();
        assert!(pred(report.buttons));
        assert_eq!(report.buttons, flag);
        assert_eq!(report.buttons.bits().count_ones(), 1);
    }

    // Reserved gap bits must be ignored cleanly
    let mut gaps = centered_body();
    gaps[13] = (1 << 2) | (1 << 5);
    gaps[14] = (1 << 0) | (1 << 1) | (1 << 7);
    gaps[15] = 0xFE;
    let report = XboxReport::parse(&gaps).unwrap();
    assert_eq!(report.buttons, Buttons::NONE);
    assert!(report.buttons.is_empty());
}

#[test]
fn rumble_encoding_matches_xbox_report_id_3() {
    assert_eq!(Rumble::STOP.to_bytes(), [0; 8]);
    assert_eq!(Rumble::STOP.to_bytes_with_id(), [3, 0, 0, 0, 0, 0, 0, 0, 0]);

    let pulse = Rumble::pulse(180, 90, 20);
    assert_eq!(pulse.to_bytes(), [0x03, 0, 0, 180, 90, 20, 0, 0]);
    assert_eq!(
        pulse.to_bytes_with_id(),
        [0x03, 0x03, 0, 0, 180, 90, 20, 0, 0]
    );

    let full = Rumble {
        enable_mask: Rumble::ENABLE_ALL,
        left_trigger: 10,
        right_trigger: 20,
        strong_motor: 255,
        weak_motor: 128,
        duration_10ms: 50,
        delay_10ms: 5,
        loop_count: 2,
    };
    assert_eq!(full.to_bytes(), [0x0F, 10, 20, 255, 128, 50, 5, 2]);

    let tick = const { Rumble::tick() };
    assert_eq!(tick, Rumble::pulse(0, 55, 6));
    assert_eq!(tick.to_bytes(), [Rumble::ENABLE_WEAK, 0, 0, 0, 55, 6, 0, 0]);
    assert_eq!(
        tick.to_bytes_with_id(),
        [0x03, Rumble::ENABLE_WEAK, 0, 0, 0, 55, 6, 0, 0]
    );

    let thump = const { Rumble::thump() };
    assert_eq!(thump, Rumble::pulse(120, 60, 12));
    assert_eq!(
        thump.to_bytes(),
        [Rumble::ENABLE_MAIN, 0, 0, 120, 60, 12, 0, 0]
    );
    assert_eq!(
        thump.to_bytes_with_id(),
        [0x03, Rumble::ENABLE_MAIN, 0, 0, 120, 60, 12, 0, 0]
    );
}

#[test]
fn mapper_deadzones_and_smooth_curve() {
    let mut mapper = XboxDriveMapper::with_speed_percent(100);

    // Within 12% stick deadzone (~3932) and 5% trigger deadzone (51)
    let mut report = XboxReport {
        left_x: 0x8000 + 3900,
        left_y: 0x8000 - 3900,
        left_trigger: 51,
        right_trigger: 51,
        ..XboxReport::default()
    };
    let out = mapper.update(&report);
    assert_eq!(
        out,
        MappedInput {
            throttle: 0,
            turn: 0,
            emergency_stop: false,
            estop_pressed: false,
            toggle_aux: false,
            flash_momentary: false,
            speed_percent: 100,
            speed_changed: false,
        }
    );

    // Half deflection on stick should be gentler than linear 500 due to (u + u^3)/2
    report.left_x = 0x8000 + 18384; // roughly halfway outside deadzone
    report.left_y = 0x8000;
    let half = mapper.update(&report);
    assert!(half.turn > 100 && half.turn < 400, "turn was {}", half.turn);

    // Full right stick deflection -> +1000
    report.left_x = 0xFFFF;
    assert_eq!(mapper.update(&report).turn, 1000);
    // Full left stick deflection -> -1000
    report.left_x = 0x0000;
    assert_eq!(mapper.update(&report).turn, -1000);
}

#[test]
fn mapper_triggers_override_stick_and_stick_fallback() {
    let mut mapper = XboxDriveMapper::with_speed_percent(100);

    // Triggers inactive -> stick Y controls throttle (up = 0 -> +1000, down = 65535 -> -1000)
    let mut report = XboxReport {
        left_y: 0,
        ..XboxReport::default()
    };
    assert_eq!(mapper.update(&report).throttle, 1000);

    report.left_y = 65535;
    assert_eq!(mapper.update(&report).throttle, -1000);

    // Right trigger overrides stick even when stick is full reverse
    report.right_trigger = 1023;
    assert_eq!(mapper.update(&report).throttle, 1000);

    // Left trigger reverses
    report.right_trigger = 0;
    report.left_trigger = 1023;
    report.left_y = 0;
    assert_eq!(mapper.update(&report).throttle, -1000);

    // Both triggers pressed equally cancel out to 0 without falling back to left_y
    report.right_trigger = 500;
    report.left_trigger = 500;
    report.left_y = 0;
    assert_eq!(mapper.update(&report).throttle, 0);
}

#[test]
fn mapper_lb_rb_speed_edges_clamping_aux_and_estop() {
    let mut mapper = XboxDriveMapper::new();
    assert_eq!(mapper.speed_percent(), DEFAULT_SPEED_PERCENT);

    // Hold RB for 2 packets: steps once from 50 -> 60
    let mut report = XboxReport {
        buttons: Buttons::RB,
        right_trigger: 1023,
        ..XboxReport::default()
    };
    let out1 = mapper.update(&report);
    assert_eq!(out1.speed_percent, 60);
    assert!(out1.speed_changed);
    assert_eq!(out1.throttle, 600);

    let out2 = mapper.update(&report);
    assert_eq!(out2.speed_percent, 60);
    assert!(!out2.speed_changed);

    // Step up to 100 and check clamp
    for expected in [70, 80, 90, MAX_SPEED_PERCENT] {
        report.buttons = Buttons::NONE;
        let _ = mapper.update(&report);
        report.buttons = Buttons::RB;
        let out = mapper.update(&report);
        assert_eq!(out.speed_percent, expected);
        assert!(out.speed_changed);
    }
    report.buttons = Buttons::NONE;
    let _ = mapper.update(&report);
    report.buttons = Buttons::RB;
    let at_max = mapper.update(&report);
    assert_eq!(at_max.speed_percent, MAX_SPEED_PERCENT);
    assert!(!at_max.speed_changed);

    // Step down to 30 and check clamp
    mapper.set_speed_percent(40);
    report.buttons = Buttons::LB;
    let down = mapper.update(&report);
    assert_eq!(down.speed_percent, MIN_SPEED_PERCENT);
    assert!(down.speed_changed);

    report.buttons = Buttons::NONE;
    let _ = mapper.update(&report);
    report.buttons = Buttons::LB;
    let at_min = mapper.update(&report);
    assert_eq!(at_min.speed_percent, MIN_SPEED_PERCENT);
    assert!(!at_min.speed_changed);

    // Rising edge of X or Y toggles aux once per press
    report.buttons = Buttons::X;
    assert!(mapper.update(&report).toggle_aux);
    assert!(!mapper.update(&report).toggle_aux);

    report.buttons = Buttons::Y;
    assert!(mapper.update(&report).toggle_aux);
    assert!(!mapper.update(&report).toggle_aux);

    // B held forces (0, 0) emergency stop; estop_pressed fires only on rising edge
    report.left_x = 0xFFFF;
    report.right_trigger = 1023;
    report.buttons = Buttons::B;
    let estop = mapper.update(&report);
    assert!(estop.emergency_stop);
    assert!(estop.estop_pressed);
    assert!(!estop.flash_momentary);
    assert_eq!(estop.throttle, 0);
    assert_eq!(estop.turn, 0);

    let estop_held = mapper.update(&report);
    assert!(estop_held.emergency_stop);
    assert!(!estop_held.estop_pressed);

    // Releasing B restores drive output
    report.buttons = Buttons::NONE;
    let resumed = mapper.update(&report);
    assert!(!resumed.emergency_stop);
    assert!(!resumed.estop_pressed);
    assert_eq!(resumed.throttle, 300);
    assert_eq!(resumed.turn, 300);
}

#[test]
fn mapper_flash_momentary_and_estop_edge() {
    let mut mapper = XboxDriveMapper::new();

    // Holding A keeps flash_momentary true every frame without affecting drive or aux
    let mut report = XboxReport {
        buttons: Buttons::A,
        ..XboxReport::default()
    };
    let f1 = mapper.update(&report);
    assert!(f1.flash_momentary);
    assert!(!f1.toggle_aux);
    assert!(!f1.emergency_stop);
    assert!(!f1.estop_pressed);

    let f2 = mapper.update(&report);
    assert!(f2.flash_momentary);

    // A + B held simultaneously: flash_momentary remains true, estop_pressed fires once
    report.buttons = Buttons::A | Buttons::B;
    report.right_trigger = 1023;
    let ab1 = mapper.update(&report);
    assert!(ab1.flash_momentary);
    assert!(ab1.emergency_stop);
    assert!(ab1.estop_pressed);
    assert_eq!(ab1.throttle, 0);

    let ab2 = mapper.update(&report);
    assert!(ab2.flash_momentary);
    assert!(ab2.emergency_stop);
    assert!(!ab2.estop_pressed);

    // Release A while keeping B held
    report.buttons = Buttons::B;
    let b_only = mapper.update(&report);
    assert!(!b_only.flash_momentary);
    assert!(b_only.emergency_stop);
    assert!(!b_only.estop_pressed);

    // reset_edges() allows estop_pressed to fire again on next press
    report.buttons = Buttons::NONE;
    let _ = mapper.update(&report);
    report.buttons = Buttons::B;
    assert!(mapper.update(&report).estop_pressed);
    mapper.reset_edges();
    assert!(mapper.update(&report).estop_pressed);
}

#[test]
fn report_reference_constants_and_parser() {
    assert_eq!(PROTOCOL_MODE_REPORT, 0x01);
    assert_eq!(REPORT_TYPE_INPUT, 0x01);
    assert_eq!(REPORT_TYPE_OUTPUT, 0x02);
    assert_eq!(REPORT_TYPE_FEATURE, 0x03);

    // Const evaluation check + Input Report ID 1 (Gamepad state)
    const GAMEPAD_IN: Option<ReportReference> = ReportReference::parse(&[0x01, 0x01]);
    const {
        assert!(match GAMEPAD_IN {
            Some(r) => r.is_gamepad_input() && !r.is_rumble_output(),
            None => false,
        });
    }
    assert_eq!(
        GAMEPAD_IN,
        Some(ReportReference {
            id: 1,
            kind: ReportType::Input,
        })
    );

    // Guide / secondary Input Report ID 2
    let guide_in = ReportReference::parse(&[0x02, REPORT_TYPE_INPUT]).unwrap();
    assert_eq!(
        guide_in,
        ReportReference {
            id: 2,
            kind: ReportType::Input,
        }
    );
    assert!(!guide_in.is_gamepad_input());
    assert!(!guide_in.is_rumble_output());

    // Rumble Output Report ID 3
    let rumble_out = ReportReference::parse(&[0x03, REPORT_TYPE_OUTPUT]).unwrap();
    assert_eq!(
        rumble_out,
        ReportReference {
            id: 3,
            kind: ReportType::Output,
        }
    );
    assert!(!rumble_out.is_gamepad_input());
    assert!(rumble_out.is_rumble_output());

    // Non-rumble Output Report ID 1 must not match rumble or gamepad input
    let other_out = ReportReference::parse(&[0x01, REPORT_TYPE_OUTPUT]).unwrap();
    assert!(!other_out.is_gamepad_input());
    assert!(!other_out.is_rumble_output());

    // Feature Report (e.g. ID 1 and ID 3)
    for id in [0x01, 0x03, 0x04] {
        let feat = ReportReference::parse(&[id, REPORT_TYPE_FEATURE]).unwrap();
        assert_eq!(
            feat,
            ReportReference {
                id,
                kind: ReportType::Feature,
            }
        );
        assert!(!feat.is_gamepad_input());
        assert!(!feat.is_rumble_output());
    }

    // Invalid descriptor lengths
    assert_eq!(ReportReference::parse(&[]), None);
    assert_eq!(ReportReference::parse(&[0x01]), None);
    assert_eq!(ReportReference::parse(&[0x01, 0x01, 0x00]), None);
    assert_eq!(ReportReference::parse(&[0x03, 0x02, 0x00, 0x00]), None);

    // Invalid report types
    for bad_type in [0x00, 0x04, 0x80, 0xFF] {
        assert_eq!(ReportReference::parse(&[0x01, bad_type]), None);
    }
}

#[test]
fn report_parse_auto_handles_16_17_wrong_id_and_invalid_lengths() {
    let mut body = centered_body();
    body[8..10].copy_from_slice(&512u16.to_le_bytes());
    body[12] = 3; // East
    body[13] = 1 << 0; // A
    body[15] = 1 << 0; // Share

    let expected = XboxReport::parse(&body).unwrap();

    // 16-byte raw GATT notification
    assert_eq!(XboxReport::parse_auto(&body), Some(expected));

    // 17-byte Report-ID-prefixed report
    let mut with_id = [0u8; 17];
    with_id[0] = XboxReport::REPORT_ID;
    with_id[1..].copy_from_slice(&body);
    assert_eq!(XboxReport::parse_auto(&with_id), Some(expected));

    // Wrong leading Report ID in 17-byte packet
    for bad_id in [0x00, 0x02, 0x03, 0xFF] {
        with_id[0] = bad_id;
        assert_eq!(XboxReport::parse_auto(&with_id), None);
    }

    // Short / legacy 15-byte / Guide 2-byte / empty / overlong slices
    assert_eq!(XboxReport::parse_auto(&[]), None);
    assert_eq!(XboxReport::parse_auto(&[0x01, 0x00]), None);
    assert_eq!(XboxReport::parse_auto(&[0u8; 15]), None);
    assert_eq!(XboxReport::parse_auto(&[0x01; 18]), None);
    assert_eq!(XboxReport::parse_auto(&[0x01; 32]), None);
}

#[test]
fn adv_matcher_cache_merges_split_packets_and_enforces_connectable() {
    let adv_only_hid = [0x03, 0x03, 0x12, 0x18];
    let scan_rsp_name = [
        0x19, 0x09, b'X', b'b', b'o', b'x', b' ', b'W', b'i', b'r', b'e', b'l', b'e', b's', b's',
        b' ', b'C', b'o', b'n', b't', b'r', b'o', b'l', b'l', b'e', b'r',
    ];
    let full_xbox_adv = [
        0x03, 0x03, 0x12, 0x18, // HID
        0x03, 0x19, 0xC4, 0x03, // Gamepad appearance
    ];

    let mut cache = AdvMatcherCache::<u8, 4>::default();

    // Non-connectable peer sending Xbox-matching advertising data must NOT match
    assert!(!cache.record(1, false, &full_xbox_adv));
    assert!(!cache.record(2, false, &adv_only_hid));
    assert!(!cache.record(2, false, &scan_rsp_name));

    // Standard split sequence: connectable ADV_IND (HID) -> non-connectable SCAN_RSP (Xbox name)
    assert!(!cache.record(3, true, &adv_only_hid));
    assert!(cache.record(3, false, &scan_rsp_name));

    // Out-of-order arrival: SCAN_RSP cached first, then connectable ADV_IND completes match
    assert!(!cache.record(4, false, &scan_rsp_name));
    assert!(cache.record(4, true, &adv_only_hid));

    // clear() resets cached state
    cache.clear();
    assert!(!cache.record(3, false, &scan_rsp_name));
}

#[test]
fn adv_matcher_cache_smart_eviction_preserves_partial_xbox_under_beacon_flood() {
    let adv_only_hid = [0x03, 0x03, 0x12, 0x18];
    let scan_rsp_name = [0x09, 0x09, b'X', b'b', b'o', b'x', b' ', b'P', b'a', b'd'];
    let keyboard_hid = [
        0x03, 0x03, 0x12, 0x18, // HID
        0x03, 0x19, 0xC1, 0x03, // Keyboard appearance
    ];
    let noisy_beacon = [
        0x02, 0x01, 0x06, // Flags
        0x05, 0xFF, 0x4C, 0x00, 0x02,
        0x15, // Apple iBeacon manufacturer data (no Xbox indicators)
    ];
    assert!(!parse_adv_info(&noisy_beacon).has_any_indicator());
    assert!(parse_adv_info(&adv_only_hid).has_any_indicator());

    let mut cache = AdvMatcherCache::<u16, 4>::new();
    let xbox_peer = 1u16;
    let keyboard_peer = 2u16;

    // Xbox controller sends connectable ADV_IND with HID UUID only (awaiting SCAN_RSP)
    assert!(!cache.record(xbox_peer, true, &adv_only_hid));
    // Another indicator-bearing non-Xbox HID device occupies a second slot
    assert!(!cache.record(keyboard_peer, true, &keyboard_hid));

    // Flood cache of capacity 4 with 64 distinct unrelated BLE beacons (> 15x capacity)
    for beacon_id in 100..164 {
        assert!(!cache.record(beacon_id, true, &noisy_beacon));
    }

    // Delayed SCAN_RSP from the Xbox controller arrives and still merges + matches!
    assert!(cache.record(xbox_peer, false, &scan_rsp_name));

    // Fallback eviction check: when ALL 4 slots hold indicator-bearing peers, round-robin
    // fallback still admits a new Xbox peer instead of wedging the cache.
    cache.clear();
    for hid_peer in 10..14 {
        assert!(!cache.record(hid_peer, true, &keyboard_hid));
    }
    let second_xbox = 99u16;
    assert!(!cache.record(second_xbox, true, &adv_only_hid));
    assert!(cache.record(second_xbox, false, &scan_rsp_name));

    // Zero-capacity cache never panics
    let mut zero = AdvMatcherCache::<u8, 0>::new();
    assert!(!zero.record(1, true, &adv_only_hid));
    assert!(zero.record(1, true, &[0x03, 0x03, 0x12, 0x18, 0x03, 0x19, 0xC4, 0x03]));
}

#[test]
fn types_are_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<AdvInfo>();
    assert_send_sync::<AdvMatcherCache<[u8; 6], 8>>();
    assert_send_sync::<ParseError>();
    assert_send_sync::<ReportType>();
    assert_send_sync::<ReportReference>();
    assert_send_sync::<Dpad>();
    assert_send_sync::<Buttons>();
    assert_send_sync::<XboxReport>();
    assert_send_sync::<Rumble>();
    assert_send_sync::<MappedInput>();
    assert_send_sync::<XboxDriveMapper>();
}

#[cfg(feature = "defmt")]
#[test]
fn types_are_defmt_format() {
    fn assert_format<T: defmt::Format>() {}
    assert_format::<AdvInfo>();
    assert_format::<AdvMatcherCache<[u8; 6], 8>>();
    assert_format::<ParseError>();
    assert_format::<ReportType>();
    assert_format::<ReportReference>();
    assert_format::<Dpad>();
    assert_format::<Buttons>();
    assert_format::<XboxReport>();
    assert_format::<Rumble>();
    assert_format::<MappedInput>();
    assert_format::<XboxDriveMapper>();
}
