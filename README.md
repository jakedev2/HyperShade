# HyperShade 1.0.0

Lightweight Rust launcher (formerly "HyperShade Companion"). Glassy coral dashboard UI.

## What it does

- **Launch Roblox** opens the Roblox app via its normal `roblox-player:` launch link (falls back to roblox.com).
  If "Start HyperShade.exe with Roblox" is on (default), it then starts
  a backend (next to `HyperShade.exe`) automatically, 2 seconds after Roblox is detected.
  It uses a normal Windows shell launch, so a UAC prompt appears if HyperShade.exe asks for admin.
- Detects Roblox Player automatically; checklist + ring on the dashboard show what's ready.
- ReShade setup page: downloads the official ReShade 6.8.0 installer from reshade.me and opens it with a
  standalone app you pick preselected (unchanged from the old app, including the same blocked targets).
- Live memory readout of HyperShade itself.
- Effects tab: install or remove effect packs (qUINT, iMMERSE, prod80, AstrayFX, ReShade official shaders, OtisFX). Each installed pack has an Effects dropdown with a switch per effect. A switched-off effect's .fx file is renamed to .fx.off, which ReShade ignores. Use Reload effects in ReShade after switching. They go into `reshade-shaders` next to the selected backend's program, under `Shaders\<pack>` and `Textures\<pack>`.
- Rounded window corners use Windows 11's built-in window rounding (Windows 10 keeps square corners).
- ReShade automatically targets the selected backend (no app picker needed).
- Themes: dark/light mode and six accent colours (blue by default) in Settings > Appearance; the choice is saved.
- Settings are saved in `%LOCALAPPDATA%\HyperShade\settings.json` (old `%LOCALAPPDATA%\HyperShade\settings.json` is read once if present).
  The activity log is `%LOCALAPPDATA%\HyperShade\activity.log`.

## Build (Windows)

1. Install Rust from https://rustup.rs (default MSVC toolchain; needs the Visual Studio C++ Build Tools).
2. Optional: Inno Setup 6 for the installer.
3. In PowerShell: `.\build.ps1`

Output: `target\release\HyperShade.exe` (+ `dist\HyperShade-Setup-1.0.0.exe` if Inno Setup is installed).
Keep the `Backends` folder next to the exe when running it without the installer.

`HyperShade.exe` in this folder is a ready-made x86_64 Windows build (cross-compiled on Linux, not run on real Windows). It sits next to `Backends`, so it works as-is.

## Why it's light

- Slint with the **software renderer** (no GPU/OpenGL context, no browser engine/WebView2).
- Only dirty regions repaint; the window is idle between clicks. One 2-second timer samples memory.
- Images are pre-decoded at build time; the ring, sparkline and themed backdrop are small CPU-drawn bitmaps.
- No HTTP/TLS stack: downloads use the `curl.exe` that ships with Windows 10/11 (PowerShell as fallback).
- Release profile: size-optimised, fat LTO, `panic = "abort"`, stripped.

## Cross-compile (Linux)

`rustup target add x86_64-pc-windows-gnu`, install `gcc-mingw-w64-x86-64`, then
`cargo build --release --target x86_64-pc-windows-gnu` with
`[target.x86_64-pc-windows-gnu] linker = "x86_64-w64-mingw32-gcc-posix"` in `.cargo/config.toml`.

## Dev preview (no display needed)

`cargo run --release --example preview -- 0 out.ppm` renders page 0/1/2 to an image (Linux/macOS).
`tools_gen_assets.py` regenerates the icons and background in `ui/img` (needs Pillow + numpy).

## Installer layout (what gets installed where)

| Item | Location |
|---|---|
| `HyperShade.exe` (launcher, the only exe you run) | `%LOCALAPPDATA%\Programs\HyperShade\` |
| Backends you add | `%LOCALAPPDATA%\HyperShade\Backends\<name>\` (or `Backends\` next to the exe) |
| Settings, activity log | `%LOCALAPPDATA%\HyperShade\` |

The launcher checks `%LOCALAPPDATA%\HyperShade\Backends\HyperShade.exe` first, then the folder it runs from.
The installer is per-user, so it needs no admin rights. Run `build.ps1` to produce `dist\HyperShade-Setup-1.0.0.exe` (needs Inno Setup 6).

## ReShade install

The ReShade step copies ReShade 6.8.0's DXGI DLL (`dxgi.dll`), `ReShade.ini` and the core effects from `assets/ReShade` into the shader tool's folder. Those files are compiled into the exe. Effects added on the Effects tab go into `reshade-shaders\Shaders\<pack>`.

ReShade hooks DirectX 10, 11 and 12 applications only. The shader tool needs to use one of those APIs for shaders to apply.

## Effects preview

Opening "Preview effects" on a pack downloads it once into `%LOCALAPPDATA%\HyperShade\Downloads\fx-<pack>` and lists its effects. Install reuses that download. The Effects tab scrolls.

## Effects library

The Effects tab reads from a bundled shader library. Put the library zip at `assets\ReShadeLibrary.zip` in the project before running `build.ps1`, or place it at `%LOCALAPPDATA%\HyperShade\ReShadeLibrary.zip`. The zip contains `Shaders\` and `Textures\` folders. The installer copies it to `%LOCALAPPDATA%\HyperShade\` if it's present.

On first launch HyperShade unpacks the zip into `%LOCALAPPDATA%\HyperShade\Library` (using `tar.exe`, falling back to PowerShell). Each folder under `Shaders` becomes a pack. Loose `.fx` files at the root become "ReShade core". Install all copies every pack. Search filters packs and effects by name. Packs keep their folder layout, so shaders that include headers relative to `Shaders\` still resolve. A pack that includes another pack's headers needs that pack installed too, so use Install all for those.

ReShade loads every installed effect file when it starts, so installing all 500+ effects makes startup slower. Use the switches to turn off effects you don't use.

The library zip can be named `ReShadeLibrary.zip` or `reshade-shaders.zip`. HyperShade looks for it in this order: the zip chosen with **Choose library zip…**, the app data folder, the exe's assets folder, then your Downloads folder.

## ReShade menu style

The in-game ReShade menu is styled automatically to match HyperShade (rounded corners, and colours from your accent colour and light/dark mode). It uses ReShade's "Custom Advanced" style (`StyleIndex=4`) and writes only the `[STYLE]` section of `ReShade.ini`. The style is applied after installing ReShade, whenever HyperShade starts, on every Launch Roblox, and whenever you change the accent or mode. Changes made in ReShade's own style settings are reset the next time one of those happens. Restart the game to see a new accent. ReShade draws its own menu, so the layout and widgets are ReShade's own.

## Performance (Settings > Performance)

- **Lean mode** (default on) sets `SkipLoadingDisabledEffects=1` in `ReShade.ini`. ReShade then loads only effects that are switched on. Without it, ReShade loads every installed effect file and keeps its textures in GPU memory even while the effects are off, which is costly if you used Install all. It is re-applied on every launch. To enable an effect that is not loaded, use ReShade's **Force load effects** button.
- **Turn off all effects** renames every installed effect to `.fx.off`, so ReShade loads none of them. Use it to get a clean baseline.
- **ReShade enabled** pauses ReShade by renaming `dxgi.dll` to `dxgi.dll.off`, so you can compare FPS with and without it. Restart the game after switching.

- **Always show ReShade FPS counter** (default on) sets `ShowFPS=1` so ReShade's FPS counter stays visible in game with the menu closed. Turn it off here to hide it. It is re-applied on every launch.
- **ReShade menu key** (default Home): click the key button and press the key that should open the ReShade menu, with Ctrl, Shift or Alt if you want a combo. Esc cancels, Reset goes back to Home. It is saved as `KeyOverlay` in `ReShade.ini` and re-applied on every launch. LunarShade always uses Home, so the key can only be changed for other backends such as MV.

## Launch order

After you press Launch Roblox, HyperShade watches for `RobloxPlayerBeta.exe` to start (up to 5 minutes), then waits 2 seconds before starting the shader tool. A backend's `backend.json` can change the 2 seconds with `delay_secs`.


## Backends

The launcher has a **Backend** dropdown on the Dashboard. Every folder inside `Backends` is an option. No backend is included: create a folder there for each one (next to `HyperShade.exe` or in `%LOCALAPPDATA%\HyperShade\Backends`) and they appear in the dropdown. A folder is run by launching its `.exe`, or by its optional `backend.json` (name, exe, args, working_dir, delay_secs, wait_for_roblox). See `Backends\README.txt`. ReShade and the effects install next to the selected backend's program, and switching backend resets any manually chosen ReShade target.

## License and disclaimer

See `DISCLAIMER.txt` (also shown at the bottom of Settings and in the installer). HyperShade does not include or distribute any backend. Download backends only from their official website or Discord.

## Updates and releases

HyperShade checks the [GitHub releases](https://github.com/jakedev2/HyperShade/releases) when it starts, then every 30 minutes. A newer installer downloads in the background. When it's ready, the app asks you to restart and update. If you choose Later, it installs quietly when you close HyperShade.

ReShade updates the same way, using the build with full add-on support. HyperShade reads the newest version from [reshade.me](https://reshade.me), downloads the official add-on setup, and checks that it is unmodified and signed with ReShade's own certificate. It takes `ReShade64.dll` out of the setup, renames it to `dxgi.dll`, and copies it into every backend folder that has ReShade installed. If ReShade is switched off in HyperShade, the file stays named `dxgi.dll.off` and is updated too. A DLL that is in use gets replaced at the next check.

To publish a new version:

1. Change `version` in `Cargo.toml` (for example `1.0.1`).
2. Run `build.ps1`. It makes `dist\HyperShade-Setup-<version>.exe`.
3. Make a GitHub release tagged `v<version>` and attach that installer: `gh release create v1.0.1 dist\HyperShade-Setup-1.0.1.exe`.

The installer's file name must start with `HyperShade-Setup` and end in `.exe`, or the app won't find it.
