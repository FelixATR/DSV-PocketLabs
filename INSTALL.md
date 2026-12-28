# Installation Guide — DSV-PocketLabs

This guide covers installing and running **DSV-PocketLabs** on modern Linux systems for the **DreamSourceLab DSLogic U3Pro16** (`2A0E:002A`) and **DSCope U3P100** (`2A0E:002B`).

Because DSV-PocketLabs uses a pure-Rust USB backend (`nusb`), a browser Web UI, and system Python 3 for upstream `sigrokproject/libsigrokdecode` protocol decoders, **no Qt, C++ `libsigrok`, or GLib build dependencies are required**.

---

## Requirements

| Component | Minimum Version | Purpose |
| :--- | :--- | :--- |
| **Rust & Cargo** | 1.80+ (tested on 1.93) | Builds the native USB 3.0/2.0 & WebSocket backend |
| **Node.js & npm** | Node 20+ (tested on 22) | Builds the React + TypeScript Web UI |
| **Python 3** | 3.10+ (tested on 3.14) | Runs upstream `sigrokdecode` Python protocol decoders |
| **C toolchain (`gcc`/`cc`)** | Any recent GCC/Clang | Linker for Rust binaries |
| **`git` & `curl`** | Any recent version | Fetching upstream FPGA bitstreams & protocol decoders |

---

## 1. Install System Dependencies

Pick the section matching your Linux distribution or package manager.

### Ubuntu / Debian / Pop!_OS / Linux Mint (`apt`)

Tested on **Ubuntu 26.04 LTS (Resolute Raccoon)**:

```bash
sudo apt update
sudo apt install -y build-essential rustc cargo nodejs npm python3 git curl
```

> **Note for older Ubuntu/Debian LTS (e.g., Ubuntu 22.04 or Debian 12):** If `rustc --version` is older than `1.80` or `node -v` is older than `v20`, install current toolchains via [`rustup`](https://rustup.rs/) and [`nvm`](https://github.com/nvm-sh/nvm) instead of the distro `rustc`/`nodejs` packages (see [Generic / Manual Toolchain Install](#generic--manual-toolchain-install-any-distro) below).

---

### Arch Linux / Manjaro / EndeavourOS / CachyOS (`pacman`)

```bash
sudo pacman -Syu --needed base-devel rust nodejs npm python git curl
```

*(If you prefer `rustup` over the distro `rust` package, replace `rust` with `rustup` and run `rustup default stable`.)*

---

### Fedora / Nobara / RHEL / Rocky / AlmaLinux (`dnf`)

```bash
sudo dnf group install -y development-tools
sudo dnf install -y rust cargo nodejs npm python3 git curl
```

*(On older `dnf4` systems, use `sudo dnf groupinstall -y "Development Tools"`.)*

---

### openSUSE Tumbleweed / Leap (`zypper`)

```bash
sudo zypper refresh
sudo zypper install -y -t pattern devel_basis
sudo zypper install -y rust cargo nodejs npm python3 git curl
```

---

### Alpine Linux (`apk`)

```bash
sudo apk add --no-cache build-base rust cargo nodejs npm python3 git curl bash
```

---

### Nix / NixOS (`nix shell`)

Enter a temporary shell with all required tools (no global install needed):

```bash
nix shell nixpkgs#gcc nixpkgs#rustc nixpkgs#cargo nixpkgs#nodejs nixpkgs#python3 nixpkgs#git nixpkgs#curl
```

*(For non-root USB access on NixOS, add the rules from `udev/60-dsv-pocketlabs.rules` to `services.udev.extraRules` in `configuration.nix`.)*

---

### Generic / Manual Toolchain Install (Any Distro)

If your distribution ships older Rust or Node.js packages (or uses a different package manager), install `gcc`, `git`, `curl`, and `python3` from your distro, then install modern Rust and Node.js directly:

```bash
# 1. Rust via rustup (https://rustup.rs)
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"

# 2. Node.js 22 LTS via nvm (https://github.com/nvm-sh/nvm)
curl -o- https://raw.githubusercontent.com/nvm-sh/nvm/v0.40.3/install.sh | bash
source "$HOME/.nvm/nvm.sh"
nvm install 22
```

Verify your toolchain versions before continuing:

```bash
rustc --version && cargo --version && node -v && npm -v && python3 --version
```

---

## 2. Clone the Repository

```bash
git clone https://github.com/FelixATR/DSV-PocketLabs.git
cd DSV-PocketLabs
```

---

## 3. Fetch FPGA Bitstreams (SHA-256 Verified)

FPGA bitstreams are **not committed to git**. Run the helper script to download `DSLogicU3Pro16.bin` and `DSCopeU3P100.bin` into `~/.local/share/dsv-pocketlabs/firmware/` and verify their SHA-256 checksums:

```bash
./scripts/fetch-firmware.sh
```

---

## 4. Fetch Upstream Protocol Decoders

Download the upstream `sigrokproject/libsigrokdecode` Python decoders into `~/.local/share/dsv-pocketlabs/decoders/`:

```bash
./scripts/fetch-decoders.sh
```

To pull rolling decoder updates from upstream at any time later:

```bash
./scripts/fetch-decoders.sh --update
```

---

## 5. Install Linux USB Permissions (`udev`)

Install the included `udev` rule so your regular user account can access the **DSLogic U3Pro16** (`2a0e:002a`) and **DSCope U3P100** (`2a0e:002b`) without `sudo`:

```bash
sudo cp udev/60-dsv-pocketlabs.rules /etc/udev/rules.d/
sudo udevadm control --reload-rules
sudo udevadm trigger
```

**Unplug and replug** your USB devices after loading the rule, then verify Linux sees them:

```bash
lsusb | grep -i 2a0e
```

Expected IDs:
- `2a0e:002a` — DreamSourceLab **DSLogic U3Pro16**
- `2a0e:002b` — DreamSourceLab **DSCope U3P100**

---

## 6. Build and Run

The launcher script installs frontend npm packages (first run only), builds the production Web UI bundle, compiles the Rust backend, and starts the server:

```bash
./scripts/run.sh
```

Open your browser to:
- **Local machine:** `http://localhost:8765`
- **Phone / tablet / other PC on LAN:** `http://<your-host-ip>:8765`

### Optional Environment Variables

| Variable | Default | Description |
| :--- | :--- | :--- |
| `DSV_HOST` | `0.0.0.0` | Interface address to bind (`127.0.0.1` for local-only) |
| `DSV_PORT` | `8765` | HTTP & WebSocket server port |
| `DSV_FIRMWARE_DIR` | `~/.local/share/dsv-pocketlabs/firmware` | Custom FPGA bitstream directory |
| `DSV_DECODERS_DIR` | `~/.local/share/dsv-pocketlabs/decoders` | Custom `libsigrokdecode` decoders directory |
| `DSV_FRONTEND_DIR` | `./frontend/dist` | Built frontend static assets directory |

Example running on a custom port:

```bash
DSV_PORT=9000 ./scripts/run.sh
```

---

## Updating & Running Automated Tests

To pull the latest `DSV-PocketLabs` updates and rebuild:

```bash
git pull
npm install --prefix frontend && npm run build --prefix frontend
cargo test --manifest-path backend/Cargo.toml
./scripts/run.sh
```

---

## Troubleshooting

- **"Permission denied" opening USB device:** Make sure you installed `udev/60-dsv-pocketlabs.rules`, reloaded `udevadm`, and **unplugged + replugged** the USB cable. Verify with `ls -l /dev/bus/usb/<bus>/<dev>`.
- **Device shows `USB 2.0` instead of `USB 3.0`:** Both instruments work automatically on USB 2.0 (with lower stream-mode sample rates on U3Pro16). For full USB 3.0 SuperSpeed, use a USB 3.0/SuperSpeed-rated USB-C cable plugged directly into a blue/SS USB 3.0 port (many charging-only USB-C cables only wire USB 2.0 data pins).
- **Can't reach `http://<ip>:8765` from phone/tablet on LAN:** Allow TCP port `8765` through your host firewall:
  - Ubuntu (`ufw`): `sudo ufw allow 8765/tcp`
  - Fedora / openSUSE (`firewalld`): `sudo firewall-cmd --add-port=8765/tcp --permanent && sudo firewall-cmd --reload`
- **Rebuilding frontend changes:** If you pull UI updates while `frontend/dist` already exists, run `npm run build --prefix frontend` so the server serves the new bundle.
