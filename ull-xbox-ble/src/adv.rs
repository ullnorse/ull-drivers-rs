//! BLE HOGP UUID constants, advertising LTV matching, and smart-eviction scan caching
//! for Xbox Wireless Controllers (Series X|S Model 1914 and LESC-updated 5.x One S Model 1708).

/// HID Service UUID16 (`0x1812`).
pub const HID_SERVICE_UUID: u16 = 0x1812;

/// HID Information Characteristic UUID16 (`0x2A4A`).
pub const HID_INFORMATION_UUID: u16 = 0x2A4A;

/// HID Report Map Characteristic UUID16 (`0x2A4B`).
pub const HID_REPORT_MAP_UUID: u16 = 0x2A4B;

/// HID Control Point Characteristic UUID16 (`0x2A4C`).
pub const HID_CONTROL_POINT_UUID: u16 = 0x2A4C;

/// HID Report Characteristic UUID16 (`0x2A4D`).
pub const HID_REPORT_UUID: u16 = 0x2A4D;

/// HID Protocol Mode Characteristic UUID16 (`0x2A4E`).
pub const HID_PROTOCOL_MODE_UUID: u16 = 0x2A4E;

/// Client Characteristic Configuration Descriptor (CCCD) UUID16 (`0x2902`).
pub const CCCD_UUID: u16 = 0x2902;

/// Report Reference Descriptor UUID16 (`0x2908`).
pub const REPORT_REFERENCE_UUID: u16 = 0x2908;

/// Battery Service UUID16 (`0x180F`).
pub const BATTERY_SERVICE_UUID: u16 = 0x180F;

/// Battery Level Characteristic UUID16 (`0x2A19`).
pub const BATTERY_LEVEL_UUID: u16 = 0x2A19;

/// GAP Appearance value for a Gamepad (`0x03C4`).
pub const GAP_APPEARANCE_GAMEPAD: u16 = 0x03C4;

/// Bluetooth SIG Company Identifier for Microsoft (`0x0006`).
pub const MICROSOFT_COMPANY_ID: u16 = 0x0006;

const AD_INCOMPLETE_UUID16: u8 = 0x02;
const AD_COMPLETE_UUID16: u8 = 0x03;
const AD_SHORT_LOCAL_NAME: u8 = 0x08;
const AD_COMPLETE_LOCAL_NAME: u8 = 0x09;
const AD_APPEARANCE: u8 = 0x19;
const AD_MANUFACTURER_DATA: u8 = 0xFF;

/// Parsed Xbox-relevant indicators extracted from BLE advertising or scan-response data.
///
/// Combine an advertising packet and its corresponding scan response with [`AdvInfo::merge`]
/// before calling [`AdvInfo::is_xbox`] when device name and service UUIDs arrive in separate
/// packets.
///
/// ```
/// use ull_xbox_ble::parse_adv_info;
///
/// let adv = [0x03, 0x03, 0x12, 0x18]; // HID service 0x1812
/// let scan_rsp = [0x09, 0x09, b'X', b'b', b'o', b'x', b' ', b'P', b'a', b'd'];
///
/// let combined = parse_adv_info(&adv).merge(parse_adv_info(&scan_rsp));
/// assert!(combined.is_xbox());
/// ```
#[derive(Debug, Copy, Clone, Default, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct AdvInfo {
    /// Advertising packet lists the HID Service UUID (`0x1812`).
    pub has_hid_service: bool,
    /// Advertising packet reports GAP Appearance = Gamepad (`0x03C4`).
    pub is_gamepad_appearance: bool,
    /// Manufacturer Specific Data (`0xFF`) starts with Microsoft's company ID (`0x0006`).
    pub is_microsoft: bool,
    /// Shortened or Complete Local Name contains `"Xbox"` (ASCII case-insensitive).
    pub is_xbox_name: bool,
}

impl AdvInfo {
    /// Combines two [`AdvInfo`] structs (for example `ADV` + `SCAN_RSP`) by OR-ing each field.
    #[must_use]
    pub const fn merge(self, other: Self) -> Self {
        Self {
            has_hid_service: self.has_hid_service || other.has_hid_service,
            is_gamepad_appearance: self.is_gamepad_appearance || other.is_gamepad_appearance,
            is_microsoft: self.is_microsoft || other.is_microsoft,
            is_xbox_name: self.is_xbox_name || other.is_xbox_name,
        }
    }

    /// Returns `true` if at least one Xbox-relevant advertising indicator flag is set.
    #[must_use]
    pub const fn has_any_indicator(&self) -> bool {
        self.has_hid_service || self.is_gamepad_appearance || self.is_microsoft || self.is_xbox_name
    }

    /// Returns `true` if the parsed flags identify an Xbox Wireless Controller.
    ///
    /// Matches when:
    /// - (`has_hid_service` OR `is_gamepad_appearance`) AND (`is_xbox_name` OR `is_microsoft`), OR
    /// - both `has_hid_service` AND `is_gamepad_appearance` are set.
    #[must_use]
    pub const fn is_xbox(&self) -> bool {
        ((self.has_hid_service || self.is_gamepad_appearance)
            && (self.is_xbox_name || self.is_microsoft))
            || (self.has_hid_service && self.is_gamepad_appearance)
    }
}

/// Parses standard BLE LTV (Length-Type-Value) structures into [`AdvInfo`].
///
/// Never panics on malformed, zero-padded, or truncated buffers. Scanning stops cleanly
/// at a `0` length byte or when a length byte exceeds the remaining slice length.
#[must_use]
pub fn parse_adv_info(adv_data: &[u8]) -> AdvInfo {
    let mut info = AdvInfo::default();
    let mut idx = 0usize;

    while idx < adv_data.len() {
        let len = usize::from(adv_data[idx]);
        if len == 0 {
            break;
        }
        let payload_start = idx + 1;
        let Some(payload_end) = payload_start.checked_add(len) else {
            break;
        };
        if payload_end > adv_data.len() {
            break;
        }

        let ltv = &adv_data[payload_start..payload_end];
        let ad_type = ltv[0];
        let value = &ltv[1..];

        match ad_type {
            AD_INCOMPLETE_UUID16 | AD_COMPLETE_UUID16 => {
                for uuid_bytes in value.chunks_exact(2) {
                    if u16::from_le_bytes([uuid_bytes[0], uuid_bytes[1]]) == HID_SERVICE_UUID {
                        info.has_hid_service = true;
                        break;
                    }
                }
            }
            AD_SHORT_LOCAL_NAME | AD_COMPLETE_LOCAL_NAME => {
                if contains_xbox_ascii(value) {
                    info.is_xbox_name = true;
                }
            }
            AD_APPEARANCE => {
                if value.len() >= 2
                    && u16::from_le_bytes([value[0], value[1]]) == GAP_APPEARANCE_GAMEPAD
                {
                    info.is_gamepad_appearance = true;
                }
            }
            AD_MANUFACTURER_DATA => {
                if value.len() >= 2
                    && u16::from_le_bytes([value[0], value[1]]) == MICROSOFT_COMPANY_ID
                {
                    info.is_microsoft = true;
                }
            }
            _ => {}
        }

        idx = payload_end;
    }

    info
}

/// Returns `true` if a single BLE advertising or scan-response packet matches an Xbox controller.
///
/// For stacks that deliver `ADV_IND` and `SCAN_RSP` separately, use [`AdvMatcherCache`] (or
/// call [`parse_adv_info`] on each packet and combine them with [`AdvInfo::merge`]).
///
/// ```
/// use ull_xbox_ble::is_xbox_advertisement;
///
/// // Microsoft manufacturer data (0x0006) + HID service (0x1812)
/// let adv = [
///     0x03, 0x03, 0x12, 0x18,
///     0x05, 0xFF, 0x06, 0x00, 0x03, 0x00,
/// ];
/// assert!(is_xbox_advertisement(&adv));
/// ```
#[must_use]
pub fn is_xbox_advertisement(adv_data: &[u8]) -> bool {
    parse_adv_info(adv_data).is_xbox()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
struct PeerEntry<K> {
    key: K,
    info: AdvInfo,
    connectable: bool,
}

/// Fixed-capacity, zero-allocation BLE scan cache that merges [`AdvInfo`] across split
/// `ADV_IND` and `SCAN_RSP` packets per peer `K` with smart eviction.
///
/// Tracks `connectable` state per peer (sticky once `true`) and protects partial indicator-bearing
/// entries (such as an Xbox `ADV_IND` advertising HID `0x1812` while awaiting its `SCAN_RSP` name)
/// from being evicted by noisy unrelated BLE beacons:
/// - When full, [`AdvMatcherCache::record`] first evicts a slot whose [`AdvInfo::has_any_indicator`]
///   is `false`, advancing a round-robin cursor.
/// - It only falls back to round-robin eviction of an indicator-bearing slot when all `N` slots
///   carry at least one indicator.
///
/// ```
/// use ull_xbox_ble::AdvMatcherCache;
///
/// let mut cache = AdvMatcherCache::<[u8; 6], 8>::new();
/// let peer = [0xAA, 0xBB, 0xCC, 0x11, 0x22, 0x33];
///
/// // Connectable ADV_IND carries only HID service UUID (0x1812)
/// assert!(!cache.record(peer, true, &[0x03, 0x03, 0x12, 0x18]));
///
/// // Non-connectable SCAN_RSP supplies the local name
/// let scan_rsp = [0x09, 0x09, b'X', b'b', b'o', b'x', b' ', b'P', b'a', b'd'];
/// assert!(cache.record(peer, false, &scan_rsp));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct AdvMatcherCache<K, const N: usize> {
    entries: [Option<PeerEntry<K>>; N],
    next_evict: usize,
}

impl<K, const N: usize> Default for AdvMatcherCache<K, N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K, const N: usize> AdvMatcherCache<K, N> {
    /// Creates an empty [`AdvMatcherCache`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            entries: [const { None }; N],
            next_evict: 0,
        }
    }
}

impl<K: Copy, const N: usize> AdvMatcherCache<K, N> {
    /// Clears all cached peer entries and resets the round-robin eviction cursor.
    pub const fn clear(&mut self) {
        self.entries = [None; N];
        self.next_evict = 0;
    }
}

impl<K: Copy + PartialEq, const N: usize> AdvMatcherCache<K, N> {
    /// Parses `adv_data`, merges its [`AdvInfo`] and sticky `connectable` flag into the entry for
    /// `key`, and returns `true` when the peer is connectable and its merged [`AdvInfo::is_xbox`]
    /// check succeeds.
    #[must_use]
    pub fn record(&mut self, key: K, connectable: bool, adv_data: &[u8]) -> bool {
        let parsed = parse_adv_info(adv_data);
        if N == 0 {
            return connectable && parsed.is_xbox();
        }

        for entry in self.entries.iter_mut().flatten() {
            if entry.key == key {
                entry.info = entry.info.merge(parsed);
                entry.connectable |= connectable;
                return entry.connectable && entry.info.is_xbox();
            }
        }

        let entry = PeerEntry {
            key,
            info: parsed,
            connectable,
        };
        let matched = entry.connectable && entry.info.is_xbox();

        if let Some(free_slot) = self.entries.iter_mut().find(|slot| slot.is_none()) {
            *free_slot = Some(entry);
            return matched;
        }

        let evict_idx = self.select_evict_slot();
        self.entries[evict_idx] = Some(entry);
        matched
    }

    fn select_evict_slot(&mut self) -> usize {
        for offset in 0..N {
            let idx = (self.next_evict + offset) % N;
            if self.entries[idx].is_some_and(|existing| !existing.info.has_any_indicator()) {
                self.next_evict = (idx + 1) % N;
                return idx;
            }
        }

        let idx = self.next_evict % N;
        self.next_evict = (idx + 1) % N;
        idx
    }
}

fn contains_xbox_ascii(bytes: &[u8]) -> bool {
    bytes
        .windows(4)
        .any(|window| window.eq_ignore_ascii_case(b"xbox"))
}
