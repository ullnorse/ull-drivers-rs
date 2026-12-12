# ull-bmp580

`no_std` Rust driver for the Bosch BMP580 pressure and temperature sensor using
`embedded-hal-async` 1.0 I2C traits.

The default address is `0x46` (SDO to GND); use `Address::ALTERNATE` for `0x47`
(SDO to VDDIO). SDO must not float. Written against datasheet BST-BMP580-DS004-02.

## Features

- Chip id check, soft reset, post-power-up checks (`init`)
- Power modes: standby, normal, forced, continuous
- Oversampling, output data rate and IIR filter configuration (including
  `DSP_CONFIG` data-register IIR routing)
- Forced measurement with the datasheet conversion time
- Raw 24-bit data, `f32`, and integer output (millidegrees Celsius, pascals and
  millipascals)
- Data-ready interrupt with explicit INT pin configuration
- Raw register read/write
- `no_std`, async, optional `defmt`

## Installation

```toml
[dependencies]
ull-bmp580 = "0.1.0"
```

## Usage

```rust,no_run
use embedded_hal_async::delay::DelayNs;
use embedded_hal_async::i2c::I2c;
use ull_bmp580::{Bmp580, Config, FixedPointMeasurement};

async fn read<I2C, D>(
    i2c: I2C,
    delay: &mut D,
) -> ull_bmp580::Result<FixedPointMeasurement, I2C::Error>
where
    I2C: I2c,
    D: DelayNs,
{
    let mut sensor = Bmp580::new(i2c);
    sensor.init(delay).await?;
    sensor.configure(delay, &Config::default()).await?;
    Ok(sensor.measure_forced(delay).await?.to_fixed_point())
}
```

For a blocking HAL bus, wrap it with `embassy_embedded_hal::adapter::BlockingAsync`
and drive calls with `embassy_futures::block_on`.

## Optional Features

```toml
ull-bmp580 = { version = "0.1.0", features = ["defmt"] }
```

- `defmt`: derives `defmt::Format` for public data and error types.

## INT Pin

The reset value of INT_CONFIG is `0x35`: **latched**, **active low**,
**open drain**, INT pin **disabled**, drive strength 3. `InterruptConfig::default()`
is exactly that configuration, and `configure_data_ready_interrupt` only adds the
enable bit (writes `0x3D`). The driver never switches the pin to push-pull
unless you set `InterruptOutput::PushPull` yourself. It needs a pull-up.

In latched mode the pin stays asserted until `interrupt_status()` is read
(INT_STATUS clears on read), so read it after each wake. The pin is disabled
after power-up and does not signal the power-on-reset interrupt.

`configure_data_ready_interrupt` follows the datasheet's mode-switch sequence:
INT_SOURCE = 0, read INT_STATUS, write INT_CONFIG, then enable data ready.

## Timing And Hardware Notes

- Wait 2 ms after power-up before the first access. `init` soft-resets, checks
  CHIP_ID (`0x50`), checks STATUS (`nvm_rdy` set, `nvm_err` clear) and clears
  INT_STATUS.
- The soft reset command byte (`0xB6` to CMD) is not acknowledged by the sensor;
  the driver treats a data or unspecified NACK on that write as success while
  propagating an address NACK, then waits 2 ms.
- Configuration registers are only writable in standby. `configure` goes to
  standby first (3 ms), updates `DSP_CONFIG` so data registers read filtered
  samples when `IirFilter` is not `Bypass` (preserving compensation and
  other `DSP_CONFIG` bits), writes `DSP_IIR`, `OSR_CONFIG`, and `ODR_CONFIG`,
  and leaves the sensor in standby; modes can only be entered from standby.
- `measure_forced` waits 4 ms start-up (the deep-standby figure) plus the typical
  conversion times for the configured oversampling with a 5 % margin, rounded up
  (9 ms for the default 1x / 4x). If the sensor is not in standby it goes there
  first.
- Pressure and temperature are read in one burst from 0x1D so they belong to the
  same measurement. Pressure is only valid when `pressure_enabled` is set.
- Not every ODR/OSR combination is valid in normal mode. `odr_osr_valid` reads
  OSR_EFF.odr_is_valid; the sensor falls back to default oversampling when it is
  invalid.

## Cancellation

The bus methods are async, so a caller can drop one partway, for example in a
`select` with a timeout. A dropped call does not stop work the sensor already
started:

| Method | Dropped after the command write |
|---|---|
| `soft_reset` | reset still runs; wait 2 ms |
| `init` | reset still runs; wait 2 ms, then call `init` again |
| `set_power_mode`, `set_standby` | mode switch still happens; wait 3 ms before configuration writes |
| `configure` | standby switch still happens, wait 3 ms; configuration may be partial, call `configure` again |
| `measure_forced` | conversion finishes, sensor returns to standby, result lost; wait the conversion time (9 ms at the default oversampling) |
| `configure_data_ready_interrupt` | interrupt may stay disabled; call it again |

The other methods are single transfers or reads. The raw escape hatches leave
sequencing to the caller.
