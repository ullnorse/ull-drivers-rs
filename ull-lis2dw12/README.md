# ull-lis2dw12

`no_std` Rust driver for the ST LIS2DW12 3-axis accelerometer using
`embedded-hal-async` 1.0 I2C traits.

The default address is `0x19` (SA0 high, which is also what the internal pull-up
gives); use `Address::ALTERNATE` for `0x18` (SA0 to GND). CS must be tied high to
select I2C. Written against datasheet DocID029682 Rev 4.

## Features

- WHO_AM_I check (`0x44`) and soft reset
- ODR, operating mode, low-power mode, full-scale, bandwidth and low-noise config
- Raw acceleration, micro-g (integer) and mg (`f32`) output
- 8-bit temperature output
- Wake-up interrupt on INT1 with threshold and duration
- Interrupt polarity, push-pull/open-drain and latched/pulsed selection
- Read and clear of the wake-up source
- Raw register read/write
- `no_std`, async, optional `defmt`

## Installation

```toml
[dependencies]
ull-lis2dw12 = "0.1.0"
```

## Usage

```rust,no_run
use embedded_hal_async::delay::DelayNs;
use embedded_hal_async::i2c::I2c;
use ull_lis2dw12::{Config, Lis2dw12, OperatingMode, OutputDataRate};

async fn read<I2C, D>(i2c: I2C, delay: &mut D) -> ull_lis2dw12::Result<[f32; 3], I2C::Error>
where
    I2C: I2c,
    D: DelayNs,
{
    let mut sensor = Lis2dw12::new(i2c);
    let config = Config {
        odr: OutputDataRate::Hz50,
        mode: OperatingMode::HighPerformance,
        ..Config::default()
    };
    sensor.init(delay).await?;
    sensor.configure(&config).await?;
    sensor.read_acceleration_mg(&config).await
}
```

For a blocking HAL bus, wrap it with `embassy_embedded_hal::adapter::BlockingAsync`
and drive calls with `embassy_futures::block_on`.

## Optional Features

```toml
ull-lis2dw12 = { version = "0.1.0", features = ["defmt"] }
```

- `defmt`: derives `defmt::Format` for public data and error types.

## Wake On Motion

```rust,no_run
use embedded_hal_async::delay::DelayNs;
use embedded_hal_async::i2c::I2c;
use ull_lis2dw12::{
    Config, Error, FullScale, InterruptMode, InterruptPinConfig, InterruptPolarity, Lis2dw12,
    OperatingMode, OutputDataRate, WakeUpConfig,
};

async fn arm<I2C: I2c, D: DelayNs>(i2c: I2C, delay: &mut D) -> ull_lis2dw12::Result<(), I2C::Error> {
    let mut sensor = Lis2dw12::new(i2c);
    sensor.init(delay).await?;
    sensor.configure(&Config {
        odr: OutputDataRate::Hz25,
        mode: OperatingMode::LowPower,
        full_scale: FullScale::G2,
        ..Config::default()
    }).await?;
    sensor.set_interrupt_pin_config(&InterruptPinConfig {
        polarity: InterruptPolarity::ActiveLow,
        mode: InterruptMode::Latched,
        ..InterruptPinConfig::default()
    }).await?;
    let wake = WakeUpConfig::from_milli_g(FullScale::G2, 500, 2).ok_or(Error::InvalidConfig)?;
    sensor.enable_wake_up_interrupt(&wake).await
}
```

- The reset state of CTRL3 is **active high**, **push-pull**, **pulsed**. A board
  that needs an active-low INT1 must call `set_interrupt_pin_config`.
- The wake-up threshold LSB is full-scale / 64 (31.25 mg at +-2 g). The duration
  LSB is 1/ODR, so the time depends on the configured data rate. The sensor has
  to be running (ODR above power-down) for wake-up to be detected.
- `enable_wake_up_interrupt` writes WAKE_UP_THS and WAKE_UP_DUR, routes
  INT1_WU, sets CTRL7.INTERRUPTS_ENABLE and finally reads ALL_INT_SRC so a stale
  flag does not hold INT1 asserted.
- In latched mode INT1 stays asserted until ALL_INT_SRC is read:
  `clear_interrupts()` returns it. `read_wake_up_source()` reads WAKE_UP_SRC
  (which axis); the datasheet only states that ALL_INT_SRC releases the flags.

## Timing And Hardware Notes

- The datasheet gives no power-up or soft-reset time. `soft_reset` sets
  CTRL2.SOFT_RESET (with IF_ADD_INC kept set), then polls CTRL2 every millisecond
  until the bit clears, up to 10 times (`Error::ResetTimeout`).
- Output words are left-justified 16-bit. 14-bit data (all modes except
  Low-Power mode 1) is shifted right by 2, 12-bit data by 4, before multiplying
  by the Table 4 sensitivity (0.244 mg/digit at +-2 g, 14-bit).
- `read_acceleration` is a six-byte burst, which relies on CTRL2.IF_ADD_INC
  (set after reset).
- `trigger_single_conversion` starts one on-demand conversion; wait
  `LowPowerMode::single_conversion_time_us` before reading.

## Cancellation

The bus methods are async, so a caller can drop one partway, for example in a
`select` with a timeout. A dropped call does not stop work the sensor already
started:

| Method | Dropped after the first write |
|---|---|
| `soft_reset`, `init` | reset still runs; poll CTRL2 until SOFT_RESET reads 0 |
| `trigger_single_conversion` | conversion finishes and SLP_MODE_1 clears itself; wait `single_conversion_time_us` or poll `Status::data_ready` |
| `configure` | CTRL6 written, CTRL1 not; call `configure` again |
| `enable_wake_up_interrupt` | setup partly applied, INT1 may hold a stale flag; call it again |

The other methods are single transfers or a read followed by one write. The raw
escape hatches leave sequencing to the caller.
