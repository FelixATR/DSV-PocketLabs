# Web UI Guide — Oscilloscope & Logic Analyzer

A concise operational reference for the **DSV-PocketLabs** browser interface covering both the **DSCope U3P100** and **DSLogic U3Pro16**, with expandable sections explaining units, divisions, triggers, FFTs, and digital capture concepts for newcomers.

---

## 1. Global Workspace Bar

| Control | Function |
| :--- | :--- |
| **`Tabs` / `L/R` / `T/B`** | Switch between single-pane tabs, side-by-side Split Left/Right, or stacked Split Top/Bottom to view both instruments simultaneously. |
| **Per-pane device dropdown** | Independently choose any connected physical USB device or built-in `(Demo)` simulator in each pane. |
| **`Arm` / `Stop`** | Start or stop all active device sessions simultaneously. |
| **`USB (N)`** | Re-scan USB buses for newly plugged-in or replugged DreamSourceLab hardware without restarting the backend. |
| **`Focus`** | Hides secondary chrome (subtitle, firmware badge, measurement footers, and control strips) to maximize waveform area—ideal on phones/tablets. |
| **`⛶` (Fullscreen)** | Enters browser fullscreen mode (hides mobile address bars) with safe inset padding for rounded phone corners. |

*Example: Simultaneous dual-device **Split Top/Bottom (`T/B`)** in Fullscreen + Focus mode:*

![Simultaneous dual-device Split T/B fullscreen layout](docs/images/split-dual-device.png)

---

## 2. Oscilloscope Pane (`DSCope U3P100`)

### Header & Control Strip

- **Header buttons:**
  - **`FFT`** — toggles the live FFT spectrum analyzer panel below the time-domain waveform.
  - **`Log` / `Lin`** *(visible when FFT is on)* — switches the FFT horizontal frequency axis between logarithmic (best for seeing harmonics across decades) and linear.
  - **`↓ CSV`** — downloads the latest capture (`time_us`, `min/mid/max mV` per channel, and measurement summary).
  - **`🎛 Pad`** — opens or collapses the right-hand (or bottom on narrow screens) benchtop **Scope Control Pad**.
  - **`⚙` / `▴`** — collapses or expands the top control strip.
  - **`Run` / `Stop`** and **`1×`** — continuous capture or single-shot trigger capture.
- **Control Strip:**
  - **`Timebase`** (`200 ns/div` → `10 ms/div`): Horizontal time per graticule column (10 divisions total). The U3P100 backend automatically scales hardware sample rate (`200 kSa/s` → `500 MSa/s` dual-ch / `1 GSa/s` single-ch) to fit the full 10-division window cleanly.
  - **`CH1` / `CH2` groups:** Toggle channel visibility, pick native **`V/div`** (`10 mV/div` → `2 V/div`), and flip **`DC` / `AC`** coupling.
  - **`Trig`:** Mode/Source (**`Auto`**, **`CH1`**, **`CH2`**), slope (**`↗`** rising / **`↘`** falling), and trigger level voltage (rendered as a red dashed horizontal line).

### Canvas Interactions

- **Scroll wheel:** Zooms horizontally (`1×`–`20×`) around the center crosshair. Click the zoom badge in the header to reset.
- **Click & drag:** Pans horizontally across the captured buffer.
- **Hover cursor:** Displays time `t` relative to the center trigger crosshair (and `f` + `dBV` inside the FFT panel when enabled).
- **Footer measurements:** Live **`Vpp`**, **`Vrms`**, and **`Freq`** per enabled channel.

### Scope Control Pad (`🎛 Pad`)

- **`CH1` / `CH2` selector:** Targets which channel the vertical D-pad and `V/DIV` encoder control.
- **4-Way D-Pad:**
  - **`◀` / `▶`** (tap or hold): Pans the capture left/right.
  - **`▲` / `▼`** (tap or hold): Shifts the targeted channel up/down (`±0.25 div`) by driving the U3P100's **real hardware analog offset DAC**.
  - **`◎`:** Resets zoom, horizontal pan, and the targeted channel's vertical offset to `0`.
- **Rotary Encoders** *(spin around the rim, drag, scroll wheel, tap `−`/`+`, or double-click to reset)*:
  - **`TIMEBASE`** — clockwise zooms in (faster `ns/div`), counter-clockwise zooms out (slower `ms/div`).
  - **`H-ZOOM`** — digital viewport zoom (`1.0×`–`20.0×`).
  - **`CHx V/DIV`** — clockwise makes the trace taller (smaller `mV/div`), counter-clockwise makes it shorter.
  - **`TRIG LVL`** — fine trigger voltage steps scaled to `1/10` of the trigger channel's `V/div`.
- **`TRACE W`:** Adjusts waveform line thickness (`0.8 px`–`5.0 px`) with a live preview bar.

*Live `DSCope U3P100` captures — `1 kHz / 3.0 V` square wave on desktop (with time cursor) and on Android portrait (with bottom-docked Scope Control Pad):*

| Desktop Scope View (`500 µs/div`, `1 V/div`) | Portrait Phone + Bottom-Docked Scope Pad |
| :---: | :---: |
| ![DSCope U3P100 desktop capture](docs/images/desktop-dscope-square.png) | <img src="docs/images/android-dscope-portrait.png" alt="DSCope U3P100 portrait mobile view with Control Pad" width="220" /> |

<details>
<summary><strong>New to Oscilloscopes?</strong> Units of measure, reading the grid, triggers, coupling &amp; FFT explained</summary>

#### Common Units

| Unit | Meaning | Quick Reference |
| :--- | :--- | :--- |
| **`V` / `mV`** | Volts / Millivolts (voltage amplitude) | `1 V = 1,000 mV` |
| **`s` / `ms` / `µs` / `ns`** | Seconds / Milliseconds / Microseconds / Nanoseconds (time) | `1 s = 1,000 ms = 1,000,000 µs = 1,000,000,000 ns` |
| **`Hz` / `kHz` / `MHz`** | Hertz / Kilohertz / Megahertz (cycles per second) | `1 kHz = 1,000 cycles/s` (period = `1 ms`); `1 MHz` = period `1 µs` |
| **`Vpp`** | Peak-to-Peak Voltage | Total height from lowest point to highest point (`Vmax − Vmin`) |
| **`Vrms`** | Root-Mean-Square Voltage | Effective heating/power voltage (for a sine wave, `Vrms ≈ Vpp ÷ 2.83`) |
| **`Sa/s` / `MSa/s` / `GSa/s`** | Samples per Second | How many voltage snapshots the ADC takes every second |
| **`dBV`** | Decibels relative to `1 Vrms` (used in FFT) | `0 dBV = 1.0 Vrms`; `+6 dBV ≈ 2 Vrms`; `-20 dBV = 0.1 Vrms`; `-40 dBV = 10 mVrms` |

#### How to Read the `10 × 8` Graticule Grid
- **Horizontally (10 boxes):** Multiply the number of boxes one repeating cycle takes by **`Timebase`**. Example: `2 boxes × 500 µs/div = 1,000 µs = 1 ms` → `1 ÷ 0.001 s = 1 kHz`.
- **Vertically (8 boxes):** Multiply the wave's box height by **`V/div`**. Example: `3 boxes × 1 V/div = 3.0 Vpp`. The `CH1` / `CH2` label on the left edge marks `0 V` (ground reference) for each channel.

#### Key Controls in Plain English
- **`DC` vs `AC` Coupling:** `DC` shows the true voltage including steady offsets (`0 V` to `3 V`). `AC` blocks steady DC and centers the changing wave around `0 V`—useful for inspecting tiny noise on a DC power supply.
- **`Auto` vs `CH1`/`CH2` Trigger:** `Auto` always updates the screen even without a valid edge (great when hunting for a signal). Selecting `CH1` or `CH2` locks the sweep horizontally onto the exact moment that channel crosses the red dashed trigger level going up (`↗`) or down (`↘`).
- **What the `FFT` Spectrum Shows:** FFT breaks a time-domain signal into its individual frequencies. A pure sine wave is **one single spike**. A square wave is a spike at its main frequency (*fundamental*, e.g. `1 kHz`) plus smaller spikes at every **odd multiple** (`3 kHz`, `5 kHz`, `7 kHz`, ...). Switching to **`Log`** spreads those harmonics cleanly across the screen.

</details>

---

## 3. Logic Analyzer Pane (`DSLogic U3Pro16`)

### Header & Control Strip

- **Header buttons:**
  - **`↓ VCD`** — exports IEEE 1364 `.vcd` (opens in GTKWave, Surfer, PulseView).
  - **`↓ .sr`** — exports a native sigrok `.sr` ZIP session archive (opens in PulseView / `sigrok-cli`).
  - **`↓ CSV`** — exports transition timestamps (trigger-relative `time_us`) + any decoded protocol annotations.
  - **`🎛 Pad`** — opens or collapses the benchtop **Logic Control Pad**.
  - **`⚙` / `▴`**, **`Run` / `Stop`**, **`1×`** — toggle controls, continuous capture, or single-shot capture.
- **Control Strip:**
  - **`Rate`** (`100 kHz` → max allowed for active mode & USB link speed): Sampling clock frequency.
  - **`Depth`** (`4K` / `16K` / `32K` / `64K` samples): Samples captured per trigger frame.
  - **`Trig`:** Hardware FPGA single-stage edge trigger (`Off` or `D0`–`D15`) + edge (**`↗`** rising, **`↘`** falling, **`↕`** either).
  - **4-Channel Banks (`0–3`, `4–7`, `8–11`, `12–15`):** Independently enable/disable blocks of 4 channels. Disabling unused banks unclutters the display *and* unlocks higher USB Stream sample rates.
  - **`Vth`:** Hardware comparator threshold voltage (`0.90 V`–`3.30 V` presets, or `0.50 V`–`3.50 V` in `0.05 V` steps via the Control Pad).
  - **`Mode`:** **`Stream`** (continuous USB streaming) vs **`Buffer (2 Gbit)`** (captures into onboard 2 Gbit SDRAM first, supporting up to `500 MHz × 16 ch` / `1 GHz × 8 ch` even over USB 2.0).
  - **Protocol Decoders (`SPI`, `I2C`, `UART`, `+PD`):** Quick-toggle standard bus presets or open **`+PD`** to browse and map channels for all **68 upstream `sigrokproject/libsigrokdecode` logic decoders** (including `pwm`, `can`, `i2s`, `onewire`, `jtag`, `swd`, `ps2`, `ir_nec`, etc.).

### Canvas Interactions

- **Trigger-Anchored Viewport:** Whenever `Trig` is enabled, the red dashed trigger line stays pinned at **20% from the left edge** across every frame and while zooming. Subtle dark shading on the left indicates time prior to sample `0` when the trigger fires early.
- **Scroll wheel / Drag:** Zooms horizontally (`1×`–`32×`) and pans left/right.
- **Hover cursor:** Displays **`Δt`** relative to the red trigger line (`-` = pre-trigger, `+` = post-trigger).
- **Decoded Protocol Rows:** Beveled color-coded annotation pills render directly beneath the digital lanes and stay aligned as you zoom and pan.

### Logic Control Pad (`🎛 Pad`)

- **4-Way D-Pad:**
  - **`◀` / `▶`** (tap or hold): Pans horizontally across the capture.
  - **`▲` / `▼`** (tap or hold): Scrolls digital channel rows vertically when zoomed in with **`LANE H`**.
  - **`◎`:** Resets zoom (`4×`), horizontal pan, lane height (`1.0×`), and vertical scroll.
- **Rotary Encoders:**
  - **`H-ZOOM`** — zooms time axis (`1.0×`–`32.0×`) pinned to the trigger line.
  - **`RATE`** — steps hardware sample rate up/down within the USB link's allowed limits.
  - **`LANE H`** — scales channel row height (`0.6×`–`3.0×`) so you can inspect specific lanes up close.
  - **`Vth`** — fine-tunes comparator threshold voltage in `0.05 V` detents (`0.50 V`–`3.50 V`).
- **`TRACE W`:** Adjusts digital trace stroke thickness (`0.8 px`–`5.0 px`).

*Live `DSLogic U3Pro16` captures — `D2` trigger-locked at 20% with live `PWM` protocol decoder pills (`50.0%` / `1000.0 µs` / `1.000 kHz`), `Δt` cursor, and right-docked Logic Control Pad:*

![DSLogic U3Pro16 with Logic Control Pad and live PWM protocol decode](docs/images/android-dslogic-landscape.png)

![DSLogic U3Pro16 trigger-locked capture with Δt cursor and upstream sigrok PWM decode](docs/images/desktop-dslogic-pwm.png)

<details>
<summary><strong>New to Logic Analyzers?</strong> Sample rate, capture depth, Stream vs Buffer, Vth &amp; export formats explained</summary>

#### Capture Window Math (`Depth ÷ Rate`)
Your total captured time is simply **`Depth ÷ Rate`**:
- `16K` (`16,384` samples) at **`1 MHz`** = **`16.4 ms`** of captured time (each sample = `1 µs`).
- `16K` at **`20 MHz`** = **`0.82 ms`** of captured time (each sample = `50 ns`).
- **Rule of thumb:** Pick **`Rate`** at least **5×–10× faster** than your signal's clock/baud rate, then pick **`Depth`** large enough to hold the whole message or burst you want to decode.

#### `Stream` Mode vs. `Buffer (2 Gbit)` Mode
- **`Stream`** sends data straight over USB as it's captured. Maximum rate depends on your USB link and enabled channels (e.g., on USB 3.0 up to `125 MHz × 16 ch` or `1 GHz × 3 ch`; on USB 2.0 up to `20 MHz × 16 ch` or `100 MHz × 3 ch`).
- **`Buffer (2 Gbit)`** records into the U3Pro16's built-in high-speed RAM first and transfers it afterward—letting you capture up to **`500 MHz × 16 ch`** or **`1 GHz × 8 ch`** even if you're plugged into a USB 2.0 port.

#### Picking `Vth` (Logic Threshold)
Anything above `Vth` is recorded as **`1` (HIGH)**; anything below is **`0` (LOW)**. Set `Vth` near the midpoint of your circuit's logic voltage:
- `1.8 V` CMOS → **`0.90 V`**
- `3.3 V` CMOS (ESP32, RP2040, STM32, RPi) → **`1.65 V`**
- `5.0 V` TTL/CMOS (Arduino Uno/Mega) → **`2.50 V`**

#### Which Export Format Should I Use?
- **`.vcd` (Value Change Dump):** Industry-standard text waveform format—opens in **GTKWave**, **Surfer**, **PulseView**, and Verilog/VHDL testbenches.
- **`.sr` (sigrok Session Archive):** Native **PulseView / `sigrok-cli`** zip format—ideal if you want to reopen the capture later in desktop PulseView or run offline `sigrok-cli` scripts.
- **`.csv` (Comma-Separated Values):** Opens straight in **Excel / LibreOffice Calc / Python (`pandas`)** and includes your decoded protocol annotations as comments at the bottom.

</details>
