# ull-max30101

`no_std` Rust driver for the Maxim MAX30101 pulse oximeter and heart-rate
sensor using `embedded-hal-async` 1.0 I2C traits. It targets the MikroE Heart rate 4
click as well as bare modules. The driver reads raw LED samples; it does not
include an HR or SpO2 algorithm.

The address is fixed at `0x57` (the device has no address pins). Written
against datasheet 19-8453 Rev 2, 9/18.

## Features

- PART_ID check (`0x15`) and reset with a bounded poll of the RESET bit
- Typed mode (HR, SpO2, multi-LED with validated slots), ADC range, sample
  rate, pulse width, LED amplitudes and FIFO config, checked against the
  datasheet's allowed rate and pulse-width combinations
- The driver stores the FIFO layout `configure` set, so `read_fifo` always
  decodes with the right channel count and resolution
- Interrupt enable and status for A_FULL, PPG_RDY, ALC_OVF, PWR_RDY and
  DIE_TEMP_RDY
- Wrap-aware FIFO fill level, FIFO clear, and FIFO reads into a caller
  buffer as typed samples, with the count of samples lost to overflow (no
  allocation)
- Shutdown and wake
- Die temperature in 1/16 degC steps
- Raw register read/write
- `no_std`, async, optional `defmt`

## Installation

```toml
[dependencies]
ull-max30101 = "0.1.0"
```

## Usage

```rust,no_run
use embedded_hal_async::delay::DelayNs;
use embedded_hal_async::i2c::I2c;
use ull_max30101::{Config, FifoRead, Max30101, Sample};

async fn read<I2C, D>(i2c: I2C, delay: &mut D) -> ull_max30101::Result<FifoRead, I2C::Error>
where
    I2C: I2c,
    D: DelayNs,
{
    let mut sensor = Max30101::new(i2c);
    sensor.init(delay).await?;
    // Default: SpO2 mode, red and IR, 100 sps, 18-bit, average of 4.
    sensor.configure(&Config::default()).await?;
    delay.delay_ms(500).await;
    let mut samples = [Sample::default(); 32];
    sensor.read_fifo(&mut samples).await
}
```

For a blocking HAL bus, wrap it with `embassy_embedded_hal::adapter::BlockingAsync`
and drive calls with `embassy_futures::block_on`.

## Optional Features

```toml
ull-max30101 = { version = "0.1.0", features = ["defmt"] }
```

- `defmt`: derives `defmt::Format` for public data and error types.

## Hardware And Timing Notes

- Supplies (p. 2): VDD 1.7 V to 2.0 V (1.8 V typical) for the core. VLED+
  3.1 V to 5.0 V for red and IR; 4.5 V to 5.5 V if the green LED is used.
  INT is open-drain and active low, so it needs a pull-up. Check the supply
  and I2C levels of your board (for example the MikroE Heart rate 4 click)
  before wiring.
- The datasheet gives no reset time. `reset` sets MODE.RESET and polls it
  every millisecond, up to 10 times (`Error::ResetTimeout`). Reset leaves
  MODE at `000`, which the datasheet marks "do not use", until `configure`;
  `read_fifo` returns `Error::NotConfigured` until then.
- `configure` writes FIFO config, SpO2 config, LED amplitudes, the slots
  (multi-LED only), clears the FIFO pointers and finally writes MODE, which
  also leaves shutdown. It is the only way to change mode, since the mode
  sets the FIFO layout; raw register writes bypass the stored layout. A
  sample rate that the device would silently lower for the chosen pulse
  width and LED count is rejected with `Error::InvalidConfig` (Table 12 for
  one LED, Table 11 for two; for three multi-LED slots, the datasheet has no
  table and the driver checks Table 11 at twice the rate, a conservative
  bound).
- FIFO: 32 samples, 3 bytes per active channel, data left-justified in
  bits 17:0. `read_fifo` returns right-justified ADC codes, `0..2^bits` for
  15 to 18 bits. `read_fifo` reads the samples waiting when it reads the
  pointers, in transfers of at most 48 bytes of whole samples (FIFO_DATA does
  not auto-increment its address, and the read pointer advances per sample).
  It also returns OVF_COUNTER as `FifoRead::lost`; the device resets that
  counter once the read pointer moves, so it is reported nowhere else.
- `OVF_COUNTER` (saturating at 31) only increments when a new sample arrives
  while the FIFO is already full (32 unread samples), whether rollover is
  enabled or disabled. Whenever `overflow_count > 0`, `FifoStatus::available`
  reports 32 samples (even when rollover advances `write_pointer` past
  `read_pointer`). When `overflow_count == 0`, equal read and write pointers
  mean either empty or an exactly full FIFO of 32 samples with nothing lost
  yet, which reads as empty; `AlmostFull` therefore accepts 17 to 31 unread
  samples, not 32.
- Reading the interrupt status registers clears the flags. `interrupt_status`
  returns them once; keep the value. Reading FIFO_DATA also clears **all**
  flags, not only PPG_RDY (p. 14), so call `interrupt_status` before
  `read_fifo`.
- `read_die_temperature` clears any stale `DIE_TEMP_RDY` flag in interrupt
  status 2, triggers a conversion (29 ms typical) and polls `DIE_TEMP_RDY`
  every 5 ms for up to 100 ms (`Error::TemperatureTimeout`). On hardware,
  TEMP_EN reads back 0 right after it is written, so it cannot signal
  completion, and `DIE_TEMP_RDY` only sets while `DIE_TEMP_RDY_EN` is on. If
  `DIE_TEMP_RDY_EN` is not already set, the driver enables it for the
  conversion and restores interrupt enable 2 afterwards. Each status register
  clears only its own flags (checked on hardware), so a pending A_FULL or
  PPG_RDY in status 1 is not lost.
- LED current is about 0.2 mA per step, 51.0 mA typical at `0xFF` (Table 8),
  and varies strongly between parts. The green LED exists on the MAX30101
  only and is driven by both LED3_PA and LED4_PA (Table 9); the driver writes
  the green amplitude to both.

## Cancellation

The bus methods are async, so a caller can drop one partway, for example in a
`select` with a timeout. A dropped call does not stop work the sensor already
started:

| Method | Dropped after the first write |
|---|---|
| `reset` | reset still runs, stored layout cleared; poll MODE until RESET reads 0, then `configure` |
| `init` | as `reset`; after the reset, call `init` again |
| `configure` | configuration partial, stored layout cleared, sensor may already be running; call `configure` again |
| `read_fifo` | sensor keeps sampling; samples already read are gone; check `fifo_status` |
| `read_die_temperature` | conversion finishes, result lost, `DIE_TEMP_RDY_EN` may stay enabled; wait 100 ms, read interrupt status 2, restore interrupt enable 2 |

The other methods are single transfers or a read followed by one write. The raw
escape hatches leave sequencing to the caller.
