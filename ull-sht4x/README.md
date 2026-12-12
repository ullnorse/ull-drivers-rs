# ull-sht4x

`no_std` Rust driver for Sensirion SHT4x (SHT40, SHT41, SHT43, SHT45) humidity
and temperature sensors using `embedded-hal-async` 1.0 I2C traits.

Written against the SHT4x datasheet. The default address is `0x44`
(`SHT4x-AD1B` / `-AD1F`); use `Address::ALTERNATE` for `0x45`
(`SHT4x-BD1B` / `-BD1F`) or `Address::CD1B` for `0x46` (`SHT4x-CD1B` / `-CD1F`).

## Features

- Single-shot measurement at high, medium or low repeatability
- CRC-8 check on every received word
- Raw ticks, `f32`, and integer fixed-point output (millidegrees Celsius,
  hundredths of %RH)
- Serial number and soft reset
- Heater commands as a raw escape hatch only
- `no_std`, async, optional `defmt`

## Installation

```toml
[dependencies]
ull-sht4x = "0.1.0"
```

## Usage

```rust,no_run
use embedded_hal_async::{delay::DelayNs, i2c::I2c};
use ull_sht4x::{FixedPointMeasurement, Repeatability, Sht4x};

async fn read<I2C, D>(
    i2c: I2C,
    delay: &mut D,
) -> ull_sht4x::Result<FixedPointMeasurement, I2C::Error>
where
    I2C: I2c,
    D: DelayNs,
{
    let mut sensor = Sht4x::new(i2c);
    sensor.soft_reset(delay).await?;
    let raw = sensor.measure_raw(delay, Repeatability::High).await?;
    Ok(raw.to_fixed_point())
}
```

For a blocking HAL bus, wrap it with `embassy_embedded_hal::adapter::BlockingAsync`
and drive calls with `embassy_futures::block_on`.

## Optional Features

```toml
ull-sht4x = { version = "0.1.0", features = ["defmt"] }
```

- `defmt`: derives `defmt::Format` for public data and error types.

## Timing And Hardware Notes

- The sensor does not clock-stretch. It NACKs the read header while a
  conversion is running, so each measurement waits the datasheet maximum,
  rounded up: 2 ms (low), 5 ms (medium), 9 ms (high). A bus NACK therefore
  means the delay was skipped or the wiring is wrong.
- Soft reset waits 1 ms. Power-up time after VDD reaches the POR level is up to
  1 ms; the driver does not wait for it.
- Fixed-point conversion floors fractional units. Relative humidity is cropped
  to `0..=100 %RH` as the datasheet recommends; the raw formula can return
  values outside that.
- The heater is rated for a duty cycle below 5 % and draws up to about 75 mA at
  200 mW. `measure_with_heater_raw` waits for the pulse plus a high-precision
  measurement (about 0.12 s or 1.11 s) and does not limit how often you call it.

## Cancellation

The bus methods are async, so a caller can drop one partway, for example in a
`select` with a timeout. A dropped call does not stop work the sensor already
started:

| Method | Dropped after the command write |
|---|---|
| `measure`, `measure_raw` | conversion finishes, result lost; wait `Repeatability::delay_ms` |
| `measure_with_heater_raw` | heater pulse and measurement finish, result lost; wait `HeaterDuration::delay_ms` |
| `soft_reset` | reset still runs; wait 1 ms |

`serial_number` starts no conversion. The raw escape hatches leave sequencing
to the caller.
