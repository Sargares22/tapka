#![windows_subsystem = "windows"]

mod actions;
mod agy;
mod apps;
mod autostart;
mod capsule;
mod config;
mod dock;
mod glyphs;
mod host;
mod keys;
mod layout;
mod limits;
mod meters;
mod repair;
mod shellicon;
mod tasks;
mod win;
#[cfg(test)]
mod stories;

use base64::Engine;
use serde_json::{json, Value};
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};
use capsule::view::Event;

struct AppState {
    settings: Mutex<config::Settings>,
    /// Why the settings file was rejected, until the next successful read.
    error: Mutex<Option<String>>,
    /// The keyboard is detached: items stand wider apart and hover shows no card.
    tablet: AtomicBool,
    /// For each item: the program it opens has a window, and its `lit` window is showing.
    marks: Mutex<Vec<(bool, bool)>>,
    /// The program of the active window, as `win::front_program` last saw it: which items with
    /// `only_in` are on the capsule.
    front: Mutex<Option<(String, Option<String>)>>,
    /// The programs whose items the capsule has already introduced since the start, by file name.
    introduced: Mutex<Vec<String>>,
    /// The progress the taskbar buttons show for the `open` items without a meter of their own:
    /// each such item's target with its percent (`meters::rims`). Their keys' rims fill.
    rims: Mutex<Vec<(String, u8)>>,
    /// What is known about a newer release.
    update: Mutex<Update>,
    /// The keys `hold` items keep pressed, and when the capsule was last tapped.
    holds: Mutex<actions::Holds>,
    /// Counts the changes of the items: an answer about an item tapped before the last change
    /// names a place that may hold another item by now.
    items_age: std::sync::atomic::AtomicU32,
    /// What each meter of the settings shows, as last read; none where nothing was found.
    /// Locked after `settings` where both are held.
    meter_values: Mutex<meters::Values>,
    /// The docked programs the panel has moved a window of, and those it lets be.
    docking: Mutex<Vec<dock::Watch>>,
    /// Where each docked window draws what a person sees, as `watch_docked` last found it.
    shapes: Mutex<Vec<dock::Shape>>,
    /// The exe paths of the settings that are gone and were not repaired, each with the one other
    /// place it was found in: their keys are grey, their docked entries say so.
    lost: Mutex<repair::Lost>,
    /// The lines about repaired paths the settings window shows.
    notices: Mutex<repair::Notices>,
    /// The item whose card the settings window opens on, by its place in the settings' list: a
    /// tap on a grey key asked for it.
    card: Mutex<Option<usize>>,
    /// The cells of the capsule's section and the tasks it shows, as `watch_tasks` last read them; no
    /// cell, and it has no section.
    tasks: Mutex<(usize, Vec<tasks::Task>)>,
}

/// The panel never says it is the latest version before a check has passed.
#[derive(Clone, serde::Serialize)]
#[serde(tag = "state", rename_all = "lowercase")]
enum Update {
    None,
    Checking,
    Latest,
    Found { version: String },
    Failed { why: String },
    Loading,
}

const GITHUB: &str = "https://github.com/Sargares22/tapka";

/// The panel speaks Russian or English: what the settings say, otherwise what Windows speaks.
fn is_russian(settings: &config::Settings) -> bool {
    match settings.lang {
        config::Lang::Ru => true,
        config::Lang::En => false,
        config::Lang::System => win::system_is_russian(),
    }
}

/// The log is cut off at this size: the full file becomes `panel.old.log` and a new one starts.
const LOG_LIMIT: u64 = 1024 * 1024;

/// The data folder: settings, icons and the log. `TAPKA_DATA_DIR` moves it, which is how a first
/// run is tried out without touching one's own settings.
fn data_dir(app: &AppHandle) -> Option<std::path::PathBuf> {
    match std::env::var_os("TAPKA_DATA_DIR").filter(|dir| !dir.is_empty()) {
        Some(dir) => Some(dir.into()),
        None => app.path().app_data_dir().ok(),
    }
}

fn log_path(app: &AppHandle) -> Option<std::path::PathBuf> {
    let dir = data_dir(app)?;
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join("panel.log"))
}

fn applog(app: &AppHandle, line: &str) {
    let Some(path) = log_path(app) else { return };
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > LOG_LIMIT) {
        let _ = std::fs::rename(&path, path.with_file_name("panel.old.log"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
        let _ = writeln!(f, "{now} {line}");
    }
}

/// An item's picture: `(data URL, built-in SVG)`, at most one of them. In order: the built-in the
/// item names; the PNG or SVG it names in `icons` of the data folder; for an `open` item, the
/// icon Windows shows for its program, file or folder. With none of these the item shows its
/// letter.
fn item_icon(app: &AppHandle, item: &config::Item) -> (Option<String>, Option<&'static str>) {
    let b64 = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
    if let Some(file) = item.icon.as_deref() {
        if let Some(svg) = glyphs::builtin(file) {
            return (None, Some(svg));
        }
        let mime = match file.rsplit_once('.').map(|(_, ext)| ext.to_lowercase()).as_deref() {
            Some("png") => Some("image/png"),
            Some("svg") => Some("image/svg+xml"),
            _ => None,
        };
        let read = data_dir(app).map(|dir| std::fs::read(dir.join("icons").join(file)));
        match (mime, read) {
            (Some(mime), Some(Ok(bytes))) => return (Some(format!("data:{mime};base64,{}", b64(&bytes))), None),
            (Some(_), Some(Err(why))) => applog(app, &format!("icon {file}: {why}")),
            _ => {}
        }
    }
    let config::Action::Open(target) = &item.action else { return (None, None) };
    (shell_icon(target), None)
}

/// The icon Windows shows for a target, as a data URL. Asking the shell takes a moment, and the
/// pages ask on every redraw, so each target is asked once.
fn shell_icon(target: &str) -> Option<String> {
    static SEEN: Mutex<Vec<(String, Option<String>)>> = Mutex::new(Vec::new());
    if let Some((_, icon)) = SEEN.lock().unwrap().iter().find(|(t, _)| t == target) {
        return icon.clone();
    }
    let icon = shellicon::png(target, 64)
        .map(|bytes| format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)));
    SEEN.lock().unwrap().push((target.to_string(), icon.clone()));
    icon
}

/// How many cells the capsule's section has now.
fn task_count(app: &AppHandle) -> usize {
    app.state::<AppState>().tasks.lock().unwrap().0
}

/// The windows on the desktop that belong to an item's program, front to back. Only `open` items
/// that name an exe or a Store app have any.
fn windows_of<'a>(item: &config::Item, windows: &'a [win::AppWindow]) -> Vec<&'a win::AppWindow> {
    let config::Action::Open(target) = &item.action else { return Vec::new() };
    windows.iter().filter(|w| actions::belongs(target, &w.exe, w.family.as_deref())).collect()
}

/// The items on the capsule now, as places in the settings' list: those for all programs, then
/// those for the active one (`actions::shown_items`).
fn shown_now(app: &AppHandle, items: &[config::Item]) -> Vec<usize> {
    let front = app.state::<AppState>().front.lock().unwrap().clone();
    actions::shown_items(items, program_ref(&front))
}

fn program_ref(program: &Option<(String, Option<String>)>) -> Option<(&str, Option<&str>)> {
    program.as_ref().map(|(exe, family)| (exe.as_str(), family.as_deref()))
}

/// The programs in the Start menu. Listing them takes a moment, so it is done once, and again
/// each time the editor lists them for a new item.
static INSTALLED: Mutex<Option<Vec<apps::App>>> = Mutex::new(None);

fn installed_known() -> Vec<apps::App> {
    if let Some(apps) = INSTALLED.lock().unwrap().clone() {
        return apps;
    }
    let apps = apps::installed();
    *INSTALLED.lock().unwrap() = Some(apps.clone());
    apps
}

/// What the editor calls the program an `only_in` names: the name of its running window's
/// program if it has one, otherwise the Start menu's name for it, otherwise its file name.
fn program_label(only_in: &str, windows: &[win::AppWindow], apps: &[apps::App]) -> String {
    match windows.iter().find(|w| actions::runs_in(only_in, &w.exe, w.family.as_deref())) {
        Some(w) => apps::name_of(apps, &w.exe, w.family.as_deref()),
        None if only_in.ends_with(".exe") => apps::name_of(apps, only_in.rsplit(['\\', '/']).next().unwrap_or(only_in), None),
        None => apps::name_of(apps, "", Some(only_in)),
    }
}

/// For each item: whether its program has a window, and whether the window it watches for is
/// showing. Looks at the desktop; never call it with a lock held.
fn item_marks(items: &[config::Item]) -> Vec<(bool, bool)> {
    let windows = win::app_windows();
    let wanted: Vec<(String, String)> = items.iter().filter_map(|it| it.lit.clone()).collect();
    let mut shown = win::shown(&wanted).into_iter();
    items
        .iter()
        .map(|it| (!windows_of(it, &windows).is_empty(), it.lit.is_some() && shown.next().unwrap_or(false)))
        .collect()
}

/// Everything the capsule draws (`host::view`).
fn capsule_view(app: &AppHandle) -> capsule::view::View {
    let state = app.state::<AppState>();
    let tablet = state.tablet.load(Ordering::Relaxed);
    // The settings are copied out: no lock is held while files are read or the desktop is looked at.
    // The values with them, so the meters drawn and their values are of the same list
    let (settings, generation, readings, values, age) = {
        let s = state.settings.lock().unwrap();
        let v = state.meter_values.lock().unwrap();
        (s.clone(), v.generation(), v.readings(), v.values().to_vec(), state.items_age.load(Ordering::Relaxed))
    };
    let lost = state.lost.lock().unwrap().clone();
    let rims = state.rims.lock().unwrap().clone();
    let marks = item_marks(&settings.items);
    let held = held_items(&settings.items, state.holds.lock().unwrap().held());
    let ring = |item: &config::Item| match &item.action {
        config::Action::Open(target) => settings.meters.iter().position(|m| matches!(&m.source, config::Source::Program(p) if meters::same_program(target, p))),
        _ => None,
    };
    let items = shown_now(app, &settings.items)
        .into_iter()
        .map(|at| {
            let it = &settings.items[at];
            let (icon, glyph) = item_icon(app, it);
            let (on, live) = marks[at];
            let lost = matches!(&it.action, config::Action::Open(target) if lost.has(target));
            let ring = ring(it);
            let rim = match &it.action {
                config::Action::Open(target) if ring.is_none() => rims.iter().find(|(t, _)| t == target).map(|(_, v)| *v),
                _ => None,
            };
            capsule::view::Item { at, on, live, held: held.contains(&at), name: it.name.clone(), hint: it.hint.clone(), icon, glyph: glyph.map(String::from), ring, rim, lost }
        })
        .collect();
    let meters = settings
        .meters
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let program = match &m.source {
                config::Source::Program(target) => Some(target),
                config::Source::File(_) | config::Source::Limit(_) => None,
            };
            let r = values.get(i).cloned().flatten().unwrap_or_default();
            capsule::view::Meter {
                name: m.name.clone(),
                icon: program.and_then(|t| shell_icon(t)),
                target: program.cloned(),
                limit: match m.source {
                    config::Source::Limit(service) => Some(service.name().to_string()),
                    _ => None,
                },
                reading: host::reading(r),
            }
        })
        .collect();
    let face = host::Face {
        screen: host::screen_of(&settings),
        tablet,
        russian: is_russian(&settings),
        system_dark: win::system_dark(),
        items,
        meters,
        tasks: state.tasks.lock().unwrap().clone(),
        generation,
        readings,
        age,
    };
    host::view(&settings, face)
}

/// The places in the settings' list of the `hold` items whose key is down: they are lit.
fn held_items(items: &[config::Item], held: &[u16]) -> Vec<usize> {
    let down = |item: &config::Item| match &item.action {
        config::Action::Hold(key) => keys::holdable(key).is_some_and(|vk| held.contains(&vk)),
        _ => false,
    };
    (0..items.len()).filter(|&i| down(&items[i])).collect()
}

/// Tells the capsule which items hold their key down now.
fn show_held(app: &AppHandle) {
    let state = app.state::<AppState>();
    let held = state.holds.lock().unwrap().held().to_vec();
    let lit = held_items(&state.settings.lock().unwrap().items, &held);
    host::tell(app, Event::Held(lit));
}

/// A tap on a `hold` item: its key goes down, or up if it was held. The key is sent with the holds
/// locked (`actions::Holds`); there is no keyboard hook in the panel for SendInput to wait on. A
/// key Windows refused changes nothing: its item is lit as it was.
fn hold(app: &AppHandle, key: &str) -> Result<(), String> {
    let vk = keys::holdable(key).ok_or(format!("cannot hold \"{key}\""))?;
    let mut sent = Ok(());
    let down = app.state::<AppState>().holds.lock().unwrap().toggle(vk, |vk, up| {
        sent = win::send_key(vk, up);
        sent.is_ok()
    });
    if let Some(down) = down {
        applog(app, &format!("hold: {key} {}", if down { "down" } else { "up" }));
        show_held(app);
    }
    sent
}

/// Lets go of held keys, every one of them or, with `idle`, only once the wait for a tap has run
/// out, and puts their items out. The keys go up with the holds locked, as in `hold`. A key
/// Windows would not let go of stays held, and its item stays lit. Returns whether no key is
/// left held.
fn let_go(app: &AppHandle, why: &str, idle: bool) -> bool {
    let mut failed = Vec::new();
    let send = |vk: u16, up: bool| match win::send_key(vk, up) {
        Ok(()) => true,
        Err(e) => {
            failed.push(format!("action failed: let go of key {vk:#x} ({why}): {e}"));
            false
        }
    };
    let state = app.state::<AppState>();
    let (vks, none_left) = {
        let mut holds = state.holds.lock().unwrap();
        if idle {
            let vks = holds.expire(std::time::Instant::now(), send);
            (vks, holds.held().is_empty())
        } else {
            holds.release_to_fold(send)
        }
    };
    for line in failed {
        applog(app, &line);
    }
    if vks.is_empty() {
        return none_left;
    }
    applog(app, &format!("hold: let go of {} key(s): {why}", vks.len()));
    show_held(app);
    none_left
}

fn let_go_all(app: &AppHandle, why: &str) -> bool {
    let_go(app, why, false)
}

/// Hides the capsule and brings it back when the clipboard changes or the wait runs out.
/// Returns once the capsule is off the screen, so the keys that follow do not catch it, with the
/// number of this hide, or with none when there was nothing to hide. Never called on the host's own
/// thread, which answers it.
fn hide_capsule_until_snapshot(app: &AppHandle) -> Result<Option<u32>, String> {
    let_go_all(app, "the capsule hid for a snapshot");
    let (answer, hidden_as) = std::sync::mpsc::channel();
    host::job(app, host::Job::HideForSnapshot(answer));
    let Some(mine) = hidden_as.recv().map_err(|_| "no capsule window")? else {
        return Ok(None); // already hidden, from the tray or by the keyboard: nothing to bring back
    };
    let app = app.clone();
    std::thread::spawn(move || {
        // The selection belongs to the Snipping Tool; while it is up, that program is in front
        let hidden = std::time::Instant::now();
        let mut snip = actions::Snip::NotYet;
        while !actions::capsule_returns(snip, hidden.elapsed().as_millis() as u64) {
            std::thread::sleep(std::time::Duration::from_millis(100));
            let snipping = matches!(win::foreground_program().as_deref(), Some("snippingtool.exe" | "screenclippinghost.exe"));
            snip = match (snip, snipping) {
                (_, true) => actions::Snip::Open,
                (actions::Snip::Open, false) => actions::Snip::Closed,
                (other, false) => other,
            };
        }
        // The capsule comes back, folded if it was folded, unless it was hidden meanwhile.
        // Whoever comes second for the same hide, this wait or a failed send, finds nothing to do
        host::job(&app, host::Job::BackFromSnapshot(mine));
    });
    std::thread::sleep(std::time::Duration::from_millis(150));
    Ok(Some(mine))
}

/// Performs a step with real Windows calls. A failure goes to the log and comes back as what the
/// capsule says about it. A step that hid the capsule for a snapshot leaves the number of its
/// hide in `hid`.
fn run_step(app: &AppHandle, step: actions::Step, hid: &mut Option<u32>) -> Option<actions::Failure> {
    use actions::Failure;
    // Keys go to the active window. If its program has rights above the panel's, Windows may drop
    // them and say nothing, so the window is looked at before they go. The look only explains:
    // the keys are sent all the same.
    let to_admin = matches!(step, actions::Step::SendKeys(_) | actions::Step::Hold(_)) && win::rights_above(win::front_rights(), win::own_rights());
    let result = match &step {
        actions::Step::Open(target) => win::open(target).map_err(|e| (Failure::Open, e)),
        // Sent with the holds locked, so a held key cannot come up between the look and the send
        actions::Step::SendKeys(keys) => keys::parse(keys)
            .and_then(|vks| {
                let state = app.state::<AppState>();
                let holds = state.holds.lock().unwrap();
                win::send_keys(&actions::without_held(&vks, holds.held()))
            })
            .map_err(|e| (Failure::Keys, e)),
        actions::Step::Hold(key) => hold(app, key).map_err(|e| (Failure::Keys, e)),
        // This fails only when there is no capsule window, and then no capsule to tell
        actions::Step::HideCapsule => hide_capsule_until_snapshot(app).map(|mine| *hid = mine).map_err(|e| (Failure::Keys, e)),
        actions::Step::Show(target) => {
            let windows = win::app_windows();
            match windows.iter().find(|w| actions::belongs(target, &w.exe, w.family.as_deref())) {
                Some(w) => win::bring_to_front(w.hwnd),
                None => win::open(target), // it closed between the tap and now
            }
            .map_err(|e| (Failure::Open, e))
        }
        actions::Step::Minimize(target) => {
            for w in win::app_windows().iter().filter(|w| actions::belongs(target, &w.exe, w.family.as_deref())) {
                win::minimize(w.hwnd);
            }
            Ok(())
        }
    };
    match result {
        Err((failure, why)) => {
            applog(app, &format!("action failed: {step:?}: {why}"));
            Some(failure)
        }
        Ok(()) if to_admin => {
            applog(app, &format!("action failed: {step:?}: the active window runs as administrator"));
            Some(Failure::Admin)
        }
        Ok(()) => None,
    }
}

/// Runs the steps of a tap on the item at `index` in the settings' list. A step that failed is
/// told to the capsule, which says so beside the item's key. `age` is `items_age` at the tap: if the
/// items have changed since, the place may hold another item, and nothing is said. A capsule
/// hidden for a snapshot whose keys then failed comes back first: there is no selection to wait
/// for, and the words would be gone before it returned.
fn run_steps(app: &AppHandle, index: usize, age: u32, steps: Vec<actions::Step>) {
    let state = app.state::<AppState>();
    // The hide this tap made, if it made one: a failure ends that hide and no other tap's
    let mut hid = None;
    // An exe that did not open because it is not where the item says: it may have moved
    let mut gone = false;
    for step in steps {
        let missing = matches!(&step, actions::Step::Open(target) if repair::repairable(target) && !std::path::Path::new(target.trim()).is_file());
        let Some(failure) = run_step(app, step, &mut hid) else { continue };
        gone |= missing;
        // Keys that were sent, to a window that may have dropped them, did not fail to go
        if let Some(mine) = hid.filter(|_| failure != actions::Failure::Admin) {
            host::job(app, host::Job::BackFromSnapshot(mine));
        }
        if state.items_age.load(Ordering::Relaxed) != age {
            continue;
        }
        let russian = is_russian(&state.settings.lock().unwrap());
        let (title, why) = failure_words(failure, russian);
        // In turn with the capsule's return
        host::job(app, host::Job::Tell(Event::Failed { at: Some(index), title: title.into(), why: why.into() }));
    }
    if gone {
        check_paths(app);
    }
}

/// What the capsule says beside a key that did not work: two lines, in the panel's language.
fn failure_words(failure: actions::Failure, russian: bool) -> (&'static str, &'static str) {
    use actions::Failure;
    match (failure, russian) {
        (Failure::Keys, true) => ("Не сработало", "Windows не приняла нажатие"),
        (Failure::Open, true) => ("Не сработало", "Не открылось"),
        (Failure::Admin, true) => ("Не сработало", "Это окно запущено от администратора"),
        (Failure::Keys, false) => ("Didn't work", "Windows did not accept the key press"),
        (Failure::Open, false) => ("Didn't work", "Couldn't open it"),
        (Failure::Admin, false) => ("Didn't work", "This window runs as administrator"),
    }
}

/// The capsule reports a tap on the item at `index` in the settings' list, or with no index on the
/// gear in the capsule's foot, which opens the editor.
fn tap(app: AppHandle, index: Option<usize>, pointer: String) {
    touched(&app);
    let Some(index) = index else {
        applog(&app, &format!("tap: settings pointer={pointer}"));
        // The host waits for no window being made
        std::thread::spawn(move || open_settings_window(&app));
        return;
    };
    let age = app.state::<AppState>().items_age.load(Ordering::Relaxed);
    let item = app.state::<AppState>().settings.lock().unwrap().items.get(index).cloned();
    let Some(item) = item else { return };
    applog(&app, &format!("tap: item {} \"{}\" pointer={pointer}", index + 1, item.name));
    // A grey key's program is gone: its card opens, where another one is chosen. Unless it is back
    // by now: then the key is drawn again as it was and opens it
    let (lost, back) = match &item.action {
        config::Action::Open(target) => {
            let state = app.state::<AppState>();
            let mut lost = state.lost.lock().unwrap();
            let back = lost.back(target, |p| std::path::Path::new(p).is_file());
            (lost.has(target), back)
        }
        _ => (false, false),
    };
    if back {
        redraw(&app);
    }
    if lost {
        *app.state::<AppState>().card.lock().unwrap() = Some(index);
        std::thread::spawn(move || {
            open_settings_window(&app);
            if let Some(w) = app.get_webview_window("settings") {
                let _ = w.emit("reload", ());
            }
        });
        return;
    }
    // A key to hold goes down or up here, on the thread of the taps, so quick taps keep their order
    if matches!(item.action, config::Action::Hold(_)) {
        run_steps(&app, index, age, actions::steps_for(&item.action, actions::Running::No));
        return;
    }
    std::thread::spawn(move || run_steps(&app, index, age, actions::steps_for(&item.action, running(&item))));
}

/// Whether the program an item opens has a window now, and whether that window is in front: what
/// a tap on the item does. Looks at the desktop; never call it with a lock held.
fn running(item: &config::Item) -> actions::Running {
    let windows = win::app_windows();
    let mine = windows_of(item, &windows);
    let front = win::foreground();
    if mine.is_empty() {
        actions::Running::No
    } else if mine.iter().any(|w| w.hwnd == front) {
        actions::Running::Front
    } else {
        actions::Running::Behind
    }
}

/// A tap on a meter that reads a program does what a tap on a key that opens the program does: the
/// program opens, or comes to the front, or folds away when it is in front. Its windows are those
/// the meter reads (`meter_windows`). `name` and `target` are the meter as the capsule drew it: when
/// the list has changed since, `index` may hold another meter, and nothing opens.
fn open_meter(app: AppHandle, index: usize, name: String, target: String) {
    let state = app.state::<AppState>();
    state.holds.lock().unwrap().touch(std::time::Instant::now());
    let meter = state.settings.lock().unwrap().meters.get(index).cloned();
    let Some(meter) = meter.filter(|m| m.name == name && m.source == config::Source::Program(target.clone())) else {
        applog(&app, &format!("tap: meter {} is not \"{name}\" any more, nothing opens", index + 1));
        return;
    };
    applog(&app, &format!("tap: meter {} \"{name}\"", index + 1));
    std::thread::spawn(move || {
        // A window's app id is read through COM
        let _com = win::Com::new(windows::Win32::System::Com::COINIT_MULTITHREADED);
        let mine = meter_windows(&meter);
        let done = if mine.is_empty() {
            win::open(&target)
        } else if mine.contains(&win::foreground()) {
            mine.iter().for_each(|&hwnd| win::minimize(hwnd));
            Ok(())
        } else {
            win::bring_to_front(mine[0])
        };
        if let Err(why) = done {
            applog(&app, &format!("action failed: meter {} \"{}\": {why}", index + 1, meter.name));
        }
    });
}

/// The windows of a meter's program that a key of it would bring forward or fold, front to back:
/// of the windows a key goes by (`win::app_windows`), those the meter reads, which go by the
/// program's full path or its whole app id (`meters::window_of`). Needs COM on this thread.
fn meter_windows(meter: &config::Meter) -> Vec<isize> {
    let config::Source::Program(target) = &meter.source else { return Vec::new() };
    let theirs: Vec<isize> = win::program_windows(meters::by_app(meter))
        .into_iter()
        .filter(|w| meters::window_of(target, meter.app.as_deref(), &w.path, w.app.as_deref()))
        .map(|w| w.hwnd)
        .collect();
    win::app_windows().into_iter().map(|w| w.hwnd).filter(|hwnd| theirs.contains(hwnd)).collect()
}

/// The divider between the keys and the meters was let go at `at`, the share of their room the
/// keys take. The capsule has drawn it there already; the settings change before the file does, so
/// reading the saved file back redraws nothing. A file that could not be written takes the
/// settings back to what they were, unless something else has changed the divider meanwhile; the
/// log says why. The pill keeps its length wherever the line stands (`layout::parts`), so the
/// window stays as it is; the capsule draws anew once it is answered.
fn set_divider(app: &AppHandle, at: f64) -> Result<(), String> {
    let _turn = APPLYING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let at = config::share(at);
    let state = app.state::<AppState>();
    let before = std::mem::replace(&mut state.settings.lock().unwrap().divider, at.as_f64());
    let saved = change_settings(app, |text| config::with_field(text, "divider", at.clone())).inspect_err(|_| {
        let mut settings = state.settings.lock().unwrap();
        if settings.divider == at.as_f64() {
            settings.divider = before;
        }
    });
    saved
}

/// The end grip was let go at `cells`: the length goes into the settings file, and the place along
/// the edge with it when the pill stood pulled back from the end of the work area, so the capsule
/// stays where it was drawn. As with the divider, the settings change before the file does, and a
/// file that could not be written takes them back.
fn set_length(app: &AppHandle, cells: usize) -> Result<(), String> {
    // In turn with the reading of the file: a setting applied meanwhile, an edge say, is placed
    // with this length, not undone by a copy taken before it
    let _turn = APPLYING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let state = app.state::<AppState>();
    let before = state.settings.lock().unwrap().clone();
    let (work, k) = host::screen_of(&before).ok_or("no screen")?;
    let cell = layout::cell(state.tablet.load(Ordering::Relaxed));
    let shown = shown_now(app, &before.items).len();
    let (along, most) = layout::reach(work, k, before.top, cell, shown, before.meters.len(), before.edge, before.length, task_count(app));
    let cells = cells.clamp(layout::LEAST, most);
    // As the file will have it, so reading the file back changes nothing
    let top = config::share(along).as_f64().unwrap_or(along);
    let moved = along != before.top;
    let settings = {
        let mut s = state.settings.lock().unwrap();
        s.length = Some(cells);
        if moved {
            s.top = top;
        }
        s.clone()
    };
    let saved = change_settings(app, |text| {
        let text = config::with_field(text, "length", json!(cells))?;
        if moved { config::with_field(&text, "top", config::share(along)) } else { Some(text) }
    });
    if saved.is_err() {
        let mut s = state.settings.lock().unwrap();
        if s.length == Some(cells) && s.top == settings.top {
            s.length = before.length;
            s.top = before.top;
        }
    }
    applog(app, &format!("length: saved {cells}"));
    saved
}

/// The person touched the capsule: the wait that lets a held key go starts anew.
fn touched(app: &AppHandle) {
    app.state::<AppState>().holds.lock().unwrap().touch(std::time::Instant::now());
}

/// Folds or unfolds the capsule, or puts the folded key at `at` along its edge: in the settings and
/// in the settings file, so it survives a restart. The host places the window.
fn set_fold(app: &AppHandle, folded: bool, at: Option<f64>) {
    let state = app.state::<AppState>();
    // As the file will have it, so reading the file back changes nothing
    let at = at.map(|at| config::share(at).as_f64().unwrap_or(at));
    let settings = {
        let mut s = state.settings.lock().unwrap();
        s.folded = folded;
        s.folded_at = at.unwrap_or(s.folded_at);
        s.clone()
    };
    let saved = change_settings(app, |text| {
        let text = config::with_field(text, "folded", json!(folded))?;
        match at {
            Some(at) => config::with_field(&text, "folded_at", config::share(at)),
            None => Some(text),
        }
    });
    if let Err(why) = saved {
        applog(app, &format!("settings: cannot save the fold: {why}"));
    }
    applog(app, &format!("capsule: {}, along {:.3}", if folded { "folded" } else { "unfolded" }, settings.folded_at));
}

/// A tap on the fold sign: the capsule becomes one key whose middle is where the sign was, and the
/// answer is its place along the edge. Every held key is let go first; if one would not come up, the
/// capsule stays open, and the answer is what it says then.
fn fold_place(app: &AppHandle) -> Result<f64, Option<(&'static str, &'static str)>> {
    touched(app);
    let state = app.state::<AppState>();
    let settings = state.settings.lock().unwrap().clone();
    if !let_go_all(app, "the capsule folds") {
        return Err(Some(failure_words(actions::Failure::Keys, is_russian(&settings))));
    }
    let (work, k) = host::screen_of(&settings).ok_or(None)?;
    let cell = layout::cell(state.tablet.load(Ordering::Relaxed));
    let shown = shown_now(app, &settings.items).len();
    let open = layout::window_rect_with(work, k, settings.top, cell, shown, settings.meters.len(), settings.edge, true, settings.length, task_count(app));
    Ok(layout::along_from(work, k, layout::fold_spot(open, k, settings.edge), settings.edge))
}

/// Changes the settings file as it is on the disk now, never as the panel last read it
/// (`config::change_file`). One change at a time: the settings window, a carry and the editor may
/// all save at the same moment, and none may write over what another has just saved. A change
/// that could not be saved goes to the log.
fn change_settings(app: &AppHandle, change: impl FnMut(&str) -> Option<String>) -> Result<(), String> {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let path = settings_path(app).ok_or("no settings path")?;
    config::change_file(&path, change).inspect_err(|why| applog(app, &format!("settings: not saved: {why}")))
}

/// A carry ended at `edge`, `along` it (`host::Carry::dropped`): dropped close to the top of the
/// screen the capsule lies down along the top edge; otherwise it goes to the nearer of the left and
/// right edges at the height it was dropped at. The edge and the place along it, of the capsule or
/// of the folded key, go into the settings file, so they survive a restart.
fn carry_end(app: &AppHandle, edge: layout::Edge, folded: bool, along: f64) {
    let state = app.state::<AppState>();
    {
        let mut s = state.settings.lock().unwrap();
        s.edge = edge;
        if folded {
            // As the file will have it, so reading the file back changes nothing
            s.folded_at = config::share(along).as_f64().unwrap_or(along);
        } else {
            s.top = along;
        }
    }
    if let Err(why) = change_settings(app, |text| config::with_landing(text, edge, folded, along)) {
        applog(app, &format!("settings: cannot save the capsule's place: {why}"));
    }
    applog(app, &format!("moved: {edge:?} edge, along {along:.3}{}", if folded { ", folded" } else { "" }));
}
/// Everything the settings window shows. The items come from the file as they are written
/// there, fields the panel does not know included, so the window can hand them back untouched.
#[tauri::command(async)]
fn get_settings(app: AppHandle) -> Value {
    let state = app.state::<AppState>();
    let s = state.settings.lock().unwrap().clone();
    let russian = is_russian(&s);
    let file_text = settings_path(&app).and_then(|path| std::fs::read_to_string(path).ok());
    let file = file_text.as_deref().and_then(|text| serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')).ok());
    let list = |key: &str| file.as_ref().and_then(|v| v.get(key).and_then(Value::as_array).cloned()).unwrap_or_default();
    let raw = list("items");
    // The card a tap on a grey key asked for, by its place among all the items of the file
    let card = state.card.lock().unwrap().take().and_then(|at| (0..raw.len()).filter(|&i| config::parse_item(&raw[i]).is_ok()).nth(at));
    let lost = state.lost.lock().unwrap().clone();
    // The programs are looked up only when some item is for one program
    let programs = s.items.iter().any(|it| it.only_in.is_some()).then(|| (win::app_windows(), installed_known()));
    let items: Vec<Value> = raw
        .into_iter()
        .map(|raw| match config::parse_item(&raw) {
            Ok(item) => {
                let (icon, glyph) = item_icon(&app, &item);
                let only = item.only_in.as_deref().zip(programs.as_ref()).map(|(p, (windows, apps))| program_label(p, windows, apps));
                let (lost, found) = match &item.action {
                    config::Action::Open(target) => (lost.has(target), lost.found(target)),
                    _ => (false, None),
                };
                json!({ "raw": raw, "icon": icon, "glyph": glyph, "problem": null, "only": only, "lost": lost, "found": found })
            }
            Err(why) => json!({ "raw": raw, "icon": null, "glyph": null, "problem": why, "only": null, "lost": false, "found": null }),
        })
        .collect();
    let meters: Vec<Value> = list("meters")
        .into_iter()
        .map(|raw| match config::parse_meter(&raw) {
            Ok(config::Meter { source: config::Source::Program(target), .. }) => json!({ "raw": raw, "icon": shell_icon(&target), "problem": null }),
            Ok(_) => json!({ "raw": raw, "icon": null, "problem": null }),
            Err(why) => json!({ "raw": raw, "icon": null, "problem": why }),
        })
        .collect();
    let presets: Vec<Value> = config::PRESETS.iter().map(|p| json!({ "id": p.id, "item": config::preset_item(p, russian) })).collect();
    let pages: Vec<Value> = config::PAGES.iter().map(|p| json!({ "item": config::page_item(p, russian) })).collect();
    // A ready set as the editor lists it: its name and the items it brings, by name and icon
    let bundles: Vec<Value> = config::BUNDLES
        .iter()
        .map(|b| json!({ "id": b.id, "name": if russian { b.ru } else { b.en }, "items": config::bundle_items(b, russian, None, &[]) }))
        .collect();
    let glyphs: serde_json::Map<String, Value> = glyphs::names().map(|n| (n.to_string(), json!(glyphs::builtin(n)))).collect();
    json!({
        "items": items,
        "meters": meters,
        "docked": docked_cards(&app, list("docked")),
        "scale": s.scale,
        "edge": config::edge_name(s.edge),
        "theme": config::theme_name(s.theme),
        "accent": s.accent,
        "lang": config::lang_name(s.lang),
        "russian": russian,
        "autostart": autostart::is_enabled(),
        "updates": s.updates,
        "tablet_only": s.tablet_only,
        "click_sound": s.click_sound,
        "version": app.package_info().version.to_string(),
        "error": *state.error.lock().unwrap(),
        "card": card,
        "repaired": state.notices.lock().unwrap().shown(),
        "presets": presets,
        "pages": pages,
        "bundles": bundles,
        "glyphs": glyphs,
        "update": *state.update.lock().unwrap(),
    })
}

/// Writes one field of the settings file and applies it at once.
fn write_field(app: &AppHandle, key: &str, value: Value) -> Result<(), String> {
    change_settings(app, |text| config::with_field(text, key, value.clone()))?;
    reload_settings(app);
    // The windows redraw even when nothing the panel itself uses has changed
    redraw(app);
    Ok(())
}

/// The settings window changes one setting. Autostart lives in the registry, the rest in the file.
#[tauri::command(async)]
fn set_pref(app: AppHandle, key: String, value: Value) -> Result<(), String> {
    let word = |allowed: &[&str]| value.as_str().filter(|v| allowed.contains(v)).map(|v| json!(v)).ok_or(format!("{key}: {value}"));
    let value = match key.as_str() {
        "autostart" => return autostart::set(value.as_bool().ok_or("autostart: not a switch")?),
        "theme" => word(&["system", "dark", "light"])?,
        "lang" => word(&["system", "ru", "en"])?,
        "edge" => word(&["left", "right", "top"])?,
        "accent" => json!(value.as_str().and_then(config::accent).ok_or("accent: not a colour")?),
        "scale" => json!(config::snap_scale(value.as_f64().ok_or("scale: not a number")?)),
        "updates" => json!(value.as_bool().ok_or("updates: not a switch")?),
        "tablet_only" => json!(value.as_bool().ok_or("tablet_only: not a switch")?),
        "click_sound" => json!(value.as_bool().ok_or("click_sound: not a switch")?),
        _ => return Err(format!("unknown setting {key}")),
    };
    write_field(&app, &key, value)
}

/// The editor hands over the whole list of items, in its order, each as the file has it. `added`,
/// from the card of programs (`first_programs`), is how many of them at the end it just added: the
/// capsule is told their places and the words it says beside them (`added`), so it brings them
/// into view and asks for a tap.
#[tauri::command(async)]
fn save_items(app: AppHandle, items: Vec<Value>, added: Option<usize>) -> Result<(), String> {
    let new = added.map_or(0, |n| items.iter().rev().take(n).filter(|raw| config::parse_item(raw).is_ok()).count());
    write_field(&app, "items", Value::Array(items))?;
    if new > 0 {
        let state = app.state::<AppState>();
        let (count, russian) = {
            let s = state.settings.lock().unwrap();
            (s.items.len(), is_russian(&s))
        };
        let tip = if russian { "Коснитесь клавиши" } else { "Tap a key" };
        let added = Event::Added { at: (count.saturating_sub(new)..count).collect(), tip: tip.into() };
        host::job(&app, host::Job::Place(Some(added)));
    }
    Ok(())
}

/// The settings window hands over the whole list of meters, in its order, each as the file has it.
#[tauri::command(async)]
fn save_meters(app: AppHandle, meters: Vec<Value>) -> Result<(), String> {
    write_field(&app, "meters", Value::Array(meters))
}

/// Starts the sign-in of an AI service's own program in a console the person sees
/// (`limits::sign_in`), from the settings window or a tap on its meter; why not, in words. When one
/// it started for the service is still open, it starts none and says so, for the caller to show.
#[tauri::command(async)]
fn limit_sign_in(app: AppHandle, service: String) -> Result<Option<String>, String> {
    let service = limits::Service::named(&service).ok_or_else(|| format!("unknown service \"{service}\""))?;
    let russian = is_russian(&app.state::<AppState>().settings.lock().unwrap());
    match limits::sign_in(service, russian) {
        Ok(Some(program)) => applog(&app, &format!("limits: {}: sign-in started ({})", service.name(), program.display())),
        Ok(None) => return Ok(Some((if russian { "Вход уже открыт" } else { "Sign-in is already open" }).into())),
        Err(why) => {
            applog(&app, &format!("limits: {}: sign-in not started ({why})", service.name()));
            return Err(why);
        }
    }
    Ok(None)
}

/// Where each AI service stands, by its name in the settings file (`limits::status`), for the
/// settings window. Asks nothing over the network.
#[tauri::command(async)]
fn limit_status(app: AppHandle) -> Value {
    let settings = app.state::<AppState>().settings.lock().unwrap().clone();
    let used = |s: limits::Service| settings.meters.iter().any(|m| m.source == config::Source::Limit(s));
    limits::Service::ALL.iter().map(|s| (s.name().to_string(), json!(limits::status(*s, used(*s), is_russian(&settings))))).collect::<serde_json::Map<_, _>>().into()
}

/// *Check again* beside a service whose read failed: it is asked again within seconds
/// (`limits::check_now`).
#[tauri::command]
fn limit_check(app: AppHandle, service: String) -> Result<(), String> {
    let service = limits::Service::named(&service).ok_or_else(|| format!("unknown service \"{service}\""))?;
    limits::check_now(service);
    applog(&app, &format!("limits: {}: asked again from the settings window", service.name()));
    Ok(())
}

/// *Install* beside a service whose program is missing: its official page opens in the browser.
#[tauri::command(async)]
fn limit_install(service: String) -> Result<(), String> {
    let service = limits::Service::named(&service).ok_or_else(|| format!("unknown service \"{service}\""))?;
    win::open(limits::install_page(service)).map_err(|e| e.to_string())
}

/// The settings window hands over the whole list of docked entries, in its order, each as the file
/// has it, and the windows just ticked (`window_token`): each is the window its entry goes by from
/// now on, even when its program has others of the same path and class.
#[tauri::command(async)]
fn save_docked(app: AppHandle, docked: Vec<Value>, chosen: Option<Vec<String>>) -> Result<(), String> {
    let names: Vec<String> = docked.iter().filter_map(|d| config::parse_docked(d).ok()).map(|d| d.exe).collect();
    applog(&app, &format!("dock: {}", if names.is_empty() { "nothing".to_string() } else { names.join(", ") }));
    write_field(&app, "docked", Value::Array(docked))?;
    let chosen = chosen.unwrap_or_default();
    if chosen.is_empty() {
        return Ok(());
    }
    let windows = win::top_windows();
    let state = app.state::<AppState>();
    let entries = state.settings.lock().unwrap().docked.clone();
    let mut watches = state.docking.lock().unwrap();
    for t in windows.iter().filter(|t| chosen.contains(&window_token(t.id))) {
        let key = config::Docked { exe: t.exe.clone(), path: Some(t.path.clone()), class: Some(t.class.clone()) }.key();
        if entries.iter().any(|e| e.key() == key) {
            dock::watch_for(&mut watches, &key, t.id);
        }
    }
    Ok(())
}

/// A docked panel as the settings window shows it: the entry as the file has it, the program's
/// name in the Start menu and its icon, and how the panel follows it: `placed`, `returns` (it goes
/// back to its own place by itself), `refused` (Windows does not let the panel move it), `several`
/// (its program has several windows it could be, and it is to be picked again), `missing` (its
/// program is gone and was not found elsewhere) or `broken` (the entry names no program).
fn dock_card(raw: Value, entry: Option<&config::Docked>, window: Option<&win::TopWindow>, apps: &[apps::App], state: &str) -> Value {
    let Some(entry) = entry else { return json!({ "raw": raw, "name": "—", "icon": null, "state": "broken" }) };
    let family = window.and_then(|w| w.family.as_deref());
    let icon = window
        .map(|w| w.path.clone())
        .or_else(|| entry.path.clone())
        .and_then(|path| shell_icon(&path))
        .or_else(|| apps.iter().find(|a| actions::belongs(&a.target, &entry.exe, family)).and_then(|a| shell_icon(&a.target)));
    json!({ "raw": raw, "name": apps::name_of(apps, &entry.exe, family), "icon": icon, "state": state })
}

/// The docked entries of the file for the settings window. Looks at the desktop only when there
/// are some.
fn docked_cards(app: &AppHandle, raws: Vec<Value>) -> Vec<Value> {
    if raws.is_empty() {
        return Vec::new();
    }
    let entries: Vec<Option<config::Docked>> = raws.iter().map(|raw| config::parse_docked(raw).ok()).collect();
    let good: Vec<config::Docked> = entries.iter().flatten().cloned().collect();
    let let_be: Vec<(String, Option<dock::Why>)> = app.state::<AppState>().docking.lock().unwrap().iter().map(|w| (w.key.clone(), w.moved.let_be)).collect();
    let lost = app.state::<AppState>().lost.lock().unwrap().clone();
    let (windows, apps) = (win::top_windows(), installed_known());
    let found = docked_windows(app, &good, &windows);
    raws.into_iter()
        .zip(entries)
        .map(|(raw, entry)| {
            let taken = entry.as_ref().and_then(|e| found.iter().find(|(d, _)| d.key() == e.key()).map(|(_, f)| *f));
            let window = match taken {
                Some(dock::Found::One(t)) => Some(t),
                _ => None,
            };
            let state = match entry.as_ref().and_then(|e| let_be.iter().find(|(k, _)| *k == e.key())).and_then(|(_, why)| *why) {
                _ if entry.as_ref().and_then(|e| e.path.as_ref()).is_some_and(|p| lost.has(p)) => "missing",
                _ if taken == Some(dock::Found::Several) => "several",
                Some(dock::Why::Returns) => "returns",
                Some(dock::Why::Refused) => "refused",
                None => "placed",
            };
            dock_card(raw, entry.as_ref(), window, &apps, state)
        })
        .collect()
}

/// The panels the settings window offers to dock: the windows of other programs that stay above
/// the others and stand at the capsule's edge right now, by the part they draw where that is known,
/// each with the entry that would dock it and the window itself (`window_token`). Two windows of
/// the same path and class are two offers: the one ticked is the one docked.
#[tauri::command(async)]
fn dock_candidates(app: AppHandle) -> Vec<Value> {
    let state = app.state::<AppState>();
    let edge = state.settings.lock().unwrap().edge;
    let Some((work, scale)) = capsule::window::primary_screen() else { return Vec::new() };
    let slack = (dock::SLACK * scale).round() as i32;
    let shapes = state.shapes.lock().unwrap().clone();
    let apps = installed_known();
    win::top_windows()
        .iter()
        .filter(|t| dock::at_edge(dock::shown_rect(t, &shapes), work, edge, slack))
        .map(|w| {
            let entry = config::Docked { exe: w.exe.clone(), path: Some(w.path.clone()), class: Some(w.class.clone()) };
            let mut card = dock_card(json!({ "exe": w.exe, "path": w.path, "class": w.class }), Some(&entry), Some(w), &apps, "placed");
            card["window"] = json!(window_token(w.id));
            card
        })
        .collect()
}

/// A key was carried to another place on the capsule: the item at `from` of the settings' list
/// goes where the item at `to` is. `name` is the item as the capsule drew it (`moved`).
fn move_item(app: AppHandle, from: usize, to: usize, name: String) -> Result<(), String> {
    moved(&app, "items", from, to, (name, None))?;
    applog(&app, &format!("order: item {} moved to place {}", from + 1, to + 1));
    reload_settings(&app);
    redraw(&app);
    Ok(())
}

/// A meter was carried to another place among the meters: the meter at `from` of the settings'
/// list goes where the meter at `to` is. The values read so far go with their meters
/// (`meters::Values::renew`). `name` and `target` are the meter as it was drawn (`moved`).
#[tauri::command(async)]
fn move_meter(app: AppHandle, from: usize, to: usize, name: String, target: Option<String>) -> Result<(), String> {
    moved(&app, "meters", from, to, (name, target))?;
    applog(&app, &format!("order: meter {} moved to place {}", from + 1, to + 1));
    reload_settings(&app);
    redraw(&app);
    Ok(())
}

/// Moves the entry at `from` of the list `key` in the settings file to `to`, as long as the file
/// still has there the entry that was carried (`config::entry_at`): nothing new is drawn
/// while an entry is held, and the file may have changed meanwhile, so the places could name
/// another one. Then nothing moves, and the log says so.
fn moved(app: &AppHandle, key: &str, from: usize, to: usize, carried: (String, Option<String>)) -> Result<(), String> {
    let mut gone = false;
    let saved = change_settings(app, |text| {
        gone = config::entry_at(text, key, from).as_ref() != Some(&carried);
        if gone { None } else { config::with_moved(text, key, from, to) }
    });
    if gone {
        applog(app, &format!("order: {key} {} is not \"{}\" any more, nothing moves", from + 1, carried.0));
    }
    saved
}

#[tauri::command(async)]
fn installed_apps() -> Vec<apps::App> {
    let apps = apps::installed();
    *INSTALLED.lock().unwrap() = Some(apps.clone());
    apps
}

/// The shortcuts pinned to the taskbar, for the editor's list.
#[tauri::command(async)]
fn pinned_apps() -> Vec<apps::App> {
    apps::pinned()
}

/// The programs the card offers to add (`apps::first_card`), in the welcome window and from the
/// Items page: those pinned to the taskbar, then those with windows open now, as the Start menu
/// names them. The page asks for their icons apart.
#[tauri::command(async)]
fn first_programs(app: AppHandle) -> Vec<apps::App> {
    let state = app.state::<AppState>();
    let items: Vec<String> = state.settings.lock().unwrap().items.iter().filter_map(|it| match &it.action {
        config::Action::Open(target) => Some(target.clone()),
        _ => None,
    }).collect();
    let installed = installed_known();
    // The windows a person calls a program's, front to back, each with the full path of its exe and
    // the id of its app, which takes COM on this thread
    let open: Vec<isize> = win::app_windows().iter().map(|w| w.hwnd).collect();
    let shown: Vec<(String, Option<String>)> = {
        let _com = win::Com::new(windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        let all = win::program_windows(true);
        open.iter().filter_map(|h| all.iter().find(|w| w.hwnd == *h)).map(|w| (w.path.clone(), w.app.clone())).collect()
    };
    let running = apps::of_windows(&installed, &shown);
    let own = std::env::current_exe().ok().and_then(|p| p.file_name().map(|f| f.to_string_lossy().into_owned())).unwrap_or_default();
    apps::first_card(apps::pinned(), running, &items, &own)
}

/// *Not now*, *Close* or *Add* of the welcome window: the window closes, and its close writes that
/// the welcome is over (`end_welcome`).
#[tauri::command(async)]
fn close_welcome(app: AppHandle) {
    if let Some(w) = app.get_webview_window("welcome") {
        let _ = w.close();
    }
}

/// The welcome is over, however its window closed: the settings file says so, unless it already
/// does, so it never comes back by itself. Written once: each write leaves a settings.json.bak.
fn end_welcome(app: &AppHandle) {
    let done = settings_path(app).and_then(|path| std::fs::read_to_string(path).ok()).is_some_and(|text| config::tour_done(&text));
    if !done {
        let _ = change_settings(app, |text| config::with_field(text, "tour_done", json!(true)));
    }
}

/// The items a ready set adds to the editor's list, named in the language of the panel, each for
/// one program when `only_in` names it; what the list already has is left out.
#[tauri::command(async)]
fn bundle_items(app: AppHandle, id: String, only_in: Option<String>, items: Vec<Value>) -> Result<Vec<Value>, String> {
    let bundle = config::BUNDLES.iter().find(|b| b.id == id).ok_or(format!("unknown set {id}"))?;
    let russian = is_russian(&app.state::<AppState>().settings.lock().unwrap());
    Ok(config::bundle_items(bundle, russian, only_in.as_deref(), &items))
}

/// A Windows file dialog of the settings window for key sets, which are `.tapka` files.
fn key_set_dialog(app: &AppHandle, window: &tauri::WebviewWindow) -> tauri_plugin_dialog::FileDialogBuilder<tauri::Wry> {
    use tauri_plugin_dialog::DialogExt;
    app.dialog().file().set_parent(window).add_filter("Tapka", &["tapka"])
}

/// "Save my keys…": writes the items of the settings file, all of them or those for the program
/// `only_in` names, into a file the user chooses; `name` is what the dialog offers to call it.
/// Answers with the number of keys saved, or nothing when the dialog was closed. The errors
/// `large` and `taken` are words the page has its own lines for.
#[tauri::command(async)]
fn save_key_set(app: AppHandle, window: tauri::WebviewWindow, name: String, only_in: Option<String>) -> Result<Option<usize>, String> {
    let text = settings_path(&app).and_then(|path| std::fs::read_to_string(path).ok()).ok_or("cannot read settings")?;
    let (text, keys) = config::set_text(&text, only_in.as_deref())?;
    let Some(file) = key_set_dialog(&app, &window).set_file_name(format!("{name}.tapka")).blocking_save_file() else { return Ok(None) };
    let chosen = file.into_path().map_err(|e| e.to_string())?;
    let path = config::set_path(&chosen, |p| p.exists()).ok_or("taken")?;
    std::fs::write(&path, text).map_err(|e| e.to_string())?;
    Ok(Some(keys))
}

/// "Set from a file…": the user chooses a file, and its keys come back for the editor to show,
/// with the file's name. Nothing of the file is run or looked up, and nothing is added yet.
/// Answers with nothing when the dialog was closed, and with an error when it is not a key set.
#[tauri::command(async)]
fn open_key_set(app: AppHandle, window: tauri::WebviewWindow) -> Result<Option<Value>, String> {
    let Some(file) = key_set_dialog(&app, &window).blocking_pick_file() else { return Ok(None) };
    let path = file.into_path().map_err(|e| e.to_string())?;
    let items = config::read_set(&path).ok_or("not a key set")?;
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    Ok(Some(json!({ "name": name, "items": items })))
}

/// What a set from a file adds to the editor's list: the items to put at its end, how many the
/// list already has, and how many open something that is not on this machine.
#[tauri::command(async)]
fn key_set_items(set: Vec<Value>, items: Vec<Value>) -> Result<Value, String> {
    let (added, had, missing) = config::set_items(&set, &items, apps::found).ok_or("not a key set")?;
    Ok(json!({ "added": added, "had": had, "missing": missing }))
}

/// The programs that have windows right now, by name, for the editor's "Show only in" list: each
/// as `{ name, exe }`.
#[tauri::command(async)]
fn running_programs() -> Vec<Value> {
    let apps = installed_known();
    let mut found: Vec<(String, String)> = Vec::new();
    for w in win::app_windows() {
        if !found.iter().any(|(_, exe)| *exe == w.exe) {
            found.push((apps::name_of(&apps, &w.exe, w.family.as_deref()), w.exe));
        }
    }
    found.sort_by_key(|(name, _)| name.to_lowercase());
    found.into_iter().map(|(name, exe)| json!({ "name": name, "exe": exe })).collect()
}

/// The icon Windows shows for a program, for the editor's list.
#[tauri::command(async)]
fn icon_of(target: String) -> Option<String> {
    shell_icon(&target)
}

/// Copies a picture the user chose into `icons` of the data folder and returns its file name,
/// which is what an item's `icon` carries.
#[tauri::command(async)]
fn import_icon(app: AppHandle, path: String) -> Result<String, String> {
    let from = std::path::Path::new(&path);
    if !matches!(path.rsplit_once('.').map(|(_, ext)| ext.to_lowercase()).as_deref(), Some("png" | "svg")) {
        return Err("PNG or SVG only".into());
    }
    let icons = data_dir(&app).ok_or("no data folder")?.join("icons");
    config::keep_icon(from, &icons).map_err(|e| e.to_string())
}

#[tauri::command]
fn open_settings_file(app: AppHandle) {
    if let Some(path) = settings_path(&app) {
        if let Err(why) = win::open(&path.to_string_lossy()) {
            applog(&app, &format!("action failed: open settings file: {why}"));
        }
    }
}

fn set_update(app: &AppHandle, update: Update) {
    *app.state::<AppState>().update.lock().unwrap() = update;
    let _ = app.emit("reload", ());
}

/// Something both the capsule and the settings window show changed: the capsule's window is placed
/// anew and both are told.
fn redraw(app: &AppHandle) {
    let _ = app.emit("reload", ());
    host::job(app, host::Job::Place(Some(Event::Reload)));
}

/// Asks GitHub for the latest release and remembers the answer. Quiet: the answer shows only in
/// the settings window.
async fn look_for_update(app: &AppHandle) {
    use tauri_plugin_updater::UpdaterExt;
    set_update(app, Update::Checking);
    let found = match app.updater() {
        Ok(updater) => updater.check().await.map_err(|e| e.to_string()),
        Err(why) => Err(why.to_string()),
    };
    let update = match found {
        Ok(Some(update)) => Update::Found { version: update.version },
        Ok(None) => Update::Latest,
        Err(why) => Update::Failed { why },
    };
    applog(app, &match &update {
        Update::Found { version } => format!("update: version {version} is available"),
        Update::Failed { why } => format!("update: check failed: {why}"),
        _ => "update: this is the latest version".to_string(),
    });
    set_update(app, update);
}

/// The settings window's "Check" button. With update checks off the panel does not go online.
#[tauri::command]
async fn check_update(app: AppHandle) -> Result<(), String> {
    if !app.state::<AppState>().settings.lock().unwrap().updates {
        return Err("update checks are off".into());
    }
    look_for_update(&app).await;
    Ok(())
}

/// The "Update" button: downloads the installer of the new version, checks its signature
/// against the project's key, runs it and leaves; the installer starts the new version.
#[tauri::command]
async fn install_update(app: AppHandle) -> Result<(), String> {
    use tauri_plugin_updater::UpdaterExt;
    set_update(&app, Update::Loading);
    let done = async {
        let update = app.updater().map_err(|e| e.to_string())?.check().await.map_err(|e| e.to_string())?.ok_or("no newer version")?;
        applog(&app, &format!("update: installing {}", update.version));
        update.download_and_install(|_, _| {}, || {}).await.map_err(|e| e.to_string())
    }
    .await;
    match done {
        Ok(()) => app.restart(),
        Err(why) => {
            applog(&app, &format!("update: failed: {why}"));
            set_update(&app, Update::Failed { why: why.clone() });
            Err(why)
        }
    }
}

#[tauri::command]
fn open_log_folder(app: AppHandle) {
    if let Some(dir) = data_dir(&app) {
        let _ = win::open(&dir.to_string_lossy());
    }
}

#[tauri::command]
fn open_github() {
    let _ = win::open(GITHUB);
}

#[tauri::command]
fn quit(app: AppHandle) {
    app.exit(0);
}

fn window_theme(theme: config::Theme) -> Option<tauri::Theme> {
    match theme {
        config::Theme::Dark => Some(tauri::Theme::Dark),
        config::Theme::Light => Some(tauri::Theme::Light),
        config::Theme::System => None,
    }
}

/// The settings window: created on demand, brought forward if open. It opens on the items. It
/// has no taskbar button, so it is put in front by force: a tap on the capsule, which never takes
/// focus, gives the panel no right to change the active window.
fn open_settings_window(app: &AppHandle) {
    // One opening at a time: a second tap that comes while the window opens adds nothing, and two
    // threads must not both find no window and make one each.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let Ok(_turn) = ONE_AT_A_TIME.try_lock() else { return };
    if let Some(w) = app.get_webview_window("settings") {
        let _ = w.unminimize();
        let _ = w.show();
        if let Ok(hwnd) = w.hwnd() {
            if let Err(why) = win::bring_to_front(hwnd.0 as isize) {
                applog(app, &format!("settings window: {why}"));
            }
        }
        let _ = w.emit("section", "items");
        return;
    }
    let theme = app.state::<AppState>().settings.lock().unwrap().theme;
    app.state::<AppState>().notices.lock().unwrap().opened();
    let built = tauri::WebviewWindowBuilder::new(app, "settings", tauri::WebviewUrl::App("settings.html".into()))
        .title("Tapka")
        .skip_taskbar(true)
        .inner_size(880.0, 640.0)
        .min_inner_size(640.0, 460.0)
        .theme(window_theme(theme))
        .build();
    match built {
        Ok(w) => {
            // Always in the middle of the screen: left to Windows, each new window lands a step
            // further down and to the right of the last one
            let _ = w.center();
            if let Ok(hwnd) = w.hwnd() {
                if let Err(why) = win::bring_to_front(hwnd.0 as isize) {
                    applog(app, &format!("settings window: {why}"));
                }
            }
        }
        Err(why) => applog(app, &format!("settings window: {why}")),
    }
}

/// The welcome window's size in logical px until its page says how tall its card is
/// (`fit_welcome`): the title, a line, two columns of four programs, the buttons.
const WELCOME: (f64, f64) = (420.0, 360.0);

/// Where the welcome window of `size` (logical px) stands, in physical px: beside the capsule's pill,
/// on the side away from the edge, and no larger than the work area (`layout::beside`).
fn welcome_place(app: &AppHandle, size: (f64, f64)) -> Option<((i32, i32, i32, i32), f64)> {
    let (window, k) = app.state::<host::Host>().placed()?;
    let (work, scale) = capsule::window::primary_screen()?;
    let edge = app.state::<AppState>().settings.lock().unwrap().edge;
    let pill = layout::pill_on_screen(window, k, edge);
    let own = ((size.0 * scale).round() as i32, (size.1 * scale).round() as i32);
    Some((layout::beside(pill, own, work, (12.0 * scale).round() as i32, edge), scale))
}

/// The welcome window's page measured its card: the window is made that tall, at most as tall as the
/// work area (the programs scroll then), and put beside the capsule again for its new height.
#[tauri::command(async)]
fn fit_welcome(app: AppHandle, height: f64) {
    let Some(w) = app.get_webview_window("welcome") else { return };
    *WELCOME_HEIGHT.lock().unwrap() = height;
    let Some(((x, y, width, height), _)) = welcome_place(&app, (WELCOME.0, height)) else { return };
    let _ = w.set_size(tauri::PhysicalSize::new(width as u32, height as u32));
    let _ = w.set_position(tauri::PhysicalPosition::new(x, y));
    show_welcome(&app);
}

/// How long the welcome window waits, hidden, for its page to say how tall its card is: past that it
/// shows as it is, so a page that never reports still leaves a window to close.
const WELCOME_WAIT: std::time::Duration = std::time::Duration::from_millis(1500);

/// The height the welcome page last asked for, in logical pixels: `show_welcome` gives it again.
static WELCOME_HEIGHT: Mutex<f64> = Mutex::new(WELCOME.1);

/// The welcome window comes up once, at its size and place: it is made hidden and shown by the
/// first `fit_welcome`, or after `WELCOME_WAIT`. Tauri took its taskbar button away while it was
/// hidden, so that is done again once it shows; and it is put in front by force, so its page has
/// the focus whose loss closes it.
fn show_welcome(app: &AppHandle) {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(w) = app.get_webview_window("welcome") else { return };
    if w.is_visible().unwrap_or(true) {
        return;
    }
    let _ = w.show();
    // A size given while the window was hidden comes out taller once it shows, and the hidden
    // window reports that taller size too: given again from the height asked for
    let height = *WELCOME_HEIGHT.lock().unwrap();
    if let Some(((x, y, width, height), _)) = welcome_place(app, (WELCOME.0, height)) {
        let _ = w.set_size(tauri::PhysicalSize::new(width as u32, height as u32));
        let _ = w.set_position(tauri::PhysicalPosition::new(x, y));
    }
    let _ = w.set_skip_taskbar(true);
    if let Ok(hwnd) = w.hwnd() {
        if let Err(why) = win::bring_to_front(hwnd.0 as isize) {
            applog(app, &format!("welcome window: {why}"));
        }
    }
}

/// The welcome of the first run: a small window of its own beside the capsule, the settings page in
/// its welcome mode (`settings.html#welcome`), with the card of programs and nothing else. It has no
/// taskbar button and no frame, like a flyout of Windows: it closes on *Not now*, after *Add*, and
/// when it loses the focus to a tap anywhere else. However it closes, the welcome is over. It is
/// made hidden, filled with the page's colour of the theme, and shows once its page has measured its
/// card (`show_welcome`): nothing white, nothing of the wrong size flashes first.
fn open_welcome_window(app: &AppHandle) {
    let theme = app.state::<AppState>().settings.lock().unwrap().theme;
    let Some(((x, y, width, height), scale)) = welcome_place(app, WELCOME) else { return };
    // The theme as it is now
    let dark = match window_theme(theme) {
        Some(theme) => theme == tauri::Theme::Dark,
        None => win::system_dark(),
    };
    // `--dlg` of settings.html, the colour of the welcome page
    let ground = if dark { tauri::window::Color(0x1b, 0x1b, 0x1b, 0xff) } else { tauri::window::Color(0xeb, 0xec, 0xef, 0xff) };
    let built = tauri::WebviewWindowBuilder::new(app, "welcome", tauri::WebviewUrl::App("settings.html#welcome".into()))
        .title("Tapka")
        .skip_taskbar(true)
        .decorations(false)
        .resizable(false)
        .always_on_top(true)
        .inner_size(width as f64 / scale, height as f64 / scale)
        .position(x as f64 / scale, y as f64 / scale)
        .theme(window_theme(theme))
        .background_color(ground)
        .visible(false)
        .build();
    match built {
        Ok(w) => {
            let handle = app.clone();
            w.on_window_event(move |event| match event {
                // A tap anywhere else; the capsule takes no focus, so a tap on it is not one. The
                // close is asked for off the thread of the windows, which is handing out this event.
                // WebView2 loses the focus once while the window is still hidden: that is no tap
                tauri::WindowEvent::Focused(false) if handle.get_webview_window("welcome").is_some_and(|w| w.is_visible().unwrap_or(false)) => {
                    let handle = handle.clone();
                    std::thread::spawn(move || close_welcome(handle));
                }
                tauri::WindowEvent::Destroyed => {
                    let handle = handle.clone();
                    std::thread::spawn(move || end_welcome(&handle));
                }
                _ => {}
            });
            let handle = app.clone();
            std::thread::spawn(move || {
                std::thread::sleep(WELCOME_WAIT);
                show_welcome(&handle);
            });
        }
        Err(why) => applog(app, &format!("welcome window: {why}")),
    }
}

const TRAY_TITLE: &str = "Tapka";

/// The tray tooltip is where a rejected settings file shows up, until the next successful read.
fn update_tray_tooltip(app: &AppHandle) {
    let Some(tray) = app.tray_by_id("tray") else { return };
    let text = match app.state::<AppState>().error.lock().unwrap().as_deref() {
        // Windows cuts tooltips at 127 characters
        Some(why) => {
            let russian = is_russian(&app.state::<AppState>().settings.lock().unwrap());
            let what = if russian { "ошибка в файле настроек" } else { "the settings file is invalid" };
            format!("{TRAY_TITLE}: {what}: {why}").chars().take(120).collect()
        }
        None => TRAY_TITLE.to_string(),
    };
    let _ = app.run_on_main_thread(move || {
        let _ = tray.set_tooltip(Some(text));
    });
}

/// Shows or hides the capsule. During a snapshot the host only remembers that the capsule should
/// be shown: the snapshot's own end shows it.
fn set_capsule_visible(app: &AppHandle, visible: bool) {
    if !visible {
        let_go_all(app, "the capsule was hidden");
    }
    host::job(app, host::Job::Visible(visible));
}

/// The tray menu in the panel's language: settings, show or hide the capsule, quit.
fn tray_menu(app: &AppHandle, russian: bool) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{Menu, MenuItem};
    let (prefs, toggle, quit) = if russian { ("Настройки…", "Показать или скрыть капсулу", "Выход") } else { ("Settings…", "Show or hide the capsule", "Quit") };
    let prefs = MenuItem::with_id(app, "prefs", prefs, true, None::<&str>)?;
    let toggle = MenuItem::with_id(app, "toggle", toggle, true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", quit, true, None::<&str>)?;
    Menu::with_items(app, &[&prefs, &toggle, &quit])
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let russian = is_russian(&app.state::<AppState>().settings.lock().unwrap());
    let mut tray = tauri::tray::TrayIconBuilder::with_id("tray").tooltip(TRAY_TITLE).menu(&tray_menu(app, russian)?);
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.on_menu_event(move |app, event| match event.id.as_ref() {
        "prefs" => open_settings_window(app),
        "toggle" => host::job(app, host::Job::Toggle),
        "quit" => app.exit(0),
        _ => {}
    })
    .build(app)?;
    Ok(())
}

/// What follows the settings outside the pages: the settings window's title bar and the language of
/// the tray menu. Posted to the main thread: the host calls this too, and it waits for no thread.
fn apply_look(app: &AppHandle, settings: &config::Settings) {
    let (theme, russian) = (settings.theme, is_russian(settings));
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(w) = handle.get_webview_window("settings") {
            let _ = w.set_theme(window_theme(theme));
        }
        if let (Some(tray), Ok(menu)) = (handle.tray_by_id("tray"), tray_menu(&handle, russian)) {
            let _ = tray.set_menu(Some(menu));
        }
    });
}

fn settings_path(app: &AppHandle) -> Option<std::path::PathBuf> {
    Some(data_dir(app)?.join("settings.json"))
}

/// One application of the settings at a time: a reading of the file, a saved length.
static APPLYING: Mutex<()> = Mutex::new(());

/// Reads settings.json over the current settings and redraws the capsule. An invalid file keeps
/// the items that are on screen; the reason goes to the log and stays in `AppState::error`.
fn reload_settings(app: &AppHandle) {
    // One reading at a time: a thread that read the file earlier must not apply it later
    let _turn = APPLYING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(path) = settings_path(app) else { return };
    let state = app.state::<AppState>();
    if app.try_state::<host::Host>().is_some_and(|h| h.carried()) {
        return; // the drop saves the file and redraws
    }
    let read = std::fs::read_to_string(&path).map_err(|e| format!("cannot read settings: {e}"));
    let current = state.settings.lock().unwrap().clone();
    let (settings, skipped, error) = match read {
        Ok(text) => config::reload(&current, &text),
        Err(why) => (current.clone(), Vec::new(), Some(why)),
    };
    // The panel's own save, or a save that changed nothing: there is nothing to redraw
    if settings == current && error == *state.error.lock().unwrap() {
        return;
    }
    for line in skipped {
        applog(app, &format!("settings: {line}"));
    }
    match &error {
        Some(why) => applog(app, &format!("settings: invalid file, items unchanged: {why}")),
        None => applog(app, &format!("settings: {} items", settings.items.len())),
    }
    // A changed list of docked programs is a fresh start: a panel the panel let be is tried again.
    // The window each entry still on the list went by stays its window
    if settings.docked != current.docked {
        dock::start_again(&mut state.docking.lock().unwrap(), &settings.docked);
    }
    {
        let mut now = state.settings.lock().unwrap();
        // The values read for the old list would stand at other meters of the new one: they go
        // with their meters to their new places. Changed with the settings held, so no read can
        // take the old list after this and publish late
        if settings.meters != now.meters {
            state.meter_values.lock().unwrap().renew(&now.meters, &settings.meters);
        }
        // Counted with the settings held, so the items and their age are always taken together
        if settings.items != now.items {
            state.items_age.fetch_add(1, Ordering::Relaxed);
        }
        *now = settings.clone();
    }
    let valid = error.is_none();
    *state.error.lock().unwrap() = error;
    apply_look(app, &settings);
    update_tray_tooltip(app);
    redraw(app);
    if valid {
        let app = app.clone();
        std::thread::spawn(move || check_paths(&app));
    }
}

/// The machine as path repair asks it (`repair::Machine`).
struct ThisMachine;

impl repair::Machine for ThisMachine {
    fn is_file(&self, path: &str) -> bool {
        std::path::Path::new(path).is_file()
    }
    fn ready(&self, root: &str) -> bool {
        std::path::Path::new(root).is_dir()
    }
    fn folders(&self, path: &str) -> Vec<String> {
        let Ok(list) = std::fs::read_dir(path) else { return Vec::new() };
        list.flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).collect()
    }
    /// Listed at most once a minute: each change of the settings file looks again while a path
    /// stays gone, and listing the Start menu takes a moment.
    fn start_menu(&self) -> Vec<String> {
        static SEEN: Mutex<Option<(std::time::Instant, Vec<String>)>> = Mutex::new(None);
        let mut seen = SEEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((_, list)) = seen.as_ref().filter(|(at, _)| at.elapsed() < std::time::Duration::from_secs(60)) {
            return list.clone();
        }
        let apps = apps::installed();
        *INSTALLED.lock().unwrap() = Some(apps.clone());
        let list: Vec<String> = apps.into_iter().map(|a| a.target).filter(|t| repair::repairable(t)).collect();
        *seen = Some((std::time::Instant::now(), list.clone()));
        list
    }
    fn processes(&self, exe: &str) -> Vec<String> {
        win::process_paths(exe)
    }
}

/// Writes repaired paths over the old ones in the settings file and tells the settings window. Each
/// pair is old and new.
fn write_paths(app: &AppHandle, settings: &config::Settings, repaired: &[(String, String)]) -> Result<(), String> {
    change_settings(app, |text| repair::with_paths(text, repaired))?;
    let state = app.state::<AppState>();
    for (old, new) in repaired {
        applog(app, &format!("path: {old} -> {new}"));
        // Named as the settings window lists it: the key, else the meter, else the program
        let same = |target: &str| repair::key(target) == repair::key(old);
        let item = settings.items.iter().find(|it| matches!(&it.action, config::Action::Open(t) if same(t))).map(|it| it.name.clone());
        let meter = || settings.meters.iter().find(|m| matches!(&m.source, config::Source::Program(t) if same(t))).map(|m| m.name.clone());
        let name = item.or_else(meter).unwrap_or_else(|| new.rsplit('\\').next().unwrap_or(new).to_string());
        state.notices.lock().unwrap().add(repair::Notice { name, path: new.clone() });
    }
    Ok(())
}

/// Looks for the programs of the settings whose exe is gone (`repair::look`): at start, after new
/// settings were applied and after a tap on a key whose program did not open. A program found in
/// exactly one place that is a newer version of its installation is written there, in place of the
/// old path and of nothing else, and the settings window says so; one found anywhere else is only
/// offered on its card, and one found nowhere or in several places is left as it is: their keys
/// turn grey. A path on a drive that is not there is left alone. Off the main thread.
fn check_paths(app: &AppHandle) {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let state = app.state::<AppState>();
    let settings = state.settings.lock().unwrap().clone();
    let found = repair::look(&repair::targets(&settings), &ThisMachine);
    let repaired = repair::repairs(&found);
    let mut lost = repair::Lost::of(&found);
    let before = state.lost.lock().unwrap().clone();
    for (old, f) in &found {
        let why = match f {
            repair::Found::Same(_) => continue,
            repair::Found::Elsewhere(at) => format!("a program of its name is in {at}, offered"),
            repair::Found::Several => "found in several places".into(),
            repair::Found::None => "found nowhere".into(),
        };
        if !before.has(old) {
            applog(app, &format!("path: {old} is gone and {why}, left as it is"));
        }
    }
    let written = !repaired.is_empty() && write_paths(app, &settings, &repaired).is_ok();
    if !written {
        repaired.iter().for_each(|(old, _)| lost.add(old));
    }
    let changed = before != lost;
    *state.lost.lock().unwrap() = lost;
    if written {
        reload_settings(app);
    }
    if changed || written {
        redraw(app);
    }
}

/// The card of a grey key: "Use it" writes the one other place its program was found in over its
/// path, wherever the settings name that path. The place is the panel's own, not the page's.
#[tauri::command(async)]
fn use_path(app: AppHandle, target: String) -> Result<(), String> {
    let state = app.state::<AppState>();
    let new = state.lost.lock().unwrap().found(&target).map(str::to_string).ok_or("nothing was found for it")?;
    if !std::path::Path::new(&new).is_file() {
        return Err(format!("{new} is not there any more"));
    }
    let settings = state.settings.lock().unwrap().clone();
    write_paths(&app, &settings, &[(target.clone(), new)])?;
    state.lost.lock().unwrap().forget(&target);
    reload_settings(&app);
    redraw(&app);
    Ok(())
}

/// Puts the docked panels by the capsule: the window of each docked entry (`dock::pick`), in the
/// order of the list, laid out by the part each draws (`dock::column`, `watch_docked`). A window
/// its program or the capsule's move took off its place is put back; one that keeps going back by
/// itself, or that Windows will not let the panel move, is let be (`dock::Moved`). Nothing moves
/// while the capsule is hidden, folded or carried; a window whose drawn part fits neither under
/// nor above the capsule, and a window let be, stay where they are; the log says once when such a
/// window stands over a docked one. Looks at the desktop; never call it with
/// a lock held.
fn follow_docked(app: &AppHandle) {
    let state = app.state::<AppState>();
    let (docked, edge, folded) = {
        let s = state.settings.lock().unwrap();
        (s.docked.clone(), s.edge, s.folded)
    };
    // While the signs are open the window is longer than the pill: the panels wait for them to go
    let host = app.state::<host::Host>();
    if docked.is_empty() || folded || host.carried() || host.stretched() || !host.shown() {
        return;
    }
    let (Some((window, k)), Some((work, scale))) = (host.placed(), capsule::window::primary_screen()) else { return };
    let pill = layout::pill_on_screen(window, k, edge);
    let windows = win::top_windows();
    let found = docked_windows(app, &docked, &windows);
    // An entry with several windows none of which it went by moves none of them; the settings
    // window says so, and asks for the panel to be picked again
    let several: Vec<String> = found.iter().filter(|(_, f)| *f == dock::Found::Several).map(|(d, _)| d.key()).collect();
    {
        static SEVERAL: Mutex<Vec<String>> = Mutex::new(Vec::new());
        let mut told = SEVERAL.lock().unwrap();
        if *told != several {
            for (d, _) in found.iter().filter(|(d, _)| several.contains(&d.key()) && !told.contains(&d.key())) {
                applog(app, &format!("dock: several windows of {} could be the docked one; none is moved until it is picked again", d.exe));
            }
            *told = several;
            redraw(app);
        }
    }
    // Each entry's watch follows its window first, so a new window of a program is followed
    // afresh even when the old one was let be; then those let be are left out of the column
    let mine: Vec<(&config::Docked, &win::TopWindow)> = {
        let mut watches = state.docking.lock().unwrap();
        docked_found(found).into_iter().filter(|(d, t)| dock::watch_for(&mut watches, &d.key(), t.id).moved.let_be.is_none()).collect()
    };
    // Each window by the part it draws; until `watch_docked` has looked at a new window, or at one
    // of a new size, nothing moves, or the column would be laid out twice
    let parts: Option<Vec<dock::Rect>> = {
        let shapes = state.shapes.lock().unwrap();
        mine.iter().map(|(_, t)| shapes.iter().find(|s| s.id == t.id && s.size == (t.rect.2, t.rect.3)).map(|s| s.part)).collect()
    };
    let Some(parts) = parts else { return };
    let places = dock::column(pill, edge, work,(dock::GAP * scale).round() as i32, &parts);
    // What shows of each window, where it is put or, left alone, where it stands
    let shows = |at: (i32, i32), p: dock::Rect| (at.0 + p.0, at.1 + p.1, p.2, p.3);
    let put: Vec<dock::Rect> = places.iter().zip(&parts).filter_map(|(at, p)| at.map(|at| shows(at, *p))).collect();
    let crowded: Vec<&str> = {
        let mut watches = state.docking.lock().unwrap();
        mine.iter()
            .zip(places.iter().zip(&parts))
            .filter_map(|((d, t), (at, p))| {
                let over = at.is_none() && put.iter().any(|q| dock::overlap(shows((t.rect.0, t.rect.1), *p), *q));
                let watch = dock::watch_for(&mut watches, &d.key(), t.id);
                let first = over && !watch.told;
                watch.told = over;
                first.then_some(t.exe.as_str())
            })
            .collect()
    };
    for exe in crowded {
        applog(app, &format!("dock: {exe} fits neither under nor above the capsule and stands over a docked panel"));
    }
    let now = std::time::Instant::now();
    let steps: Vec<(String, &win::TopWindow, (i32, i32), dock::Step)> = {
        let mut watches = state.docking.lock().unwrap();
        mine.iter()
            .zip(places)
            .filter_map(|((d, t), place)| {
                let place = place?;
                let step = dock::watch_for(&mut watches, &d.key(), t.id).moved.step(now, (t.rect.0, t.rect.1), place);
                Some((d.key(), *t, place, step))
            })
            .collect()
    };
    let mut let_be = None;
    for (key, t, (px, py), step) in steps {
        let why = match step {
            dock::Step::Stay => None,
            dock::Step::Release(why) => Some(why),
            dock::Step::Place => match win::place_other(t, px, py) {
                Ok((rx, ry)) => {
                    applog(app, &format!("dock: {} from {},{} to {px},{py}, reads {rx},{ry}", t.exe, t.rect.0, t.rect.1));
                    None
                }
                Err(why) => {
                    applog(app, &format!("dock: {} cannot be moved: {why}", t.exe));
                    dock::watch_for(&mut state.docking.lock().unwrap(), &key, t.id).moved.failed()
                }
            },
        };
        match why {
            Some(dock::Why::Returns) => applog(app, &format!("dock: {} goes back to its own place; left alone until the list changes", t.exe)),
            Some(dock::Why::Refused) => applog(app, &format!("dock: Windows does not let {} be moved; left alone until the list changes", t.exe)),
            None => {}
        }
        let_be = let_be.or(why);
    }
    // The settings window says which panel is let be
    if let_be.is_some() {
        redraw(app);
    }
}

/// The window of each docked entry now (`dock::pick`), in the order of the list: the window the
/// entry went by while that still exists, its process the same run of its program (`win::still`),
/// else one found again; a window two entries would both take goes to the first. Whether a window
/// stands at the capsule's edge goes by the part it draws, once that is known (`dock::shown_rect`).
fn docked_windows<'a, 'w>(app: &AppHandle, docked: &'a [config::Docked], windows: &'w [win::TopWindow]) -> Vec<(&'a config::Docked, dock::Found<'w>)> {
    let state = app.state::<AppState>();
    let edge = state.settings.lock().unwrap().edge;
    let Some((work, scale)) = capsule::window::primary_screen() else { return Vec::new() };
    let slack = (dock::SLACK * scale).round() as i32;
    let shapes = state.shapes.lock().unwrap().clone();
    let kept: Vec<(String, win::WindowId)> = state.docking.lock().unwrap().iter().map(|w| (w.key.clone(), w.id)).collect();
    let mut found: Vec<(&config::Docked, dock::Found)> = Vec::new();
    for entry in docked {
        let key = entry.key();
        let kept = kept.iter().find(|(k, _)| *k == key).map(|(_, id)| *id).filter(|id| win::still(*id));
        let free = windows.iter().filter(|t| !found.iter().any(|(_, f)| matches!(f, dock::Found::One(f) if f.id == t.id)));
        let taken = dock::pick(entry, kept, free, |t| dock::at_edge(dock::shown_rect(t, &shapes), work, edge, slack));
        found.push((entry, taken));
    }
    found
}

/// The window each docked entry has now, in the order of the list; an entry without one is left out.
fn docked_found<'a, 'w>(found: Vec<(&'a config::Docked, dock::Found<'w>)>) -> Vec<(&'a config::Docked, &'w win::TopWindow)> {
    found.into_iter().filter_map(|(d, f)| if let dock::Found::One(t) = f { Some((d, t)) } else { None }).collect()
}

/// A window as the settings window hands it back when it is ticked: its handle, its process and
/// when that started, as text, since the last is too large for a number of JavaScript.
fn window_token(id: win::WindowId) -> String {
    format!("{}:{}:{}", id.hwnd, id.pid, id.born)
}

/// Finds where each docked window draws what a person sees (`dock::part_of`): a panel is often a
/// large transparent window, and the column is laid out by what shows. Only a window that can be
/// seen through is asked through UI Automation (`meters::Reader::drawn`); an opaque one, and every
/// window when UI Automation is not there, is taken whole. A thread of its own, about once a second
/// while the capsule is open on the screen: the question goes to the program, which may be slow to
/// answer, and the half-second loop that moves the windows must not wait. A window is asked again
/// when its size changed or after `dock::REFRESH`.
fn watch_docked(app: AppHandle) {
    std::thread::spawn(move || {
        let reader = meters::Reader::new()
            .map_err(|e| applog(&app, &format!("dock: UI Automation is not available ({e}); windows are docked whole")))
            .ok();
        loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
            let state = app.state::<AppState>();
            let (docked, folded) = {
                let s = state.settings.lock().unwrap();
                (s.docked.clone(), s.folded)
            };
            if docked.is_empty() || folded || !app.state::<host::Host>().shown() {
                continue;
            }
            let windows = win::top_windows();
            let mine: Vec<&win::TopWindow> = docked_found(docked_windows(&app, &docked, &windows)).into_iter().map(|(_, t)| t).collect();
            let now = std::time::Instant::now();
            let stale: Vec<&win::TopWindow> = {
                let shapes = state.shapes.lock().unwrap();
                mine.iter()
                    .copied()
                    .filter(|t| !shapes.iter().any(|s| s.id == t.id && s.size == (t.rect.2, t.rect.3) && now.duration_since(s.when) < dock::REFRESH))
                    .collect()
            };
            let mut found: Vec<(&win::TopWindow, dock::Rect)> = Vec::new();
            for t in stale {
                let drawn = match (&reader, t.see_through) {
                    (Some(reader), true) => reader.drawn(t.id.hwnd),
                    _ => Vec::new(),
                };
                // The answer takes a moment: a window that moved, changed size or owner meanwhile
                // gave rectangles of two places, and is asked again next time
                if !drawn.is_empty() && !win::unchanged(t) {
                    continue;
                }
                found.push((t, dock::part_of(t.see_through, t.rect, &drawn)));
            }
            let mut shapes = state.shapes.lock().unwrap();
            for (t, part) in found {
                let size = (t.rect.2, t.rect.3);
                let before = shapes.iter().position(|s| s.id == t.id);
                if before.is_none_or(|at| shapes[at].part != part || shapes[at].size != size) {
                    applog(&app, &format!("dock: {} draws {}x{} at {},{} of its {}x{} window", t.exe, part.2, part.3, part.0, part.1, size.0, size.1));
                }
                if let Some(at) = before {
                    shapes.remove(at);
                }
                shapes.push(dock::Shape { id: t.id, size, part, when: now });
            }
            // Windows that are gone, or no longer docked, are forgotten
            shapes.retain(|s| mine.iter().any(|t| t.id == s.id));
        }
    });
}

/// Looks at the active window's program. When it brings other items to the capsule, the capsule
/// takes the new set; the first time in this start a program brings its own items, the capsule is
/// also given the words that say whose they are.
fn follow_front(app: &AppHandle) {
    let state = app.state::<AppState>();
    let front = win::front_program();
    let before = std::mem::replace(&mut *state.front.lock().unwrap(), front.clone());
    if front == before {
        return;
    }
    let_go_all(app, "the active program changed");
    let settings = state.settings.lock().unwrap().clone();
    // A folded capsule stays folded and says nothing; unfolded, it draws the keys of the program
    // in front then
    if settings.folded {
        return;
    }
    let now = actions::shown_items(&settings.items, program_ref(&front));
    if now == actions::shown_items(&settings.items, program_ref(&before)) {
        return;
    }
    let brings = now.iter().any(|&i| settings.items[i].only_in.is_some());
    let note = match &front {
        Some((exe, family)) if brings && !state.introduced.lock().unwrap().contains(exe) => {
            state.introduced.lock().unwrap().push(exe.clone());
            let name = apps::name_of(&installed_known(), exe, family.as_deref());
            Some(if is_russian(&settings) { format!("Клавиши для {name}") } else { format!("Keys for {name}") })
        }
        _ => None,
    };
    host::job(app, host::Job::Place(Some(Event::Set(note))));
}

/// Notices a saved settings file, a detached or attached keyboard and a turned or resized screen
/// within half a second. `by_keyboard` is where the keyboard rule had the capsule at start.
fn watch_settings(app: AppHandle, mut by_keyboard: bool) {
    let Some(path) = settings_path(&app) else { return };
    let modified = move || std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    std::thread::spawn(move || {
        let mut seen = modified();
        let mut was_shown = true;
        loop {
            std::thread::sleep(std::time::Duration::from_millis(500));
            let now = modified();
            if now != seen {
                seen = now;
                reload_settings(&app);
            }
            let tablet = win::tablet_mode();
            let state = app.state::<AppState>();
            let_go(&app, &format!("no tap for {} seconds", actions::HOLD_IDLE_MS / 1000), true);
            // A hidden capsule shows no marks: the desktop is not looked over until it is back
            let host = app.state::<host::Host>();
            let shown = host.shown();
            if shown && !host.carried() {
                // Other programs' windows that stay above the others take the front whenever they
                // are raised: the capsule takes it back, but not from a game or a video in full
                // screen, nor from the panel's own windows such as the welcome window
                host::job(&app, host::Job::Raise);
                follow_front(&app);
                follow_docked(&app);
            }
            // A program an item opens appeared or closed: the capsule marks the item
            let items = state.settings.lock().unwrap().items.clone();
            let now = if shown { item_marks(&items) } else { state.marks.lock().unwrap().clone() };
            let changed = {
                let mut marks = state.marks.lock().unwrap();
                let changed = *marks != now;
                if changed {
                    *marks = now.clone();
                }
                changed
            };
            // Back from hiding, the capsule is told the marks whether or not they differ from the
            // last ones sent: it may have redrawn itself in between
            let back = shown && !was_shown;
            was_shown = shown;
            if changed || back {
                host::tell(&app, Event::Marks(now));
            }
            if state.tablet.swap(tablet, Ordering::Relaxed) != tablet {
                applog(&app, if tablet { "tablet mode: on" } else { "tablet mode: off" });
                redraw(&app);
            }
            // The keyboard was attached or detached, or the switch was turned: the capsule goes
            // where the rule puts it. Between such moments the tray's choice stands
            let tablet_only = state.settings.lock().unwrap().tablet_only;
            let now = actions::keyboard_shows_capsule(tablet_only, tablet);
            if now != by_keyboard {
                by_keyboard = now;
                applog(&app, if now { "capsule: shown by the keyboard rule" } else { "capsule: hidden, a keyboard is attached" });
                set_capsule_visible(&app, now);
            }
        }
    });
}

/// Reads the meters about once a second while the capsule is open on the screen, and tells the
/// capsule when a value changed. The files and the programs are read in two threads, and both apart
/// from the rest of the panel: UI Automation asks other programs, and one that hangs holds the
/// answer up to its timeout, which no file and nothing else of the panel may wait for. The AI
/// services are asked in threads of their own while a meter names them (`limits::watch`), those
/// asked together in one (`limits::ASKED`); the files' thread shows what they last told, as it
/// shows a file.
fn watch_meters(app: AppHandle) {
    for services in limits::ASKED {
        let (app, log) = (app.clone(), app.clone());
        let used = move |service| app.state::<AppState>().settings.lock().unwrap().meters.iter().any(|m| m.source == config::Source::Limit(service));
        std::thread::spawn(move || limits::watch(services, used, |line| applog(&log, line)));
    }
    let files = app.clone();
    std::thread::spawn(move || {
        poll_meters(&files, |list, russian| {
            let mut found = meters::read_files(list, russian);
            found.extend(limits::read(list, russian));
            found
        })
    });
    std::thread::spawn(move || {
        let reader = match meters::Reader::new() {
            Ok(reader) => reader,
            Err(e) => return applog(&app, &format!("meters: UI Automation is not available ({e})")),
        };
        if !reader.bounded() {
            applog(&app, "meters: UI Automation has no timeouts; programs' own windows are not asked");
        }
        poll_programs(&app, &reader);
    });
}

/// Reads the folder of the tasks twice a second, so a change shows within a second. A changed list
/// goes to the capsule; another number of cells (`layout::task_cells`) sizes the window first, as the
/// keys of a program in front do, and waits while the capsule is carried or its length dragged: what
/// those measured when they began must stay true until they end.
fn watch_tasks(app: AppHandle) {
    let Some(dir) = tasks::folder() else { return };
    let mut known = Vec::new();
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_millis(500));
        let state = app.state::<AppState>();
        let settings = state.settings.lock().unwrap().clone();
        if !capsule_open(&app, settings.folded) {
            continue;
        }
        known = tasks::scan(&dir, &known);
        let now = tasks::shown(&known, chrono::Utc::now().timestamp(), is_russian(&settings));
        let Some((work, k)) = host::screen_of(&settings) else { continue };
        let cell = layout::cell(state.tablet.load(Ordering::Relaxed));
        let shown = shown_now(&app, &settings.items).len();
        let cells = layout::task_cells(work, k, cell, shown, settings.meters.len(), settings.edge, settings.length, now.len());
        let (same, resized) = {
            let told = state.tasks.lock().unwrap();
            (told.0 == cells && told.1 == now, told.0 != cells)
        };
        if same {
            continue;
        }
        if resized && (app.state::<host::Host>().carried() || app.state::<host::Host>().dragging()) {
            continue;
        }
        *state.tasks.lock().unwrap() = (cells, now.clone());
        let told = Event::Tasks { cells, tasks: now.iter().cloned().map(host::task).collect() };
        host::job(&app, if resized {
            applog(&app, &format!("tasks: {} in {cells} cells", now.len()));
            host::Job::Place(Some(told))
        } else {
            host::Job::Tell(told)
        });
    });
}

/// Whether the capsule is open on the screen: the meters and the rims are read only then.
fn capsule_open(app: &AppHandle, folded: bool) -> bool {
    !folded && app.state::<host::Host>().shown()
}

/// Takes what a reader found into the values, and tells the capsule when that changed any. The two
/// readers' news may arrive out of order: the capsule goes by the generation and `readings`.
fn publish_meters(app: &AppHandle, generation: u64, found: &[(usize, Option<meters::Reading>)]) {
    let state = app.state::<AppState>();
    let news = {
        let mut values = state.meter_values.lock().unwrap();
        values.publish(generation, found).map(|now| (values.readings(), now))
    };
    if let Some((readings, now)) = news {
        let values = now.into_iter().map(|r| r.map(host::reading)).collect();
        host::tell(app, Event::Meters { generation, readings: Some(readings), values });
    }
}

/// The reader of the files: `read` gives what it found, by the meter's place in the list, with the
/// words of its label in Russian or not. Read each round whether the file changed or not: the
/// words about time follow the clock.
fn poll_meters(app: &AppHandle, read: impl Fn(&[config::Meter], bool) -> Vec<(usize, Option<meters::Reading>)>) {
    loop {
        std::thread::sleep(std::time::Duration::from_secs(1));
        let state = app.state::<AppState>();
        let (list, folded, generation, russian) = {
            let s = state.settings.lock().unwrap();
            (s.meters.clone(), s.folded, state.meter_values.lock().unwrap().generation(), s.lang)
        };
        if list.is_empty() || !capsule_open(app, folded) {
            continue;
        }
        let russian = match russian {
            config::Lang::Ru => true,
            config::Lang::En => false,
            config::Lang::System => win::system_is_russian(),
        };
        publish_meters(app, generation, &read(&list, russian));
    }
}

/// The reader of the programs. The taskbar is read once a round, for the meters of programs and for
/// the rims of the keys of all other programs; only the meters go on to the programs' own windows.
/// A changed set of rims, or a changed list of items, goes to the capsule as `Event::Rims`: the age
/// of the items (`items_age`) and `[place, percent]` for each item of the settings file whose key
/// fills.
fn poll_programs(app: &AppHandle, reader: &meters::Reader) {
    // What the capsule was last told: the change of the items, and the places that fill
    let mut told: Option<(u32, Vec<(usize, u8)>)> = None;
    loop {
        std::thread::sleep(std::time::Duration::from_secs(1));
        let state = app.state::<AppState>();
        let (settings, generation, age) = {
            let s = state.settings.lock().unwrap();
            (s.clone(), state.meter_values.lock().unwrap().generation(), state.items_age.load(Ordering::Relaxed))
        };
        let programs = settings.meters.iter().any(|m| matches!(m.source, config::Source::Program(_)));
        let keys = settings.items.iter().any(|it| matches!(&it.action, config::Action::Open(t) if meters::watched(t)));
        if !(programs || keys) || !capsule_open(app, settings.folded) {
            continue;
        }
        let taskbar = reader.taskbar();
        if programs {
            publish_meters(app, generation, &reader.read_programs(&settings.meters, &taskbar));
        }
        let apps = if taskbar.is_empty() { Vec::new() } else { start_menu_ids(&settings.items) };
        let rims = meters::rims(&settings.items, &settings.meters, &apps, &taskbar, win::known_folder);
        let places: Vec<(usize, u8)> = settings
            .items
            .iter()
            .enumerate()
            .filter_map(|(at, it)| match &it.action {
                config::Action::Open(target) => rims.iter().find(|(t, _)| t == target).map(|(_, v)| (at, *v)),
                _ => None,
            })
            .collect();
        *state.rims.lock().unwrap() = rims;
        // A new list is told even with the same percents: the places it names are its own
        let now = Some((age, places));
        if told != now {
            let (age, rims) = now.clone().unwrap_or_default();
            host::tell(app, Event::Rims { age, rims });
            told = now;
        }
    }
}

/// The Start menu's programs, for the ids desktop programs give their windows, once an item opens an
/// exe. Listed on a thread of its own the first time: the shell wants COM in another mode than the
/// thread that reads the taskbar has.
fn start_menu_ids(items: &[config::Item]) -> Vec<apps::App> {
    let exe = items.iter().any(|it| matches!(&it.action, config::Action::Open(t) if meters::watched(t) && !t.trim().to_lowercase().starts_with("shell:")));
    if !exe {
        return Vec::new();
    }
    if let Some(apps) = INSTALLED.lock().unwrap().clone() {
        return apps;
    }
    std::thread::spawn(installed_known).join().unwrap_or_default()
}

/// First read at start: brings the settings over from 0.1.0's folder if they are there, creates
/// the default file if there is none. An invalid file gives an empty capsule and the reason. The
/// last value says that the file was created just now.
fn load_settings(app: &AppHandle) -> (config::Settings, Option<String>, bool) {
    let Some(path) = settings_path(app) else { return (config::Settings::empty(), None, false) };
    let own = std::env::var_os("TAPKA_DATA_DIR").is_none();
    if let (true, Some(dir), Some(roaming)) = (own, path.parent(), path.parent().and_then(|d| d.parent())) {
        match config::migrate(&roaming.join(config::OLD_DATA_DIR), dir) {
            Ok(copied) if copied.is_empty() => {}
            Ok(copied) => applog(app, &format!("moved from {}: {}", config::OLD_DATA_DIR, copied.join(", "))),
            Err(why) => applog(app, &format!("moving from {} failed: {why}", config::OLD_DATA_DIR)),
        }
    }
    // The default set fits the machine as it is at the first run, and is not changed after
    let first = || config::default_text(win::system_is_russian(), !win::tablet_mode(), win::pen_present());
    match config::load_or_create(&path, first) {
        Ok((settings, skipped, created)) => {
            for line in skipped {
                applog(app, &format!("settings: {line}"));
            }
            applog(app, &format!("settings: {} items{}", settings.items.len(), if created { ", first run" } else { "" }));
            (settings, None, created)
        }
        Err(why) => {
            applog(app, &format!("settings: invalid file, capsule is empty: {why}"));
            (config::Settings::empty(), Some(why), false)
        }
    }
}
fn main() {
    tauri::Builder::default()
        // A second launch ends itself and shows the first one's capsule
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| set_capsule_visible(app, true)))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            get_settings,
            set_pref,
            save_items,
            save_meters,
            limit_sign_in,
            limit_status,
            limit_check,
            limit_install,
            dock_candidates,
            save_docked,
            use_path,
            move_meter,
            installed_apps,
            pinned_apps,
            first_programs,
            close_welcome,
            fit_welcome,
            bundle_items,
            save_key_set,
            open_key_set,
            key_set_items,
            running_programs,
            icon_of,
            import_icon,
            check_update,
            install_update,
            open_settings_file,
            open_log_folder,
            open_github,
            quit
        ])
        .setup(|app| {
            let (settings, error, created) = load_settings(app.handle());
            let tablet = win::tablet_mode();
            applog(app.handle(), if tablet { "tablet mode: on" } else { "tablet mode: off" });
            let by_keyboard = actions::keyboard_shows_capsule(settings.tablet_only, tablet);
            let mut meter_values = meters::Values::default();
            meter_values.reset(settings.meters.len());
            app.manage(AppState {
                settings: Mutex::new(settings),
                error: Mutex::new(error),
                tablet: AtomicBool::new(tablet),
                marks: Mutex::new(Vec::new()),
                front: Mutex::new(None),
                introduced: Mutex::new(Vec::new()),
                rims: Mutex::new(Vec::new()),
                update: Mutex::new(Update::None),
                holds: Mutex::new(actions::Holds::default()),
                items_age: std::sync::atomic::AtomicU32::new(0),
                meter_values: Mutex::new(meter_values),
                docking: Mutex::new(Vec::new()),
                shapes: Mutex::new(Vec::new()),
                lost: Mutex::new(repair::Lost::default()),
                notices: Mutex::new(repair::Notices::default()),
                card: Mutex::new(None),
                tasks: Mutex::new((0, Vec::new())),
            });
            let settings = app.state::<AppState>().settings.lock().unwrap().clone();
            host::start(app.handle());
            host::job(app.handle(), host::Job::Place(Some(Event::Reload)));
            host::job(app.handle(), host::Job::Visible(by_keyboard));
            if !by_keyboard {
                applog(app.handle(), "capsule: hidden, a keyboard is attached");
            }
            applog(app.handle(), "start");
            if let Err(why) = build_tray(app.handle()) {
                applog(app.handle(), &format!("tray: {why}"));
            }
            update_tray_tooltip(app.handle());
            apply_look(app.handle(), &settings);
            if created {
                host::job(app.handle(), host::Job::Welcome);
            }
            watch_settings(app.handle().clone(), by_keyboard);
            watch_meters(app.handle().clone());
            watch_tasks(app.handle().clone());
            watch_docked(app.handle().clone());
            let handle = app.handle().clone();
            std::thread::spawn(move || check_paths(&handle));
            if settings.updates {
                // Once per start, a few seconds in, so the start itself waits for nothing
                let app = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(5));
                    // The switch may have been turned off in these seconds. The file is asked, not
                    // the memory: a carry in progress puts off re-reading the file
                    let on = settings_path(&app)
                        .and_then(|path| std::fs::read_to_string(path).ok())
                        .and_then(|text| config::parse(text.trim_start_matches('\u{feff}')).ok())
                        .is_some_and(|(settings, _)| settings.updates);
                    if on {
                        tauri::async_runtime::block_on(look_for_update(&app));
                    }
                });
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while running Tapka")
        .run(|app, event| match event {
            // The panel lives without a window of Tauri: only *Quit* and an update end it
            tauri::RunEvent::ExitRequested { code: None, api, .. } => api.prevent_exit(),
            // No key stays down after the panel is gone
            tauri::RunEvent::Exit => {
                let_go_all(app, "the panel quits");
            }
            _ => {}
        });
}
