# How DocOpen is built, and how to add to it

DocOpen is three things: a notepad, a screenshot tool and a paint editor. It is small and quick, and it never loses work.
A change that makes it none of these better doesn't belong. When this file and the code disagree, fix one of them.

## What it looks like

**The frame.** One slim bar: tabs, then open, new, screenshot, menu. Below it the document fills the window. No sidebar, no
status panels, no document header. A file's name is in its tab and nowhere else; the window is called "DocOpen".

**Where a new thing goes.** The first that fits:

1. A command for the document in front: the `…` menu (`app/top_bar.rs`), with a key if it is used often.
2. A drawing tool: the strip left of the picture (`TOOLS` in `app/paint_bar.rs`) and a letter (`TOOL_KEYS` in `paint/mod.rs`). Its
   settings go in the row above the picture and show only while it is in hand.
3. Something about the whole picture: the *Picture* menu.
4. Something about what is under the mouse: the right-click menu, as well as one of the places above, never only there.
5. A preference: *Settings*. Only when people really differ; otherwise pick the better way.

A new button in the top bar needs a very good reason.

**Colours** come from the `Palette` in `theme.rs`, never from a number in a screen. The accent is for what is on, active or the
one expected answer, not for decoration. Text on it uses `on_accent`. Look at every change in Dark and in Light.

| Use | For |
|---|---|
| `bg`, `bar`, `raised` | the page; the top bar and around a picture; menus and dialogs |
| `button`, `hover`, `press` | a control at rest, under the mouse, held down |
| `border`, `border_strong` | lines between things; edges of things |
| `text`, `muted`, `faint` | what you read; labels and icons; asides |

**Sizes.** Bars are 40 high (`BAR_HEIGHT`), controls 28, menu rows 30. Text is 13.5, headings 17, asides 12. Corners: 6 for
controls, 8 for tabs, 10 for menus and dialogs.

**Widgets** are in `app/widgets.rs`. Use these, and add there what a second place needs too:

| Need | Use |
|---|---|
| Button with only an icon | `icon_button`, always with `name` and a tooltip |
| Menu, right-click menu | `menu_button` (with words on it: `icons::DOWN` behind them), `context_menu`; in them `item`, `check_item`, `divider` |
| On or off | `switch`; in settings `switch_row`. No tick boxes. |
| One of a few | `choice`; one of many: a `ComboBox` with `menu_style` |
| A size | `slider`; where there is little room, only the number (`size_ui` in `app/paint_bar.rs`) |
| The expected answer in a dialog | `primary_button`, one per dialog, on the left |

Icons are characters of the font Windows uses for its own (`theme::icons`); there are no image files. Everything that can be
clicked has a name for screen readers and works with the keyboard.

**Dialogs** (`app/dialogs.rs`) are for questions that can't wait and for errors. Escape means no. A question's buttons say what they
do: "Don't save", not "No". Good news is a toast, which goes by itself. Settings apply at once; there is no OK to forget.

**Words.** Plain and short, about the user's things and not about the program: "Couldn't save notes.txt", then why, then what is
still safe. Sentence case. `…` only when more questions follow.

**Keys.** What Windows users expect. Global: only `Ctrl+Alt+S`. Single letters only while a picture has the keyboard. Every
key is in a menu or a tooltip, and in the README.

## How the code is laid out

`.rs` files in `src/`, by what they know about:

- **No window**: `buffer`, `canvas/`, `file`, `find`, `picture`, `state`, `update`. Plain data in and out, tested directly.
- **Show one of those**: `editor/` a buffer, `paint/` a canvas.
- **The window**: `app/`, one file per part of it. `shell/` is the event loop and the painter, and knows nothing of documents.
- **Windows itself**: `gdi`, `snip/`, `tray/`, `instance`, `autostart`.
- `main.rs` picks the role, window or tray, and starts it.

One responsibility per file. Past about 400 lines, split along a real seam into a folder; don't split into halves or make files
of one function. No layers with a single user, no options nobody sets, no dependency for what a few lines do. A new crate is a
decision: write down in the commit what it saves and what it adds to the size.

Comments say why, or what would go wrong; the code says what. A shortcut taken on purpose says where it stops being enough.

## Adding something

1. **The work** goes in a module without a window, with a test.
2. **The wish** is an `Act` (`app/actions.rs`). Buttons, menus and keys only push one; `run` does it once the frame is drawn.
   From outside the window (another launch, the tray, a thread) it is a `Message` (`app/inbox.rs`) sent with `Post`.
3. **The place** is chosen from the list above, with the shared widgets.
4. **A test** in `app/tests/` does what a user would, with made-up keys and mouse, and checks what the user would notice.
5. **Look at it**: `cargo run --release --example shots -- <folder> [theme] [width]` draws every screen off-screen. Add yours to its
   script. Check Dark, Light and a width of 460.
6. **README** if users should know.

A setting is a field of `Settings` in `state.rs` with a default, and a row in `settings_ui`. Old settings files must still load.

## Rules that protect people's work

There are no backup files, so these are not up for trade:

- Files are written only through `file::write`: a temporary file, then a rename. A failed save leaves the old file as it was.
- What wasn't changed is saved back byte for byte: encoding, line endings, untouched pixels, colour profiles.
- A file that changed on disk is never overwritten without asking. Formats we only read are saved under a new name.
- Everything that closes a tab or the program goes through `request_close` or `request_quit`, which ask first.
- Anything a tab holds must be in the recovery copy (`App::unsaved`), or a crash loses it.
- Nothing is run or trusted because of where it came from: updates only with a valid signature.

## Code that talks to Windows

- State shared with a window procedure is held by a raw pointer (`Box::into_raw`), never by a `Box` or `&mut` next to it. The
  compiler assumes nobody else changes those; in release builds the region picker once never saw the mouse being released.
- Coordinates of the screen are physical pixels. Don't scale them.
- Everything per user is named with the user name, so tests can run beside the real program: start it with another `USERNAME`,
  `APPDATA` and `LOCALAPPDATA`.
- Try message loops with a time limit (`timeout 12 …`), in a release build. A window that covers the screen can lock you out.

## Before it is done

- `cargo test --lib`, and again with `--release` after touching `unsafe`. `cargo clippy --all-targets` says nothing new.
- After changing `canvas/`: `cargo test --release --lib timing -- --ignored --nocapture`. A brush stroke stays under 1 ms on a 4K
  picture. After changing `editor/`: `cargo run --release --example spike_text -- 10`. Typing stays under a few ms in 10 MB.
- After changing `tray/`: `cargo test --release --lib a_delay -- --ignored`, which shows a menu for a moment.
- After changing dependencies: `cargo run --example notices`.
- Memory with an empty window is about 15 MB and the tray 2 MB. If that grows, know why.

## Releasing

Releases are tested, built, signed and published on the maker's computer. GitHub only runs the tests, so the private key never
leaves that computer. It takes Git Bash, `gh` signed in, Inno Setup 6, and the key in `~/.docopen-signing/update-key.pem`.

1. Raise `version` in `Cargo.toml` and run `cargo test --lib`, which puts it in `Cargo.lock` too. Do what "Before it is done" says.
2. Write the release notes, for users, in a file that git doesn't see: what is new, and what to know before installing.
3. Commit, push to `main`, and wait until the tests on GitHub are green.
4. `bash installer/release.sh <notes file>`. It refuses work that isn't committed or isn't on GitHub's `main`, and a version that
   exists already. It makes a draft first and publishes it once all three files are there: `DocOpen-Setup.exe`, `update.json`, `update.json.sig`.
5. Look at the release page, then choose *Check for updates* in an installed copy: the version before offers the new one, the new
   one says it is the newest.

If it stops halfway, delete the draft (`gh release delete v<version>`) and run it again. If a published version is bad, don't
replace its files: release a higher one, because installed copies only ever go up.

Installed copies accept only updates signed with the private key that belongs to `assets/update-key.bin` (made once, with
`installer/new-key.sh`). Lose it, and everyone has to install the next version by hand; leak it, and others can sign updates.
