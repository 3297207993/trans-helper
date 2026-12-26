# trans-helper

[简体中文](README.md) | English

A lightweight, cross-platform desktop translation tool: **freely switch between multiple engines, no sign-in or credentials required, with select-to-translate and system tray support**. Built with Rust and egui/eframe, with all UI components custom-drawn, it supports Windows, macOS, and Linux.

> **Disclaimer**: This project is intended for learning and technical exchange only. Do not use it for any commercial or illegal purposes.

## Features

### Multiple translation engines, ready to use without sign-in

Four switchable translation engines are built in, with no account registration or API key configuration required:

| Engine | Endpoint | Languages | Highlights |
| --- | --- | --- | --- |
| **Google Translate** (default) | `clients5` | All 18 | No credentials, simple structure; recommended as the first choice |
| **Youdao Translate** | Web `webtranslate` SSE | 16 (no Polish or Turkish) | Automatically obtains and signs with a session key |
| **Bing Translate** | Web `ttranslatev3` | All 18 | Automatically fetches and caches short-lived tokens, refreshes and retries when they expire; follows region redirects |
| **DeepL Translate** | `oneshot` | 17 (no Thai) | Uses the same endpoint as the DeepL client; capped at about 1,500 UTF-16 code units per request |

- Supports 18 languages: Simplified Chinese, Traditional Chinese, English, Japanese, Korean, French, German, Spanish, Russian, Portuguese, Italian, Arabic, Thai, Vietnamese, Indonesian, Dutch, Polish, and Turkish.
- The source language can be set to **Auto-detect** or chosen manually.
- Switch engines at any time via the pill-shaped selector at the top; unsupported language options are adjusted automatically for the selected engine.
- Translation requests run asynchronously in the background without blocking the UI; while a translation is in progress, the engine and language selectors are locked to prevent mismatched results.
- If a request fails, the specific reason is shown in the UI, and you can try again after making changes.

### Main window translation workbench

- **Source / Translation cards**: live character counts; the source text is editable, while the translation is read-only and can be selected and copied.
- **One-click copy**: after copying the translation, the button briefly changes to "Copied" as feedback.
- **Swap languages**: swaps the source and target languages and moves the current translation into the source box, making back-translation or further edits easy.
- **Shortcuts and quick actions**:
  - `Ctrl + Enter` (`Cmd + Enter` on macOS) translates immediately.
  - The source card has a "Clear" button.
  - Multi-line input and paste are supported.
- **Adaptive layout**: the source and translation sit side by side in wide windows and stack vertically in narrow ones.
- **Status bar**: shows states such as "Ready / Translating / Translation ready / Translation failed".

### Select-to-Translate

Drag to select text in any application; releasing the mouse translates it right next to the cursor:

1. **Trigger a selection**: hold the left mouse button and drag more than 6 pixels, then release. Empty content, selections longer than 600 characters, and selections consisting only of digits or symbols are ignored; selecting text within this app's own window does not trigger a duplicate popup.
2. **Read the selection**: text is read directly through system accessibility APIs where possible, without simulating keystrokes, typically taking only tens of milliseconds; if the control is unsupported or returns no text, it falls back to the clipboard (simulating `Ctrl+C`).
3. **Two-step popup**:
   - A **toolbar** first appears next to the cursor with three actions: "Translate", "Open in Main Window", and "Copy"; no translation request is sent at this point.
   - After clicking "Translate", the same popup expands into a **translation card** showing the source text and translation, with "Copy Translation" and "Open in Main Window"; on failure, a "Retry" action is offered.
   - "Open in Main Window" brings the source text into the main window and translates it immediately.
4. **Automatic translation direction**:
   - Selected Chinese without kana → translated into English.
   - Any other text → translated into the main window's current target language; if that target language is English, it is translated into Simplified Chinese instead.
   - The result is then automatically adjusted to a language supported by the current engine.
5. **Thoughtful interaction details**:
   - The popup appears near the bottom-right of the cursor and automatically flips or clamps back into the current monitor's work area near screen edges; Windows supports multiple monitors and high-DPI scaling.
   - The toolbar and the translation card each have a dotted drag handle (on the left of the toolbar and at the top center of the card): press and drag the handle to move the window anywhere; after moving the toolbar, "Translate" expands the card at the dragged position. All other areas keep their usual click, text-selection, and scrolling behavior.
   - Pressing `Esc`, clicking the close button, clicking outside the popup, or starting to type in the source window closes it automatically.
   - On Windows and Linux/X11 the popup never steals focus from the source window when shown or clicked, so you can keep editing the selected text right after selecting it (on those platforms the popup closes on outside click / typing instead of on focus loss).
   - The popup is pre-created hidden at startup and simply moved into view on selection, so no new windows are created each time; on Windows, system transition animations are disabled for a snappier appearance.
   - The popup follows the main window's light / dark theme.

Platform-specific accessibility implementations:

| Platform | Accessibility capture | Global selection listener |
| --- | --- | --- |
| Windows | UI Automation (`TextPattern`, skips password fields automatically) | Low-level mouse hook |
| macOS | Accessibility API (`AXUIElement`, requires Accessibility permission) | `CGEventTap` (requires Accessibility permission) |
| Linux | AT-SPI2 (over D-Bus) | X11 `XRecord` |

> If accessibility capture fails, it automatically falls back to the clipboard approach, so select-to-translate still works even when some controls don't support accessibility APIs.

### System tray and window management

- **Windows / macOS**:
  - Left-click the tray icon to toggle the main window; when the main window is visible, clicking the close button hides it to the tray instead of quitting.
  - The right-click menu provides "Show Main Window", "Select-to-Translate" (can be turned on or off at any time), and "Quit".
  - Select-to-translate keeps working while the main window is hidden in the tray.
- **Linux**: No system tray for now, to avoid gtk / libappindicator system dependencies; closing the window quits the app, and select-to-translate is enabled by default.
- If the tray or global selection listener fails to initialize, the app degrades gracefully without affecting main-window translation or other features.

### Look and feel

- Supports **light / dark** themes; follows the system theme on first launch, with a button in the top-right corner to switch manually.
- A complete semantic color palette in a cool-toned paper style, with custom-drawn buttons, cards, icons, dropdown selectors, and other components.
- Automatically loads system Chinese fonts (Microsoft YaHei, PingFang, Noto Sans CJK, etc.), with a dedicated bold weight for headings and buttons.
- On Windows, both the executable and the window embed the app icon, and release builds use the GUI subsystem so no console window appears at launch.

## Platform support at a glance

| Capability | Windows | macOS | Linux |
| --- | --- | --- | --- |
| Main window translation | ✅ | ✅ | ✅ |
| Select-to-Translate | ✅ | ✅ (requires Accessibility permission) | ✅ (X11 session) |
| System tray / hide to tray | ✅ | ✅ | ❌ (quits on close) |
| Release artifacts | `windows-x64.zip` | `macos-arm64.tar.gz` | `linux-x64.tar.gz` |

> The global selection listener on Linux is based on X11 and may not work in Wayland sessions.

## Quick start

### Requirements

- A recent Rust stable toolchain (the project uses the Rust 2024 edition).

### Run

```bash
cargo run --release
```

### Linux build dependencies (Debian / Ubuntu)

```bash
sudo apt-get update
sudo apt-get install -y --no-install-recommends \
  pkg-config libxkbcommon-dev libxkbcommon-x11-dev \
  libx11-dev libxcb1-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev \
  libxdo-dev libxtst-dev libxrandr-dev libxi-dev libxcursor-dev libwayland-dev
```

On macOS, the first time you use select-to-translate, go to **System Settings → Privacy & Security → Accessibility** to grant permission to this app.

### Tests

```bash
# Local unit tests; no network required
cargo test --locked --lib --bins

# Integration tests that send real requests to each translation platform; network required (configure a proxy if needed)
cargo test --locked --tests -- --nocapture
```

Integration tests are affected by upstream API changes, network conditions, and rate limits. CI runs only local unit tests by default; integration tests must be triggered manually.

### Release

Pushing a tag matching `v*` triggers GitHub Actions to automatically build release binaries for Windows x64, macOS ARM64, and Linux x64, and create a GitHub Release.

## Using as a Rust library

The project also exports a library crate. All engines implement the unified `Translator` trait, and callers only need the unified `Lang` enum:

```rust
use trans_helper::{Engine, Lang, Translator};

let engine = Engine::Google.create();
let translated = engine
    .translate("hello world", None, Lang::ZhHans) // None means auto-detect the source language
    .await?;
```

In addition to the desktop-switchable `Engine::Google`, `Engine::Youdao`, `Engine::Bing`, and `Engine::DeepL`, the library also provides the `Engine::GoogleGtx` fallback endpoint.

## Notes and known limitations

- **Unofficial APIs**: All engines use undocumented, login-free endpoints called by the frontends of the respective translation websites. There is no official SLA, and they may rate-limit, change, or stop working; use them only in personal tools or within authorized scope. The Google `gtx` endpoint is more prone to rate limiting, so it is not included in the UI engine list; the DeepL endpoint may need adjustments as client versions are updated.
- **Network and proxy**: Translation requests need to reach the corresponding online services; a proxy can be configured via the `HTTP_PROXY` / `HTTPS_PROXY` environment variables.
- **No saved history or settings**: The app does not record translation history, and choices such as engine, languages, and theme only last for the current run.
- **Selection length**: To keep the app lightweight and responsive, select-to-translate only handles selections of up to 600 characters; use the main window for longer text.
- **Clipboard fallback**: When accessibility APIs are unavailable, the app simulates a copy operation, which may overwrite the existing clipboard contents.

## Project structure

```text
src/
├── main.rs            # Desktop entry point
├── lib.rs             # Library crate root
├── translator/        # Translation engines: Translator trait, Lang, Engine, and per-platform implementations
├── app/               # Desktop UI: main window, selection popup, tray, theme, and custom widgets
│   ├── capture/       # Accessibility text capture: Windows UIA / macOS AX / Linux AT-SPI2
│   ├── widgets/       # Cards, buttons, language selectors, brand bar, status bar, etc.
│   └── ...
└── util.rs            # Shared utility functions
docs/接口文档.md        # Research and live-test notes on the login-free translation APIs
tests/                 # Integration tests for the APIs and engines (require internet access)
```

## Related documentation

- [Translation API Documentation](docs/接口文档.md) (in Chinese): research notes, request formats, and live-test records for each platform's login-free endpoints.

## License

This project is open source under the [MIT License](LICENSE).
