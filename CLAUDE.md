# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

ClaudesMacro is a single-account macro for the Roblox game Sol's RNG. It reads the Roblox log and the screen, and plays
by sending mouse and keyboard input. `README.md` describes every feature from the user's side.

- `crates/sols-core`: all logic
- `crates/sols-gui`: the egui window (binary `ClaudesMacro`)

Windows is the system it's built and tested on. Linux (Sober client, X11 and Wayland) was only tested with a stand-in for
the game, and the macOS build has never been run on a Mac.

## Commands

```
cargo build --release                                     # target/release/ClaudesMacro(.exe)
cargo test --workspace --locked                           # what CI runs, on all three systems
cargo test -p sols-core rebase_keeps_unsaved_edits        # one test, by name
cargo clippy --workspace --all-targets
cargo clippy --workspace --target aarch64-apple-darwin    # type-checks the macOS code from Windows
rustfmt --edition 2024 <changed files>
```

- CI runs only the tests and release builds, not clippy or rustfmt. `cargo fmt --all` also reformats a line in
  `quest_board.rs` that isn't yours, so format only the files you changed (`rustfmt` on a `mod.rs` or `lib.rs` also
  formats its submodules).
- The Linux code can't be type-checked from Windows (`openssl-sys` needs a Linux OpenSSL). Use a Linux machine or
  container with `pkg-config` and `libssl-dev`.
- `#[ignore]`d tests need a real screenshot, the network or a display. Most take their input from an environment
  variable (`DIALOGUE_SHOT`, `FISHING_FRAMES`, `CHAT_SHOT`...); the test says which.
  `x11_end_to_end` and `wayland_end_to_end` move the mouse and press keys: run the first under Xvfb, the second in a
  headless compositor with `/dev/uinput` and a desktop portal.
- **Starting the program isn't a harmless check**: it installs global hotkeys and keyboard/mouse hooks, can send input to
  Roblox, and shows a message box if another copy is running. Don't start it while a macro is in use on the same machine.
- `CLAUDESMACRO_SECTION=calibration` opens that page first (the page's name in the sidebar).
- Settings, stats, recorded paths and logs go to `data/` next to the executable, so a `cargo run` build has its own in
  `target/debug/data`.

## Architecture

### Threads (`engine.rs`)

`Engine` starts every thread and is the GUI's and the Discord bot's only way in. They share `Shared`: the config
(`ArcSwap`), `SharedState` (live status), `Control` (run state and cancellation) and the task queue.

```
Roblox log -> log thread -> dispatcher --queue_task--> actor -> input
                            (webhooks, stats)            ^
        supervisor, chat, GUI, Discord bot --------------+
```

- **log**: `roblox/logs.rs` tails the file, `parser.rs` turns a line into a stateless `LogFact`, and `interpreter.rs` turns
  facts into `GameEvent`s. Lines from before the macro attached only seed the state and produce no events.
- **dispatcher**: reacts to events with webhooks, stats and tasks. It sends no webhooks and queues no tasks unless the
  macro is running.
- **supervisor**: hotkeys, calibration picks, the relaunch watchdog (the rules are in `watchdog.rs`), saving stats. It
  has to stay quick, so nothing slow like OCR belongs there.
- **chat**: reads the game's chat for merchants and Eden, and notices when the chat is closed.
- **actor**: **the only thread that may send input** (others may only call `input::release_all`). It runs queued tasks by
  priority, including the interval tasks that `Scheduler` adds. With nothing queued it runs the idle activity (fishing,
  Limbo or anti-AFK). The task code in `automation/` runs here. Tasks wait while the game can't be played
  (`SharedState::playing`): not in a server, relaunching, or no picture of the screen.

Start a thread the macro can't do without through `Shared::keep_running`. It reports a crash and starts the thread again.

### Tasks (`automation/`)

Anything the macro does in the game is a `TaskKind` (`automation/tasks.rs`), handled by a function that takes `&mut Ctx`
and returns `Step<T>` (`Result<T, Abort>`).

- Go through `Ctx` for clicks, keys, OCR and waiting. Its input methods check for Stop, Pause and preemption, and focus
  Roblox if it isn't in front, after waiting until the user's hands are off the mouse. `ctx.sleep_ms` can be interrupted,
  `thread::sleep` can't. Code that has to use `input::` directly (drags, the fishing reel) needs its own
  `ctx.checkpoint()` calls.
- `Abort::Stopped`, `Abort::Preempted` and `Abort::Rejoined` (the game joined a server again, so nothing is where the
  task left it) have to propagate. Only `Abort::Failed` may be caught and handled.
- Preemptible tasks can end at any checkpoint when something more important is queued. Only the kinds in
  `Scheduler::retry_soon` run again soon after, from the start. Wrap a sequence that must not be cut in half in
  `ctx.critical(..)`.
- Stop works by bumping `Control`'s epoch: a `Ctx` from an older epoch aborts at its next checkpoint. A relaunch does the
  same.
- `manual` tasks (Run now, tests, the Discord bot) also run while the macro is stopped. Those in
  `again_when_cut_off` go back into the queue when something more important cuts them off.
- `Ctx::cfg` is a snapshot from when the task started.
- A task equal to one that is already queued is dropped.

Walks (`automation/paths.rs`) are recorded key presses replayed on the clock. They only work after `ui::prelude` (unequip
aura, reset character, align camera, normalize zoom, step to the middle of the spawn pad), so a change to the prelude can
break every recorded path. `data/paths` overrides the defaults in `assets/paths`.

Nothing checks where the character is, except at a walk's stops: places where it stood still during a recording "from
above". There `automation/landmarks.rs` compares the edges of the blocks around the character with a saved map, steps exactly
onto the place, and the walk goes on from another stop if that's where the character is (a failed jump). It only works with
the camera looking straight down, and the game hides many prompts ("E Talk") from there, so the camera is tilted back after
the last stop. A walk without VIP takes longer, but a jump doesn't, so it gets less far.

### Adding a task

The compiler points out `priority()`, `label()` and `run_kind()`. It doesn't point out these:

- `preemptible`, `needs_clear_screen`, `may_start_dialogue` and `moves_character` in `tasks.rs` are `matches!` lists.
  `moves_character` makes the idle activity walk back to its place.
- `enters_game` and `again_when_cut_off` in `tasks.rs`: `matches!` lists as well
- Interval tasks: `Scheduler::start`, `due_tasks` and `retry_soon` in `engine.rs`
- The task order in `README.md`, which a test compares with `priority()`
- The tutorial: the places the task needs in `FEATURES` and its walk in `walks_in_use` (`tutorial/checks.rs`). A test checks
  that the windowed preset has all of those places
- Run now: `run_now_actions` (`tabs/status.rs`), and `RUN_ACTIONS` with `run_action` (`discord/bot/commands.rs`)

### Settings (`config/`)

- Read the macro's own JSON files with `util::load_saved`: it keeps a damaged file as `<name>.broken-<time>`, so the next
  save doesn't wipe it out.
- Every config struct is `#[serde(default)]`, so old files keep loading. Renamed or moved fields are migrated in
  `Config::normalize`, which also adds the missing entry for each known biome, merchant, quest type and path slot.
- The Discord bot's `/settings` and the GUI's "Show changes" window are generated from the config's JSON form, so a new
  field appears there by itself. Add it to `LABELS` in `labels.rs` if the generated name reads badly. A new top-level
  section needs an entry in `SECTIONS` there and in `SECTION_PAGES` (`sols-gui/src/diff.rs`).
- The GUI edits `App::draft`, and nothing applies until it's saved. The config can change underneath it (Discord,
  calibration picks); `settings::rebase` merges that into the draft.
- Calibration isn't part of the draft: the engine saves it directly, and `apply_config` keeps the live one.

### Calibration and vision

- The positions of buttons and text aren't hard-coded. They're named keys in `config/calibration.rs` (`KEYS`), stored as
  fractions of Roblox's client area. Preset values are pixels on a 1920x1080 monitor, relative to that monitor's corner.
  A preset is only applied to a window that `Preset::fit` accepts.
- A key added to a preset reaches existing users by itself (`top_up_preset`). Keys without a preset value have to be picked
  by the user, so check `ctx.has_key` or handle the failure from `ctx.point`.
- OCR differs between Windows (Windows.Media.Ocr) and Linux/macOS (Tesseract) and misreads letters. Match game text with
  `platform/fuzzy.rs` and the lookups in `data/`, not with `==`. `data/game_text.rs` undoes the misreadings that always
  come out the same ("Lucl<y").
- Image checks are plain functions on a `Frame`, tested with screenshots in `crates/sols-core/tests/fixtures`. When one
  fails in the game, add the screenshot as a fixture: only the part that matters, without player names.
- Save a picture of a failure with `ctx.save_shot`. `tracking/cleanup.rs` recognizes the names it gives them and deletes the
  oldest.

### Platform code (`platform/`)

The modules in `platform/` are shared; `platform/sys/{windows,linux,macos}` are the backends behind them, and `sys/unix` is
shared by Linux and macOS. Windows has its own `input.rs`; the other two use `platform/input.rs` on top of their backend. A
function added to one backend usually has to be added to all three.

`sys/linux` has two backends and picks one at runtime (`is_wayland`, overridden by `CLAUDESMACRO_BACKEND=x11|wayland`):
Sober is an X11 window in an X11 session and a Wayland window in a Wayland session. `wayland/mod.rs` explains how each
part works there. Things that differ from every other backend:

- The macro sees only the monitor the user shared, and screen coordinates count from its corner. Compositors use logical
  units instead; `wayland/geometry.rs` converts them, so never mix the two.
- What the user still has to allow comes from `platform/setup.rs`, and the Status page shows it with buttons.
- The GNOME extension (`assets/gnome-extension`) is embedded in the program. After changing it, users see it as missing
  and have to install it again.
- KWin and GNOME tell a game about an absolute jump of the pointer as a movement of zero, so `input.rs` moves it like an
  ordinary mouse where it can. The absolute device must have nothing but position and three buttons, or the kernel takes
  it for a joystick.
- Never name a size in the PipeWire format (`pipewire.rs`): KWin resizes a virtual screen to it.

Sober, with either backend, runs Roblox's Android app:

- It joins a private server from `roblox://experiences/start?placeId=..&linkCode=..` and opens its home screen for the
  desktop form (`links.rs`). Relaunch notices that from the log (no join after Sober started) and tries the next form.
- Relaunch starts it with `systemd-run --user`, because Sober that inherits a finite `RLIMIT_RTTIME` quits while it joins.
  The macro's PipeWire client leaves out the realtime module, which would set one for the whole program.
- Any process whose name starts with "sober" counts as Sober, so don't give a test binary such a name: relaunch code
  would close it.

### GUI (`sols-gui`)

- All pages draw from one `App`, and the same page can be open in several tabs and windows at once. State that belongs to
  a page goes in `App`.
- Buttons that delete something the user made ask first (`widgets::ask_first`).
- The tutorial (`tutorial/steps.rs`) quotes buttons and settings in `**bold**`, and tests check that the pages' source
  still has that exact text and every outlined `Spot`. Renaming a button means updating the tutorial.
- Never call `ctx.request_repaint_of`, or anything else that writes the egui context, inside an `input(|i| ..)` closure: it
  deadlocks.

## Releases

**Pushing a new `## vX.Y.Z` heading in `changelogs.md` to `main` publishes a release**, and the updater offers it to every
user. Don't push one without being asked.

- The version in `Cargo.toml` has to match the heading, or CI fails. Update `Cargo.lock` too, since CI builds with
  `--locked`. A suffix such as `-beta.1` makes it a pre-release.
- The updater (`update.rs`) depends on the release file names (`-win-x64.exe`, `-linux-x64.tar.gz`,
  `-macos-universal.zip`) and on what's inside them.
- Changelog entries are written for players. The first sentence of each entry that starts in **bold** is a highlight in the
  update prompt.
- Bug fixes start with "Fixed" and name the problem ("Fixed fishing pathing not walking to the water"). Features say
  what's new ("Added ...", "There's a ...").
