# ull-sht3x

`no_std` Rust driver for Sensirion SHT3x-DIS humidity and temperature sensors
using `embedded-hal-async` 1.0 I2C traits.

Supported parts include SHT30-DIS, SHT31-DIS, and SHT35-DIS. The usual I2C
address is `0x44`; use `Address::ALTERNATE` for `0x45` when ADDR is tied high.

## Features

- Single-shot measurement with CRC-8 validation
- Raw `u16`, converted `f32`, and integer-only fixed-point readings
- Temperature-only reads when humidity is not needed
- Periodic acquisition and ART mode with typestate mode transitions that
  preserve the driver on bus errors (`StateChangeError`)
- Status register (Repeated Start), soft reset, general-call reset, heater
  control, and raw command / break escape hatches
- `no_std`, async, optional `defmt`

## Installation

```toml
[dependencies]
ull-sht3x = "0.1.0"
```

## Usage

```rust,no_run
use embedded_hal_async::{delay::DelayNs, i2c::I2c};
use ull_sht3x::{Measurement, Repeatability, Sht3x};

async fn read_sht3x<I2C, D>(i2c: I2C, delay: &mut D) -> ull_sht3x::Result<Measurement, I2C::Error>
where
    I2C: I2c,
    D: DelayNs,
{
    let mut sensor = Sht3x::new(i2c);
    sensor.soft_reset(delay).await?;
    sensor.clear_status_and_wait(delay).await?;
    sensor.measure(delay, Repeatability::High).await
}
```

Use `measure_raw` when you want raw sensor words or integer-only conversion:

```rust,no_run
use embedded_hal_async::{delay::DelayNs, i2c::I2c};
use ull_sht3x::{FixedPointMeasurement, Repeatability, Sht3x};

async fn read_fixed_point<I2C, D>(
    sensor: &mut Sht3x<I2C>,
    delay: &mut D,
) -> ull_sht3x::Result<FixedPointMeasurement, I2C::Error>
where
    I2C: I2c,
    D: DelayNs,
{
    let raw = sensor.measure_raw(delay, Repeatability::High).await?;
    Ok(raw.to_fixed_point())
}
```

For a blocking HAL bus, wrap it with `embassy_embedded_hal::adapter::BlockingAsync`
and drive calls with `embassy_futures::block_on`.

## Choosing A Method

- Use `measure` for most single-shot reads.
- Use `measure_raw` for raw data or fixed-point conversion.
- Use `measure_temperature`, `measure_temperature_millicelsius`, or
  `measure_temperature_raw` when humidity is not needed.
- Use `measure_with_clock_stretching` only if your I2C peripheral supports
  clock stretching.
- Use `_and_wait` configuration methods when you want the driver to enforce the
  datasheet's 1 ms command gap.

For periodic acquisition, call `start_periodic_and_wait`, then `fetch` or
`fetch_raw`, then `stop_periodic` before returning to single-shot commands. ART
mode follows the same shape with `start_art_and_wait`. If a mode-transition
command fails on the bus, `StateChangeError::into_parts` hands back the
preserved driver and the underlying `Error`.

## Optional Features

All optional features are disabled by default:

```toml
ull-sht3x = { version = "0.1.0", features = ["defmt"] }
```

- `defmt`: derives `defmt::Format` for public data and error types.

## Timing And Hardware Notes

Single-shot measurements without clock stretching wait for the datasheet maximum
conversion time: 4 ms for low repeatability, 6 ms for medium, and 15 ms for
high. If VDD is below 2.4 V, use `Repeatability::low_voltage_delay_ms()` with
your own timing logic.

After most command writes, the sensor needs a 1 ms gap before receiving another
command. Helpers with `_and_wait` in the name enforce that gap.

`status` reads the 16-bit status word and CRC in one `write_read` (Repeated
Start) transaction per SHT3x-DIS §4.11 Table 17. `fetch` and `fetch_raw` issue
the `0xE000` command write and 6-byte read as two separate transfers so an
address NACK on the read header can be mapped to `Error::NotReady` while an
address NACK on the command write itself still reports `Error::Bus`.

`soft_reset` (`0x30A2`) is only accepted when the sensor is in idle
(single-shot) state (SHT3x-DIS §4.9). If the sensor may still be in periodic or
ART mode, send Break (`0x3093`) via `break_acquisition`, wait 1 ms, and then
call `soft_reset`.

`general_call_reset` writes the I2C general-call reset sequence to address
`0x00`. Any compatible device on the same bus segment may reset, not only this
sensor.

## Cancellation

The bus methods are async, so a caller can drop one partway, for example in a
`select` with a timeout. A dropped call does not stop work the sensor already
started:

| Method | Dropped after the command write |
|---|---|
| `measure`, `measure_raw`, `measure_temperature`, `measure_temperature_millicelsius`, `measure_temperature_raw` | conversion finishes, result lost; wait `Repeatability::delay_ms` |
| `measure_with_clock_stretching`, `measure_raw_with_clock_stretching`, `measure_temperature_raw_with_clock_stretching` | conversion finishes, result lost; wait `Repeatability::delay_ms` |
| `start_periodic`, `start_periodic_and_wait`, `start_art`, `start_art_and_wait` | sensor is in periodic or ART mode, driver is gone; new driver, `break_acquisition` (`0x3093`), wait 1 ms, then `soft_reset` (or `general_call_reset`) |
| `stop_periodic` | sensor still returns to single-shot mode; wait 1 ms |
| `soft_reset`, `general_call_reset` | reset still runs; wait 2 ms |
| `set_heater_and_wait`, `clear_status_and_wait` | command still takes effect; wait 1 ms |

`set_heater`, `clear_status`, `status`, `fetch`, and `fetch_raw` are single
commands or reads that start no background work. The raw escape hatches
(`break_acquisition`, `write_raw_command`, `read_raw_bytes`) leave sequencing to
the caller.
