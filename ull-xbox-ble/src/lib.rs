#![no_std]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![doc = include_str!("../README.md")]

mod adv;
mod mapper;
mod report;

pub use adv::{
    AdvInfo, AdvMatcherCache, BATTERY_LEVEL_UUID, BATTERY_SERVICE_UUID, CCCD_UUID,
    GAP_APPEARANCE_GAMEPAD, HID_CONTROL_POINT_UUID, HID_INFORMATION_UUID, HID_PROTOCOL_MODE_UUID,
    HID_REPORT_MAP_UUID, HID_REPORT_UUID, HID_SERVICE_UUID, MICROSOFT_COMPANY_ID,
    REPORT_REFERENCE_UUID, is_xbox_advertisement, parse_adv_info,
};
pub use mapper::{
    DEFAULT_SPEED_PERCENT, MAX_SPEED_PERCENT, MIN_SPEED_PERCENT, MappedInput, SPEED_STEP,
    XboxDriveMapper,
};
pub use report::{
    Buttons, Dpad, PROTOCOL_MODE_REPORT, ParseError, REPORT_TYPE_FEATURE, REPORT_TYPE_INPUT,
    REPORT_TYPE_OUTPUT, ReportReference, ReportType, Rumble, XboxReport,
};

#[cfg(test)]
mod tests;
