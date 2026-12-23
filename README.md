<div align="center">

<img src="icon/icon.svg" width="112" alt="">

# logitech-easy-switch

**Switch your Logitech keyboard to another computer, and the mouse follows.**

[![CI](https://github.com/alexszolowicz-blockether/logitech-easy-switch/actions/workflows/ci.yml/badge.svg)](https://github.com/alexszolowicz-blockether/logitech-easy-switch/actions/workflows/ci.yml)
![macOS and Windows](https://img.shields.io/badge/macOS_%7C_Windows-444)
![MIT or Apache-2.0](https://img.shields.io/badge/license-MIT_or_Apache--2.0-blue)
![Rust 1.100+](https://img.shields.io/badge/Rust-1.100%2B-b7410e)

<img src="docs/settings.png" width="400" alt="The settings window: battery levels, mouse follows the keyboard, pointer sensitivity, scroll wheel mode, low battery warning">

</div>

Easy-Switch moves one device at a time: press <kbd>2</kbd> on the keyboard and the mouse stays behind.
This runs on both computers and sends the mouse after the keyboard, usually within a second or two.

- **Mouse follows keyboard**, in both directions, also when you switch back right away
- **Settings per computer**: pointer sensitivity (DPI) and scroll wheel mode (SmartShift)
- **Battery levels** in the menu bar or next to the Windows clock, and a warning when one is low
- **Nothing in the cloud**: the two computers talk only to each other

Made for and tested with an MX Keys and an MX Master 3S, connected over Bluetooth to a Mac and a Windows PC.
Other Logitech devices with Easy-Switch may work over Bluetooth. Receivers (Bolt, Unifying) are not supported.

## Install

You need [Rust](https://rustup.rs) 1.100 or newer, both devices paired with both computers, and a private network between them, such as [Tailscale](https://tailscale.com).

```sh
git clone https://github.com/alexszolowicz-blockether/logitech-easy-switch
cd logitech-easy-switch
```

### 1. Write the configuration

Each computer has its own file: `~/.config/logitech-easy-switch/config.toml` on the Mac, `%APPDATA%\logitech-easy-switch\config.toml` on Windows.

```toml
listen = "100.64.0.1:47811"  # this computer
peer = "100.64.0.2:47811"    # the other computer
channel = 1                  # Easy-Switch key of this computer
peer_channel = 2             # and of the other one
keyboard = { vendor = 0x046d, product = 0xb361 }  # MX Keys
mouse = { vendor = 0x046d, product = 0xb034 }     # MX Master 3S
```

On the other computer, swap the two addresses and the two channels.

> [!IMPORTANT]
> The traffic between the computers is not encrypted, and `lesd` only checks the address a request comes from. Use addresses of a private network, not public ones.

### 2. Mac

```sh
scripts/install-mac.sh
```

Then allow `lesd` in **System Settings > Privacy & Security > Input Monitoring**.

### 3. Windows

Build on the Mac:

```sh
brew install mingw-w64
rustup target add x86_64-pc-windows-gnu
cargo build --release --workspace --target x86_64-pc-windows-gnu
```

Copy `les.exe`, `lesd.exe` and `les-app.exe` from `target/x86_64-pc-windows-gnu/release`, and `scripts/install-windows.ps1`, into one folder on the PC. Run the script there; it does not need an administrator.

Both computers need the same version. Check with `les status`, which should show `here` and `peer`.

## Settings

Open **Easy Switch** from Applications or the Start menu, or use the icon in the menu bar. Changes apply at once, to that computer only.

They are also in `config.toml`, all optional:

| Setting | Default | |
| --- | --- | --- |
| `follow` | `true` | The mouse follows the keyboard |
| `dpi` | the mouse's own | Pointer sensitivity |
| `wheel` | left alone | `"auto"` clicks until spun fast, `"ratchet"` always clicks, `"free"` always spins |
| `wheel_force` | `10` | How fast to spin before `"auto"` lets go, 1 to 50 |
| `low_battery` | `20` | Warn at this many percent, `0` for never |
| `tray` | `true` | Icon in the menu bar or next to the clock |

The mouse takes its wheel mode along to the other computer, so set `wheel` on both or on neither.

## Command line

```console
$ les status              # what is connected where
$ les devices             # channel and battery of the devices connected here
$ les move mouse 2        # move one device
$ les notify              # show a test notification on both computers
$ les bench follow 10     # switch the keyboard 10 times and time the mouse
```

## How it works

```mermaid
sequenceDiagram
    participant K as Keyboard
    participant B as Computer 2
    participant A as Computer 1
    participant M as Mouse
    K->>B: connects (you pressed 2)
    B->>A: claim
    A->>B: do you still want it?
    B-->>A: yes
    A->>M: go to channel 2
    M->>B: connects
```

The daemon, `lesd`, checks ten times a second which devices are connected. It does not watch for the Easy-Switch keys, so it cannot miss a quick press. The mouse is moved with one [HID++](https://github.com/Logitech/cpg-docs) command, repeated until the mouse is gone.

- A sleeping mouse moves when it wakes up.
- A mouse you move by hand more than 10 seconds after a switch stays there.
- If the other computer cannot be reached, the mouse stays where it is.

## Troubleshooting

- **What happened?** `lesd.log` is next to `config.toml`.
- **`not permitted` on the Mac**: allow `lesd` in Input Monitoring. Without a signing certificate macOS asks again after every rebuild.
- **The mouse jumps back**: turn off other programs that move it between computers, such as Logitech Flow.
- **Battery stuck at 50%**: older devices like the MX Keys only report rough steps.

<details>
<summary><b>Uninstall</b></summary>

Mac:

```sh
launchctl bootout gui/$UID/com.blockether.lesd
rm ~/Library/LaunchAgents/com.blockether.lesd.plist ~/.local/bin/les ~/.local/bin/lesd
rm -r "/Applications/Easy Switch.app"
```

Windows, in PowerShell:

```powershell
Stop-Process -Name lesd, les-app -ErrorAction SilentlyContinue
Remove-ItemProperty HKCU:\Software\Microsoft\Windows\CurrentVersion\Run lesd
Remove-Item "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Easy Switch.lnk"
Remove-Item -Recurse "$env:LOCALAPPDATA\Programs\logitech-easy-switch"
Remove-Item -Recurse HKCU:\Software\Classes\AppUserModelId\Blockether.les
```

The configuration stays in the folder named above.

</details>

## Development

```sh
cargo clippy --workspace --all-targets
cargo test --workspace
```

`src` has the shared library, the `les` command and the `lesd` daemon; `app` has the settings window, made with [GPUI](https://github.com/zed-industries/gpui).

GPUI's Windows shaders can only be compiled on Windows, so `app/shaders` has them ready-made. After updating GPUI, make them again on a PC with `scripts/compile-shaders.ps1`.

## License

[MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), whichever you prefer. The compiled shaders in `app/shaders` come from GPUI by Zed Industries and are under Apache-2.0 only.

This project is not affiliated with or endorsed by Logitech. Logitech, Easy-Switch, MX Keys and MX Master are trademarks of their owner.
