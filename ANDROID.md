# Android USB-C OTG App

**DSV-PocketLabs** includes a native Android USB-C OTG app (`android/`) that embeds the same Rust hardware driver (`libdsv_pocketlabs.so`) and React/Canvas Web UI inside a lightweight Kotlin `WebView` + `UsbManager` shell — **no root required**.

| DSLogic U3Pro16 (USB 3.0 OTG · 16 fps · Live PWM Decode) | DSCope U3P100 (USB 3.0 OTG · Portrait Scope Pad) |
| :---: | :---: |
| ![DSLogic U3Pro16 live on Android USB-C OTG](docs/images/android-dslogic-landscape.png) | <img src="docs/images/android-dscope-portrait.png" alt="DSCope U3P100 live on Android USB-C OTG" width="210" /> |

---

## 1. Installing on Android

Pre-built APKs are compiled automatically by [`.github/workflows/ci-and-android.yml`](.github/workflows/ci-and-android.yml):

1. Download **`DSV-PocketLabs-android.apk`** from the latest [GitHub Release](https://github.com/FelixATR/DSV-PocketLabs/releases) (or from the latest green **CI & Android APK Build** artifact on the [Actions tab](https://github.com/FelixATR/DSV-PocketLabs/actions)).
2. Open the `.apk` on your Android 8.0+ (`minSdk 26`) phone or tablet to install it. *(Optional: [Obtainium](https://obtainium.imranr.dev/) can track GitHub Releases for automatic updates.)*
3. Launch **DSV-PocketLabs** and plug in a **DSLogic U3Pro16** (`2A0E:002A`) or **DSCope U3P100** (`2A0E:002B`) using a data-capable USB-C cable:
   - Approve Android's USB permission prompt when it appears.
   - On first use with physical hardware, tap **Download & Verify** when prompted to fetch the SHA-256-verified FPGA bitstreams (`DSLogicU3Pro16.bin` and `DSCopeU3P100.bin`) into app storage.
   - *(Power note: A single instrument runs directly off most USB-C OTG phones. Running both devices simultaneously on a phone works best through a powered USB-C hub.)*

---

## 2. Architecture & Building from Source

The Android app is 100% open source with zero proprietary SDKs (no Google Play Services / Firebase dependencies) and includes Fastlane store metadata (`fastlane/metadata/android/en-US/`) and a reproducible build recipe (`fdroid/com.felixatr.dsvpocketlabs.yml`).

### Build Prerequisites
- Rust toolchain with targets `aarch64-linux-android` and `armv7-linux-androideabi`
- `cargo-ndk` (`cargo install cargo-ndk --locked`)
- Node.js 20+ & npm
- JDK 17, Android SDK (API 35), Android NDK, and Gradle 8.11+

### Build Steps

```bash
# 1. Build the Web UI and bundle it into Android assets
npm ci --prefix frontend
npm run build --prefix frontend
mkdir -p android/app/src/main/assets/web
cp -r frontend/dist/. android/app/src/main/assets/web/

# 2. Cross-compile the Rust core + JNI bridge (libdsv_pocketlabs.so)
(cd backend && cargo ndk -t arm64-v8a -t armeabi-v7a -o ../android/app/src/main/jniLibs build --release --lib)

# 3. Assemble the APK
gradle -p android assembleDebug
```

*(For signed release builds, set `KEYSTORE_FILE`, `KEYSTORE_PASSWORD`, `KEY_ALIAS`, and `KEY_PASSWORD` and run `gradle -p android assembleRelease`.)*

---

## 3. Android vs. Linux Desktop Feature Comparison

| Feature | Linux Desktop | Android USB-C OTG |
| :--- | :--- | :--- |
| **USB Hardware Drivers** | `nusb` via Linux `udev` | Shared `nusb` core via Android `UsbManager` FD (`Device::from_fd`) |
| **Web UI & Control Pads** | Browser (`localhost:8765` or LAN) | Embedded fullscreen `WebView` (`127.0.0.1:8765`) |
| **Protocol Decoders** | 68 upstream Python `sigrokdecode` decoders | Built-in offline Rust decoders (**PWM, SPI, I²C, UART**) |
| **Exports (`.vcd`/`.sr`/`.csv`)** | Browser download | Saved directly into Android `Downloads/` folder |
| **FPGA Bitstreams** | `./scripts/fetch-firmware.sh` | One-tap in-app **Download & Verify (SHA-256)** dialog |
