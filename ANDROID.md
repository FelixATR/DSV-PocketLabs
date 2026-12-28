# Android USB-C OTG App & F-Droid Guide

**DSV-PocketLabs** includes a native Android USB-C OTG app (`android/`) that embeds the exact same Rust hardware driver (`libdsv_pocketlabs.so`) and React/Canvas Web UI inside a lightweight Kotlin `WebView` + `UsbManager` shell — **no root required**.

| DSLogic U3Pro16 (USB 3.0 OTG · 16 fps · Live PWM Decode) | DSCope U3P100 (USB 3.0 OTG · Portrait Scope Pad) |
| :---: | :---: |
| ![DSLogic U3Pro16 live on Android USB-C OTG](docs/images/android-dslogic-landscape.png) | <img src="docs/images/android-dscope-portrait.png" alt="DSCope U3P100 live on Android USB-C OTG" width="210" /> |

---

## 1. Installing the APK from GitHub Actions (Fastest Way Today)

Every push to `main` (and every `v*` tag) automatically builds an installable Android `.apk` via [`.github/workflows/ci-and-android.yml`](.github/workflows/ci-and-android.yml):

1. Open the **Actions** tab on `https://github.com/FelixATR/DSV-PocketLabs/actions`.
2. Click the latest green **CI & Android APK Build** run.
3. Under **Artifacts**, download **`dsv-pocketlabs-android-apk`** and unzip **`DSV-PocketLabs-android.apk`** on your Android phone/tablet.
4. Tap **`DSV-PocketLabs-android.apk`** to install (Android will prompt once to allow installing from your browser/file manager).
5. Plug your **DSLogic U3Pro16** or **DSCope U3P100** directly into your phone's USB-C port (using a data-capable USB-C to USB-C cable):
   - Android pops up *"Allow DSV-PocketLabs to access USB device?"* → tap **OK**.
   - On first launch, tap **Download & Verify** to fetch the SHA-256-verified FPGA bitstreams (`DSLogicU3Pro16.bin` & `DSCopeU3P100.bin`) into app storage.
   - *(Tip: Running both devices simultaneously on a phone works best through a powered USB-C hub.)*

> **Automatic GitHub Release updates:** When you tag a release (`git tag v0.1.0 && git push origin v0.1.0`), GitHub Actions automatically attaches the `.apk` to the GitHub Release page—compatible with the open-source [Obtainium](https://obtainium.imranr.dev/) app for automatic updates.

---

## 2. Submitting to F-Droid (Free Open-Source App Store)

This repository is already structured to meet F-Droid's FOSS & reproducible build policies:
- **Zero proprietary SDKs** (no Google Play Services / GMS / Firebase / closed blobs).
- `dependenciesInfo { includeInApk = false; includeInBundle = false }` enabled in `android/app/build.gradle.kts`.
- No binary `gradle-wrapper.jar` committed to git.
- Store listing metadata ready in `fastlane/metadata/android/en-US/`.
- Starter F-Droid build recipe ready in [`fdroid/com.felixatr.dsvpocketlabs.yml`](fdroid/com.felixatr.dsvpocketlabs.yml).

### Steps to Submit When You're Ready
1. Test the GitHub Actions `.apk` on your physical Android device with your U3Pro16 and U3P100.
2. Create a clean version tag:
   ```bash
   git tag v0.1.0
   git push origin v0.1.0
   ```
3. Fork [fdroid/fdroiddata](https://gitlab.com/fdroid/fdroiddata) on GitLab, copy `fdroid/com.felixatr.dsvpocketlabs.yml` to `metadata/com.felixatr.dsvpocketlabs.yml`, and open a Merge Request (or host your own personal F-Droid repo anytime using `fdroidserver`).

---

## 3. Android vs. Linux Desktop Differences

| Feature | Linux Desktop | Android USB-C OTG |
| :--- | :--- | :--- |
| **USB Hardware Drivers** | `nusb` via Linux `udev` | Same `nusb` core via Android `UsbManager` FD (`Device::from_fd`) |
| **Web UI & Control Pads** | Browser (`localhost:8765` or LAN) | Embedded fullscreen `WebView` (`127.0.0.1:8765`) |
| **Protocol Decoders** | 68 upstream Python `sigrokdecode` decoders | Built-in zero-dependency Rust decoders (**PWM, SPI, I²C, UART**) |
| **Exports (`.vcd`/`.sr`/`.csv`)** | Browser download | Saved directly into Android `Downloads/` folder |
| **FPGA Bitstreams** | `./scripts/fetch-firmware.sh` | One-tap in-app **Download & Verify (SHA-256)** dialog |
