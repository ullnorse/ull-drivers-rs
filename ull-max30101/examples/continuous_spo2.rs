//! HAL-agnostic compile-checked continuous SpO2 FIFO streaming example.

use embedded_hal_async::delay::DelayNs;
use embedded_hal_async::i2c::I2c;
use ull_max30101::{
    AdcRange, Config, FifoConfig, InterruptEnable, LedAmplitudes, Max30101, Mode, PulseWidth,
    Sample, SampleRate, Spo2Config,
};

/// Configures SpO2 mode (red and IR) and drains the FIFO once the A_FULL
/// interrupt fires. Each batch of raw samples goes to `handle` with the number
/// of samples the device dropped before it (non-zero means a gap in the
/// signal). No HR or SpO2 algorithm runs.
///
/// Wire the sensor's INT pin (open-drain, active low) to a GPIO and run the
/// loop body when it goes low, or poll `fifo_status().await?.available()` instead.
#[allow(dead_code)]
async fn stream_spo2<I2C, D>(
    i2c: I2C,
    delay: &mut D,
    mut handle: impl FnMut(&[Sample], u8),
) -> ull_max30101::Result<(), I2C::Error>
where
    I2C: I2c,
    D: DelayNs,
{
    let mut sensor = Max30101::new(i2c);
    sensor.init(delay).await?;

    let config = Config {
        mode: Mode::Spo2,
        spo2: Spo2Config {
            adc_range: AdcRange::Na4096,
            sample_rate: SampleRate::Hz100,
            pulse_width: PulseWidth::Us411,
        },
        // 6.2 mA typical on both LEDs; raise until the signal is not clipped.
        leds: LedAmplitudes {
            red: 0x1F,
            ir: 0x1F,
            green: 0,
        },
        // Average 4 samples, so 25 FIFO samples per second; A_FULL fires at
        // 17 unread samples.
        fifo: FifoConfig::default(),
    };
    sensor.configure(&config).await?;
    sensor
        .set_interrupt_enable(InterruptEnable {
            a_full: true,
            ..InterruptEnable::default()
        })
        .await?;

    let mut buffer = [Sample::default(); 32];
    loop {
        // Read the status before the FIFO: both reads clear every flag and
        // release INT.
        if sensor.interrupt_status().await?.a_full {
            let read = sensor.read_fifo(&mut buffer).await?;
            handle(&buffer[..read.samples], read.lost);
        }
        delay.delay_ms(100).await;
    }
}

fn main() {}
