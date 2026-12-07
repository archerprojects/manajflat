# ManajFlat

**Version 1.0.3 — Tuesday 8 December 2026.**

A unified Flatpak manager for Linux. A single tool for the entire Flatpak
experience — discovery, installation, updates, housekeeping, remotes, and
per-application permissions. Full replacement for Bazaar, Warehouse, and Flatseal.

---

**Developer**

```
Developed for Lean Linux by:
archerprojects
archer.projects@proton.me
https://github.com/archerprojects/ManajFlat
```

Developed for Lean Linux. Not exclusive to Lean Linux — runs on any standard
Linux desktop with Flatpak.

---

## Screenshots

| Installed | Browse Flathub | Housekeeping |
|---|---|---|
| ![Installed](screenshots/manajflat1.png) | ![Browse Flathub](screenshots/manajflat2.png) | ![Housekeeping](screenshots/manajflat3.png) |

*The opening Installed page, browsing Flathub by category, and unused-runtime cleanup in Housekeeping.*

---

## Features

**Browse Flathub** — Search and browse Flathub by category. Verified and unverified
apps are clearly badged, with an explicit warning before installing anything
unverified. Branch selection where an app publishes more than one branch.

**Install from File** — Install a local `.flatpak` bundle, chosen with the file
picker or opened from the file manager (Open With / double-click). Before anything
is installed, ManajFlat reads the runtime the bundle needs and shows whether it is
installed. A missing runtime can be installed from Flathub in one step. If the
runtime is end-of-life, the page shows flatpak's own end-of-life warning, the
current versions of that runtime, and whether the app has a Flathub build on a
current runtime.

**Installed** — Full installed app list from both the system-wide and the per-user
installation, with per-user apps badged. Detail view shows which installation each
app belongs to. Single and batch uninstall
with deliberate checkbox selection, optional user-data removal, and a follow-up
prompt to clear leftover data after an application-only uninstall.

**Updates** — Live update check querying remotes directly, for both the system-wide
and the per-user installation. Per-app and update-all with download size preview.
Update all also installs any new related packages flatpak needs, such as GPU driver
packages for a new driver.

**Housekeeping** — Unused runtime cleanup for both installations, per-app disk usage breakdown, orphaned
user-data scanner with selective removal, and Flatpak installation repair with full
output capture.

**Remotes** — List, add, remove, enable, and disable Flatpak remotes. Each remote
shows how many installed apps and runtimes came from it. Disabling a remote that
installed apps or runtimes came from asks first, because `flatpak update` then skips
them all without saying why. A disabled remote that installed items came from
carries a standing warning.

**Permissions** — Full per-application permission editor and a global override editor.
Shared resources, sockets, devices, features, filesystem access, persistent storage,
session and system bus policies, and environment variables. Reads application defaults
merged with user overrides; writes only user override files.

---

## How it works

- **Tauri 2 / React.** Rust backend; React frontend.
- **Local operations** use libflatpak 0.7.0 directly — no elevation for reads.
- **Flathub** is queried through the Flathub API v2 (reqwest, in the backend).
- **Both installations.** Installed, Updates and Unused Runtimes cover the
  system-wide and the per-user installation. Installs from Flathub and from file,
  Disk Usage, Permissions and Remotes work on the system-wide installation. User
  data checks look at both installations, so data belonging to an app still
  installed in either is never treated as orphaned.
- **System-wide write operations run through `pkexec`** — one polkit dialog per
  operation, no policy file. Per-user updates and removals run as the user, with no
  password prompt. Values from the interface are checked before use and passed
  after `--`, so they can never be read as options.

### Runtimes from a trusted source only

A runtime is installed only from the system `flathub` remote, and only when that
remote is enabled, has signature checking on, and its keyring holds exactly one
key: Flathub's signing key (fingerprint
`6E5C 05D9 79C7 6DAF 93C0 8135 4184 DD4D 907A 7CAE`). The remote's URL is shown
but does not decide trust, so a Flathub URL change keeps working, while a
different key is refused. The `runtime-repo` URL inside a bundle is never used —
anyone who builds a bundle can put any URL there.

End-of-life advice is read-only: it reads Flathub's metadata from the system
`flathub` remote, or the per-user one if the system remote is disabled, and never
installs anything.

---

## Prerequisites

ManajFlat manages Flatpak, so Flatpak must be installed and configured on the system.
The `.deb` declares its runtime dependencies, so `apt` will pull in anything missing:

- `flatpak` and `libflatpak0`
- `libwebkit2gtk-4.1-0` and `libgtk-3-0`
- `gpg` — checks the Flathub signing key
- `xdg-utils` — opens Flathub pages in the browser
- polkit — for the authorisation prompts (`pkexec`)

---

## Compatibility

Built and tested on Linux Mint 22.3 (Ubuntu 24.04 base) with Flatpak 1.14.6,
packaged as a native `.deb` (amd64).

---

## Building

Build-time system dependency:

```bash
sudo apt install libflatpak-dev
```

vite 7 requires Node 20.19+ on the 20.x line, or 22.12+. With nvm:

```bash
. "$NVM_DIR/nvm.sh"
npm ci
npm run build && cargo tauri build
```

Output: `target/release/bundle/deb/ManajFlat_<version>_amd64.deb`

The version is set by hand in `package.json`, `src-tauri/Cargo.toml` and
`src-tauri/tauri.conf.json`; the three must match.

---

## License

GPL-3.0-or-later. See [`LICENSE`](./LICENSE).

Copyright (C) 2026 archerprojects (archer.projects@proton.me)

---
Developed for Lean Linux by archerprojects (archer.projects@proton.me) Copyright (C) 2026
