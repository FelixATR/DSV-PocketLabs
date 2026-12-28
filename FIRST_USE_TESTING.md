# First-Use Hardware Testing Guide

A step-by-step bench checkout for verifying your **DSCope U3P100** (`2A0E:002B`) and **DSLogic U3Pro16** (`2A0E:002A`) with **DSV-PocketLabs**. Designed to skim fast if you know bench gear—with expandable explainers if you are new to oscilloscopes or logic analyzers.

> **Prerequisite:** Complete [INSTALL.md](INSTALL.md) (bitstreams fetched, sigrok decoders fetched, `udev` rules installed, and `./scripts/run.sh` running on `http://localhost:8765`).

---

## 0. Pre-Flight Checklist

1. Plug in your **DSCope U3P100** and/or **DSLogic U3Pro16** via USB-C.
2. Open `http://localhost:8765` (or `http://<host-ip>:8765` on LAN) and click **`USB`** in the top bar if you plugged them in after starting the server.
3. Confirm:
   - Top bar shows **`FW OK`** and **`USB (1)`** or **`USB (2)`**.
   - Device dropdown lists physical entries: `DSCope U3P100 (USB 3.0)` / `DSLogic U3Pro16 (USB 3.0)` (or `USB 2.0` if on a USB 2.0 cable/port—both work).
   - Select the physical device (not `(Demo)`) in the pane header.

<img src="docs/images/hardware-pair.jpg" alt="DSLogic U3Pro16 and DSCope U3P100 hardware" width="320" />

---

## 1. Testing the Oscilloscope (`DSCope U3P100`)

**Reference source:** Any known square wave—for example, a handheld signal generator (`1.000 kHz`, `3.0 V` peak, `50%` duty) or a microcontroller PWM pin (`3.3 V`).

### Bench Steps

1. **Connect probe + ground:**
   - Attach the BNC probe to **`CH1`** (or **`CH2`**).
   - Set the probe slide switch to **`1×`** (the U3P100 UI displays native `1×` voltages).
   - Clip the **probe tip** to the signal generator output and the **alligator ground clip** to the signal generator's **GND** / negative lead.
2. **Set initial controls** in the Scope pane:
   - **Timebase:** `500 µs/div` *(shows 5 ms across 10 divisions = 5 full cycles of a 1 kHz wave)*
   - **Active channel (`CH1` or `CH2`):** `1 V/div`, **`DC`** coupling
   - **Trigger:** Source = your active channel (`CH1` or `CH2`), Slope = **`↗`**, Level = **`1.0V`** or **`1.5V`**
3. **Click `Run`:**
   - Expect a steady, crisp square wave spanning **2 horizontal divisions per cycle** (`1.0 ms`) and **3 vertical divisions tall** (`3.0 V`).
   - Bottom measurement bar should read **`Vpp ≈ 3.00 V`** and **`Freq ≈ 1.0 kHz`**.
4. **Verify FFT Spectrum (optional):**
   - Click **`FFT`** in the scope header (keep **`Log`** selected).
   - Expect a sharp peak diamond at **`1.0 kHz`** plus descending odd harmonics at **`3 kHz`**, **`5 kHz`**, **`7 kHz`**, and **`9 kHz`**.
5. **Verify Control Pad & Export:**
   - Click **`🎛 Pad`**, select your active channel (`CH1`/`CH2`), and test **`▲`/`▼`** (shifts the trace vertically via the U3P100's analog offset DAC) and **`TIMEBASE` / `V/DIV` / `TRACE W`**.
   - Click **`↓ CSV`** to confirm a timestamped `.csv` download.

*Expected result on a `1.000 kHz` / `3.0 V` square wave (`500 µs/div`, `1 V/div`, `DC`):*

![Expected DSCope U3P100 1 kHz 3V square wave capture](docs/images/desktop-dscope-square.png)

<details>
<summary><strong>New to Oscilloscopes?</strong> Probe 1× vs 10×, why ground clips matter, DC vs AC coupling, and common gotchas</summary>

- **Why you MUST clip the ground lead:** Voltage is always measured *between two points*. If only the probe tip is connected, the probe acts like an antenna picking up 50/60 Hz mains hum and static, producing a noisy, jumping trace. Clipping the black alligator clip to the signal source's ground closes the circuit and immediately cleans up the waveform.
- **Probe `1×` vs `10×` switch:**
  - **`1×`** passes the exact voltage straight to the scope (`3.0 V` reads as `3.0 V`). Great for low-voltage bench signals (`≤ 10 V`) and getting started.
  - **`10×`** divides the voltage by 10 inside the probe (`3.0 V` reads as `0.3 V` on a `1×` display) to protect the scope on higher voltages and reduce probe capacitance on fast high-frequency signals (`> 10 MHz`).
- **DC vs AC coupling:**
  - **`DC`** shows the *true* signal including any constant voltage offset (e.g., a `0 V` to `+3.0 V` square wave sits from `0` up to `+3` divisions). Use **`DC`** by default.
  - **`AC`** puts a capacitor in series to strip out the average DC voltage and center the wiggle around `0 V` (so a `0 V` to `+3.0 V` square wave appears centered from `-1.5 V` to `+1.5 V`). Handy for spotting tiny power-supply ripple riding on top of a `5 V` or `12 V` rail.
- **Why a fast timebase hides a slow signal:** At `2 µs/div`, the entire 10-division screen only shows `20 µs` (`0.02 ms`). A `1 kHz` wave stays flat HIGH for `500 µs` and flat LOW for `500 µs`—so at `2 µs/div` it just looks like a flat line jumping up and down! Always match the timebase to roughly **0.5× to 2× one signal period** (`1 / frequency`).
- **Double-check generator jacks:** Many multi-function handheld meters (such as the FNIRSI 2C53T) have separate **multimeter jacks** on the bottom and a dedicated **DDS / Signal Generator** output on the top—make sure you are clipped to the generator output, not the multimeter terminals.

</details>

---

## 2. Testing the Logic Analyzer (`DSLogic U3Pro16`)

**Reference source:** The same `1.000 kHz`, `3.0 V` square wave (or any `1.8 V`–`5 V` digital signal—**do not exceed 5 V** on DSLogic inputs).

### Bench Steps

1. **Connect a channel + ground:**
   - Plug the ribbon harness into the **DSLogic U3Pro16**.
   - Clip **one digital channel** (e.g., **`D0`** or **`D2`**) to the signal output.
   - Clip one of the harness **`GND`** leads to the signal source's ground.
2. **Set initial controls** in the Logic pane:
   - **Channel banks:** Click the 4-channel bank chips (`0–3`, `4–7`, `8–11`, `12–15`) so only the bank containing your connected pin is shown (e.g., **`0–3`** only).
   - **Rate:** `1 MHz` *(gives 1 µs resolution)*
   - **Depth:** `16K` *(at `1 MHz`, `16,384` samples = `16.4 ms` window = ~16 cycles of a `1 kHz` wave)*
   - **Vth (Threshold):** `1.65 V` *(halfway point for `3.0 V`–`3.3 V` logic)*
   - **Trig:** Select your connected pin (e.g., **`D2`**) and **`↗`** (rising edge)
3. **Click `Run`:**
   - The red dashed trigger line stays pinned at **20% from the left**, with your channel's rising edge locked dead-on it.
   - Hover the mouse over the next falling edge—the cursor should read **`Δt +500 µs`** (half of a `1000 µs` period).
4. **Verify Live Protocol Decoding:**
   - Click **`+PD (68)`**, pick **`PWM (pwm)`**, set **`PWM in`** to your connected channel (e.g., **`D2`**), and click **`Add`**.
   - Three decoded rows appear below the waveforms reading **`50.0%`**, **`1000.0 µs`**, and **`1.000 kHz`**.
5. **Verify Exports:**
   - Click **`↓ VCD`** (GTKWave/Surfer), **`↓ .sr`** (PulseView/sigrok), and **`↓ CSV`** to confirm all three download cleanly.

*Expected result on `D2` with `Trig: D2 ↗`, bank `0–3`, and the `PWM` protocol decoder enabled:*

![Expected DSLogic U3Pro16 D2 trigger-locked capture with PWM decode](docs/images/desktop-dslogic-pwm.png)

<details>
<summary><strong>New to Logic Analyzers?</strong> Digital 0/1 vs analog, threshold voltage (Vth), triggers, and sample rate</summary>

- **Oscilloscope vs. Logic Analyzer:** An oscilloscope draws the *exact voltage shape* of 2 channels (analog noise, ringing, exact volts). A logic analyzer converts up to 16 channels into pure **`0` (LOW)** or **`1` (HIGH)** by comparing each pin against a single voltage cutoff called **`Vth`**, letting you inspect multi-wire digital buses (SPI, I²C, UART, PWM, CAN) and decode them automatically.
- **How to pick `Vth` (Threshold Voltage):** Set `Vth` to roughly **half of your circuit's logic HIGH voltage**:
  - `1.8 V` logic → **`0.90 V`**
  - `2.5 V` logic → **`1.20 V`**
  - `3.3 V` logic (Arduino Due, ESP32, Raspberry Pi, STM32, 3 V generator) → **`1.65 V`**
  - `5.0 V` logic (Arduino Uno, classic TTL) → **`2.50 V`**
- **Why the trace bounces without a trigger:** With `Trig: Off`, the analyzer grabs snapshots at random moments, so edges appear at random horizontal positions on every frame. Setting `Trig` to a channel and edge (like `D2 ↗`) tells the FPGA hardware: *"Wait until `D2` flips from LOW to HIGH, then align the capture right on that exact moment."*
- **How fast to set `Rate` (Sample Rate):** A good rule of thumb is **5× to 10× faster than the fastest signal** you're measuring (e.g., `1 MHz` for a `100 kHz` I²C bus or `10 MHz` for a `1 MHz` SPI clock). Faster sample rates give finer timing detail, while slower sample rates fit a longer stretch of time into the same sample `Depth` (`Window Time = Depth ÷ Rate`).
- **Harness safety:** Always connect a `GND` lead from the DSLogic harness to your circuit's ground, and never probe voltages above `5 V` on the logic analyzer inputs.

</details>

---

## 3. Simultaneous Dual-Device Test

1. Click **`L/R`** (Split Left/Right) or **`T/B`** (Split Top/Bottom) in the top bar.
2. Select **`DSCope U3P100`** in one pane and **`DSLogic U3Pro16`** in the other.
3. Click **`Arm`** in the top bar—both USB instruments capture independently in parallel without blocking each other.
4. *(Optional on phone/tablet)* Tap **`Focus`** and **`⛶`** (Fullscreen) to maximize waveform screen real estate.

---

## Quick Troubleshooting

| Symptom | Likely Cause | Fix |
| :--- | :--- | :--- |
| Scope shows noisy erratic squiggles | Missing ground clip or wrong output jack | Clip probe ground alligator to signal GND; verify you're on the generator output |
| Scope trace looks flat, jumping up/down | Timebase is way too fast for the signal | Slow down `Timebase` (e.g. `500 µs/div` for `1 kHz`) |
| Logic channel is always flat LOW or HIGH | `Vth` wrong, missing GND, or wrong pin | Clip harness `GND`; set `Vth` to half logic voltage (`1.65 V` for `3.3 V`); confirm pin index (`D0` = lead 0) |
| Logic wave bounces left/right | Trigger is `Off` | Set `Trig` to your active channel (`D0`–`D15`) + `↗` |
| Logic `Run` times out waiting | Trigger channel isn't toggling | Confirm signal is running, or temporarily set `Trig: Off` to see raw activity |
| Device badge says `USB 2.0` | USB 2.0 cable or port | Normal fallback; use a USB 3.0 SuperSpeed cable & port for full Stream rates |

---

**Next:** See [UI_GUIDE.md](UI_GUIDE.md) for a complete walkthrough of every control, the benchtop rotary Control Pad, FFT spectrum view, and protocol decoders.
