# ull-xbox-ble

Pure `#![no_std]` Rust BLE HOGP (HID-over-GATT Profile) constants, advertising
matcher and scan cache, GATT Report Reference parser, input report parser,
rumble output encoder, and integer drive mapper for Xbox Wireless Controllers —
Xbox Series X|S (Model 1914) and LESC-updated 5.x Xbox One S (Model 1708)
16/17-byte BLE HOGP reports (older legacy-pairing 15-byte Model 1708 firmwares
are out of scope).

Zero radio, async, float, or HAL dependencies — feed raw BLE advertising bytes
and GATT HID report notifications from any BLE stack (`trouble-host`, NimBLE,
BlueZ, `bluer`, etc.).

## Features

- Standard BLE HOGP / Battery / GAP UUID16 constants (`0x1812`, `0x2A4A`–`0x2A4E`,
  `0x2902`, `0x2908`, `0x180F`, `0x2A19`, `0x03C4`, `0x0006`), `PROTOCOL_MODE_REPORT`
  (`0x01`), and `ReportReference` (`0x2908`) descriptor parser
- Panic-free LTV advertising parser (`parse_adv_info`, `is_xbox_advertisement`)
  and zero-alloc smart-eviction `AdvMatcherCache<K, N>` merging split
  `ADV_IND` + `SCAN_RSP` packets while resisting beacon floods
- 16-byte GATT notification body parser (`XboxReport::parse`), 17-byte
  Report-ID-prefixed parser (`XboxReport::parse_with_id`), and automatic
  16/17-byte dispatcher (`XboxReport::parse_auto`)
- Zero-dependency `Buttons` bitflags, `Dpad` hat decoder, and signed/normalized
  axis helpers
- 8-byte / 9-byte rumble output report encoder (`Rumble`, including `tick` and `thump` presets) for Report ID `0x03`
- Stateful integer `XboxDriveMapper` with stick/trigger deadzones, cubic-blend
  curve, `RT - LT` / `-left_y` throttle, held-`B` E-stop + rising-edge `estop_pressed`,
  `X`/`Y` aux toggle, held-`A` momentary flash, and `LB`/`RB` speed limit stepping (`30..=100%`)
- `no_std`, `forbid(unsafe_code)`, optional `defmt`

## Installation

Not on crates.io yet:

```toml
[dependencies]
ull-xbox-ble = { git = "https://github.com/ullnorse/ull-drivers-rs" }
```

## Usage

```rust
use ull_xbox_ble::{XboxDriveMapper, XboxReport, is_xbox_advertisement};

// 1. Match BLE advertising payload
let adv = [
    0x03, 0x03, 0x12, 0x18, // Complete 16-bit Service UUIDs: HID (0x1812)
    0x03, 0x19, 0xC4, 0x03, // Appearance: Gamepad (0x03C4)
];
assert!(is_xbox_advertisement(&adv));

// 2. Parse a 16-byte GATT notification from characteristic 0x2A4D (Report ID 1 body)
let mut raw = [0u8; 16];
raw[0..2].copy_from_slice(&0x8000u16.to_le_bytes()); // left_x centered
raw[2..4].copy_from_slice(&0x0000u16.to_le_bytes()); // left_y full up
raw[4..6].copy_from_slice(&0x8000u16.to_le_bytes()); // right_x centered
raw[6..8].copy_from_slice(&0x8000u16.to_le_bytes()); // right_y centered

let report = XboxReport::parse(&raw).unwrap();
let mut mapper = XboxDriveMapper::new();
let drive = mapper.update(&report);
assert_eq!(drive.throttle, 500); // 100% forward scaled by default 50% speed limit
assert_eq!(drive.turn, 0);
```

## Optional Features

- `defmt`: derives `defmt::Format` for all public types.

## Protocol Notes

- Targets the 16-byte body / 17-byte ID-prefixed BLE HOGP report layout used by
  Xbox Series X|S (Model 1914) and LESC-updated 5.x Xbox One S (Model 1708)
  controllers. Older legacy-pairing 15-byte Model 1708 firmwares use a different
  layout and are out of scope.
- GATT notifications on the HID Report characteristic (`0x2A4D`) deliver the
  16-byte report body **without** the leading 1-byte Report ID (`0x01`). Use
  `XboxReport::parse` for 16-byte GATT notifications, `XboxReport::parse_with_id`
  when your BLE stack prepends Report ID `0x01` (17 bytes total), or
  `XboxReport::parse_auto` to accept either format transparently.
- Use `ReportReference::parse` on 2-byte `0x2908` descriptors (`is_gamepad_input`
  for Input Report ID `0x01`, `is_rumble_output` for Output Report ID `0x03`) and
  write `[PROTOCOL_MODE_REPORT]` (`0x01`) to `HID_PROTOCOL_MODE_UUID` (`0x2A4E`).
- Xbox Model 1914 (and LESC-updated 5.x Model 1708) leaves unused bit gaps in
  button bytes 13 (`0x04`, `0x20`) and 14 (`0x01`, `0x02`), and places the
  Share button at byte 15 bit 0 (`0x01`).
- Rumble commands target Output Report ID `0x03`. Write `Rumble::to_bytes`
  (8 bytes) to the Output Report characteristic (`0x2A4D` with Report Reference
  type `0x02`, ID `0x03`), or `Rumble::to_bytes_with_id` (9 bytes) if the stack
  expects the Report ID prefix.
