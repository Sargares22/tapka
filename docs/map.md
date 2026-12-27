# Where things live

Tapka is one binary, one settings file, a native window for the capsule and one web page for the
settings. Rust + Tauri 2; WebView2 runs only while the settings or the welcome window is open.

## Words

- **Record** — `tests/golden`: what the capsule did while it was a web page, step by step, and the
  pictures of it. Code comments say *the page* for that web page where they keep its ways.
- **Capsule** — the panel on the screen: a borderless layered window at a screen edge that never
  takes focus, drawn by `src/capsule` itself.
- **Core**, **host** — the core (`src/capsule/core.rs`) knows what the capsule shows and what its
  presses do, and nothing of Windows; the host (`src/host.rs`) is the one thread that places and
  shows the window and does what the core asks for. The **view** is what the core draws from.
- **Pill** — the dark strip with the keys inside the capsule's window. The window is larger than
  the pill; where the drawing leaves it clear, presses reach what is behind.
- **Key**, **item** — one button of the pill; an item is its entry in the settings file.
- **Foot** — the end of the pill after the keys. At rest it shows the plus; a tap puts the
  **signs** there for a few seconds: the gear (settings), the arrow (fold) and the **end grip**,
  the handle's strip and bar again as the last part of the pill, which stretches the capsule by whole
  key cells (`length`).
- **Handle** — the bar at the head of the pill. A press on it that moves takes the window along:
  a **carry**; the **slot** is the outline that shows where it will land.
- **Folded** — the capsule shrunk to one key at the edge. That key is carried by a press that
  moves and unfolds on one that does not.
- **Hidden** — the capsule is not on the screen. `wanted` is what the person asked for (the
  tray, or the rule *only without a keyboard*, `tablet_only`); a **snapshot** (Win+Shift+S)
  hides it for a moment whatever `wanted` says.
- **Held key** — a modifier a key keeps down (the action `hold`) until it is tapped again.
- **Mark** — the dot on a key whose program is running.
- **Label** — the name and hint shown beside a key; also where a failure is said.
- **Meter** — a small rounded square under the keys with a percent, filled along its outline:
  the progress of a program the user chose, the number in a file the user chose, or an **AI limit** (*AI usage* in the window),
  the share used of the usage limits of the Claude Code, the Codex or the Antigravity sign-in on this
  machine (`meters` in the settings file, `limit`: `claude`, `chatgpt`, `antigravity-gemini` or
  `antigravity-claude`). A file may also give a second number, drawn as a thin **outer ring**, a
  second outline just outside the square, and lines of **hint**,
  which the meter's label shows under its percent, and lines of **times**: when its writer last read
  the numbers, how long they stay fresh, when they reset. A meter of a file older than it allows is
  **stale**: grey, with its last percent. The keys and
  the meters are parted by the **divider**, a thin line pulled to share the room between them a
  whole meter at a time (`divider`, the share of the room where the keys' part ends). A meter of a program may also carry `app`, the id the
  program gives its windows. A key whose program has a meter shows it as a **ring**
  along its rim. A key of an `open` item without a meter gets the same ring, a **rim**, while its
  program shows progress on its taskbar button, with no setting at all.
- **Task** — something an agent or a script says it is working on: a small file of its own in the
  **tasks folder** (`%USERPROFILE%\.tapka\tasks`, or `TAPKA_TASKS_DIR`). The capsule shows the tasks
  in a **section** of their own between the meters and the foot, only while there is one: name, percent
  or the time of work, and a bar, status in the label. It has at most four **cells**, as many as the work
  area has room for (`layout::task_cells`); with more tasks the last cell says how many more. A task whose file stayed unwritten longer than it allows is
  **stale**, grey with an orange bar; an hour later it leaves the section.
- **Card of programs** — up to eight programs of the machine, all ticked, that *Add* makes keys
  of: the settings window opens it from the quiet line *Find my programs* under the items.
- **Welcome** — the card of programs alone in a small window of its own beside the capsule (the
  **welcome window**), on the first run only. Its end is `tour_done` in the settings file.
- **Tip** — the capsule's label beside the list after the card added keys: *Tap a key*, until the
  first tap on a key or six seconds.
- **Grey key** — a key whose program's exe is gone and was found nowhere else, in several places,
  or only in some other folder (*path repair*, `src/repair.rs`). Its label says so; a tap opens its
  card in the settings window instead of running it, and the card offers the one other place with
  *Use it*. A path found in exactly one place that is a newer version beside the old folder is
  *repaired*: written over the old one in the settings file.
- **Docked panel** — a window of another program that stays above the others and that the user
  ticked to stand under the capsule (`docked` in the settings file: the full path of its program
  and its window class; an older entry is the file name alone). The panel
  moves it there and keeps it there as the capsule moves; one that keeps going back to its own
  place, or that Windows will not let the panel move, is **let be**.

## Files

| File | What lives there |
|---|---|
| `src/main.rs` | App state, the settings window's commands, what the host calls for a press, the settings and welcome windows, tray, the watcher threads, updater |
| `src/config.rs` | The settings file: parsing, writing, ready-made Windows actions (`PRESETS`), ready sets (`BUNDLES`), key sets in files |
| `src/actions.rs` | Pure logic: a tap becomes a list of steps; which items show; the held keys; whose hide a snapshot ends. Tested without Windows |
| `src/win.rs` | Win32: keys, windows, rights, the desktop scan, the running processes of a file name |
| `src/host.rs` | The host of the capsule: one thread that does what it asks for, places and shows its window; the view, the window's place and the carry's landing, pure |
| `src/layout.rs` | Capsule geometry, pure: where the window, the pill and the folded key go |
| `src/limits.rs` | The meters of AI limits: Claude Code's and Codex's sign-ins, the questions to Anthropic and OpenAI, the token renewal, Codex's log of its last run, what each service last told (`limits::read`) |
| `src/agy.rs` | Antigravity's quota: an HTTPS check before launch, then plain pipes and `CREATE_NO_WINDOW`. A sign-in prompt ends the job immediately and triggers another network check. Each report row gives one model group and time window |
| `src/meters.rs` | Where a docked window draws itself (`Reader::drawn`); the meters: a program's progress through UI Automation (its taskbar button, its windows' progress bars) or its window title, the number in a file; the rims of keys whose program shows taskbar progress |
| `src/tasks.rs` | The tasks: where their folder is, a file read into what it says (`scan`), what the capsule shows at a moment, stale and gone included (`shown`) |
| `src/dock.rs` | Docking, pure: which part of a docked window shows, where the docked panels stand under the capsule, which windows stand at its edge, when one that fights back is let be |
| `src/repair.rs` | Path repair, pure but for what the `Machine` it is given answers: which targets are exe paths, the newest sibling version folder that holds the exe, whether a find is the same installation, what the look found (`Same`, `Elsewhere`, none, several), the paths that are lost, the settings text with the old paths put right, the lines the settings window shows about it |
| `src/keys.rs` | Shortcut strings like `win+shift+s` |
| `src/apps.rs`, `src/shellicon.rs` | Installed and pinned programs and their icons; what the card of programs offers |
| `src/autostart.rs`, `src/glyphs.rs` | Start with Windows (the registry); built-in icons |
| `src/stories.rs` | Tests named after user stories |
| `src/capsule/mod.rs`, `src/capsule/core.rs` | The capsule's core: what it shows and does about what happens, pure |
| `src/capsule/press.rs` | The core's presses on the keys: tap, long press, scroll by a finger, a key carried to another place, a key hidden by a fading end |
| `src/capsule/grip.rs` | The core's end grip: its drag a cell at a time, the length saved on the release |
| `src/capsule/label.rs` | The core's label: what it says, where it stands, how it is drawn |
| `src/capsule/meters.rs` | The core's meters: their values by generation, a press, a carry and a sign-in from a meter, the line between keys and meters pulled |
| `src/capsule/tasks.rs` | The core's tasks: a press on one, the bar moved on between the writes of its file |
| `src/capsule/motion.rs` | The core's motions: dips, the lift of a carry, keys stepping aside and arriving, a smooth scroll to a key, a running bar |
| `src/capsule/place.rs` | The core's geometry: the parts of the pill, what is at a point, scrolling, fades, how the keys and meters share the room |
| `src/capsule/ops.rs` | The core's picture: the list of what is drawn, with the page's colours and styles |
| `src/capsule/view.rs` | The core's contract: the view, the events that reach it, the effects it asks for |
| `src/capsule/paint.rs` | The core's contract: the list of what is drawn, the parts, the styles of text |
| `src/capsule/pictures.rs` | The pictures on the keys: the dots of a data address, how a picture reads on its key, pure |
| `src/capsule/draw.rs` | The list of what is drawn, put on a surface through Direct2D and DirectWrite, and the sizes of texts; reads `Op` and nothing else |
| `src/capsule/window.rs` | The capsule's window and the outline of where it lands, on a thread of their own with the core and the drawing: input, carrying, size, scale, frames; talks to the rest by a channel alone |
| `src/capsule/sound.rs` | The click of a key: the bytes of a WAV worked out once, played by Windows from memory |
| `examples/stand.rs` | The stand: the recorded scenes played and drawn without a window, sizes of texts, time of a frame, memory |
| `examples/stand_parts/live.rs`, `examples/stand_parts/probe.rs` | The stand's real window with a host that answers it, and the probe with an injected finger and pen |
| `tests/golden.rs` | Holds `src/capsule` to the record |
| `tests/capsule.rs` | What holds of `src/capsule` and the record does not show: no press stays stuck, every wait ends, nothing sent breaks it |
| `tests/golden/` | The record: sequences of events with what came of them, made-up ones too, scenes and their pictures, pictures on keys, sizes of texts |
| `ui/settings.html` | The settings window, and opened as `settings.html#welcome` the welcome window; all its texts are in the `T` dictionary (ru, en) |
| `glyphs/` | The built-in icons, one SVG each; what each is for is in `glyphs/NOTICE.md` |
| `Cargo.toml`, `tauri.conf.json` | Dependencies; the bundle and the updater |
| `capabilities/default.json` | What the settings and welcome windows are allowed to call |
| `installer/hooks.nsh` | The installer's own steps: autostart is cleared on uninstall |
| `scripts/` | Checks, the checklist, preview, the comparison of the stand's pictures with the record's (`scripts/shots-diff.py`), pictures of the settings window, a look at the panel's windows, icons, the release build, the sync of the public copy |

The settings file is JSON, settings.json, in the panel's data folder
(`%APPDATA%\sargares22.tapka`, or the folder named by `TAPKA_DATA_DIR`). The log, panel.log,
is beside it.

# What leads to what

**The capsule and the program.** `host::start` makes the capsule's window
(`window::Capsule::start`) and one thread that answers it. The window thread turns input into
`view::Event`s for the core and hands what the core asks for (`view::Effect`) to the host; the
rest of the program talks to the host with `host::job` (what places or shows the window, or must
come in order with that) and to the capsule with `host::tell`. For `Effect::Ask` the host takes
`capsule_view` in `src/main.rs` (`host::view`), answers `Event::View`, and, unfolded, writes the
log line `capsule: на капсуле: <keys> | индикаторы: <meters>` when it differs from the last one
(`host::on_capsule`).

**A tap on a key.** The core decides what the press was. An ordinary key asks `Effect::Tap` with
the item's place in the settings file. The plus opens the signs (`Effect::Foot`), the arrow asks
`Effect::Fold`; the gear asks `Effect::Tap` with no place, which opens the settings window. `tap`
in `src/main.rs` turns the item into steps with `src/actions.rs` and runs them (`run_steps`,
`run_step`) through `src/win.rs`. A step that failed goes to the log, the steps after it still
run, and the capsule gets `Event::Failed` and shows the label. `Effect::Click` plays the click of
a key (`src/capsule/sound.rs`).

**The settings file.** `src/config.rs` reads it. `watch_settings` in `src/main.rs` re-reads it
within a second of a change and has the capsule and the settings window draw again (`redraw`:
`Event::Reload` after a placing, and the event `reload`). What the panel changes while it
runs goes through `change_settings`, which changes the file as it is on the disk then and keeps
the version it replaces as settings.json.bak in the same step (`config::change_file`, `ReplaceFileW`), and
starts over from the file when an editor saved it meanwhile; the first file of a first
run and the move from an older data folder are written by `src/config.rs` itself. The settings window (`ui/settings.html`)
reads with `get_settings` and writes with `save_items` and `set_pref`.

**The program in front.** Every half second, while the capsule is shown and not being carried,
`follow_front` asks `win::front_program` which program is active. When the set of items for it
changes (`actions::shown_items`), the window is placed and the capsule gets `Event::Set`, then
asks for the view. Held keys are let go when the program changes, and `Event::Held` says which
keys are held. The same loop works out the
marks of running programs separately (`item_marks`, told as `Event::Marks`).

**Where the capsule is.** `src/layout.rs` computes; the host places and sizes the capsule's
window on the primary monitor's work area (`host::spot`, `window::primary_screen`). A message
of Windows about the screen, the scale, the work area or the theme comes to the host as
`Out::Surroundings`, which draws again when any of them changed and logs `screen:` for a new work
area or scale. With each placing the window gets what a carry goes by (`host::Carry`: where the
window may be, where it would dock, the slot); its thread carries it itself and tells the host the
beginning and the end (`Out::CarryBegan`, `Out::Carried`). The end calls `carry_end`, which writes
the edge and the place to the settings file: `top` for the capsule, `folded_at` for the folded key.
The capsule may be as long as its keys, up to four, and all its meters, or `length` cells for the keys
and the meters together (`layout::room_for`), and is never longer than its keys and meters need (`layout::room`).
Where the divider stands does not change the length: `layout::parts` shares that room, the meters a
whole number of meters, one or more and no more than all of them, the keys the rest, a key's cell or more. While the signs are open the window is as long as the most cells from the
pill's start that `layout::reach` gives (`host::Stretch`). A press on the end grip asks
`Effect::Resize` (`Start`). The core draws the pill as long as the view's `reach` says for the
cells the pointer is at and tells each step (`Step`, for the log); the window stays as it is until
the release. The release asks `Effect::SetLength`, and `set_length` writes `length`, and `top` too
when the pill stood pulled back from the end of the work area; a release without a move, or a
press taken away, asks `Resize` (`End`, with why). A change of what the drag was worked out for
ends it: the host logs it and tells `Event::Stretch`. The log says `length: drag start` with the
pointer, `step`, `cancelled` and `saved`.

**Shown, hidden, folded.** Three separate things. `set_capsule_visible` changes what is asked
for (`wanted`). A snapshot hides and shows the window by itself and leaves `wanted` alone
(`hide_capsule_until_snapshot`). Folding is `set_fold`, kept in the settings file as `folded`;
an edit of the file by hand is taken up at the next read.

**The meters.** `watch_meters` in `src/main.rs` reads them about once a second while the capsule
is open on the screen, in two threads (`poll_meters`): the files (`meters::read_files`, UTF-8 or
UTF-16; `meters::file_reading` takes out the lines of times (`updated:`, `fresh:`, `reset:`,
`reset2:`, also in Russian, `meters::moment` for the time), then takes the first line that is not
blank for the percent and the outer ring, the next lines for the hint; `meters::dated` makes of the
times, with the file's own time when it gives no `updated:`, whether the meter is stale and the
lines its label says, in the language of the settings) and the programs (`poll_programs`, `meters::Reader`): the progress bar on the program's
taskbar button, matched by the full path of its exe (`meters::taskbar_names`, a known folder the
button names turned into its path by `win::known_folder`) or by the id it gives its windows (`app`
of the meter, kept from the program list), or for an app by its whole id; else a progress bar in
any visible window of the program, its dialogs included (`win::program_windows`,
`meters::window_of`), else a title of one that starts with a percent. Both put what they found
into `meters::Values`, a `meters::Reading` per meter: the percent, and from a file the outer ring,
and what its label says: `rows`, the names of its rows (an AI limit's `5 часов` and `Неделя`),
`when`, each row's reset in words, `ago`, how old a stale reading is, `hint`, plain lines (a
file's own text), and `problem`, why an AI limit could not be read; a program's has only the percent. A meter of an AI limit comes into
the files' round too (`limits::read`): each service has a thread of its own (`limits::watch`,
started by `watch_meters`; Antigravity's two groups share one, `limits::ASKED`, as one run of its
command, `agy::read_quota`, tells both) that asks it soon after the start and after a meter of it is added, then
every five minutes, only while a meter names it, whether the capsule is open or not, and keeps the
last good reading; `limits::read` makes of it a `Reading` with the five hours as the percent, the
week as the outer ring, rows named by the windows' lengths, both resets, the reason of a failure as
the problem, that it comes from Codex's log as a line only once stale, and the time it was read as
`updated`, which `meters::dated` turns grey after 12 minutes. With no reading yet it gives a
`Reading` without a percent whose problem is why the read failed, which the label shows under *no
data*; before any read, none. The label of a meter is built by `show_meter_card` in
`src/capsule/label.rs`: a
grid of rows (name, percent, reset), the plain lines, the problem under a thin line. A file is read each round whether it
changed or not, so the words about time change every minute and go to the capsule as any change. A changed value goes to the capsule as `Event::Meters`, with the generation
of the list it is for and `readings`, the count of changes of the values. The capsule draws the meters under the keys and the rings on the keys of the
same program (`meters::same_program`). The programs' thread reads the taskbar once a round
(`Reader::taskbar`), for those meters and for the rims: whenever an `open` item names an exe or an
app, with or without meters, while the capsule is open. `meters::rims` gives the items without a
meter whose program's button has progress (matched as a meter's program, with the id the Start
menu knows the exe gives its windows, `start_menu_ids`), kept in `rims` by target; a change of them, or
of the list of items, goes to the capsule as `Event::Rims`: the age of the items (`items_age`) and
the place and percent per item. The view gives each item its `rim` and the `age` of its
list; the capsule drops an event of another age. The programs' own windows are never asked for a rim. Letting the divider go after a move asks
`Effect::SetDivider`, and `set_divider` writes `divider`; the window does not change. A tap on a meter of a program asks `Effect::OpenMeter` with the meter's place, name and
program, and `open_meter` does what a tap on a key of the program does: it opens the program, brings it
forward, or folds it away when it is in front. A meter held and carried to another place asks
`Effect::MoveMeter` with the two places in the settings' list of meters and the meter's name and program
(`move_meter`, `config::with_moved`; `Effect::MoveItem` and `move_item` for the keys, with the key's name); the reload keeps the values read so far with their meters
(`meters::Values::renew`). The settings window writes the list with `save_meters`, and a meter
carried there by its dots (`reorderable` in `ui/settings.html`, the same as for the items) goes
by `move_meter` too, by places among the meters the panel uses.
A meter of an AI limit whose sign-in is what is wrong (`sign_in` of its `Reading`) starts the
sign-in on a tap: `Effect::SignIn` with its service, and on a thread of its own `limit_sign_in`
runs `limits::sign_in` (what it came to returns as `Event::SignIn`): the program's
own sign-in (`claude auth login`, `codex login`, or `agy`, which signs in as it starts) in a
console window of its own, out of any job so it outlives the call, and has the service asked
every few seconds for three minutes (`HURRY` in `src/limits.rs`, 30 s for Antigravity). The
settings window shows where each service stands with `limit_status` (`limits::status`: the last
read; never read but named by a meter, `checking`, which its thread resolves within seconds; else
its sign-in files and its program, no network), in the row of each meter of a limit, in its card
and under each choice of *AI usage*. The card offers what can be done: *Connect* (`limit_sign_in`),
*Check again* (`limit_check`, `limits::check_now`: asked within seconds) and *Install*
(`limit_install`: the program's official page in the browser, `limits::install_page`). The window
reads the states with the settings, when it comes to the front, every two seconds while one is
`checking`, and every three seconds after *Connect* or *Check again*.

**The tasks.** `watch_tasks` in `src/main.rs`, on a thread of its own, reads the tasks folder twice a
second while the capsule is open (`tasks::scan`; a file is read again only when its time or size
changed), works out what shows at that moment (`tasks::shown`) and how many cells it takes
(`layout::task_cells`), both kept in `tasks` of the state. A changed list goes to the capsule as
`Event::Tasks`, each second while a task shows its time of work. The core takes the same number of
cells where they stand (`tasks_told` in `src/capsule/tasks.rs`), with the words of an open label;
it keeps the last percents of each task by its `id`, timed by `written` (`track_tasks`), and
moves its bar on between the writes (`glide_on`) while it moves. Another number first sizes the
window (`Job::Place`, `layout::tasks_length` through `layout::pill_length`), then the event; the
core then asks for the view, which gives the tasks and the pill's length. Such a change waits
while the capsule is carried or its length dragged. A press on a task shows its label and does
nothing else.

**The settings window's pages.** Keys, Indicators (the meters), Nearby panels (the docked panels),
Look, General, About, each a `section` of `ui/settings.html`; the UI words changed, the names in
the code and the settings file did not. The rows of the three lists open a card: `editItem`,
`editMeter` (a rename put onto the meter as the file has it now, Change through `addMeter` with
`replacing`, which puts the new source in the old one's place), `editDocked` (the state and
Remove). Only the cards remove.

**Docking.** In the same half-second loop, while the capsule is shown, open and not carried,
`follow_docked` in `src/main.rs` finds the window of each entry of `docked` among those that stay
above the others (`win::top_windows`, `dock::pick`): the window it went by while that exists, else
the only one of its path and class at the capsule's edge; with several, none, and the settings
window asks to pick the panel again. A panel is often a large transparent window that draws a small
pill in it, so the column is laid out by the part each window draws: `watch_docked`, a thread of its
own, asks UI Automation for it (`meters::Reader::drawn`, `dock::part_of`) and keeps it in `shapes`
as an offset from the window's corner. Until a window's part is known nothing moves. The parts
stand flush to the capsule's edge, 8 logical px apart, in the order of the list: under the pill,
then above it; at the top edge to the right of the pill, then to its left (`dock::column`). Each
window is moved by the offset of its part (`win::place_other`), so a carry, a turned screen, a
restarted program and a move by the program itself are followed within half a second. A window
that fits on neither side stays where it is (`dock::overlap`). One that fights back or that Windows
refuses to move is let be (`dock::Moved`); the settings window, told by `reload`, shows it next to
that panel. The settings window offers each window that stays above the others at the capsule's
edge now (`dock_candidates`, `dock::at_edge`, `dock::shown_rect`) and writes the list with
`save_docked`, with the windows ticked. Removed from the list, a window stays where it is. The
rules of all this are in `docs/traps.md`, Docking.

**Path repair.** `check_paths` in `src/main.rs`, on a thread of its own, at start, after
`reload_settings` applied a changed file, and after a tap whose exe did not open because it is not
there. It hands the exe paths of the settings (`repair::targets`: `open` items, meters of a program,
docked entries with a path) to `repair::look` with `ThisMachine`. A path on a drive whose root is not
there or cannot be read is skipped; for each other one that is no file, the paths of the same file
name come from the Start menu (`apps::installed`, listed at most once a minute, which also refreshes
the list the editor shows) and the running processes (`win::process_paths`), and one from the newest
sibling folder with a version (`repair::newer_folder`, never an older version, and an equal one
counts as several); `repair::find` keeps those that are files. One that is a newer version beside
the old folder (`repair::same_install`) is `Same`: all such are written in one change
(`write_paths`: `change_settings`, `repair::with_paths`), logged, and each adds a line for the
settings window (`repair::Notices`, in memory). One anywhere else is `Elsewhere`; none or several are
what they say: these go into `lost` (`repair::Lost`, with the one other place) and are logged once. A
changed `lost` draws again (`redraw`): the view marks the item `lost` and the capsule draws its key grey
with the words of `View::lost` in its label; `get_settings` marks the item with `lost` and `found` and
gives the docked entry the state `missing`. A tap on a grey key (`tap`) first looks whether the exe
is back (`Lost::back`); if so the key is drawn again and the tap opens it, else it puts the item's
place into `card` and opens the settings window, which opens that item's card (`get_settings` gives
`card`, by its place among all the items of the file) unless a card with edits not saved is open.
*Use it* on the card calls `use_path`, which writes the place `lost` holds, not one the page sends.
A card's save reads the settings again and puts only the fields the card changed onto the item as it
is now. A meter of a program that is gone finds nothing and stays empty and grey as any other.

**The settings window.** `open_settings_window` makes it on demand and brings it to the front.
It is made anew after each close; each new one drops the lines about repaired paths the last one
showed (`repair::Notices::opened`).

**The first run.** `load_settings` writes the first settings file with `config::default_text`:
four ready actions, Undo, Snip, the on-screen keyboard and File Explorer, with Redo for the
keyboard when one is attached (`win::tablet_mode` is off) and Hold Shift for File Explorer when the
screen takes a pen (`win::pen_present`), chosen once (`config::default_ids`); a file that is there
is never changed. The start that wrote it opens the welcome window (`Job::Welcome`,
`open_welcome_window`, once the capsule has its place), not the
settings window: the settings page as `settings.html#welcome`, without a frame or a taskbar button,
always on top, beside the pill on the side away from the edge and whole on the screen
(`layout::beside`, `welcome_place`). Each time its card is drawn the page measures it and calls
`fit_welcome`: the window becomes that tall, no larger than the work area, where the programs then
scroll, and is put beside the pill again. It closes on *Not now* and *Close* (the command `close_welcome`), after *Add*,
and when the page loses the focus; however it closes, `end_welcome` writes `"tour_done": true`
through `change_settings`, once. Nothing opens it again; a later start never does.

**The card of programs.** The welcome window shows it as soon as the settings come; the settings
window opens it as a dialog from the line *Find my programs* under the items. It asks `first_programs`:
the pinned programs (`apps::pinned`), then the programs of the open windows found in the Start menu
by the full path of their exe or the whole id of their app (`apps::of_windows`, `meters::window_of`),
through `apps::first_card` (without the panel, Windows' own programs that have a default key,
services such as uninstallers, updaters, setups, helpers, crash reporters and the Store
(`apps::service`, by file name and arguments), programs the items already open, repeats; eight at
most); the page asks `icon_of` for each. *Add* appends the ticked ones as `open` items through
`save_items`, without those the list holds by then, with `added`, how many it appended;
`save_items` then sends the capsule their places and the words of the tip as `Event::Added`, and
the capsule scrolls its list until the last of them is in view and brings them in softly, whichever
comes first, the event or the drawing that has them; once they stand in view it shows the tip. The card
closes only once the save is done; a save that failed keeps the card and says why. With nothing
found the card says so and offers only *Close*.

# Commands and events

Every command the settings window can call and every event Rust sends to it is named here; the
checklist fails when one is missing. The capsule calls no command: its contract with the host is
`view::Effect` and `view::Event` in `src/capsule/view.rs`.

**What the capsule asks for** (`Effect`): `Ask` (the view), `Tap`, `Foot` (the signs open or
close, so the window is sized), `Fold`, `Unfold`, `MoveItem`, `MoveMeter`, `OpenMeter`, `SignIn`,
`SetDivider`, `Resize` (the end grip is pressed, moved a cell, or let go without a move; nothing is
saved), `SetLength`, `Click`.

**What the program tells the capsule** (`Event`, besides input, size and time): `View` (the answer
to `Ask`), `Set` (the items for the program in front changed), `Reload` (draw anew), `Stretch` (a
drag of the end grip ended without a save), `Failed`, `Marks`, `Held`, `Rims`, `Meters`, `Tasks`,
`Added`, `Saved` (what a command came to), `SignIn`.

**Commands of the settings window** (the welcome window is the same page): `get_settings`, `set_pref`, `save_items`, `save_meters`, `move_meter` (a meter carried by its dots), `limit_status` (where each AI service stands), `limit_sign_in` (*Connect* in a meter's card or after choosing a service), `limit_check` (*Check again*), `limit_install` (*Install*),
`dock_candidates` (the panels at the capsule's edge now, each window apart), `save_docked` (with
the windows ticked), `use_path` (*Use it* on the card of a grey key), `installed_apps`, `pinned_apps`, `first_programs` (the programs the card of programs offers), `close_welcome` (the welcome window closes), `fit_welcome` (the welcome window's card is this tall), `running_programs`, `icon_of`, `import_icon`, `bundle_items`
(a ready set), `save_key_set`, `open_key_set`, `key_set_items` (a key set in a file),
`check_update`, `install_update`, `open_settings_file`, `open_log_folder`, `open_github`,
`quit`.

**Events to the settings window:** `reload` (the settings changed, or a docked panel was let be), `section`
(which part of the settings window to show).

# Setup by an agent

How an agent or a script adds a task is in `.agents/skills/tapka-setup/references/tasks.md`.

The README gives a phrase for a coding agent with the address of `docs/install.txt`. That note
names the files of the skill `.agents/skills/tapka-setup/SKILL.md` by the release tag. The skill
installs Tapka with the person's help, finds their programs
(`.agents/skills/tapka-setup/scripts/candidates.ps1`), adds keys and meters to the settings file
after a backup of its own, and checks the result by the log, its line of what is on the capsule
included. Scripts that feed meters for other programs (recipes) live outside this repository.
