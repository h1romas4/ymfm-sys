# ymfm-sys

[![Build](https://github.com/h1romas4/ymfm-sys/actions/workflows/build.yml/badge.svg?branch=v0.3.0)](https://github.com/h1romas4/ymfm-sys/actions/workflows/build.yml?query=branch%3Av0.3.0)
[![Crates.io](https://img.shields.io/crates/v/ymfm-sys.svg)](https://crates.io/crates/ymfm-sys)

Rust bindings to [ymfm](https://github.com/aaronsgiles/ymfm), by Aaron Giles-san
(BSD 3-Clause License), a portable C++ library for emulating Yamaha FM and related
sound chips.

This is not a complete raw binding to ymfm's C++ API; it is an adapter that
makes the relevant chip interfaces usable from Rust.

This crate exposes ymfm's per-chip interface through a small C++ shim and
[`cxx`](https://cxx.rs/). It is intended for emulator authors and other Rust
applications that need direct access to chip registers and native-rate audio
generation.

## Public API

The public API is under the [`ffi`] module:

| API | Purpose | Notes |
| --- | --- | --- |
| [`create_chip(chip_type: ChipType, clock: u32)`](ffi::create_chip) | Construct an opaque chip instance. | Optional interface callbacks are disabled. |
| [`create_chip_with_callbacks(chip_type: ChipType, clock: u32, callbacks: Box<InterfaceCallbacks>)`](ffi::create_chip_with_callbacks) | Construct an opaque chip instance with Rust callbacks. | Forwards the selected ymfm interface callbacks to the supplied receiver; see [Callbacks](#callbacks) below for details. |
| [`chip_type(&self)`](ffi::Chip::chip_type) | Identify the chip type. | `Ym2610B` is reported as `Ym2610`, matching ymfm's register routing. |
| [`channels(&self)`](ffi::Chip::channels) | Return the number of output channels per native sample. | Use this to size interleaved output buffers. |
| [`sample_rate(&self)`](ffi::Chip::sample_rate) | Return the chip's native output sample rate. | Depends on the input clock and, where supported, fidelity setting. |
| [`adpcm_b_memory(&self)`](ffi::Chip::adpcm_b_memory) | Return the ADPCM-B ROM/RAM selection. | YM2608 and Y8950 only; returns `Unsupported` on other chips. |
| [`write(&mut self, offset: u32, data: u8)`](ffi::Chip::write) and [`read(&self, offset: u32)`](ffi::Chip::read) | Access the chip's register and status ports directly. | Port layout is chip-specific and follows ymfm. |
| [`apply_delayed_mode_write(&mut self, data: u8)`](ffi::Chip::apply_delayed_mode_write) | Apply a host-scheduled OPM mode write. | Returns `false` for chips other than YM2151 and YM2164. |
| [`generate(&mut self, buffer: &mut [i32])`](ffi::Chip::generate) | Generate interleaved signed 32-bit samples at the chip's native rate. | Generates one sample at a time and advances timers and the internal clock for each sample. |
| [`reset(&mut self)`](ffi::Chip::reset) | Reset the emulated chip state. | Restores the chip to its post-power-on state. |
| [`save_state(&mut self)`](ffi::Chip::save_state) and [`restore_state(&mut self, data: &[u8])`](ffi::Chip::restore_state) | Serialize and restore the emulated state. | Use with the same chip type and input clock. |
| [`set_fidelity(&mut self, fidelity: Fidelity)`](ffi::Chip::set_fidelity) | Select the accuracy/speed tradeoff. | Applies to OPN-family chips that support ymfm's `opn_fidelity`; it is a no-op for other chip types. |
| [`set_instrument_data(&mut self, data: &[u8])`](ffi::Chip::set_instrument_data) | Replace the instrument data used by OPLL-family chips. | Requires exactly `0x90` bytes; returns `false` for unsupported chips or an invalid length. |

The supported chip types are [`Ym2149`](ffi::ChipType::Ym2149),
[`Ym2151`](ffi::ChipType::Ym2151), [`Ym2164`](ffi::ChipType::Ym2164),
[`Ym2203`](ffi::ChipType::Ym2203), [`Ym2413`](ffi::ChipType::Ym2413),
[`Ym2414`](ffi::ChipType::Ym2414), [`Ym2420`](ffi::ChipType::Ym2420),
[`Ym2423`](ffi::ChipType::Ym2423),
[`Ym2608`](ffi::ChipType::Ym2608), [`Ym2610`](ffi::ChipType::Ym2610),
[`Ym2610B`](ffi::ChipType::Ym2610B), [`Ym2612`](ffi::ChipType::Ym2612),
[`Ym3438`](ffi::ChipType::Ym3438), [`Ymf276`](ffi::ChipType::Ymf276),
[`Ym3526`](ffi::ChipType::Ym3526), [`Ym3533`](ffi::ChipType::Ym3533),
[`Y8950`](ffi::ChipType::Y8950), [`Ym3812`](ffi::ChipType::Ym3812),
[`Ymf262`](ffi::ChipType::Ymf262), [`Ymf281`](ffi::ChipType::Ymf281),
[`Ymf278B`](ffi::ChipType::Ymf278B), [`Ymf289B`](ffi::ChipType::Ymf289B),
[`Ymf288`](ffi::ChipType::Ymf288), [`Ym3806`](ffi::ChipType::Ym3806),
and [`Ds1001`](ffi::ChipType::Ds1001).

The ymfm `ssg_override` interface is not exposed. Replacing the built-in SSG
engine with a custom implementation would require a C++ callback interface and
is outside the scope of this binding.

## Example

```rust
use ymfm_sys::ffi::{self, ChipType};

let mut chip = ffi::create_chip(ChipType::Ym2612, 7_670_000);
let channels = chip.channels() as usize;
let mut samples = vec![0_i32; channels * 256];

// ymfm uses address/data ports. The exact register protocol depends on the
// selected chip.
chip.pin_mut().write(0, 0x22);
chip.pin_mut().write(1, 0x00);
chip.pin_mut().generate(&mut samples);
```

`generate` overwrites the supplied buffer. Its length must be a multiple of
`channels()`; the buffer is channel-interleaved. The returned sample rate is
available from `sample_rate()`.

Saved states are not versioned by ymfm and may not be compatible across
different ymfm versions, even for the same chip type and clock.

## Callbacks

Clients that need host-side behavior can use
`create_chip_with_callbacks`. Every callback in `InterfaceHandler` is optional.
`create_chip` uses the same handler with every callback set to `None`, which
provides the defaults shown below.

`generate()` produces one native output sample at a time. For each sample it
advances ymfm's audio and clock state together, then forwards any expired timer
bits returned by `advance_clock` to ymfm. This clock progression is required for
timer expiry, CSM key-on behavior, and BUSY state tracking; it is not a
separate user-controlled clocking step.

| Callback | Purpose | Default when omitted |
| --- | --- | --- |
| `advance_clock(clocks)` | Advance the host-side clock and return a bit mask of timers that expired during the interval. | Returns `0`. |
| `read_data(access, base, length)` | Read a block of external ROM/RAM data for the selected [`AccessClass`](ffi::AccessClass). | Returns a zero-filled buffer of `length` bytes. |
| `write_data(access, base, data)` | Write a block of external ROM/RAM data for the selected [`AccessClass`](ffi::AccessClass). | Does nothing. |
| `ymfm_external_read(access, offset)` | Return one byte when ymfm reads external chip memory or I/O during emulation, such as ADPCM or PCM data. | Returns `0`. |
| `ymfm_external_write(access, offset, data)` | Receive one byte when ymfm writes external chip memory or I/O during emulation, such as RAM or device-port output. | Does nothing. |
| `ymfm_is_busy()` | Report whether the emulated device is currently BUSY. | Returns `false`. |
| `ymfm_set_busy_end(clocks)` | Set or extend the BUSY period in chip clocks. | Does nothing. |
| `ymfm_set_timer(tnum, duration_in_clocks)` | Receive a timer number and its duration, allowing the host to schedule expiry. | Does nothing. |
| `ymfm_update_irq(asserted)` | Receive ymfm's IRQ assertion state. | Does nothing. |

The `ymfm_*` callbacks correspond directly to ymfm interface operations. The
other callbacks provide host-side data access and time progression used by the
shim when implementing those operations.

### ADPCM-B memory selection

YM2608 and Y8950 report ADPCM-B ROM/RAM selection to the optional
[`InterfaceCallbacks::with_adpcm_b_read`] and
[`InterfaceCallbacks::with_adpcm_b_write`] handlers. Each takes precedence
over the corresponding `ymfm_external_*` handler for these chips; other
accesses and omitted handlers continue to use the existing callbacks. The
selection reflects the register bit and does not enforce ROM write protection.

```rust
use ymfm_sys::{ffi, InterfaceCallbacks, InterfaceHandler};

let callbacks = InterfaceCallbacks::new(InterfaceHandler::default())
    .with_adpcm_b_read(|memory, _address| {
        if memory == ffi::AdpcmBMemory::Rom { 0x55 } else { 0xaa }
    })
    .with_adpcm_b_write(|memory, address, data| {
        // Route the write to the host's selected memory.
        println!("{memory:?} {address:#x}: {data:#x}");
    });
let chip = ffi::create_chip_with_callbacks(
    ffi::ChipType::Ym2608, 8_000_000, Box::new(callbacks),
);
assert!(chip.adpcm_b_memory() == ffi::AdpcmBMemory::Ram);
```

### Delayed OPM mode writes

For YM2151 and YM2164, [`InterfaceCallbacks::with_delayed_mode_write`]
provides the value and delay in master clocks (currently 8). The host schedules
and applies writes in event order; without a scheduler, writes are immediate.

```rust
use std::{cell::{Cell, RefCell}, rc::Rc};
use ymfm_sys::{ffi, InterfaceCallbacks, InterfaceHandler};

let clock = Rc::new(Cell::new(0_u64));
let pending = Rc::new(RefCell::new(Vec::new()));
let callbacks = InterfaceCallbacks::new(InterfaceHandler::default())
    .with_delayed_mode_write({
        let clock = Rc::clone(&clock);
        let pending = Rc::clone(&pending);
        move |value, delay| pending.borrow_mut().push((clock.get() + u64::from(delay), value))
    });
let mut chip = ffi::create_chip_with_callbacks(
    ffi::ChipType::Ym2151, 3_579_545, Box::new(callbacks),
);
chip.pin_mut().write(0, 0x14);
chip.pin_mut().write(1, 0x10);

// Simulate the host clock reaching the scheduled deadline.
let (deadline, value) = pending.borrow_mut().remove(0);
clock.set(deadline);
assert!(chip.pin_mut().apply_delayed_mode_write(value));
```

Apply writes after the callback returns. The host must discard pending writes on
reset and save or restore them with its clock and timers. `generate()` advances
in whole samples and cannot apply a write mid-sample; the example simulates host
time without generating audio.

## Building

The crate builds the bundled C++ implementation through `build.rs`, so a Rust
toolchain and a C++17-compatible compiler are required.

```sh
git clone --recurse-submodules https://github.com/h1romas4/ymfm-sys.git
cd ymfm-sys
```

```sh
cargo build
cargo test
cargo doc --open --no-deps
```

The `components/ymfm` directory contains the upstream ymfm source used by the
build. The C++ implementation is compiled as part of this crate and does not
need to be installed separately.

### wasm32-unknown-unknown

The bundled sysroot provides libc++ and a subset of libc for this target.
Install Clang and the Rust target, and configure the C++ flags for `cxx` and
other dependencies as well as this crate:

```sh
rustup target add wasm32-unknown-unknown
export YMFM_WASM_SYSROOT="$PWD/components/wasm32-unknown-unknown-libcxx"
export CC_SHELL_ESCAPED_FLAGS=1
export CXXFLAGS_wasm32_unknown_unknown="--sysroot=\"$YMFM_WASM_SYSROOT\" -D__OpenBSD__ -D__WASM32_UNKNOWN_UNKNOWN__"
cargo build --target wasm32-unknown-unknown --example buildall
```

For applications using this crate as a dependency, download the sysroot from
the [release](https://github.com/h1romas4/ymfm-sys/releases) matching the
`ymfm-sys` version. On Linux or macOS:

```sh
version=v0.7.0 # Replace with the tag matching your ymfm-sys version.
base="https://github.com/h1romas4/ymfm-sys/releases/download/$version"
name=wasm32-unknown-unknown-libcxx
curl -fLO "$base/$name.tar.gz"
curl -fLO "$base/$name.sha256"
grep "  $name.tar.gz$" "$name.sha256" | shasum -a 256 -c -
tar -xzf "$name.tar.gz"
export YMFM_WASM_SYSROOT="$PWD/$name"
export CC_SHELL_ESCAPED_FLAGS=1
export CXXFLAGS_wasm32_unknown_unknown="--sysroot=\"$YMFM_WASM_SYSROOT\" -D__OpenBSD__ -D__WASM32_UNKNOWN_UNKNOWN__"
cargo build --target wasm32-unknown-unknown
```

On Windows (PowerShell), using LLVM's Clang:

```powershell
$version = "v0.7.0" # Replace with the tag matching your ymfm-sys version.
$base = "https://github.com/h1romas4/ymfm-sys/releases/download/$version"
$name = "wasm32-unknown-unknown-libcxx"
Invoke-WebRequest "$base/$name.zip" -OutFile "$name.zip"
Invoke-WebRequest "$base/$name.sha256" -OutFile "$name.sha256"
$line = Get-Content "$name.sha256" | Where-Object { $_ -match "^[0-9a-f]{64}  $name\.zip$" }
if (-not $line -or (Get-FileHash "$name.zip" -Algorithm SHA256).Hash -ne $line.Substring(0, 64)) {
    throw "Sysroot archive checksum mismatch"
}
Expand-Archive "$name.zip" -DestinationPath .
$env:YMFM_WASM_SYSROOT = (Resolve-Path $name).Path.Replace('\', '/')
$env:CC_SHELL_ESCAPED_FLAGS = "1"
$env:CXXFLAGS_wasm32_unknown_unknown = "--sysroot=`"$env:YMFM_WASM_SYSROOT`" -D__OpenBSD__ -D__WASM32_UNKNOWN_UNKNOWN__"
cargo build --target wasm32-unknown-unknown
```

Install the `wasm32-unknown-unknown` Rust target and ensure `clang++` is on
`PATH` before building.

Releases include an experimental `wasm32-unknown-unknown-libcxx-atomics`
sysroot and checksummed archives. The build script selects it when Cargo reports
`atomics` or Rust flags explicitly enable `+atomics`, compiling this crate's
C/C++ with `-matomics -mbulk-memory`. Stable Rust may not report atomics enabled
by `target-cpu`.

Shared-memory builds require nightly Rust, a rebuilt standard library, and
compatible sysroots and flags for other C/C++ dependencies. AudioWorklet remains
untested; see the [sysroot README](https://github.com/h1romas4/ymfm-sys/blob/main/components/wasm32-unknown-unknown-libcxx-atomics/README.md).

The crate supplies global `malloc`, `aligned_alloc`, and `free` symbols for
this target; they must not be provided again by the application, and the Rust
global allocator must not call these symbols (which would recurse).

Since bare WebAssembly has no stderr or process, failed C++ assertions and fatal runtime
errors trap without printing a diagnostic. C++ exceptions are not enabled by
these build instructions.

The wasm smoke test can be linked and run with Node.js:

```sh
CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER="node tests/run_wasm.cjs" \
  cargo test --target wasm32-unknown-unknown --test wasm_runtime
```

CI also runs this test in release mode and executes the all-chip example on
Linux, Windows, and macOS using Clang.

#### externref example

[`wasm_externref.rs`](examples/wasm_externref.rs) demonstrates JavaScript
instance references using `wasm-bindgen` and Wasm `externref` (not a C ABI).
After setting the compiler flags above, build and run it with Node.js:

```sh
cargo install wasm-bindgen-cli --version 0.2.130 --locked
RUSTFLAGS="-C target-feature=+reference-types" \
  cargo build --release --target wasm32-unknown-unknown --example wasm_externref
wasm-bindgen --debug --target nodejs --out-dir target/wasm-externref \
  target/wasm32-unknown-unknown/release/examples/wasm_externref.wasm
node examples/wasm_externref.cjs target/wasm-externref/wasm_externref.js
```

See [`wasm_externref.cjs`](examples/wasm_externref.cjs) for usage and error
handling. Call `ymfm_destroy` to release each instance. Generated audio resides
in Wasm memory until the next generation or destruction of that instance;
recreate JavaScript typed-array views after memory growth. `--debug` exposes
the raw Wasm exports for the example's reference-type check.

### wasm32-wasip1

Install the Rust target and the [WASI SDK](https://github.com/WebAssembly/wasi-sdk/releases),
then configure the target-specific C++ compiler, compiler flags, and linker:

```sh
rustup target add wasm32-wasip1
export WASI_SDK=/path/to/wasi_sdk
export CXX_wasm32_wasip1="$WASI_SDK/bin/clang++"
export CXXFLAGS_wasm32_wasip1="--target=wasm32-wasip1 --sysroot=$WASI_SDK/share/wasi-sysroot -fno-exceptions"
export CARGO_TARGET_WASM32_WASIP1_LINKER="$WASI_SDK/bin/clang"
export CARGO_TARGET_WASM32_WASIP1_RUSTFLAGS="-C link-arg=--sysroot=$WASI_SDK/share/wasi-sysroot -C link-arg=-lc++ -C link-arg=-lc++abi"
```

Build with:

```sh
cargo build --target wasm32-wasip1
```

### Unsupported targets

- `wasm32-wasip2` (Component Model support is not available yet)

## Upstream

The bundled ymfm source is pinned to commit
[`de0929ffd7f12cd46a810305471a91128c72f8bb`](https://github.com/aaronsgiles/ymfm/commit/de0929ffd7f12cd46a810305471a91128c72f8bb).

## License

BSD 3-Clause License.
