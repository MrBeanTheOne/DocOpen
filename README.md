<div align="center">
  <img src="native/assets/logo.png" alt="" width="96" height="96">

  # DocOpen

  **Notepad, screenshots and a paint editor for Windows, in one small program.**

  A 5 MB download. 15 MB of memory with a window open, 2 MB in the tray. No cloud, no account.

  [![Latest release](https://img.shields.io/github/v/release/MrBeanTheOne/DocOpen?label=release&color=6e62f2)](https://github.com/MrBeanTheOne/DocOpen/releases/latest)
  [![License](https://img.shields.io/badge/license-All%20rights%20reserved-lightgrey)](LICENSE)
  [![Platform](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078d4)](#install)

</div>

## What it does

**Notepad.** Tabs, find and replace, word wrap. Opens text, logs, Markdown, JSON, CSV and configuration files as plain
text, ready to edit, also when they are large. Encoding and line endings stay as they were.

**Screenshots.** `Ctrl+Alt+S` for a region, or full screen and all screens from the menu, with a delay of 3, 5 or 10 seconds
if you need it. The picture lands on the clipboard and in a tab, ready to draw on. Switch on *Start with Windows* in *Settings*
to have the shortcut right after a restart.

**Paint.** Brush, eraser, arrow, lines, shapes, text, fill and a colour picker; select, move, crop, copy and paste; rotate,
flip, resize; undo and redo. Opens PNG, JPEG, GIF, BMP, WebP and ICO, saves PNG and JPEG.

**And it looks after your work.** Unsaved tabs are kept every 30 seconds and offered back after a crash. A save either
succeeds completely or leaves the file as it was. A file that something else changed is never overwritten without asking.

Themes: Dark, Light, Black, Midnight, Mocha, or whatever Windows uses, with nine accent colours.

## Install

Get `DocOpen-Setup.exe` from the [latest release](https://github.com/MrBeanTheOne/DocOpen/releases/latest). It needs Windows 10
(2004) or 11, 64-bit, and no administrator. The installer isn't signed with a paid certificate, so Windows SmartScreen may
warn; choose *More info*, then *Run anyway*.

Once a day DocOpen looks here for a new version. It installs one only when you say so, and only if it carries DocOpen's own
signature. You can turn this off in *Settings*.

To make DocOpen the default for a file type, choose it under *Open with*, or in *Settings > Default apps*.

**Coming from 0.17 or older?** Those were a different program that also opened Word, Excel and PDF files. The installer
replaces it; your documents stay where they are, but recent files and settings start afresh.

## Keys

| Keys | |
|---|---|
| `Ctrl+Alt+S` | Screenshot of a region, from anywhere |
| `Ctrl+N`, `Ctrl+Shift+N` | New text, new picture |
| `Ctrl+O`, `Ctrl+S`, `Ctrl+Shift+S` | Open, save, save as |
| `Ctrl+W`, `Ctrl+Tab`, `Ctrl+Shift+Tab` | Close tab, next, previous |
| `Ctrl+F`, `Ctrl+H`, `F3`, `Shift+F3` | Find, replace, next match, previous |
| `Alt+Z` | Word wrap |
| `Ctrl++`, `Ctrl+-`, `Ctrl+0` | Zoom; in pictures `Ctrl+0` fits the window and `Ctrl+1` is actual size |

In pictures: `S` select, `B` brush, `E` eraser, `I` pick a colour, `F` fill, `T` text, `L` line, `A` arrow, `R` rectangle,
`O` ellipse, `[` and `]` for the size. Hold `Shift` for straight lines, squares and circles.

## Building it

Rust and the Windows SDK, and [Inno Setup 6](https://jrsoftware.org/isinfo.php) for the installer. From `native/`:

```powershell
cargo run --release           # the program
cargo test --lib              # the tests, about a second
bash installer/build.sh out   # the installer
```

How the code is organised and how to add to it: [native/STANDARDS.md](native/STANDARDS.md). `installer/release.sh`
builds, signs and publishes a release; installed copies find it within a day and offer to restart into it.

## Licence

Copyright © 2026 Retile. **All rights reserved**, see [LICENSE](LICENSE). The source is there to read; official releases are free
for personal use. The libraries inside are listed in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
