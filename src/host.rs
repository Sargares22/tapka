//! The host of the capsule: what it is told to draw, where its window stands, and what is done about
//! what it asks for. The window and the drawing are `capsule::window`; the core is `capsule::core`.

use crate::capsule::sound;
use crate::capsule::view::{self, Effect, Event, Pointer, Saved, Step, View};
use crate::capsule::window::{self, Bounds, Capsule, Land, Landing, Out};
use crate::{actions, config, glyphs, layout, meters, tasks, win, AppState};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager};

/// Physical px of the work area `(x, y, width, height)` and px per logical px.
pub type Screen = ((i32, i32, i32, i32), f64);

// ---------- what the capsule draws

/// Everything the view is made of that the settings do not say by themselves.
pub struct Face {
    pub screen: Option<Screen>,
    pub tablet: bool,
    pub russian: bool,
    /// Windows asks programs to be dark, for a `system` theme.
    pub system_dark: bool,
    pub items: Vec<view::Item>,
    pub meters: Vec<view::Meter>,
    /// The cells of the section of tasks and the tasks; no cell, and there is no section.
    pub tasks: (usize, Vec<tasks::Task>),
    pub generation: u64,
    pub readings: u64,
    pub age: u32,
}

pub fn reading(r: meters::Reading) -> view::Reading {
    view::Reading { value: r.value, outer: r.outer, hint: r.hint, rows: r.rows, when: r.when, ago: r.ago, problem: r.problem, stale: r.stale, sign_in: r.sign_in }
}

pub fn task(t: tasks::Task) -> view::Task {
    view::Task { id: Some(t.id), name: t.name, percent: t.percent, status: t.status, rate: t.rate, written: t.written, stale: t.stale, ago: t.ago, elapsed: t.elapsed }
}

fn edge_of(edge: layout::Edge) -> view::Edge {
    match edge {
        layout::Edge::Right => view::Edge::Right,
        layout::Edge::Left => view::Edge::Left,
        layout::Edge::Top => view::Edge::Top,
    }
}

fn theme_of(theme: config::Theme, system_dark: bool) -> view::Theme {
    match theme {
        config::Theme::Dark => view::Theme::Dark,
        config::Theme::Light => view::Theme::Light,
        config::Theme::System if system_dark => view::Theme::Dark,
        config::Theme::System => view::Theme::Light,
    }
}

/// The whole view of the capsule.
pub fn view(settings: &config::Settings, face: Face) -> View {
    let Face { screen, tablet, russian, system_dark, items, meters, tasks, generation, readings, age } = face;
    let words = |ru: &str, en: &str| if russian { ru.to_string() } else { en.to_string() };
    let sign = |name: String, hint: String, glyph: &str| view::Sign { name, hint, glyph: glyphs::builtin(glyph).unwrap_or_default().into() };
    // The arrows are the built-in ones: to the edge to fold, away from it on the folded key
    let (to_edge, from_edge) = match settings.edge {
        layout::Edge::Right => ("right", "left"),
        layout::Edge::Left => ("left", "right"),
        layout::Edge::Top => ("up", "down"),
    };
    let cell = layout::cell(tablet);
    let (n, m) = (items.len(), settings.meters.len());
    // A folded capsule is one key
    let (t, tasks) = if settings.folded { (0, Vec::new()) } else { tasks };
    let (edge, length) = (settings.edge, settings.length);
    let pill = screen.map(|(work, k)| {
        let long = |signs| layout::pill_length(work, k, cell, n, m, edge, signs, length, t) as f32;
        (long(false), long(true))
    });
    let room = screen.map(|(work, k)| {
        let room = |signs| layout::room(work, k, cell, n, m, edge, signs, length, t) as f32;
        (room(false), room(true))
    });
    let reach = screen.map_or(Vec::new(), |(work, k)| {
        let (_, most) = layout::reach(work, k, settings.top, cell, n, m, edge, length, t);
        (layout::LEAST..=most)
            .map(|cells| view::Reach {
                cells,
                pill: layout::pill_length(work, k, cell, n, m, edge, true, Some(cells), t) as f32,
                room: Some(layout::room(work, k, cell, n, m, edge, true, Some(cells), t) as f32),
            })
            .collect()
    });
    View {
        items,
        cell: cell as f32,
        tablet,
        edge: edge_of(edge),
        theme: theme_of(settings.theme, system_dark),
        accent: settings.accent.clone(),
        click_sound: settings.click_sound,
        add: (words("Добавить", "Add"), words("Настройки и сворачивание капсулы", "Settings and folding the capsule")),
        gear: sign(words("Настройки", "Settings"), words("Открыть окно настроек", "Open the settings window"), "gear"),
        fold: sign(words("Свернуть", "Fold"), words("Свернуть капсулу в одну клавишу", "Fold the capsule into one key"), to_edge),
        unfold: glyphs::builtin(from_edge).unwrap_or_default().into(),
        folded: settings.folded,
        pill,
        length,
        room,
        reach,
        meters,
        tasks: tasks.into_iter().map(task).collect(),
        task_cells: t,
        more_tasks: Some((words("ещё", "more"), words("Ещё задачи", "More tasks"))),
        generation: Some(generation),
        readings: Some(readings),
        divider: settings.divider,
        lost: words("Программа не найдена — коснитесь, чтобы выбрать", "Program not found — tap to choose"),
        no_data: Some(words("нет данных", "no data")),
        used: words("израсходовано", "used"),
        age: Some(age),
    }
}

/// The line of the log that says what is on the capsule; a setup reads it back.
pub fn on_capsule(view: &View) -> String {
    let list = |names: Vec<&str>| if names.is_empty() { "-".to_string() } else { names.join(", ") };
    format!(
        "capsule: на капсуле: {} | индикаторы: {}",
        list(view.items.iter().map(|i| i.name.as_str()).collect()),
        list(view.meters.iter().map(|m| m.name.as_str()).collect())
    )
}

// ---------- where the window stands

/// What the capsule's length depends on besides its cells: the work area, px per logical px, the
/// cell, the keys that show, the meters, the edge, the place along it, the saved length and the
/// tasks.
type Geometry = ((i32, i32, i32, i32), f64, f64, usize, usize, layout::Edge, f64, Option<usize>, usize);

/// What of the geometry changed, for the log.
fn what_changed(was: &Geometry, now: &Geometry) -> &'static str {
    match () {
        _ if was.0 != now.0 => "the work area",
        _ if was.1 != now.1 => "the scale",
        _ if was.2 != now.2 => "the keyboard",
        _ if was.3 != now.3 => "the keys shown",
        _ if was.4 != now.4 => "the meters",
        _ if was.5 != now.5 => "the edge",
        _ if was.6 != now.6 => "the place",
        _ if was.7 != now.7 => "the saved length",
        _ => "the tasks",
    }
}

/// The window while the signs are open. From the moment they open it is as long as the most cells
/// the pill may reach from where it starts (`layout::reach`, `along`), so it does not change under a
/// finger that then drags the end grip. `of` is the geometry this was worked out for; `dragging`
/// says the grip is held, and a change of the geometry then ends the drag.
#[derive(Clone, Copy, Debug)]
pub struct Stretch {
    along: f64,
    most: usize,
    of: Geometry,
    pub dragging: bool,
}

/// What the window's place is worked out from.
#[derive(Clone, Copy)]
pub struct Spot<'a> {
    pub screen: Screen,
    pub settings: &'a config::Settings,
    pub tablet: bool,
    /// The keys that show.
    pub shown: usize,
    /// The cells of the section of tasks.
    pub tasks: usize,
    pub signs: bool,
}

/// The window of the capsule on the screen. A change of what an open window was worked out for ends a
/// drag of the end grip: the second answer says what changed then.
pub fn spot(s: Spot, stretched: &mut Option<Stretch>) -> (Bounds, Option<&'static str>) {
    let Spot { screen: (work, k), settings, tablet, shown, tasks, signs } = s;
    if settings.folded {
        *stretched = None;
        return (layout::folded_window(work, k, settings.folded_at, settings.edge), None);
    }
    let cell = layout::cell(tablet);
    let m = settings.meters.len();
    let now: Geometry = (work, k, cell, shown, m, settings.edge, settings.top, settings.length, tasks);
    let ended = stretched.filter(|s| s.of != now && s.dragging).map(|s| what_changed(&s.of, &now));
    if stretched.is_some_and(|s| s.of != now) || !signs {
        *stretched = None;
    }
    if signs && stretched.is_none() {
        let (along, most) = layout::reach(work, k, settings.top, cell, shown, m, settings.edge, settings.length, tasks);
        *stretched = Some(Stretch { along, most, of: now, dragging: false });
    }
    let (along, length) = stretched.map_or((settings.top, settings.length), |s| (s.along, Some(s.most)));
    (layout::window_rect_with(work, k, along, cell, shown, m, settings.edge, signs, length, tasks), ended)
}

/// What a carry needs, taken when the window is placed: where the window may go and where it would
/// dock if it were let go.
#[derive(Clone, Copy)]
pub struct Carry {
    work: (i32, i32, i32, i32),
    k: f64,
    cell: f64,
    shown: usize,
    meters: usize,
    tasks: usize,
    length: Option<usize>,
    signs: bool,
    folded: bool,
    /// The edge the capsule is at: its strip inside the window is worked out for it.
    from: layout::Edge,
    rgb: u32,
}

impl Carry {
    pub fn new(s: Spot) -> Carry {
        let Spot { screen: (work, k), settings, tablet, shown, tasks, signs } = s;
        Carry {
            work,
            k,
            cell: layout::cell(tablet),
            shown,
            meters: settings.meters.len(),
            tasks,
            length: settings.length,
            signs,
            folded: settings.folded,
            from: settings.edge,
            rgb: u32::from_str_radix(settings.accent.trim_start_matches('#'), 16).unwrap_or(0x008a_b4ff),
        }
    }

    /// The capsule's strip inside a window of this size, `(x, y, width, height)` from its corner.
    fn strip(&self, at: Bounds) -> Bounds {
        layout::strip((at.2, at.3), self.k, self.from)
    }

    /// The edge a window let go at `at` docks to, and its place along it.
    pub fn dropped(&self, at: Bounds) -> (layout::Edge, f64) {
        let (sx, sy, sw, sh) = self.strip(at);
        let on_screen = (at.0 + sx, at.1 + sy, sw, sh);
        let edge = layout::drop_edge(self.work, self.k, on_screen);
        (edge, layout::along_from(self.work, self.k, on_screen, edge))
    }

    /// Where a window a carry takes to `at` may go, and the outline of where the pill would
    /// stand if let go there: as long and as shaped as it will be at that edge.
    pub fn land(&self, at: Bounds) -> Land {
        let (wx, wy, ww, wh) = self.work;
        let (sx, sy, sw, sh) = self.strip(at);
        let x = at.0.clamp(wx - sx, (wx + ww - sx - sw).max(wx - sx));
        let y = at.1.clamp(wy - sy, (wy + wh - sy - sh).max(wy - sy));
        let (edge, along) = self.dropped((x, y, at.2, at.3));
        let landing = if self.folded {
            layout::folded_window(self.work, self.k, along, edge)
        } else {
            layout::window_rect_with(self.work, self.k, along, self.cell, self.shown, self.meters, edge, self.signs, self.length, self.tasks)
        };
        Land { at: (x, y), slot: layout::pill_on_screen(landing, self.k, edge), radius: (layout::RADIUS * self.k).round() as i32, rgb: self.rgb }
    }

    /// For the capsule window's thread: numbers only.
    pub fn landing(self) -> Landing {
        Arc::new(move |at| self.land(at))
    }
}

// ---------- the thread

/// What other threads ask the host for. None of them waits for it, but the thread of a snapshot's
/// tap.
pub enum Job {
    /// The window is placed from what holds now, then the capsule is told this.
    Place(Option<Event>),
    /// The capsule is told this, in turn with the placings.
    Tell(Event),
    /// What the person asked for: the tray, the keyboard rule, a second launch.
    Visible(bool),
    Toggle,
    /// The capsule goes back above the other windows that stay above.
    Raise,
    /// The capsule leaves the screen; answered with the number of this hide, or none when it was
    /// not asked to be on the screen.
    HideForSnapshot(Sender<Option<u32>>),
    BackFromSnapshot(u32),
    /// The welcome window opens beside the capsule, once that has its place.
    Welcome,
}

enum Msg {
    Out(Out),
    Job(Job),
}

/// The way to the host, and the little of what it holds that others may look at.
pub struct Host {
    capsule: Capsule,
    msgs: Sender<Msg>,
    /// The capsule is on the screen.
    shown: AtomicBool,
    /// The capsule is being carried.
    carried: AtomicBool,
    /// The signs are open: the window is longer than the pill.
    stretched: AtomicBool,
    /// The end grip is being dragged.
    dragging: AtomicBool,
    /// The window as last placed and px per logical px; held only to copy.
    placed: Mutex<Option<(Bounds, f64)>>,
}

impl Host {
    pub fn shown(&self) -> bool {
        self.shown.load(Ordering::Relaxed)
    }

    pub fn carried(&self) -> bool {
        self.carried.load(Ordering::Relaxed)
    }

    pub fn stretched(&self) -> bool {
        self.stretched.load(Ordering::Relaxed)
    }

    pub fn dragging(&self) -> bool {
        self.dragging.load(Ordering::Relaxed)
    }

    pub fn placed(&self) -> Option<(Bounds, f64)> {
        *self.placed.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Asks the host. Before there is one, at the very start, there is nothing to ask.
pub fn job(app: &AppHandle, job: Job) {
    if let Some(host) = app.try_state::<Host>() {
        let _ = host.msgs.send(Msg::Job(job));
    }
}

/// Tells the capsule what changed in what it draws. What moves or shows the window goes by `job`.
pub fn tell(app: &AppHandle, event: Event) {
    if let Some(host) = app.try_state::<Host>() {
        host.capsule.event(event);
    }
}

/// The primary monitor's work area and px per logical px of the capsule on it.
pub fn screen_of(settings: &config::Settings) -> Option<Screen> {
    window::primary_screen().map(|(work, scale)| (work, scale * settings.scale))
}

/// Makes the capsule's window and the one thread that answers it. The window starts hidden: the
/// first jobs place it and show it.
pub fn start(app: &AppHandle) {
    let (msgs, taken) = std::sync::mpsc::channel();
    let (outs, said) = std::sync::mpsc::channel();
    let capsule = Capsule::start(outs, false);
    let into = msgs.clone();
    std::thread::spawn(move || {
        for out in said {
            if into.send(Msg::Out(out)).is_err() {
                return;
            }
        }
    });
    app.manage(Host {
        capsule,
        msgs,
        shown: AtomicBool::new(false),
        carried: AtomicBool::new(false),
        stretched: AtomicBool::new(false),
        dragging: AtomicBool::new(false),
        placed: Mutex::new(None),
    });
    let app = app.clone();
    std::thread::spawn(move || {
        // The meters' and the items' icons are asked of the shell
        let _com = win::Com::new(windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        let mut runner = Runner {
            surroundings: surroundings(),
            app,
            signs: false,
            stretched: None,
            carry: None,
            wanted: false,
            snapping: false,
            hides: 0,
            on_capsule: String::new(),
        };
        for msg in taken {
            match msg {
                Msg::Out(out) => runner.out(out),
                Msg::Job(job) => runner.job(job),
            }
        }
    });
}

/// What the capsule's place and look depend on besides the settings.
fn surroundings() -> (Option<(Bounds, f64)>, bool) {
    (window::primary_screen(), win::system_dark())
}

/// What the host alone holds. It does what the capsule asks for in turn and waits for no thread.
struct Runner {
    app: AppHandle,
    signs: bool,
    stretched: Option<Stretch>,
    /// What a carry would go by, as of the last placing.
    carry: Option<Carry>,
    wanted: bool,
    snapping: bool,
    /// Counts the hides for a snapshot: only the latest one's end brings the capsule back.
    hides: u32,
    surroundings: (Option<(Bounds, f64)>, bool),
    /// The line of the log about what is on the capsule, as last written.
    on_capsule: String,
}

impl Runner {
    fn host(&self) -> tauri::State<'_, Host> {
        self.app.state::<Host>()
    }

    fn tell(&self, event: Event) {
        self.host().capsule.event(event);
    }

    fn job(&mut self, job: Job) {
        match job {
            Job::Place(then) => {
                self.place();
                if let Some(event) = then {
                    self.tell(event);
                }
            }
            Job::Tell(event) => self.tell(event),
            Job::Visible(wanted) => self.visible(wanted),
            Job::Toggle => {
                if self.wanted {
                    crate::let_go_all(&self.app, "the capsule was hidden");
                }
                self.visible(!self.wanted);
            }
            Job::Raise => {
                let host = self.host();
                if host.shown() && !host.carried() && !win::front_is_full_screen() && !win::front_is_mine() {
                    host.capsule.raise();
                }
            }
            Job::HideForSnapshot(answer) => {
                let hide = self.wanted.then(|| {
                    self.snapping = true;
                    self.hides += 1;
                    self.show_or_hide();
                    self.hides
                });
                let _ = answer.send(hide);
            }
            Job::BackFromSnapshot(mine) => {
                if actions::ends_hide(self.hides, mine, self.snapping) {
                    self.snapping = false;
                    self.show_or_hide();
                }
            }
            Job::Welcome => {
                let app = self.app.clone();
                std::thread::spawn(move || crate::open_welcome_window(&app));
            }
        }
    }

    fn visible(&mut self, wanted: bool) {
        self.wanted = wanted;
        // During a snapshot it is only remembered: the snapshot's own end shows it
        if !(wanted && self.snapping) {
            self.show_or_hide();
        }
    }

    fn show_or_hide(&self) {
        let shown = self.wanted && !self.snapping;
        let host = self.host();
        host.shown.store(shown, Ordering::Relaxed);
        if shown {
            host.capsule.show();
        } else {
            host.capsule.hide();
        }
    }

    /// Sizes the capsule's window for what holds now and docks it to its edge of the primary
    /// monitor's work area.
    fn place(&mut self) {
        let host = self.app.state::<Host>();
        if host.carried() {
            return; // the person has it; it is placed again when the carry ends
        }
        let state = self.app.state::<AppState>();
        let settings = state.settings.lock().unwrap().clone();
        let Some(screen) = screen_of(&settings) else { return };
        let spot_now = Spot {
            screen,
            settings: &settings,
            tablet: state.tablet.load(Ordering::Relaxed),
            shown: crate::shown_now(&self.app, &settings.items).len(),
            tasks: crate::task_count(&self.app),
            signs: self.signs,
        };
        let (at, ended) = spot(spot_now, &mut self.stretched);
        if let Some(why) = ended {
            crate::applog(&self.app, &format!("length: cancelled ({why} changed)"));
            self.tell(Event::Stretch);
        }
        let carry = Carry::new(spot_now);
        self.carry = Some(carry);
        host.stretched.store(self.stretched.is_some(), Ordering::Relaxed);
        host.dragging.store(self.stretched.is_some_and(|s| s.dragging), Ordering::Relaxed);
        host.capsule.place(at, screen.1, Some(carry.landing()));
        *host.placed.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some((at, screen.1));
    }

    /// The settings or what is around changed: the window, then both pages.
    fn redraw(&mut self) {
        self.place();
        self.tell(Event::Reload);
        let _ = self.app.emit("reload", ());
    }

    fn out(&mut self, out: Out) {
        match out {
            Out::Effect(effect) => self.effect(effect),
            Out::CarryBegan => self.host().carried.store(true, Ordering::Relaxed),
            Out::Carried(at) => {
                self.host().carried.store(false, Ordering::Relaxed);
                if let Some(carry) = self.carry {
                    let (edge, along) = carry.dropped(at);
                    crate::carry_end(&self.app, edge, carry.folded, along);
                }
                self.redraw();
            }
            Out::Surroundings => {
                let now = surroundings();
                // A carry's end places the window; what changed meanwhile is taken up after it
                if now == self.surroundings || now.0.is_none() || self.host().carried() {
                    return;
                }
                if let (true, Some(((_, _, w, h), scale))) = (now.0 != self.surroundings.0, now.0) {
                    crate::applog(&self.app, &format!("screen: work area {w}x{h}, scale {scale}"));
                }
                self.surroundings = now;
                self.redraw();
            }
            Out::Trouble(why) => crate::applog(&self.app, &format!("capsule: {why}")),
            Out::Gone => {
                // There is no other capsule to go on with
                crate::applog(&self.app, "capsule: the window is gone, quitting");
                self.app.exit(1);
            }
            // Told only to a window started with `tell_frames`
            Out::Drawn { .. } | Out::Waited(_) => {}
        }
    }

    fn effect(&mut self, effect: Effect) {
        let app = self.app.clone();
        match effect {
            Effect::Ask { set, note } => {
                let view = crate::capsule_view(&app);
                if !view.folded {
                    let line = on_capsule(&view);
                    if line != self.on_capsule {
                        crate::applog(&app, &line);
                        self.on_capsule = line;
                    }
                }
                self.tell(Event::View { view: Box::new(view), set, note });
            }
            Effect::Tap { index, pointer } => crate::tap(app, index, pointer_name(pointer)),
            Effect::Foot(open) => {
                if open {
                    crate::touched(&app);
                }
                if self.signs != open {
                    self.signs = open;
                    self.place();
                }
                if !open {
                    self.tell(Event::Saved(Saved::FootClosed));
                }
            }
            Effect::Fold => match crate::fold_place(&app) {
                Ok(at) => self.fold(true, Some(at)),
                Err(Some((title, why))) => self.tell(Event::Failed { at: None, title: title.into(), why: why.into() }),
                Err(None) => {}
            },
            Effect::Unfold => {
                crate::touched(&app);
                self.fold(false, None);
            }
            Effect::MoveItem { from, to, name } => {
                if crate::move_item(app, from, to, name).is_err() {
                    self.tell(Event::Saved(Saved::MoveFailed));
                }
            }
            Effect::MoveMeter { from, to, name, target } => {
                if crate::move_meter(app, from, to, name, target).is_err() {
                    self.tell(Event::Saved(Saved::MoveFailed));
                }
            }
            Effect::OpenMeter { index, name, target } => crate::open_meter(app, index, name, target),
            Effect::SignIn { meter, service } => {
                std::thread::spawn(move || {
                    let words = crate::limit_sign_in(app.clone(), service).unwrap_or_else(Some);
                    tell(&app, Event::SignIn { meter, words });
                });
            }
            Effect::SetDivider(at) => {
                if let Err(why) = crate::set_divider(&app, at) {
                    crate::applog(&app, &format!("settings: cannot save the divider: {why}"));
                }
                self.tell(Event::Saved(Saved::Divider));
            }
            Effect::Resize { cells, step, pointer, why } => self.resize(cells, step, pointer, why),
            Effect::SetLength(cells) => {
                self.stretched = None;
                if let Err(why) = crate::set_length(&app, cells) {
                    crate::applog(&app, &format!("length: not saved ({why})"));
                }
                self.place();
                self.tell(Event::Saved(Saved::Length));
            }
            Effect::Click => sound::click(),
        }
    }

    fn fold(&mut self, folded: bool, at: Option<f64>) {
        crate::set_fold(&self.app, folded, at);
        self.signs = false;
        self.redraw();
    }

    /// The end grip is being dragged: `step` is `Start` when it is pressed, `Step` for each new
    /// number of `cells` the capsule draws, `End` when it is let go without a move or the press was
    /// taken away (`why`). The window stays as it is: it was made long enough when the signs opened.
    /// Nothing is saved before the release (`SetLength`).
    fn resize(&mut self, cells: Option<usize>, step: Step, pointer: Option<Pointer>, why: Option<String>) {
        let state = self.app.state::<AppState>();
        let settings = state.settings.lock().unwrap().clone();
        let Some((work, k)) = screen_of(&settings) else { return };
        let cell = layout::cell(state.tablet.load(Ordering::Relaxed));
        let shown = crate::shown_now(&self.app, &settings.items).len();
        let (_, most) = layout::reach(work, k, settings.top, cell, shown, settings.meters.len(), settings.edge, settings.length, crate::task_count(&self.app));
        let cells = cells.map(|c| c.clamp(layout::LEAST, most));
        let line = match step {
            Step::Start => format!("length: drag start {} ({})", settings.length.unwrap_or(shown.min(layout::SHOWN)), pointer.map_or("unknown".into(), pointer_name)),
            Step::Step => format!("length: step {}", cells.unwrap_or(layout::LEAST)),
            Step::End => format!("length: cancelled ({})", why.as_deref().unwrap_or("let go without a move")),
        };
        crate::applog(&self.app, &line);
        if let Some(s) = self.stretched.as_mut() {
            s.dragging = step != Step::End;
        }
        self.host().dragging.store(self.stretched.is_some_and(|s| s.dragging), Ordering::Relaxed);
    }
}

/// A pointer as the log names it.
fn pointer_name(pointer: Pointer) -> String {
    match pointer {
        Pointer::Mouse => "mouse",
        Pointer::Touch => "touch",
        Pointer::Pen => "pen",
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Edge;

    const WORK: (i32, i32, i32, i32) = (0, 40, 2880, 1784);
    const K: f64 = 2.0;

    fn settings(edge: Edge, folded: bool) -> config::Settings {
        let mut s = config::Settings::empty();
        s.edge = edge;
        s.folded = folded;
        s
    }

    fn spot_of(s: &config::Settings, signs: bool) -> Spot<'_> {
        Spot { screen: (WORK, K), settings: s, tablet: false, shown: 4, tasks: 0, signs }
    }

    /// The numbers of the carry by the handle window of the program before this one: the capsule was
    /// held inside the work area by its strip, the outline was the pill of where it would dock.
    fn as_before(s: &config::Settings, signs: bool, window: Bounds, at: (i32, i32)) -> ((i32, i32), Bounds) {
        let (sx, sy, sw, sh) = layout::strip((window.2, window.3), K, s.edge);
        let (wx, wy, ww, wh) = WORK;
        let cx = at.0.clamp(wx - sx, (wx + ww - sx - sw).max(wx - sx));
        let cy = at.1.clamp(wy - sy, (wy + wh - sy - sh).max(wy - sy));
        let on_screen = (cx + sx, cy + sy, sw, sh);
        let edge = layout::drop_edge(WORK, K, on_screen);
        let along = layout::along_from(WORK, K, on_screen, edge);
        let landing = if s.folded {
            layout::folded_window(WORK, K, along, edge)
        } else {
            layout::window_rect_with(WORK, K, along, layout::cell(false), 4, 0, edge, signs, s.length, 0)
        };
        ((cx, cy), layout::pill_on_screen(landing, K, edge))
    }

    #[test]
    fn a_carry_lands_where_the_carry_by_the_handle_landed() {
        for from in [Edge::Right, Edge::Left, Edge::Top] {
            for folded in [false, true] {
                for signs in [false, true] {
                    let s = settings(from, folded);
                    let (window, _) = spot(spot_of(&s, signs && !folded), &mut None);
                    let carry = Carry::new(spot_of(&s, signs && !folded));
                    // The corners of the screen and far past them, the middle, and near the top
                    for at in [(-900, -900), (0, 40), (5000, -900), (-900, 5000), (5000, 5000), (1200, 700), (1300, 60), (2800, 41), (3, 1700)] {
                        let land = carry.land((at.0, at.1, window.2, window.3));
                        let (corner, slot) = as_before(&s, signs && !folded, window, at);
                        assert_eq!((land.at, land.slot), (corner, slot), "{from:?} folded {folded} signs {signs} at {at:?}");
                        assert_eq!((land.radius, land.rgb), ((layout::RADIUS * K).round() as i32, 0x8ab4ff));
                    }
                }
            }
        }
    }

    #[test]
    fn the_outline_is_the_pill_not_the_window() {
        let s = settings(Edge::Right, false);
        let (window, _) = spot(spot_of(&s, false), &mut None);
        let carry = Carry::new(spot_of(&s, false));
        let pill = (layout::PILL * K).round() as i32;
        for (at, edge) in [((2500, 600), Edge::Right), ((0, 600), Edge::Left), ((1300, 40), Edge::Top)] {
            let land = carry.land((at.0, at.1, window.2, window.3));
            let long = (layout::pill_length(WORK, K, layout::cell(false), 4, 0, edge, false, None, 0) * K).round() as i32;
            let size = if edge == Edge::Top { (long, pill) } else { (pill, long) };
            assert_eq!((land.slot.2, land.slot.3), size, "{edge:?}");
        }
    }

    #[test]
    fn a_window_with_the_signs_stays_until_its_geometry_changes_and_a_drag_is_told_why() {
        let mut s = settings(Edge::Right, false);
        let mut stretched = None;
        let (open, _) = spot(spot_of(&s, true), &mut stretched);
        stretched.as_mut().unwrap().dragging = true;
        assert_eq!(spot(spot_of(&s, true), &mut stretched), (open, None));
        s.edge = Edge::Left;
        assert_eq!(spot(spot_of(&s, true), &mut stretched).1, Some("the edge"));
        assert!(stretched.is_some_and(|s| !s.dragging));
        s.folded = true;
        spot(spot_of(&s, true), &mut stretched);
        assert!(stretched.is_none());
    }

    #[test]
    fn the_view_speaks_the_language_and_the_theme_of_the_settings_and_the_log_names_what_shows() {
        let mut s = settings(Edge::Left, false);
        s.theme = config::Theme::System;
        let face = |russian, dark| Face {
            screen: Some((WORK, K)),
            tablet: false,
            russian,
            system_dark: dark,
            items: vec![view::Item { name: "Undo".into(), ..Default::default() }, view::Item { at: 1, name: "Snip".into(), ..Default::default() }],
            meters: vec![view::Meter { name: "Build".into(), ..Default::default() }],
            tasks: (0, Vec::new()),
            generation: 3,
            readings: 4,
            age: 5,
        };
        let ru = view(&s, face(true, true));
        assert_eq!((ru.theme, ru.edge, ru.add.0.as_str()), (view::Theme::Dark, view::Edge::Left, "Добавить"));
        assert!(ru.pill.is_some_and(|(plus, signs)| signs > plus) && !ru.reach.is_empty() && !ru.unfold.is_empty());
        let en = view(&s, face(false, false));
        assert_eq!((en.theme, en.add.0.as_str(), en.generation, en.age), (view::Theme::Light, "Add", Some(3), Some(5)));
        assert_eq!(on_capsule(&en), "capsule: на капсуле: Undo, Snip | индикаторы: Build");
        assert_eq!(on_capsule(&View::default()), "capsule: на капсуле: - | индикаторы: -");
    }
}
