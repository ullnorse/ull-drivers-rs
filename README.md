# ull-drivers-rs

`no_std` Rust drivers for sensors and displays, one crate per chip, built on
the `embedded-hal` and `embedded-hal-async` 1.0 traits only. They run on any MCU with an
`embedded-hal` implementation (ESP32, STM32, RP2040, nRF, …) and never depend
on a concrete HAL.

The aim is drivers I fully understand and can change easily: a clear main path
for normal use, plus raw register access for experimenting with the device.

## Crates

| Crate | Device | Bus |
|---|---|---|
| [`ull-bmp580`](ull-bmp580) | Bosch BMP580 pressure and temperature sensor | I2C |
| [`ull-gc9a01`](ull-gc9a01) | GalaxyCore GC9A01 round TFT (1.28", 240×240), optional `embedded-graphics-core` | SPI |
| [`ull-lis2dw12`](ull-lis2dw12) | ST LIS2DW12 accelerometer | I2C |
| [`ull-max17048`](ull-max17048) | Maxim MAX17048 single-cell fuel gauge | I2C |
| [`ull-max30101`](ull-max30101) | Maxim MAX30101 pulse oximeter and heart-rate sensor | I2C |
| [`ull-sht3x`](ull-sht3x) | Sensirion SHT3x-DIS humidity and temperature | I2C |
| [`ull-sht4x`](ull-sht4x) | Sensirion SHT4x (SHT40) humidity and temperature | I2C |
| [`ull-ssd1306`](ull-ssd1306) | SSD1306 OLED, optional `embedded-graphics-core` | I2C |
| [`ull-ssd1681`](ull-ssd1681) | SSD1681 e-paper (Good Display GDEY0154D67, 200×200), optional `embedded-graphics-core` | SPI |

Each crate is async only (`embedded-hal-async` 1.0) with optional `defmt`
derives. Code with a blocking bus can wrap it in
`embassy_embedded_hal::adapter::BlockingAsync` and call the driver through a
`block_on` executor. Each crate's README covers its API and hardware
notes.

## Where this fits

```text
ull-fleet-rs                            fleet server + UI
        ▲
        │
ull-esp-rs (or another platform repo)   platform → board → app   ──► jumperwire.dev
        │                    │                                       virtual breadboard + MCU sim
        ▼                    ▼
ull-drivers-rs          ull-dsp-rs
chip drivers,           signal processing,
embedded-hal only       no driver or HAL dependency
```

- **Drivers (`ull-drivers-rs`)** talk to one chip through `embedded-hal` traits
  and return raw or unit-converted readings, or drive a display. No MCU, board
  or RTOS code.
- **[ull-dsp-rs](https://github.com/ullnorse/ull-dsp-rs)** turns readings into
  results (for example heart rate and SpO2 from `ull-max30101` samples). It does
  not depend on these crates; it takes plain sample data.
- **Platform repos** such as
  [ull-esp-rs](https://github.com/ullnorse/ull-esp-rs) own the HAL, the board
  pins and the app firmware, wiring a driver to the bus and feeding its output
  into the processing crates. A different MCU needs only a new platform repo.
- **[ull-fleet-rs](https://github.com/ullnorse/ull-fleet-rs)** manages, updates
  and monitors fleets of ESP32 nodes running the firmware.
- **[jumperwire.dev](https://jumperwire.dev)** simulates breadboard circuits and
  ESP32 firmware so these drivers and apps can run on virtual hardware before or
  alongside a physical board.

## Layout

```text
ull-drivers-rs/
├── ull-<chip>/              one crate per device family
│   ├── src/
│   │   ├── lib.rs           docs and re-exports
│   │   ├── types.rs         config, values, Address, Error
│   │   ├── tests.rs         unit tests against embedded-hal-mock
│   │   └── driver/          mod.rs (shared), io.rs (bus methods)
│   ├── tests/public_api.rs
│   ├── examples/
│   ├── LICENSE
│   └── README.md
├── docs/driver-style.md     house style for every driver
└── Cargo.toml               workspace
```

New drivers follow [`docs/driver-style.md`](docs/driver-style.md). Code stays
inside each crate until several drivers need exactly the same thing.

## Using a driver

Add any driver crate from crates.io:

```toml
[dependencies]
ull-gc9a01 = "0.1"
```

Optional features such as `defmt` and (on display crates) `graphics` are off by
default:

```toml
[dependencies]
ull-gc9a01 = { version = "0.1", features = ["graphics", "defmt"] }
```

## Checks

Rust is pinned to 1.85.0 (edition 2024) and `unsafe` code is forbidden
workspace-wide. CI runs the following across both `--all-features` and
`--no-default-features`, plus a `riscv32imac-unknown-none-elf` build and full
9-crate feature-powerset checks:

```bash
cargo fmt --check --all
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo test --locked --workspace --all-targets --all-features
```

## License

MIT
