# RBC Macro for Windows

[Download the latest Windows release](https://github.com/1k1u1b1a/bssrbc/releases/latest) or [download the public source ZIP](https://github.com/1k1u1b1a/bssrbc/archive/refs/heads/main.zip). The build instructions and model requirements below apply to the source edition. Published executables may differ.

RBC Macro automates Robo Bear Challenge runs in Bee Swarm Simulator. Rust handles input, Windows OCR and image processing. A React interface runs in WebView2.

This source edition builds without any AI model. The first build needs internet access to install dependencies and the ONNX Runtime libraries. The application never downloads model weights.

## Build and run

Use 64-bit Windows 10 or 11 with the following tools.

- Node.js 24 or 26 and npm
- Rust for x86_64-pc-windows-msvc through rustup (tested with Rust 1.98.1)
- Visual Studio Build Tools with Desktop development with C++ and the Windows SDK, including rc.exe
- Microsoft Edge WebView2 Runtime, the x64 Visual C++ Redistributable and English (US) OCR support

Extract the entire archive or clone the repository. Open PowerShell in the folder containing package.json and run

```powershell
npm ci
npm run build:debug
.\rbc-macro.exe
```

Keep DirectML.dll beside rbc-macro.exe. The build copies both files to the project root and embeds the UI in the executable. For an optimized local build use `npm run build:desktop`. A standalone Cargo build on a fresh checkout skips the frontend and asset manifest generation.

For UI development run `npm run dev` and then `npm run desktop:dev` in a second terminal. The browser preview alone has no native bridge. To run the regression suite after building, use

```powershell
node --test tests/*.test.mjs
cargo test --locked --manifest-path desktop/Cargo.toml --bin rbc-macro
```

Some ignored tests require local reference captures, installed components, an open game or compatible models. Those inputs are outside this repository.

## Detection and round limits

| Feature | Without models | With a compatible local model |
| --- | --- | --- |
| Target Practice | Orange and neon ring matching | Same built-in detector |
| Sprinkler alignment | Cyan pixel detection | Same built-in detector |
| Cogmower avoidance and Smiley | Unavailable | Ground model |
| Round 10 combat | Disabled | Ground model |
| Round 10 detection | Unavailable | Ground model and `model/aerial.onnx` |

To enable optional detection, put a trusted ground model in `model/best.onnx` next to the executable and restart the app. For Round 10 detection, also add `model/aerial.onnx` and restart. Settings shows which detectors loaded. The two JSON files in model contain field boundaries.

At startup the app checks the model interface and runs a sample inference. Missing, unreadable or incompatible ground models limit the round aim to 9 and clear manual starts at round 10 or above, including saved overrides. After round 9 the macro may enter the next selection screen to spend remaining cogs and quit. It does not start round 10 combat. A compatible ground model restores the standard preset limits (Red up to 14, Blue and White up to 9) and manual round selection. Without Round 10 detection, the macro checks fields on foot.

The expected input is a single float32 tensor named `images` with shape `[1, 3, S, S]` and RGB values scaled to 0–1. Use a static square size. The reference ground format is `[1, N, 6]` with pixel corners, score and class ID (0 Cogmower, 1 Smiley, 2 Mechsquito). The reference output format for Round 10 detection is `[1, 5, N]` with center, size and Cogmower score. Passing validation cannot guarantee correct class labels or accuracy.

## Operation and privacy

Open Roblox Player and use English game text. Use a 1920×1080 display or a 1920×1009 game window. OCR and clicks can vary with display scaling, window size and game changes. F1 starts or resumes, F2 pauses and F3 stops by default. Some diagnostic controls move the character. Automated tests do not establish live gameplay reliability, especially for round 10 or multiple Windows sessions.

This edition has no telemetry client or automatic updater. Settings and logs use `%APPDATA%\RBC-Macro-Source`. The WebView2 profile uses `%LOCALAPPDATA%\RBC-Macro-Source`. Alt sessions use local Windows named pipes. Roblox joins use the configured server. Optional Discord reports are off by default and use the destination you configure. If enabled, image reports can show in-game names or chat. Treat settings files, logs and screenshots as private.

## Acknowledgments

- [Natro Macro](https://github.com/NatroTeam/NatroMacro) by NatroTeam and contributors. The Rust adaptations include planter data, planning, vision and movement routines, HUD checks and timing. See the [upstream GPL v3 text](notices/NatroMacro-GPL-3.0.txt).
- [DigitMatch](https://github.com/ninjubaer/DigitMatch/tree/8d5d9d2) by ninjubaer, revision 8d5d9d2, for the digit matching templates used by the HUD reader.
- Bee Swarm Simulator and its game artwork belong to their respective creators. This is an independent project.
