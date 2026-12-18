# ull-drivers-rs

`no_std` Rust drivers for sensors and displays, one crate per chip, built on
the `embedded-hal` and `embedded-hal-async` 1.0 traits only. They run on any MCU with an
`embedded-hal` implementation (ESP32, STM32, RP2040, nRF, …) and never depend
on a concrete HAL.

The aim is drivers I fully understand and can change easily: a clear main path
for normal use, plus raw register access for experimenting with the device.

## Crates

Nine crates are published on crates.io at `0.1`; `ull-l298n`, `ull-ov2640`, `ull-ov3660` and `ull-xbox-ble` are not published yet:

| Crate | Device | Bus | crates.io |
|---|---|---|---|
| [`ull-bmp580`](ull-bmp580) | Bosch BMP580 pressure and temperature sensor | I2C | [![Crates.io](https://img.shields.io/crates/v/ull-bmp580.svg)](https://crates.io/crates/ull-bmp580) |
| [`ull-gc9a01`](ull-gc9a01) | GalaxyCore GC9A01 round TFT (1.28", 240×240), optional `embedded-graphics-core` | SPI | [![Crates.io](https://img.shields.io/crates/v/ull-gc9a01.svg)](https://crates.io/crates/ull-gc9a01) |
| [`ull-l298n`](ull-l298n) | ST L298N dual H-bridge DC motor driver | PWM | not published |
| [`ull-lis2dw12`](ull-lis2dw12) | ST LIS2DW12 accelerometer | I2C | [![Crates.io](https://img.shields.io/crates/v/ull-lis2dw12.svg)](https://crates.io/crates/ull-lis2dw12) |
| [`ull-max17048`](ull-max17048) | Maxim MAX17048 single-cell fuel gauge | I2C | [![Crates.io](https://img.shields.io/crates/v/ull-max17048.svg)](https://crates.io/crates/ull-max17048) |
| [`ull-max30101`](ull-max30101) | Maxim MAX30101 pulse oximeter and heart-rate sensor | I2C | [![Crates.io](https://img.shields.io/crates/v/ull-max30101.svg)](https://crates.io/crates/ull-max30101) |
| [`ull-ov2640`](ull-ov2640) | OmniVision OV2640 camera sensor (SCCB setup; JPEG, RGB565, YUV422) | I2C (SCCB) | not published |
| [`ull-ov3660`](ull-ov3660) | OmniVision OV3660 3 MP camera sensor (SCCB setup; JPEG, RGB565, YUV422, Y8) | I2C (SCCB) | not published |
| [`ull-sht3x`](ull-sht3x) | Sensirion SHT3x-DIS humidity and temperature | I2C | [![Crates.io](https://img.shields.io/crates/v/ull-sht3x.svg)](https://crates.io/crates/ull-sht3x) |
| [`ull-sht4x`](ull-sht4x) | Sensirion SHT4x (SHT40) humidity and temperature | I2C | [![Crates.io](https://img.shields.io/crates/v/ull-sht4x.svg)](https://crates.io/crates/ull-sht4x) |
| [`ull-ssd1306`](ull-ssd1306) | SSD1306 OLED, optional `embedded-graphics-core` | I2C | [![Crates.io](https://img.shields.io/crates/v/ull-ssd1306.svg)](https://crates.io/crates/ull-ssd1306) |
| [`ull-ssd1681`](ull-ssd1681) | SSD1681 e-paper (Good Display GDEY0154D67, 200×200), optional `embedded-graphics-core` | SPI | [![Crates.io](https://img.shields.io/crates/v/ull-ssd1681.svg)](https://crates.io/crates/ull-ssd1681) |
| [`ull-xbox-ble`](ull-xbox-ble) | Xbox Wireless Controller BLE HOGP parser, adv matcher, rumble & drive mapper | BLE HOGP | not published |

## Try it in jumperwire.dev

Several of these drivers run live on simulated ESP32 circuits in the browser (no install required):

- **SSD1306 OLED (`ull-ssd1306`)** — [Try it in jumperwire.dev](https://jumperwire.dev/app#l=eyJib2FyZCI6eyJjb2wiOjF9LCJwYXJ0cyI6W3siaWQiOiJvbGVkMSIsImtpbmQiOiJvbGVkX3NzZDEzMDYiLCJwaW5zIjpbImUyMyIsImUyNiJdLCJwYXJhbXMiOnsiYWRkcmVzcyI6NjB9fV0sIndpcmVzIjpbeyJpZCI6IncxIiwiYSI6ImEyIiwiYiI6IlQtMiIsImNvbG9yIjoiYmxhY2siLCJzdHlsZSI6ImZsYXQifSx7ImlkIjoidzIiLCJhIjoiYTMiLCJiIjoiVCszIiwiY29sb3IiOiJyZWQiLCJzdHlsZSI6ImZsYXQifSx7ImlkIjoidzMiLCJhIjoiYTIzIiwiYiI6IlQtMjMiLCJjb2xvciI6ImJsYWNrIiwic3R5bGUiOiJmbGF0In0seyJpZCI6Inc0IiwiYSI6ImEyNCIsImIiOiJUKzI1IiwiY29sb3IiOiJyZWQiLCJzdHlsZSI6ImZsYXQifSx7ImlkIjoidzUiLCJhIjoiaTUiLCJiIjoiYjI1IiwiY29sb3IiOiJ5ZWxsb3ciLCJ2aWEiOltbMTUwLDE0MF0sWzE1MCw1MF1dLCJzdHlsZSI6ImZsYXQifSx7ImlkIjoidzYiLCJhIjoiaTQiLCJiIjoiYzI2IiwiY29sb3IiOiJibHVlIiwidmlhIjpbWzYwLDE1MF0sWzE2MCwxNTBdLFsxNjAsNjBdXSwic3R5bGUiOiJmbGF0In1dLCJncGlvIjp7fX0&fw=esp-hal-oled_hello&n=SSD1306%20OLED)
- **GC9A01 round TFT clock (`ull-gc9a01`)** — [Try it in jumperwire.dev](https://jumperwire.dev/app#l=eyJicmVhZGJvYXJkcyI6W3siaWQiOjEsInR5cGUiOiJmdWxsIn0seyJpZCI6MiwidHlwZSI6ImZ1bGwiLCJhdCI6WzAsMTkwXX1dLCJib2FyZCI6eyJjb2wiOjQsImNoaXAiOiJzMyIsImJvYXJkIjoiczMtZGV2a2l0Yy0xIiwic3RyYWRkbGUiOnsib24iOjIsImNvbCI6NCwidG9wX3JvdyI6OCwiYm90dG9tX3JvdyI6MX19LCJwYXJ0cyI6W3siaWQiOiJ0ZnQxIiwia2luZCI6ImdjOWEwMV8yNDAiLCJwaW5zIjpbIjI6ZjQ2IiwiMjpmNDAiXSwicGFyYW1zIjp7fX1dLCJ3aXJlcyI6W3siaWQiOiJ3MSIsImEiOiJoNCIsImIiOiJULTQiLCJjb2xvciI6ImJsYWNrIiwic3R5bGUiOiJmbGF0In0seyJpZCI6IncyIiwiYSI6ImgyNCIsImIiOiJUKzI0IiwiY29sb3IiOiJyZWQiLCJzdHlsZSI6ImZsYXQifSx7ImlkIjoidzMiLCJhIjoiMjplNCIsImIiOiIyOkItNCIsImNvbG9yIjoiYmxhY2siLCJzdHlsZSI6ImZsYXQifSx7ImlkIjoidzQiLCJhIjoiVCs1NSIsImIiOiIyOkIrNTUiLCJjb2xvciI6InJlZCIsInN0eWxlIjoiZmxhdCJ9LHsiaWQiOiJ3NSIsImEiOiJULTU3IiwiYiI6IjI6Qi01NyIsImNvbG9yIjoiYmxhY2siLCJzdHlsZSI6ImZsYXQifSx7ImlkIjoidzYiLCJhIjoiMjpCKzQ2IiwiYiI6IjI6ajQ2IiwiY29sb3IiOiJyZWQiLCJzdHlsZSI6ImZsYXQifSx7ImlkIjoidzciLCJhIjoiMjpCLTQ1IiwiYiI6IjI6ajQ1IiwiY29sb3IiOiJibGFjayIsInN0eWxlIjoiZmxhdCJ9LHsiaWQiOiJ3OCIsImEiOiJmOCIsImIiOiIyOmo0NCIsImNvbG9yIjoieWVsbG93IiwidmlhIjpbWzEwMCw1MF0sWzMyNSw1MF0sWzMyNSwzNDVdLFs0NjAsMzQ1XV0sInN0eWxlIjoiZmxhdCJ9LHsiaWQiOiJ3OSIsImEiOiJmOSIsImIiOiIyOmo0MyIsImNvbG9yIjoiZ3JlZW4iLCJ2aWEiOltbMTEwLDYwXSxbMzM1LDYwXSxbMzM1LDM0MF1dLCJzdHlsZSI6ImZsYXQifSx7ImlkIjoidzEwIiwiYSI6ImYxMCIsImIiOiIyOmg0MSIsImNvbG9yIjoiYmx1ZSIsInZpYSI6W1sxMjAsNzBdLFszNTUsNzBdLFszNTUsMzIwXV0sInN0eWxlIjoiZmxhdCJ9LHsiaWQiOiJ3MTEiLCJhIjoiZjIxIiwiYiI6IjI6ZzQwIiwiY29sb3IiOiJvcmFuZ2UiLCJ2aWEiOltbMjMwLDk1XSxbMzY1LDk1XSxbMzY1LDMxMF1dLCJzdHlsZSI6ImZsYXQifSx7ImlkIjoidzEyIiwiYSI6ImYyMiIsImIiOiIyOmk0MiIsImNvbG9yIjoid2hpdGUiLCJ2aWEiOltbMjQwLDgwXSxbMzQ1LDgwXSxbMzQ1LDMzMF1dLCJzdHlsZSI6ImZsYXQifV0sImdwaW8iOnt9fQ&fw=s3-round_clock&n=S3%20DevKitC-1%20clock)
- **SHT40, BMP580, MAX17048, LIS2DW12 + SSD1681 e-paper (`ull-pocket`)** — [Try it in jumperwire.dev](https://jumperwire.dev/app#l=eyJib2FyZCI6eyJjb2wiOjF9LCJwYXJ0cyI6W3siaWQiOiJlcGQxIiwia2luZCI6ImVwYXBlcl9zc2QxNjgxIiwicGlucyI6WyJhMTgiLCJhMjUiXSwicGFyYW1zIjp7fX0seyJpZCI6InUxIiwia2luZCI6InNodDQwIiwicGlucyI6WyJhMjkiLCJhMjYiXSwicGFyYW1zIjp7ImNlbHNpdXMiOjIyLjUsImFkZHJlc3MiOjY4LCJodW1pZGl0eSI6NDUuMH19LHsiaWQiOiJ1MiIsImtpbmQiOiJibXA1ODAiLCJwaW5zIjpbImoxOSIsImoyMiJdLCJwYXJhbXMiOnsiY2Vsc2l1cyI6MjIuNSwiYWRkcmVzcyI6NzAsImhwYSI6MTAxMy4wfX0seyJpZCI6InUzIiwia2luZCI6Im1heDE3MDQ4IiwicGlucyI6WyJqMjMiLCJqMjYiXSwicGFyYW1zIjp7ImFkZHJlc3MiOjU0LCJjZWxsX3YiOjMuODV9fSx7ImlkIjoidTQiLCJraW5kIjoibGlzMmR3MTIiLCJwaW5zIjpbImoyNyIsImozMCJdLCJwYXJhbXMiOnsiYWRkcmVzcyI6MjV9fSx7ImlkIjoiZG4iLCJraW5kIjoiYnV0dG9uIiwicGlucyI6WyJlOSIsImYxMSJdLCJwYXJhbXMiOnt9fSx7ImlkIjoib2siLCJraW5kIjoiYnV0dG9uIiwicGlucyI6WyJlMTIiLCJmMTQiXSwicGFyYW1zIjp7fX0seyJpZCI6InVwIiwia2luZCI6ImJ1dHRvbiIsInBpbnMiOlsiZTE1IiwiZjE3Il0sInBhcmFtcyI6e319XSwid2lyZXMiOlt7ImlkIjoidzEiLCJhIjoiYTIiLCJiIjoiVC0yIiwiY29sb3IiOiJibGFjayIsInN0eWxlIjoiZmxhdCJ9LHsiaWQiOiJ3MiIsImEiOiJhMyIsImIiOiJUKzMiLCJjb2xvciI6InJlZCIsInN0eWxlIjoiZmxhdCJ9LHsiaWQiOiJ3MyIsImEiOiJhMTEiLCJiIjoiVC0xMSIsImNvbG9yIjoiYmxhY2siLCJzdHlsZSI6ImZsYXQifSx7ImlkIjoidzQiLCJhIjoiYTE0IiwiYiI6IlQtMTQiLCJjb2xvciI6ImJsYWNrIiwic3R5bGUiOiJmbGF0In0seyJpZCI6Inc1IiwiYSI6ImExNyIsImIiOiJULTE3IiwiY29sb3IiOiJibGFjayIsInN0eWxlIjoiZmxhdCJ9LHsiaWQiOiJ3NiIsImEiOiJqNiIsImIiOiJqOSIsImNvbG9yIjoid2hpdGUiLCJzdHlsZSI6ImZsYXQifSx7ImlkIjoidzciLCJhIjoiajMiLCJiIjoiajEyIiwiY29sb3IiOiJ3aGl0ZSIsInZpYSI6W1s1MCwxNTVdLFsxNDAsMTU1XV0sInN0eWxlIjoiZmxhdCJ9LHsiaWQiOiJ3OCIsImEiOiJqMiIsImIiOiJqMTUiLCJjb2xvciI6IndoaXRlIiwidmlhIjpbWzQwLDE2MF0sWzE3MCwxNjBdXSwic3R5bGUiOiJmbGF0In0seyJpZCI6Inc5IiwiYSI6ImI4IiwiYiI6ImIyMSIsImNvbG9yIjoib3JhbmdlIiwic3R5bGUiOiJmbGF0In0seyJpZCI6IncxMCIsImEiOiJiNyIsImIiOiJjMjAiLCJjb2xvciI6ImdyZWVuIiwic3R5bGUiOiJmbGF0In0seyJpZCI6IncxMSIsImEiOiJiNiIsImIiOiJkMTkiLCJjb2xvciI6InB1cnBsZSIsInN0eWxlIjoiZmxhdCJ9LHsiaWQiOiJ3MTIiLCJhIjoiYTQiLCJiIjoiYzIyIiwiY29sb3IiOiJ5ZWxsb3ciLCJzdHlsZSI6ImZsYXQifSx7ImlkIjoidzEzIiwiYSI6ImE1IiwiYiI6ImIyMyIsImNvbG9yIjoiYmx1ZSIsInN0eWxlIjoiZmxhdCJ9LHsiaWQiOiJ3MTQiLCJhIjoiaTEiLCJiIjoiZTE4IiwiY29sb3IiOiJncmF5IiwidmlhIjpbWzIwMCwxNDBdXSwic3R5bGUiOiJmbGF0In0seyJpZCI6IncxNSIsImEiOiJiMjQiLCJiIjoiVC0yMyIsImNvbG9yIjoiYmxhY2siLCJzdHlsZSI6ImZsYXQifSx7ImlkIjoidzE2IiwiYSI6ImIyNSIsImIiOiJUKzI1IiwiY29sb3IiOiJyZWQiLCJzdHlsZSI6ImZsYXQifSx7ImlkIjoidzE3IiwiYSI6ImMyNCIsImIiOiJjMjgiLCJjb2xvciI6ImJsYWNrIiwic3R5bGUiOiJmbGF0In0seyJpZCI6IncxOCIsImEiOiJjMjUiLCJiIjoiYzI5IiwiY29sb3IiOiJyZWQiLCJzdHlsZSI6ImZsYXQifSx7ImlkIjoidzE5IiwiYSI6Imo0IiwiYiI6ImkyMiIsImNvbG9yIjoiYmx1ZSJ9LHsiaWQiOiJ3MjAiLCJhIjoiajUiLCJiIjoiaTIxIiwiY29sb3IiOiJ5ZWxsb3cifSx7ImlkIjoidzIxIiwiYSI6ImgyMiIsImIiOiJoMjYiLCJjb2xvciI6ImJsdWUifSx7ImlkIjoidzIyIiwiYSI6ImgyMSIsImIiOiJoMjUiLCJjb2xvciI6InllbGxvdyJ9LHsiaWQiOiJ3MjMiLCJhIjoiZzI2IiwiYiI6ImczMCIsImNvbG9yIjoiYmx1ZSIsInN0eWxlIjoiZmxhdCJ9LHsiaWQiOiJ3MjQiLCJhIjoiZzI1IiwiYiI6ImcyOSIsImNvbG9yIjoieWVsbG93Iiwic3R5bGUiOiJmbGF0In0seyJpZCI6IncyNSIsImEiOiJmMTkiLCJiIjoiZjIzIiwiY29sb3IiOiJyZWQiLCJzdHlsZSI6ImZsYXQifSx7ImlkIjoidzI2IiwiYSI6ImYyMCIsImIiOiJmMjQiLCJjb2xvciI6ImJsYWNrIiwic3R5bGUiOiJmbGF0In0seyJpZCI6IncyNyIsImEiOiJpMjMiLCJiIjoiaTI3IiwiY29sb3IiOiJyZWQifSx7ImlkIjoidzI4IiwiYSI6ImkyNCIsImIiOiJpMjgiLCJjb2xvciI6ImJsYWNrIn0seyJpZCI6IncyOSIsImEiOiJlMjkiLCJiIjoiZjI3IiwiY29sb3IiOiJyZWQifSx7ImlkIjoidzMwIiwiYSI6ImUyOCIsImIiOiJmMjgiLCJjb2xvciI6ImJsYWNrIn0seyJpZCI6InczMSIsImEiOiJlMjciLCJiIjoiaDI5IiwiY29sb3IiOiJ5ZWxsb3cifSx7ImlkIjoidzMyIiwiYSI6ImUyNiIsImIiOiJoMzAiLCJjb2xvciI6ImJsdWUifV0sImdwaW8iOnt9fQ&fw=esp-hal-ull_pocket&n=ull-pocket)

Each crate is async only (`embedded-hal-async` 1.0) with optional `defmt`
derives. Code with a blocking bus can wrap it in
`embassy_embedded_hal::adapter::BlockingAsync` and call the driver through a
`block_on` executor. Each crate's README covers its API and hardware
notes.

## The `ull` Stack

```text
write once ──► cargo sim (jumperwire.dev) ──► jumperwire test ──► cargo run (espflash) ──► ull-fleet-rs
```

| Layer | Project | Role |
|---|---|---|
| Drivers | **`ull-drivers-rs`** (this repo) | 11 `no_std` `embedded-hal-async` 1.0 sensor, camera & display crates, 9 on crates.io (`0.1`) |
| Signal DSP | [`ull-dsp-rs`](https://github.com/ullnorse/ull-dsp-rs) | Pure `no_std` signal processing (zero HAL or driver dependencies) |
| ESP32 platform & BSPs | [`ull-esp-rs`](https://github.com/ullnorse/ull-esp-rs) | `ull-esp-core`, `ull-esp-platform`, and board crates (`c3-supermini`, `s3-devkitc`, `pocket`, `devkit-v1`) on crates.io (`0.1`); `cargo {c3,c6,s3}-sim` and `cargo {c3,c6,s3}-run` run the same ELF |
| Hardware & app logic | [`ull-pocket`](https://github.com/ullnorse/ull-pocket) | Open-hardware ESP32-C6 pocket environment meter (KiCad + `pocket-logic`/`pocket-ui`) |
| Fleet & OTA | [`ull-fleet-rs`](https://github.com/ullnorse/ull-fleet-rs) | Self-hosted fleet telemetry + Ed25519-signed OTA server & Leptos UI |
| Serial tool | [`rustcom`](https://github.com/ullnorse/rustcom) | Cross-platform graphical serial terminal |
| Simulator | [`jumperwire.dev`](https://jumperwire.dev) | Browser & CLI ESP32-C3/C6/S3 + analog circuit simulator (`cargo sim` & `jumperwire test`) |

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
