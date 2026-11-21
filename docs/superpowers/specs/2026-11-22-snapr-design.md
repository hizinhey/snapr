# snapr — Design Spec

Date: 2026-11-22
Status: Draft, awaiting user review

## 1. Goal

A lightweight macOS screenshot tool written in Rust. The user presses a global
hotkey (`Cmd+Shift+S`), drags to select a screen region, quickly annotates it
with basic editing tools, then copies it to the clipboard (`Ctrl+C`) or saves
it to a file.

Primary constraint: **as light on the machine as possible** (small binary,
minimal idle RAM, no GPU/webview).

Future goal: be portable to Ubuntu without rewriting the core.

## 2. Decisions

| Topic | Decision |
|---|---|
| Language | Rust |
| UI stack | Native AppKit via `objc2` crates. No egui, Tauri, or webview. |
| App form | Menu bar app (`NSStatusItem`), no Dock icon (`NSApplicationActivationPolicyAccessory`) |
| Hotkey | Global, default `Cmd+Shift+S`, configurable |
| Rendering | CPU only. Shapes rendered by `tiny-skia` into an RGBA buffer; macOS layer only blits it |
| Edit tools | Arrow, Rectangle, Ellipse, Pen, Highlight, Text, Blur/Pixelate, color + stroke width, undo/redo |
| Quick save | `Cmd+S` writes PNG to Desktop with timestamp name |
| Save As | Dialog, PNG or JPG |
| Platforms | macOS now; Linux later via a `Platform` trait |

## 3. Architecture

Cargo workspace with a hard boundary between portable logic and OS code.

```
snapr/
├─ Cargo.toml                 # workspace
├─ snapr-core/                # pure Rust, no OS deps, unit tested
│  └─ src/
│     ├─ lib.rs
│     ├─ platform.rs          # Platform trait + shared types (Image, Rect, Hotkey)
│     ├─ app.rs               # state machine: Idle → Capturing → Selecting → Editing
│     ├─ shapes.rs            # shape model: Arrow, Rect, Ellipse, Pen, Text, Highlight, Blur
│     ├─ render.rs            # tiny-skia: base image + shapes → RGBA buffer
│     ├─ history.rs           # undo/redo
│     ├─ imageops.rs          # pixelate / blur on RGBA buffers, PNG/JPG encode
│     └─ config.rs            # TOML config
├─ snapr-macos/               # binary crate, all objc2 / FFI code
│  └─ src/
│     ├─ main.rs              # NSApplication setup, run loop, CLI flags
│     ├─ hotkey.rs            # Carbon RegisterEventHotKey
│     ├─ capture.rs           # screen capture of the display under the cursor
│     ├─ overlay.rs           # borderless NSWindow: dim + region drag
│     ├─ editor.rs            # editor NSWindow, NSView blit, toolbar, input events
│     ├─ clipboard.rs         # NSPasteboard (PNG)
│     ├─ dialogs.rs           # NSSavePanel
│     ├─ menubar.rs           # NSStatusItem + menu
│     ├─ notify.rs            # user notifications / error alerts
│     └─ permission.rs        # Screen Recording permission check
└─ docs/superpowers/specs/
```

`snapr-linux/` is a future crate implementing the same `Platform` trait.

### 3.1 Platform trait

`app.rs` depends only on this trait, never on AppKit.

```rust
pub trait Platform {
    fn register_hotkey(&self, combo: Hotkey, on_press: Box<dyn Fn()>) -> Result<(), PlatformError>;
    fn capture_screen(&self) -> Result<Image, PlatformError>;          // display under cursor, native pixels
    fn select_region(&self, frozen: &Image) -> Option<Rect>;           // overlay; None = cancelled
    fn show_editor(&self, session: EditorSession);
    fn set_clipboard_png(&self, png: &[u8]) -> Result<(), PlatformError>;
    fn save_dialog(&self, suggested_name: &str) -> Option<PathBuf>;
    fn install_tray(&self, menu: TrayMenu);
    fn notify(&self, message: &str);
}
```

The exact signatures may be adjusted during planning (callbacks vs. channel for
events); the boundary — core never imports OS code — is fixed.

### 3.2 Rendering model

- `snapr-core::render` draws the cropped base image plus all shapes into one
  RGBA buffer with `tiny-skia`.
- The editor view displays that buffer (blit via `CGImage`/`CGContextDrawImage`).
- Export (clipboard, PNG, JPG) uses the **same** render function at native
  pixel resolution, so exported pixels match what is displayed.
- Shapes are stored in logical (point) coordinates and scaled by the display
  scale factor at render time. Export is at native Retina pixel resolution.
- Blur/Pixelate is a shape whose effect samples the base image (not other
  shapes) within its rect.

### 3.3 Lightness rules

- Idle: only the status item and hotkey handler exist. No windows, no image buffers.
- Capture the display once at hotkey press; the overlay shows that frozen image.
- On Copy / Save / Esc: close all windows, drop all buffers.
- No GPU, no Metal, no webview. Core Graphics (CPU) only.
- Release profile: `opt-level = "z"`, `lto = true`, `codegen-units = 1`,
  `strip = true`, `panic = "abort"`.
- Target: binary a few MB; idle RSS roughly 10–20 MB (to be measured, not a hard guarantee).

## 4. Flow

```
Idle ──hotkey──► Capturing ──► Selecting ──mouse up──► Editing ──► Idle
                    │             │                       │
                    │ no perm     │ Esc / right-click     │ Esc / Copy / Save
                    ▼             ▼                       ▼
                 guidance        Idle                 free buffers
```

1. **Capturing** — capture the display containing the mouse cursor at native
   resolution (multi-monitor: that display only).
2. **Selecting** — borderless overlay covers that display, frozen image dimmed
   ~40%. Dragging reveals the region at full brightness with a `W × H` label
   near the cursor. Holding `Space` while dragging moves the region.
   `Esc` or right-click cancels. A region smaller than 3×3 px counts as cancel.
3. **Editing** — on mouse up, the editor window appears exactly over the
   selected region (no visual jump). A floating toolbar sits below the region;
   if there is no room it moves above or inside the region.
4. **Finish** — Copy, Save, or Esc closes everything and returns to Idle.

While not Idle, further hotkey presses are ignored.

## 5. Editor

### 5.1 Tools

| Tool | Key | Notes |
|---|---|---|
| Arrow | `A` | drag start → end |
| Rectangle | `R` | `Shift` = square |
| Ellipse | `E` | `Shift` = circle |
| Pen | `P` | freehand |
| Highlight | `H` | thick, semi-transparent stroke |
| Text | `T` | click to place; `Enter` = newline; `Esc` or click outside commits |
| Blur/Pixelate | `B` | drag a region; default effect is pixelate |

- Existing shapes can be selected, moved, and deleted (`Delete`).
- Toolbar: tool buttons, 6 preset colors, 3 stroke widths, Undo, Redo, Copy, Save, Save As.
- Defaults come from config.

### 5.2 Shortcuts

| Action | Shortcut |
|---|---|
| Copy to clipboard and close | `Ctrl+C` (also `Cmd+C`) |
| Quick save PNG to Desktop and close | `Cmd+S` |
| Save As (PNG/JPG dialog) | `Cmd+Shift+S` in editor, or toolbar button |
| Undo / Redo | `Cmd+Z` / `Cmd+Shift+Z` |
| Cancel and close | `Esc` |

Quick-save filename: `snapr-YYYY-MM-DD-HH.MM.SS.png`. A small notification shows
the saved path.

## 6. Configuration

`~/.config/snapr/config.toml`, read once at startup. Menu bar has "Open Config"
and "Reload Config". Missing file → defaults. Invalid value → default for that
key plus a notification; the app never fails to start because of config.

```toml
hotkey = "cmd+shift+s"
save_dir = "~/Desktop"
default_color = "#FF3B30"
default_stroke = 3
launch_at_login = false
```

`launch_at_login` is implemented in `snapr-macos` (a user LaunchAgent plist);
it is the only key that has side effects beyond in-memory settings.

## 7. Error handling

| Situation | Behavior |
|---|---|
| Screen Recording permission missing | Alert with a button that opens System Settings → Privacy & Security → Screen Recording; the message says the app may need a restart after granting. |
| Hotkey already taken | Notification + menu bar warning state; instruct to change `hotkey` in config. |
| Region < 3×3 px | Treated as cancel. |
| Hotkey while Selecting/Editing | Ignored. |
| File write fails | Notification with reason; editor stays open for retry or Save As. |
| Clipboard write fails | Notification; editor stays open. |
| Crash/abort during capture | Overlay must not stay stuck. The app is run under a LaunchAgent with `KeepAlive` when `launch_at_login` is on; otherwise the user relaunches it. |

## 8. Testing

**Automated (`snapr-core`)**
- Render each shape type and compare against golden images (small tolerance).
- Undo/redo sequences.
- Pixelate/blur correctness on synthetic buffers.
- Config parsing: defaults, invalid values, hotkey string parsing.
- Point ↔ pixel coordinate conversion at scale 1.0 and 2.0.
- State machine transitions in `app.rs` using a fake `Platform`.

**Manual on a real Mac (`snapr-macos`)** — checklist to be included in the plan:
hotkey while other apps are focused, permission flow, multi-monitor, Retina
and non-Retina, paste of Ctrl+C result into Slack/Preview/Notes, Save/Save As,
and idle memory measurement.

## 9. Future Linux port (not in scope now)

The design only prepares for it: `snapr-core` has no OS dependencies and all OS
access goes through `Platform`. Known Linux issues to address later:

- **Wayland** (Ubuntu default): no generic global hotkey API. Use the
  `GlobalShortcuts` portal where available, otherwise provide a CLI
  (`snapr capture`) that users bind in system settings.
- Screen capture via `xdg-desktop-portal` (may prompt the user).
- No `layer-shell` on GNOME: use a fullscreen window showing the captured image
  for region selection.
- Tray icon via StatusNotifierItem; GNOME needs the AppIndicator extension.

To keep that path open, the macOS binary also accepts `snapr capture` to
trigger a capture in the running instance.

## 10. Out of scope for the first version

Re-crop after selection, numbered step markers, screen recording, cloud upload,
capture history, pinned floating screenshots, Linux implementation.
