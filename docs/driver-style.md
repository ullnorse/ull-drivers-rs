# Driver Style

This is the house style for `ull-*` embedded-hal drivers. Drivers use these
patterns unless a device has a concrete reason to differ.

The goal is consistency, not framework code. Each driver stays easy to read,
easy to use on hardware, and small enough to understand without a shared
abstraction layer getting in the way.

## Crate Shape

Each device family gets one crate at the repository root, `ull-device/`.

```text
ull-device/
├── Cargo.toml
├── LICENSE
├── README.md
├── examples/
├── src/
│   ├── lib.rs
│   ├── types.rs
│   ├── tests.rs
│   └── driver/
│       ├── mod.rs
│       └── io.rs
└── tests/
    └── public_api.rs
```

The standard layout is:

- `lib.rs`: `#![no_std]`, `#![cfg_attr(docsrs, feature(doc_cfg))]`, crate docs, module declarations, and public re-exports only.
- `types.rs`: public value types, config types, address types, error types, and pure conversion helpers.
- `driver/mod.rs`: main driver type, typestate markers, command constants, and private shared helpers.
- `driver/io.rs`: the bus methods, using `embedded-hal-async` traits.
- `framebuffer.rs` (when needed): standalone caller-backed pixel buffer for larger displays.
- `src/tests.rs`: crate-internal behavior tests.
- `tests/public_api.rs`: external public API smoke tests.
- `examples/`: small hardware-oriented examples.

Shared crates, macro frameworks, and common traits are avoided until multiple
drivers prove they need exactly the same code.

## Public API Shape

The main driver type owns the bus or device interface.

```rust
pub struct Device<BUS, MODE = DefaultMode> {
    bus: BUS,
    address: u8,
    _mode: core::marker::PhantomData<MODE>,
}
```

Field names match the transport when that improves readability, such as `i2c`
for an I2C-only driver or `spi` for an SPI-only driver. Generic names like
`interface` are reserved for drivers that really support multiple transport
kinds.

I2C drivers expose these basics when applicable:

```rust
impl<BUS> Device<BUS> {
    pub const fn new(bus: BUS) -> Self;
    pub const fn with_address(bus: BUS, address: Address) -> Self;
}

impl<BUS, MODE> Device<BUS, MODE> {
    pub const fn address(&self) -> u8;
    pub fn release(self) -> BUS;
}
```

`new` creates the default practical configuration. `with_address` selects a
typed address. `release`, not `destroy`, is the standard way to return owned
peripherals.

Operations usually take `&mut self`. Methods consume and return `self` only for
real state transitions, especially typestate transitions.

### SPI Displays And Framebuffers

SPI display controllers typically own an `SpiDevice` (which manages chip
select), GPIO pins (`OutputPin` for D/C and reset, `InputPin` for BUSY where
present), and a `DelayNs` provider:

```rust
impl<SPI, DC, RST, DELAY> Display<SPI, DC, RST, DELAY> {
    pub const fn new(spi: SPI, dc: DC, rst: RST, delay: DELAY) -> Self;
    pub const fn with_config(spi: SPI, dc: DC, rst: RST, delay: DELAY, config: Config) -> Self;
    pub const fn config(&self) -> Config;
    pub fn release(self) -> (SPI, DC, RST, DELAY);
}
```

- `with_config` overrides power-up or timeout defaults; `config(&self) -> Config`
  returns the active configuration, including runtime mutations such as
  orientation or contrast changes.
- `release(self)` returns a tuple of all owned peripherals in constructor order.
- GPIO failures map to `Error::Pin(Pin)`, where `Pin` is a `#[non_exhaustive]`
  enum naming the failing line (`DataCommand`, `Reset`, `Busy`, `Backlight`),
  avoiding multi-parameter generic pin error types on the main `Result`.
- Larger displays (such as RGB565 TFTs or e-paper panels) keep pixel memory out
  of the driver struct in a standalone `Framebuffer<'a>` wrapping a caller-owned
  slice or array. `Framebuffer<'a>` is always available without optional Cargo
  features, implements a concise manual `Debug` (never dumping kilobytes of
  pixels), and gains `embedded-graphics-core` `DrawTarget` behind `features = ["graphics"]`.

## Address Types

I2C devices use a typed address wrapper.

```rust
pub struct Address(u8);

impl Address {
    pub const DEFAULT: Self = Self(0x00);
    pub const ALTERNATE: Self = Self(0x00);

    pub const fn custom(address: u8) -> Option<Self>;
    pub const fn as_u8(self) -> u8;
}
```

`custom` only accepts supported addresses. `Default` is implemented as
`Address::DEFAULT`.

## Errors

`Bus` is the transport error variant for all drivers, even I2C-only drivers.
This keeps I2C, SPI, and future transports consistent.

```rust
pub type Result<T, E> = core::result::Result<T, Error<E>>;

#[non_exhaustive]
pub enum Error<BusError> {
    Bus(BusError),
    DeviceSpecific,
}
```

- `Error` and extensible public enums (`Pin`, `InitError`, `DataWord`, …) are
  marked `#[non_exhaustive]` so new variants can be added without breaking
  downstream matches.
- Separate error types (`InitError`) are used only when another fallible
  resource is passed to a single helper rather than owned by the driver.
- Public errors implement `core::fmt::Display` and `core::error::Error` with
  `where BusError: core::error::Error + 'static`, returning `Some(error)` from
  `source()` for `Error::Bus(error)`.
- `Copy + Eq` public value and error types also derive `Hash`.
- `defmt::Format` derives are gated with `#[cfg_attr(feature = "defmt", derive(defmt::Format))]`.
- Every fallible `pub fn` or `pub async fn` documents its failure modes in an
  `# Errors` rustdoc section (enforced with `-D clippy::missing_errors_doc`).

## Async Only

Drivers are async only: bus methods use the `embedded-hal-async` traits and
have plain names, with no `_async` suffix and no `async` feature.

```rust
pub async fn init(&mut self) -> Result<(), BUS::Error>;
```

There is no blocking mirror. Code with a blocking bus wraps it in
`embassy_embedded_hal::adapter::BlockingAsync` and runs the call with a
`block_on` executor such as `embassy_futures::block_on`.

Pin-only operations without an async trait (`OutputPin` for chip select, reset
or data/command lines; `InputPin` for BUSY polling) keep the `embedded-hal`
traits.

Protocol logic (command encoding, CRC, parsing, unit conversion) stays in pure
functions in `types.rs`, so most tests need no executor.

## Cancellation

A caller can drop any async method partway, for example in a `select` with a
timeout. Dropping the future does not stop work the device already started.

Every public method that starts device work outliving a dropped call (a
conversion, reset, heater pulse, refresh or erase) has a `# Cancellation`
section in its docs that states:

- what keeps running on the device and whether a result is lost
- what the caller must do before the next command: wait a stated time, poll a
  status bit, or reset

The crate README has a `Cancellation` table with one row per such method.
Methods that are a single bus transfer and raw escape hatches need no section:
what happens to an interrupted transfer is the HAL's concern, and escape
hatches leave sequencing to the caller.

Statements about device behavior come from the datasheet or a hardware check,
never from guesses. Where the datasheet is silent, the docs give the
conservative rule (wait the full operation time) instead.

## Typestate And `StateChangeError`

Typestate is used when it prevents real invalid device behavior:

- acquisition modes that accept different commands
- raw vs buffered display modes
- scroll-active states that must block RAM writes

Typestate is not used just to make the API look clever. If a normal method with
a runtime argument is clearer and safe enough, the normal method is used.

Typestate marker names are public when users see them in return types.
Zero-sized markers derive `Debug`, `Copy`, `Clone`, `Eq`, `PartialEq`, `Hash`,
and `Default`, plus `#[cfg_attr(feature = "defmt", derive(defmt::Format))]`.

When a typestate transition consumes `self` and performs fallible bus I/O, it
returns `Result<NextDriver, StateChangeError<CurrentDriver, BusError>>` rather
than discarding the driver on a transient bus error. `StateChangeError` exposes
`driver(&self)`, `error(&self)`, and `into_parts(self) -> (DRIVER, Error<BusError>)`
so callers can recover both the peripheral and the error.

## Raw Escape Hatches

Drivers preserve practical lower-level control.

Good examples:

- raw command writes for displays
- raw sensor words before unit conversion
- status-register access
- fixed-point conversion paths for targets without floating-point support

Drivers do not model the whole datasheet up front. They start with the main path
plus the escape hatches that are useful for real hardware work.

## Tests And Examples

Bus tests use `embedded-hal-mock` (`eh1` with `embedded-hal-async`) and
`embassy_futures::block_on`, both as dev-dependencies; crates do not carry their
own mock buses. Each test lists the exact bus transactions and delays it
expects (`CheckedDelay` where the timing is part of the behavior, `NoopDelay`
otherwise) and calls `.done()` on every mock, so a missing or extra transfer
fails the test. Bus errors are injected with `Transaction::with_error` (or a
minimal failing-bus stub where `embedded-hal-mock` panics on `transaction`).
Unit tests also verify `Send` propagation (`driver_is_send`) and `defmt::Format`
bounds under `#[cfg(feature = "defmt")]`.

Every driver has a `tests/public_api.rs` smoke test that uses the crate as an
external user would. It covers:

- construction with default or alternate address / config
- one normal bus flow
- `release()` returning the bus or peripheral tuple
- one important typestate or raw escape hatch when present

Examples are short and hardware-shaped. They show one complete task rather than
exhaustive API demonstrations.

## Documentation And `docs.rs`

Each crate enables feature badges on `docs.rs` by putting
`#![cfg_attr(docsrs, feature(doc_cfg))]` in `src/lib.rs` and setting:

```toml
[package.metadata.docs.rs]
all-features = true
rustdoc-args = ["--cfg", "docsrs"]
```

Workspace lints enforce `missing_docs` and `missing_debug_implementations`, and
every crate carries at least one runnable doctest on a pure helper or buffer
type alongside its `no_run` bus example.

Each crate README states:

- what device family the crate targets
- transport and embedded-hal version
- installation from crates.io and the simple usage path
- optional features (`defmt`, `graphics`)
- hardware or timing caveats that affect real use
- the `Cancellation` table, when any method has one

Workspace docs describe policy and style. Crate docs describe the driver a user
has in front of them.
