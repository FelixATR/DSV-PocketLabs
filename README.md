# DSV-PocketLabs

A clean-sheet, modern Linux-friendly rewrite of the DreamSourceLab instrument software stack—built with a **Rust backend** and a responsive **browser Web UI**—specifically targeting DreamSourceLab's USB-C / USB 3.0 pocket lab pair: the **DSLogic U3Pro16** and **DSCope U3P100**.

> **Status:** Early setup / Pre-Alpha — repository initialized, upstream references pulled, architecture finalized. Hardware driver & UI implementation coming next.

## Why This Project Exists

DreamSourceLab's official **DSView** software (`DreamSourceLab/DSView`, last updated November 2024) bundles older forked libraries (`libsigrok4DSL`, `libsigrokdecode4DSL`) and legacy Qt build targets that regularly break on modern Linux distributions (such as Ubuntu 26.04 LTS).

**DSV-PocketLabs** replaces that legacy stack with a minimal, maintainable design:
- **Zero Linux GUI toolkit rot:** Served locally from a Rust backend directly to any modern browser (or installable as a PWA window)—adapting cleanly to laptops, desktop monitors, ultrawides, and tablets.
- **Rolling upstream protocol decoders:** Integrates with upstream `sigrokproject/libsigrokdecode` (Python decoders) rather than maintaining a frozen fork.
- **Focused hardware support:** Clean native Rust USB 3.0 + USB 2.0 driver scoped specifically to the **DSLogic U3Pro16** and **DSCope U3P100** instead of carrying legacy FX2 hardware quirks.

---

## Planned Supported Devices (v1)

Both target devices support **USB 3.0 (SuperSpeed)** and automatic **USB 2.0 (HighSpeed) fallback** using the same FPGA bitstreams (`DSLogicU3Pro16.bin` and `DSCopeU3P100.bin`).

| Device | Category | USB VID:PID | Interface | Key Capabilities |
| :--- | :--- | :--- | :--- | :--- |
| **DSLogic U3Pro16** | 16-ch Logic Analyzer | `2A0E:002A` | USB 3.0 / USB 2.0 fallback | **Buffer mode (2 Gbit):** 500 MHz × 16 ch, 1 GHz × 8 ch (both USB 3.0 & 2.0)<br>**Stream mode (USB 3.0):** up to 125 MHz × 16 ch / 1 GHz × 3 ch<br>**Stream mode (USB 2.0):** up to 20 MHz × 16 ch / 100 MHz × 3 ch |
| **DSCope U3P100** | 2-ch Digital Oscilloscope | `2A0E:002B` | USB 3.0 / USB 2.0 fallback | 100 MHz analog bandwidth, up to 1 GSa/s DSO mode, 2 Gbit capture memory, continuous analog mode (lower frame refresh throughput on USB 2.0) |

---

## DreamSourceLab Devices NOT Supported in This Version

For clarity, the following DreamSourceLab devices listed in `DreamSourceLab/DSView` (`libsigrok4DSL/hardware/DSL/dsl.h`) are **not supported** in this version of `DSV-PocketLabs`:

### Logic Analyzers (`DSLogic` family)

| Device | USB VID:PID | Notes |
| :--- | :--- | :--- |
| **DSLogic** | `2A0E:0001` | Legacy USB 2.0 / FX2 model |
| **DSLogic Pro** | `2A0E:0003` | Legacy USB 2.0 / FX2 model |
| **DSLogic Plus** | `2A0E:0020`, `2A0E:0030`, `2A0E:0034` | USB 2.0 / FX2 & PGL12 revisions |
| **DSLogic Basic** | `2A0E:0021` | Legacy USB 2.0 / FX2 model |
| **DSLogic U2Basic** | `2A0E:0029`, `2A0E:0031`, `2A0E:0035` | USB 2.0 / PGL12 revisions |
| **DSLogic U2Pro16** | `2A0E:002D` | USB 2.0 model |
| **DSLogic U3Pro32** | `2A0E:002C` | USB 3.0 32-channel sibling (architecturally close, out of scope for v1) |

### Oscilloscopes (`DSCope` family)

| Device | USB VID:PID | Notes |
| :--- | :--- | :--- |
| **DSCope** | `2A0E:0002` | Legacy USB 2.0 / FX2 model |
| **DSCope20** | `2A0E:0004` | Legacy USB 2.0 / FX2 model |
| **DSCope B20** | `2A0E:0022` | Legacy USB 2.0 model |
| **DSCope C20** | `2A0E:0023`, `2A0E:0025` | Legacy USB 2.0 model |
| **DSCope C20P** | `2A0E:0024` | Legacy USB 2.0 model |
| **DSCope U2B20** | `2A0E:0026` | USB 2.0 model |
| **DSCope U2P20** | `2A0E:0027` | USB 2.0 model |
| **DSCope U2B100** | `2A0E:0028` | USB 2.0 model |

---

## Architecture (Planned)

- **`backend/` (Rust):**
  - **USB & FPGA driver (`nusb`):** Native Rust async USB 3.0/2.0 transfers, device discovery, FPGA `.bin` bitstream upload, and hardware register/trigger control.
  - **Capture & DSP engine:** Keeps full raw captures in Rust memory, performs hardware calibration/zeroing, FFT/measurements, and min/max viewport decimation.
  - **Protocol decoder bridge:** Feeds captures into upstream `sigrokproject/libsigrokdecode` Python decoders (SPI, I2C, UART, CAN, etc.).
  - **Local server:** Serves the built Web UI over HTTP and streams decimated waveform frames + decoded annotations over binary WebSockets.
- **`frontend/` (TypeScript + React + Canvas/WebGL2):**
  - Responsive, multi-screen waveform UI with smooth pan/zoom, triggers, cursors, measurements, and protocol decoder overlays.

---

## Project Roadmap

- [x] Select architecture (Rust backend + Browser Web UI) and pull upstream reference repos (`DSView`, `libsigrokdecode`)
- [x] Initialize public repository and document device support scope
- [ ] Set up Rust & Node/TypeScript toolchains and Linux `udev` rules for `2A0E:002A` & `2A0E:002B`
- [ ] Implement USB discovery, link-speed detection, and FPGA bitstream upload
- [ ] Implement capture engine & hardware verification for **DSLogic U3Pro16** and **DSCope U3P100**
- [ ] Build responsive Web UI waveform viewer with binary WebSocket streaming
- [ ] Integrate upstream `sigrokproject/libsigrokdecode` Python protocol decoders

---

## License & Attribution

- This project is licensed under the **GNU General Public License v3.0** (see [LICENSE](LICENSE)).
- Hardware protocol reference and FPGA bitstream definitions originate from [DreamSourceLab/DSView](https://github.com/DreamSourceLab/DSView) (GPLv3; `DSView/res` resources carry DreamSourceLab's MIT notice).
- Protocol decoding integrates with upstream [sigrokproject/libsigrokdecode](https://github.com/sigrokproject/libsigrokdecode) (GPLv3).
