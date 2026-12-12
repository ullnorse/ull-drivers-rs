pub(crate) mod private {
    pub trait Sealed {
        const MULTIPLEX: u8;
        const COM_PINS: u8;

        fn make_buffer() -> <Self as super::DisplaySize>::Buffer
        where
            Self: super::DisplaySize;
    }
}

/// Typed SSD1306 panel geometry.
pub trait DisplaySize: Copy + private::Sealed {
    /// Panel width in pixels.
    const WIDTH: u8;
    /// Panel height in pixels.
    const HEIGHT: u8;
    /// Framebuffer storage type.
    type Buffer: AsRef<[u8]> + AsMut<[u8]>;
}

/// 128x64 SSD1306 panel.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct DisplaySize128x64;

impl DisplaySize for DisplaySize128x64 {
    const WIDTH: u8 = 128;
    const HEIGHT: u8 = 64;
    type Buffer = [u8; 1024];
}

impl private::Sealed for DisplaySize128x64 {
    const MULTIPLEX: u8 = 0x3F;
    const COM_PINS: u8 = 0x12;

    fn make_buffer() -> <Self as DisplaySize>::Buffer {
        [0; 1024]
    }
}

/// 128x32 SSD1306 panel.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct DisplaySize128x32;

impl DisplaySize for DisplaySize128x32 {
    const WIDTH: u8 = 128;
    const HEIGHT: u8 = 32;
    type Buffer = [u8; 512];
}

impl private::Sealed for DisplaySize128x32 {
    const MULTIPLEX: u8 = 0x1F;
    const COM_PINS: u8 = 0x02;

    fn make_buffer() -> <Self as DisplaySize>::Buffer {
        [0; 512]
    }
}

/// 96x16 SSD1306 panel.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct DisplaySize96x16;

impl DisplaySize for DisplaySize96x16 {
    const WIDTH: u8 = 96;
    const HEIGHT: u8 = 16;
    type Buffer = [u8; 192];
}

impl private::Sealed for DisplaySize96x16 {
    const MULTIPLEX: u8 = 0x0F;
    const COM_PINS: u8 = 0x02;

    fn make_buffer() -> <Self as DisplaySize>::Buffer {
        [0; 192]
    }
}
