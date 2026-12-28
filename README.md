# DSV-PocketLabs

A clean-sheet, modern Linux-friendly rewrite of the DreamSourceLab instrument software stack—built with a **Rust backend** and a responsive **browser Web UI**—specifically targeting DreamSourceLab's USB-C / USB 3.0 pocket lab pair: the **DSLogic U3Pro16** and **DSCope U3P100**.

> **Status:** Milestones 1–4 & Android USB-C OTG Complete — Both physical instruments (**DSCope U3P100** and **DSLogic U3Pro16**) are bench-verified on **Linux (Ubuntu 26.04 LTS)** and **Android USB-C OTG (USB 3.0 SuperSpeed, no root)** through our shared pure-Rust `nusb` drivers, responsive Web UI with benchtop rotary Control Pads, live Log/Lin FFT spectrum analyzer, `.vcd`/`.csv`/`.sr` exports, and upstream `sigrokproject/libsigrokdecode` protocol decoders.

## Screenshots

| DSLogic U3Pro16 (USB 3.0 OTG + Logic Control Pad + Live PWM Decode) | DSCope U3P100 (USB 3.0 OTG + Portrait Scope Pad) |
| :---: | :---: |
| ![DSLogic U3Pro16 live on Android USB-C OTG](docs/images/android-dslogic-landscape.png) | <img src="docs/images/android-dscope-portrait.png" alt="DSCope U3P100 live on Android USB-C OTG" width="230" /> |

![Simultaneous dual-device Split Top/Bottom fullscreen view](docs/images/split-dual-device.png)

## Why This Project Exists

DreamSourceLab's official **DSView** software (`DreamSourceLab/DSView`, last updated November 2024) bundles older forked libraries (`libsigrok4DSL`, `libsigrokdecode4DSL`) and legacy Qt build targets that regularly break on modern Linux distributions (such as Ubuntu 26.04 LTS).

**DSV-PocketLabs** replaces that legacy stack with a minimal, maintainable design:
- **Zero Linux GUI toolkit rot:** Served locally from a Rust backend directly to any modern browser (or installable as a PWA window)—adapting cleanly to laptops, desktop monitors, ultrawides, and tablets.
- **Rolling upstream protocol decoders:** Integrates with upstream `sigrokproject/libsigrokdecode` (Python decoders) rather than maintaining a frozen fork.
- **Focused hardware support:** Clean native Rust USB 3.0 + USB 2.0 driver scoped specifically to the **DSLogic U3Pro16** and **DSCope U3P100** instead of carrying legacy FX2 hardware quirks.

---

## Planned Supported Devices (v1)

Both target devices support **USB 3.0 (SuperSpeed)** and automatic **USB 2.0 (HighSpeed) fallback** using the same FPGA bitstreams (`DSLogicU3Pro16.bin` and `DSCopeU3P100.bin`).

<img src="docs/images/hardware-pair.jpg" alt="DreamSourceLab DSLogic U3Pro16 and DSCope U3P100 hardware pair" width="340" />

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
  - **Multi-device session manager:** Runs independent async sessions per connected device (`DSLogic U3Pro16`, `DSCope U3P100`, and built-in demo/mock devices) so both instruments can run simultaneously without blocking each other.
  - **USB & FPGA driver (`nusb`):** Native Rust async USB 3.0/2.0 transfers, device discovery, FPGA `.bin` bitstream upload (loaded from a local firmware cache rather than committed to git), and hardware register/trigger control.
  - **Capture & DSP engine:** Keeps full raw captures in Rust memory, performs hardware calibration/zeroing, FFT/measurements, and min/max viewport decimation.
  - **Protocol decoder bridge:** Feeds captures into upstream `sigrokproject/libsigrokdecode` Python decoders (SPI, I2C, UART, CAN, etc.).
  - **Local server:** Serves the built Web UI over HTTP and streams decimated waveform frames + decoded annotations over binary WebSockets.
- **`frontend/` (TypeScript + React + Canvas/WebGL2):**
  - Responsive, multi-screen workspace supporting **simultaneous dual-device views** with instant switching between **Tabs**, **Split Left / Right**, and **Split Top / Bottom** layouts (plus multi-window support across monitors).
  - Benchtop-style collapsible **Control Pad** per pane with tactile rotary encoders (Timebase, Zoom, V/div, Trigger Level, Sample Rate, Lane Height, Vth), a 4-way navigation D-pad (horizontal pan + vertical channel offset / lane scroll), and adjustable trace width.
  - Smooth pan/zoom, hardware triggers, cursors, measurements, and protocol decoder overlays.

---

## Documentation

- **[INSTALL.md](INSTALL.md)** — Full installation guide for Ubuntu/Debian (`apt`), Arch (`pacman`), Fedora (`dnf`), openSUSE (`zypper`), Alpine (`apk`), Nix, and generic `rustup` + `nvm` setups.
- **[FIRST_USE_TESTING.md](FIRST_USE_TESTING.md)** — Step-by-step first-use hardware checkout for the `DSCope U3P100` and `DSLogic U3Pro16` (with expandable beginner guides on probes, grounding, coupling, and `Vth`).
- **[UI_GUIDE.md](UI_GUIDE.md)** — Complete oscilloscope & logic analyzer UI reference covering the benchtop rotary Control Pads, live FFT spectrum view, sigrok protocol decoders, and exports (with expandable units & fundamentals breakdowns).
- **[ANDROID.md](ANDROID.md)** — Android USB-C OTG app install guide (via GitHub Actions `.apk` builds) and F-Droid submission setup.

## Quick Start & Installation

For full installation instructions across **Ubuntu/Debian (`apt`)**, **Arch (`pacman`)**, **Fedora (`dnf`)**, **openSUSE (`zypper`)**, **Alpine (`apk`)**, **Nix**, and generic **`rustup` + `nvm`** setups, see **[INSTALL.md](INSTALL.md)**.

Quick start on Ubuntu 26.04 LTS:

```bash
sudo apt update && sudo apt install -y build-essential rustc cargo nodejs npm python3 git curl
./scripts/fetch-firmware.sh
./scripts/fetch-decoders.sh
sudo cp udev/60-dsv-pocketlabs.rules /etc/udev/rules.d/
sudo udevadm control --reload-rules && sudo udevadm trigger
./scripts/run.sh
```

Then open `http://localhost:8765` (or `http://<your-host-ip>:8765` from another device on your LAN). To pull rolling upstream sigrok decoder updates anytime, run `./scripts/fetch-decoders.sh --update`.

---

## Project Roadmap

- [x] Select architecture (Rust backend + Browser Web UI) and pull upstream reference repos (`DSView`, `libsigrokdecode`)
- [x] Initialize public repository and document device support scope
- [x] Set up Rust & Node/TypeScript toolchains and local SHA-256-verified firmware cache
- [x] Milestone 1: Scaffold Rust multi-device backend (with `UsbTransport` abstraction, live USB 3.0/2.0 scanner, and built-in Demo U3Pro16 & U3P100) + responsive Web UI (Tabs, Split L/R, Split T/B, Fullscreen & Focus mode)
- [x] Milestone 2: Implement & bench-verify full USB 3.0/2.0 FPGA upload, register/ADC control, and capture drivers for **DSLogic U3Pro16** and **DSCope U3P100** *(both physical devices verified simultaneously on Ubuntu 26.04 LTS)*
- [x] Milestone 3: Integrate upstream `sigrokproject/libsigrokdecode` Python protocol decoders (68 logic decoders including SPI, I²C, UART, CAN, PWM, I²S, JTAG, SWD) with live protocol annotation rendering in the Web UI
- [x] Milestone 4: Capture export/save (`.vcd`, `.csv`, and PulseView-compatible `.sr` archives), live Log/Lin FFT spectrum view for DSCope U3P100, and expanded automated backend test suite (23 unit & HTTP integration tests)
- [x] Android USB-C OTG App (v0.1 Verified Live): Native Kotlin USB-C OTG app (`android/`) reusing the Rust `nusb::Device::from_fd` hardware core + Web UI + built-in Rust PWM/SPI/I²C/UART decoders, automated GitHub Actions `.apk` builds, and F-Droid Fastlane metadata & recipe *(both physical U3P100 & U3Pro16 verified live at USB 3.0 SuperSpeed on Android)*

---

## License & Attribution

- This project is licensed under the **GNU General Public License v3.0** (see [LICENSE](LICENSE)).
- Hardware protocol reference and FPGA bitstream definitions originate from [DreamSourceLab/DSView](https://github.com/DreamSourceLab/DSView) (GPLv3; `DSView/res` resources carry DreamSourceLab's MIT notice).
- Protocol decoding integrates with upstream [sigrokproject/libsigrokdecode](https://github.com/sigrokproject/libsigrokdecode) (GPLv3).
