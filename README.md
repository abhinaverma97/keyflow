# Keyflow

A minimal, transparent Windows desktop typing widget built in pure Rust (`Direct2D` + `DirectWrite` + `DirectComposition`).

## Features
- **Desktop-Pinned & Transparent:** Sits on the Windows desktop layer with a true radial Gaussian wallpaper blur (`PaintDesktop` + Direct2D `GaussianBlur`).
- **Flow-State Story Stream:** Shuffles 8 atmospheric, lowercase, symbol-free stories on every launch so every session starts fresh.
- **Instant Home-Screen Activation:** Begins typing automatically when you press the next expected letter on the desktop; stops when you click away or switch focus.
- **Live WPM:** Subtle live WPM readout beneath the caret that brightens while typing.
- **Custom Dark Settings UI:** Right-click the widget or tray icon (or press `Ctrl+,`) to toggle radial blur, adjust blur strength and text size, pick a theme (`Frost`, `Ink`, `Amber`), or toggle `Always on top`.

## Build
```powershell
cargo build --release
```
