//! The capsule's window: one thread that owns it, the outline of where it lands, the core and the
//! drawing. The others only post to it and never wait for it; what the core asks for goes out on a
//! channel, and the answer comes back as an event.
//!
//! The window is layered: what the drawing leaves clear lets presses through to what is behind.
//! A finger and a pen arrive as pointer messages, the mouse as mouse messages. A press on the parts
//! the core calls `Grip` and `Unfold` carries the window, which follows the point on the screen:
//! given to Windows as a title bar, a window dragged by a finger gets a plate of its whole size
//! under it and shrinks a little (2026-12-01, Windows 11).
//!
//! No state is borrowed across a call of Windows that sends a message: what arrives meanwhile waits
//! in `QUEUE` and is taken up by the call of `pump` that is running.

use super::core::Core;
use super::draw::Painter;
use super::paint::{Op, Part};
use super::view::{Effect, Event, Pointer};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, CreateSolidBrush, DeleteObject, FillRect, GetMonitorInfoW, MonitorFromPoint, ScreenToClient, SetWindowRgn, AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, HDC, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{SetWindowFeedbackSetting, FEEDBACK_GESTURE_PRESSANDTAP, FEEDBACK_PEN_BARRELVISUALIZATION, FEEDBACK_PEN_DOUBLETAP, FEEDBACK_PEN_PRESSANDHOLD, FEEDBACK_PEN_RIGHTTAP, FEEDBACK_PEN_TAP, FEEDBACK_TOUCH_CONTACTVISUALIZATION, FEEDBACK_TOUCH_DOUBLETAP, FEEDBACK_TOUCH_PRESSANDHOLD, FEEDBACK_TOUCH_RIGHTTAP, FEEDBACK_TOUCH_TAP};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::UI::Input::Pointer::{GetPointerInfo, GetPointerType, POINTER_INFO};
use windows::Win32::UI::WindowsAndMessaging::*;

/// The state of the mouse's button in the core's ids; a pointer's id is 16 bits.
const MOUSE: u32 = 1 << 31;
/// A press on the handle that moved the window at most this far, in logical px, is a touch.
const TAP_SLACK: f64 = 8.0;
/// How far one notch of the wheel scrolls, in logical px, as in a browser.
const NOTCH: f32 = 100.0;
/// How solid the outline of where the capsule lands is, out of 255.
const SLOT_ALPHA: u8 = 70;

const WM_COMMAND_IN: u32 = WM_APP + 1;
const WM_FRAME: u32 = WM_APP + 2;
const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_TABLET_QUERYSYSTEMGESTURESTATUS: u32 = 0x02CC;
const WAKE: usize = 1;
const RETRY: usize = 2;
const RETRY_MS: u32 = 200;
/// The flags of a pointer, in the high half of its message.
const IN_CONTACT: u32 = 0x0004;
const CANCELED: u32 = 0x8000;
/// Press and hold as a right click, and the barrel button's right click, are Windows' own.
const NO_GESTURES: isize = 0x0001 | 0x0008;
/// What the extra info of a mouse message made of a finger or a pen starts with.
const FROM_TOUCH: u32 = 0xFF51_5700;

/// Physical px of the screen: left, top, width, height.
pub type Bounds = (i32, i32, i32, i32);

/// Where a carried capsule may be and where it would dock if let go now.
#[derive(Debug, Clone, Copy)]
pub struct Land {
    pub at: (i32, i32),
    pub slot: Bounds,
    /// The corners of the slot, in physical px.
    pub radius: i32,
    /// `#rrggbb` as a number.
    pub rgb: u32,
}

/// Asked on the window's thread for each step of a carry with where the finger takes the window: pure,
/// it only works out numbers.
pub type Landing = Arc<dyn Fn(Bounds) -> Land + Send + Sync>;

/// What the window tells whoever started it.
#[derive(Debug)]
pub enum Out {
    Effect(Effect),
    /// The capsule began to be carried.
    CarryBegan,
    /// The carry ended with the window here.
    Carried(Bounds),
    /// The screen, the scale, the work area or the theme changed.
    Surroundings,
    /// A frame reached the screen: how long after the input message that caused it, if one did.
    /// Only for a window started with `tell_frames`.
    #[allow(dead_code)] // only the stand reads the times
    Drawn { ms: Option<f32>, moving: bool },
    /// How many ms the start of a touch came after the sensor had it. With `tell_frames` too.
    #[allow(dead_code)] // only the stand reads the times
    Waited(f32),
    Trouble(String),
    /// The window was destroyed from outside.
    Gone,
}

enum Command {
    Event(Event),
    Place { at: Bounds, k: f64, landing: Option<Landing> },
    Show,
    Hide,
    Raise,
    Quit,
}

#[derive(Default)]
struct Shared {
    hwnd: AtomicIsize,
    rect: Mutex<Bounds>,
}

/// The way to the capsule's window. Dropping it destroys the window.
pub struct Capsule {
    commands: Sender<Command>,
    shared: Arc<Shared>,
}

impl Capsule {
    /// The window starts hidden and without a size. `tell_frames` is for measuring: a program that
    /// does not read `Out::Drawn` leaves it off, or the channel grows with every frame.
    pub fn start(outs: Sender<Out>, tell_frames: bool) -> Capsule {
        let (commands, taken) = std::sync::mpsc::channel();
        let shared = Arc::new(Shared::default());
        let theirs = shared.clone();
        std::thread::spawn(move || run(outs, taken, theirs, tell_frames));
        Capsule { commands, shared }
    }

    pub fn event(&self, event: Event) {
        self.post(Command::Event(event));
    }

    /// `at` is where the window goes; `k` is the dots to a logical px it was worked out with, the
    /// screen's scale and the person's own.
    pub fn place(&self, at: Bounds, k: f64, landing: Option<Landing>) {
        self.post(Command::Place { at, k, landing });
    }

    pub fn show(&self) {
        self.post(Command::Show);
    }

    pub fn hide(&self) {
        self.post(Command::Hide);
    }

    /// Puts the capsule above the other windows that stay above.
    pub fn raise(&self) {
        self.post(Command::Raise);
    }

    /// Where the window is, as last told: kept, never asked of the window's thread.
    /// The program works the place out itself; the stand asks.
    #[allow(dead_code)]
    pub fn rect(&self) -> Bounds {
        *self.shared.rect.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn post(&self, command: Command) {
        if self.commands.send(command).is_err() {
            return;
        }
        // Before the window exists the thread takes the commands up by itself
        let hwnd = self.shared.hwnd.load(Ordering::SeqCst);
        if hwnd != 0 {
            unsafe {
                let _ = PostMessageW(Some(HWND(hwnd as _)), WM_COMMAND_IN, WPARAM(0), LPARAM(0));
            }
        }
    }
}

impl Drop for Capsule {
    fn drop(&mut self) {
        self.post(Command::Quit);
    }
}

/// The primary monitor's work area in physical px and its scale.
pub fn primary_screen() -> Option<(Bounds, f64)> {
    unsafe {
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return None;
        }
        let (mut x, mut y) = (0, 0);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y).ok()?;
        let r = info.rcWork;
        Some(((r.left, r.top, r.right - r.left, r.bottom - r.top), f64::from(x) / 96.0))
    }
}

// ---------- the thread

/// What waits for `pump`.
enum Msg {
    /// Windows moved the window while carrying it.
    MovedTo(Bounds),
    Commands,
    Input(Event, Instant),
    /// How long a touch took from the sensor to here, in ticks of the performance counter.
    Waited(i64),
    Wake,
    Frame,
    /// The drawing is to be made anew: the screen woke or changed.
    Redraw,
    Settings,
    CarryBegan,
    /// `began`: it moved, and was not a press that stayed where it was.
    CarryEnded { began: bool },
    /// The time of day was set, or the machine woke.
    Clock,
    /// A frame that did not reach the screen is tried once more.
    Retry,
}

struct State {
    hwnd: HWND,
    outs: Sender<Out>,
    commands: Receiver<Command>,
    shared: Arc<Shared>,
    core: Core,
    painter: Painter,
    at: Bounds,
    /// Dots to a logical px.
    k: f64,
    shown: bool,
    calm: bool,
    /// The window is to be put at `at` with the next frame.
    moved: bool,
    last: Vec<Op>,
    pacer: Option<Arc<AtomicBool>>,
    frame_pending: Arc<AtomicBool>,
    /// A place told during a carry: put when the carry is over.
    waiting: Option<(Bounds, f64, Option<Landing>)>,
    /// Frames in a row the window did not take.
    failed: u32,
    /// Whether each frame is told, for the stand's times.
    tell_frames: bool,
}

/// A press on a part the capsule is carried by: whose, where in the window and on the screen, and
/// where the window stood.
#[derive(Clone, Copy)]
struct Carrying {
    id: u32,
    kind: Pointer,
    at: (f32, f32),
    pressed: POINT,
    from: Bounds,
    began: bool,
    slack: i32,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    static QUEUE: RefCell<VecDeque<Msg>> = const { RefCell::new(VecDeque::new()) };
    static LANDING: RefCell<Option<Landing>> = const { RefCell::new(None) };
    static CARRY: Cell<Option<Carrying>> = const { Cell::new(None) };
    /// What a window procedure needs while the state is taken up: dots to a logical px, the way
    /// out and the kept rectangle.
    static K: Cell<f64> = const { Cell::new(1.0) };
    static OUTS: RefCell<Option<Sender<Out>>> = const { RefCell::new(None) };
    static SHARED: RefCell<Option<Arc<Shared>>> = const { RefCell::new(None) };
    static SLOT: Cell<isize> = const { Cell::new(0) };
    static SLOT_RGB: Cell<u32> = const { Cell::new(0x008a_b4ff) };
    /// The ids of the fingers and pens that are down, and the mouse's button.
    static DOWN: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
    static QUITTING: Cell<bool> = const { Cell::new(false) };
    static CLOCK: Cell<Option<(u64, Instant)>> = const { Cell::new(None) };
}

fn wall_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// The core's time: ms since 1970, as the task files have it, carried on by a clock nobody sets, so
/// a changed time of day does not stand the timers still until `rebase` takes it up.
fn now_ms() -> u64 {
    let (base, since) = CLOCK.get().unwrap_or_else(rebase);
    base + since.elapsed().as_millis() as u64
}

fn rebase() -> (u64, Instant) {
    let base = (wall_ms(), Instant::now());
    CLOCK.set(Some(base));
    base
}

fn calm() -> bool {
    let mut animations = windows::core::BOOL(1);
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(std::ptr::from_mut(&mut animations).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    !animations.as_bool()
}

fn push(msg: Msg) {
    QUEUE.with_borrow_mut(|q| q.push_back(msg));
    pump();
}

/// Takes up what waits, unless a call further up the stack is doing so already.
fn pump() {
    let Some(mut state) = STATE.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.take())) else { return };
    while let Some(msg) = QUEUE.with_borrow_mut(VecDeque::pop_front) {
        state.take_up(msg);
    }
    STATE.with_borrow_mut(|s| *s = Some(state));
}

fn input(event: Event) {
    push(Msg::Input(event, Instant::now()));
}

impl State {
    fn say(&self, out: Out) {
        let _ = self.outs.send(out);
    }

    fn send(&mut self, event: Event) {
        self.send_at(now_ms(), event);
    }

    fn send_at(&mut self, now: u64, event: Event) {
        for effect in self.core.event(now, event, self.painter.words()) {
            self.say(Out::Effect(effect));
        }
    }

    /// The size of the window in logical px, told to the core, and the scale to the painter.
    fn size(&mut self) {
        let k = self.k;
        K.set(k);
        self.painter.set_scale(k as f32);
        let (w, h) = (self.at.2, self.at.3);
        if w > 0 && h > 0 {
            self.send(Event::Size((f64::from(w) / k) as f32, (f64::from(h) / k) as f32));
        }
    }

    fn take_up(&mut self, msg: Msg) {
        match msg {
            Msg::MovedTo(at) => (self.at.0, self.at.1) = (at.0, at.1),
            Msg::Commands => {
                while let Ok(command) = self.commands.try_recv() {
                    self.obey(command);
                }
            }
            Msg::Input(event, since) => {
                self.send(event);
                self.refresh(Some(since));
            }
            Msg::Waited(ticks) if self.tell_frames => {
                let mut second = 0;
                if unsafe { QueryPerformanceFrequency(&mut second) }.is_ok() && second > 0 {
                    self.say(Out::Waited(ticks as f32 * 1000.0 / second as f32));
                }
            }
            Msg::Waited(_) => {}
            Msg::Wake => {
                // A timer of Windows may fire a few ms early: then it is set again below
                while self.core.wake().is_some_and(|at| at <= now_ms()) {
                    self.send(Event::Tick);
                }
                self.refresh(None);
            }
            Msg::Frame => {
                self.frame_pending.store(false, Ordering::SeqCst);
                self.refresh(None);
            }
            Msg::Redraw => {
                self.painter.release();
                self.last.clear();
                self.moved = true;
                self.refresh(None);
            }
            Msg::Settings => {
                let now = calm();
                if now != self.calm {
                    self.calm = now;
                    self.send(Event::Calm(now));
                }
                self.say(Out::Surroundings);
                self.refresh(None);
            }
            Msg::CarryBegan => {
                self.say(Out::CarryBegan);
                self.send(Event::Carry);
                self.refresh(None);
            }
            Msg::CarryEnded { began } => {
                let mut r = RECT::default();
                if unsafe { GetWindowRect(self.hwnd, &mut r) }.is_ok() {
                    (self.at.0, self.at.1) = (r.left, r.top);
                }
                // Carried somewhere, it is placed anew from there
                if let Some((at, k, landing)) = self.waiting.take().filter(|_| !began) {
                    self.obey(Command::Place { at, k, landing });
                }
            }
            Msg::Clock => {
                let before = now_ms();
                rebase();
                let now = now_ms();
                if now < before {
                    // The core's waits name times of the old clock: those are let come now, or they
                    // would stand for as long as the clock went back. A wait that names itself anew
                    // is left after a few rounds.
                    for _ in 0..8 {
                        let Some(at) = self.core.wake().filter(|&at| at > now + 10_000) else { break };
                        self.send_at(at, Event::Tick);
                    }
                }
                self.refresh(None);
            }
            Msg::Retry => {
                self.last.clear();
                self.refresh(None);
            }
        }
    }

    fn obey(&mut self, command: Command) {
        match command {
            Command::Event(event) => {
                self.send(event);
                self.refresh(None);
            }
            // While the window is carried the finger alone says where it is
            Command::Place { at, k, landing } if CARRY.get().is_some() => self.waiting = Some((at, k, landing)),
            Command::Place { at, k, landing } => {
                LANDING.with_borrow_mut(|l| *l = landing);
                self.at = at;
                self.k = k;
                self.moved = true;
                self.size();
                self.last.clear();
                if self.shown {
                    self.refresh(None);
                } else {
                    unsafe {
                        let _ = SetWindowPos(self.hwnd, None, at.0, at.1, at.2, at.3, SWP_NOACTIVATE | SWP_NOZORDER);
                    }
                }
                self.keep_rect();
            }
            Command::Show => {
                if !self.shown {
                    self.shown = true;
                    self.last.clear();
                    self.moved = true;
                    // The picture is there before the window is, so no old one flashes
                    self.refresh(None);
                    unsafe {
                        let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                    }
                }
            }
            Command::Hide => {
                if self.shown {
                    self.shown = false;
                    unsafe { let_go(self.hwnd, true) };
                    let held = DOWN.with_borrow_mut(std::mem::take);
                    for id in held {
                        self.send(Event::Cancel { id });
                    }
                    self.send(Event::Hover(None));
                    hide_slot();
                    unsafe {
                        let _ = ReleaseCapture();
                        let _ = ShowWindow(self.hwnd, SW_HIDE);
                    }
                    self.painter.release();
                    self.last.clear();
                    self.refresh(None);
                }
            }
            Command::Raise => unsafe {
                let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            },
            Command::Quit => {
                QUITTING.set(true);
                self.stop_pacer();
                unsafe {
                    let _ = DestroyWindow(self.hwnd);
                }
            }
        }
    }

    fn keep_rect(&self) {
        let mut r = RECT::default();
        unsafe {
            if GetWindowRect(self.hwnd, &mut r).is_err() {
                return;
            }
        }
        keep(&self.shared, r);
    }

    /// Draws if the picture changed and the window shows, then waits for what is next: a time the
    /// core named, or the screen while the picture moves by itself.
    fn refresh(&mut self, since: Option<Instant>) {
        let moving = self.shown && self.core.moving(now_ms());
        if self.shown && self.at.2 > 0 && self.at.3 > 0 {
            let ops = self.core.paint(now_ms(), self.painter.words());
            if self.moved || ops != self.last {
                match self.present(&ops) {
                    Ok(()) => {
                        self.moved = false;
                        self.failed = 0;
                        self.last = ops;
                        if self.tell_frames {
                            self.say(Out::Drawn { ms: since.map(|t| t.elapsed().as_secs_f32() * 1000.0), moving });
                        }
                    }
                    // Once more a moment later, and then one word about it; what comes after
                    // tries again without a word until a frame gets through
                    Err(why) => {
                        self.painter.release();
                        self.last.clear();
                        self.failed = self.failed.saturating_add(1);
                        match self.failed {
                            1 => unsafe {
                                SetTimer(Some(self.hwnd), RETRY, RETRY_MS, None);
                            },
                            2 => self.say(Out::Trouble(why)),
                            _ => {}
                        }
                    }
                }
            }
        }
        // A window that takes no frames is not given one with each of the screen's
        if moving && self.failed == 0 {
            self.start_pacer();
        } else {
            self.stop_pacer();
        }
        unsafe {
            match self.core.wake() {
                Some(at) => {
                    let ms = at.saturating_sub(now_ms()).min(u64::from(u32::MAX >> 1)) as u32;
                    SetTimer(Some(self.hwnd), WAKE, ms, None);
                }
                None => {
                    let _ = KillTimer(Some(self.hwnd), WAKE);
                }
            }
        }
    }

    fn present(&mut self, ops: &[Op]) -> Result<(), String> {
        let (x, y, w, h) = self.at;
        self.painter.draw(ops, (w as u32, h as u32))?;
        let dc = self.painter.dc().ok_or("no surface to show")?;
        let at = POINT { x, y };
        let size = SIZE { cx: w, cy: h };
        let from = POINT::default();
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        // A carried window is not put anywhere by a frame
        let place = (self.moved && CARRY.get().is_none()).then_some(&at as *const POINT);
        unsafe { UpdateLayeredWindow(self.hwnd, None, place, Some(&size), Some(dc), Some(&from), COLORREF(0), Some(&blend), ULW_ALPHA) }.map_err(|e| format!("the window did not take a frame: {e}"))
    }

    /// While the picture moves by itself a thread of its own waits for each frame of the screen and
    /// asks for ours. It ends with the motion.
    fn start_pacer(&mut self) {
        if self.pacer.is_some() {
            return;
        }
        let run = Arc::new(AtomicBool::new(true));
        let (theirs, pending, hwnd) = (run.clone(), self.frame_pending.clone(), self.hwnd.0 as isize);
        pending.store(false, Ordering::SeqCst);
        std::thread::spawn(move || {
            while theirs.load(Ordering::SeqCst) {
                let began = Instant::now();
                unsafe {
                    let _ = DwmFlush();
                }
                // A screen that is off answers at once, and sees nothing
                if began.elapsed().as_millis() < 1 {
                    std::thread::sleep(std::time::Duration::from_millis(16));
                }
                if !pending.swap(true, Ordering::SeqCst) {
                    unsafe {
                        let _ = PostMessageW(Some(HWND(hwnd as _)), WM_FRAME, WPARAM(0), LPARAM(0));
                    }
                }
            }
        });
        self.pacer = Some(run);
    }

    fn stop_pacer(&mut self) {
        if let Some(run) = self.pacer.take() {
            run.store(false, Ordering::SeqCst);
        }
    }
}

fn keep(shared: &Shared, r: RECT) {
    *shared.rect.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = (r.left, r.top, r.right - r.left, r.bottom - r.top);
}

fn run(outs: Sender<Out>, commands: Receiver<Command>, shared: Arc<Shared>, tell_frames: bool) {
    unsafe {
        // The window works in dots of the screen whatever the process does
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let made = create();
        let (hwnd, slot) = match made {
            Ok(made) => made,
            Err(why) => {
                let _ = outs.send(Out::Trouble(format!("no capsule window: {why}")));
                let _ = outs.send(Out::Gone);
                return;
            }
        };
        // The first place tells the scale
        let painter = match Painter::new(1.0) {
            Ok(painter) => painter,
            Err(why) => {
                let _ = outs.send(Out::Trouble(format!("no drawing: {why}")));
                let _ = outs.send(Out::Gone);
                let _ = DestroyWindow(hwnd);
                return;
            }
        };
        SLOT.set(slot.0 as isize);
        let calm = calm();
        let mut state = State {
            hwnd,
            outs: outs.clone(),
            commands,
            shared: shared.clone(),
            core: Core::new(),
            painter,
            at: (0, 0, 0, 0),
            k: 1.0,
            shown: false,
            calm,
            moved: false,
            last: Vec::new(),
            pacer: None,
            frame_pending: Arc::new(AtomicBool::new(false)),
            waiting: None,
            failed: 0,
            tell_frames,
        };
        OUTS.with_borrow_mut(|o| *o = Some(outs.clone()));
        SHARED.with_borrow_mut(|o| *o = Some(shared.clone()));
        K.set(state.k);
        state.send(Event::Calm(calm));
        STATE.with_borrow_mut(|s| *s = Some(state));
        shared.hwnd.store(hwnd.0 as isize, Ordering::SeqCst);
        // What was asked before the window was there
        push(Msg::Commands);

        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        shared.hwnd.store(0, Ordering::SeqCst);
        let _ = DestroyWindow(slot);
        STATE.with_borrow_mut(|s| {
            if let Some(mut state) = s.take() {
                state.stop_pacer();
            }
        });
    }
}

unsafe fn create() -> windows::core::Result<(HWND, HWND)> {
    let module = GetModuleHandleW(None)?;
    let capsule = WNDCLASSW { lpfnWndProc: Some(capsule_proc), hInstance: module.into(), hCursor: LoadCursorW(None, IDC_ARROW)?, lpszClassName: w!("TapkaCapsule"), ..Default::default() };
    let slot = WNDCLASSW { lpfnWndProc: Some(slot_proc), hInstance: module.into(), lpszClassName: w!("TapkaSlot"), ..Default::default() };
    // A second capsule of one process finds the classes registered
    RegisterClassW(&capsule);
    RegisterClassW(&slot);
    let style = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED;
    let make = |class: PCWSTR, extra: WINDOW_EX_STYLE| CreateWindowExW(style | extra, class, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(module.into()), None);
    let hwnd = make(w!("TapkaCapsule"), WINDOW_EX_STYLE(0))?;
    // The outline never takes a press
    let outline = make(w!("TapkaSlot"), WS_EX_TRANSPARENT)?;
    SetLayeredWindowAttributes(outline, COLORREF(0), SLOT_ALPHA, LWA_ALPHA)?;
    quiet_feedback(hwnd);
    Ok((hwnd, outline))
}

/// No circles under a finger, no square of a press and hold: the capsule shows its own.
unsafe fn quiet_feedback(hwnd: HWND) {
    let off = windows::core::BOOL(0);
    let kinds = [
        FEEDBACK_TOUCH_CONTACTVISUALIZATION,
        FEEDBACK_TOUCH_TAP,
        FEEDBACK_TOUCH_DOUBLETAP,
        FEEDBACK_TOUCH_PRESSANDHOLD,
        FEEDBACK_TOUCH_RIGHTTAP,
        FEEDBACK_PEN_BARRELVISUALIZATION,
        FEEDBACK_PEN_TAP,
        FEEDBACK_PEN_DOUBLETAP,
        FEEDBACK_PEN_PRESSANDHOLD,
        FEEDBACK_PEN_RIGHTTAP,
        FEEDBACK_GESTURE_PRESSANDTAP,
    ];
    for kind in kinds {
        let _ = SetWindowFeedbackSetting(hwnd, kind, 0, std::mem::size_of_val(&off) as u32, Some(std::ptr::from_ref(&off).cast()));
    }
}

// ---------- the window procedures

fn point_of(lparam: LPARAM) -> POINT {
    POINT { x: i32::from(lparam.0 as u16 as i16), y: i32::from((lparam.0 >> 16) as u16 as i16) }
}

/// Where on the screen the mouse was at the message: a point of the window's own would go along with
/// a window that is being carried.
fn message_point() -> POINT {
    point_of(LPARAM(unsafe { GetMessagePos() } as isize))
}

/// A point of the window's own area, in dots, as logical px.
fn in_window(at: POINT) -> (f32, f32) {
    let k = K.get();
    ((f64::from(at.x) / k) as f32, (f64::from(at.y) / k) as f32)
}

/// A point of the screen in the logical px of the window.
fn on_screen(hwnd: HWND, mut at: POINT) -> (f32, f32) {
    unsafe {
        let _ = ScreenToClient(hwnd, &mut at);
    }
    in_window(at)
}

/// Whether a point of the window's own area is within it.
fn within(hwnd: HWND, client: POINT) -> bool {
    let mut r = RECT::default();
    unsafe {
        if GetClientRect(hwnd, &mut r).is_err() {
            return false;
        }
    }
    (0..r.right).contains(&client.x) && (0..r.bottom).contains(&client.y)
}

fn is_down(id: u32) -> bool {
    DOWN.with_borrow(|d| d.contains(&id))
}

/// Whether the id was down.
fn lift(id: u32) -> bool {
    DOWN.with_borrow_mut(|d| {
        let was = d.contains(&id);
        d.retain(|&i| i != id);
        was
    })
}

/// A mouse message that Windows made of a finger or a pen: those are heard as pointers.
fn promoted() -> bool {
    unsafe { GetMessageExtraInfo().0 as u32 & 0xFFFF_FF00 == FROM_TOUCH }
}

unsafe fn track_leave(hwnd: HWND) {
    let mut event = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
    let _ = TrackMouseEvent(&mut event);
}

/// Whether a press at a point of the window, in logical px, takes hold of a part the capsule is
/// carried by; it is then the carry's, and the core hears of it only if it ends as a touch.
unsafe fn hold(hwnd: HWND, id: u32, kind: Pointer, at: (f32, f32), pressed: POINT) -> bool {
    // Taken up by a call further up: nothing is carried meanwhile
    let grip = STATE.with(|s| s.try_borrow().ok().is_some_and(|s| s.as_ref().is_some_and(|s| matches!(s.core.part_at(at), Part::Grip | Part::Unfold))));
    let mut r = RECT::default();
    if !grip || CARRY.get().is_some() || GetWindowRect(hwnd, &mut r).is_err() {
        return false;
    }
    let from = (r.left, r.top, r.right - r.left, r.bottom - r.top);
    CARRY.set(Some(Carrying { id, kind, at, pressed, from, began: false, slack: (TAP_SLACK * K.get()).round() as i32 }));
    true
}

fn carries(id: u32) -> bool {
    CARRY.get().is_some_and(|c| c.id == id)
}

/// The press that holds the capsule is over. Taken away, it carried the capsule as far as it did.
unsafe fn let_go(hwnd: HWND, taken_away: bool) {
    let Some(c) = CARRY.take() else { return };
    hide_slot();
    push(Msg::CarryEnded { began: c.began });
    if c.began {
        let mut r = RECT::default();
        let _ = GetWindowRect(hwnd, &mut r);
        say(Out::Carried((r.left, r.top, r.right - r.left, r.bottom - r.top)));
    } else if !taken_away {
        input(Event::Down { id: c.id, kind: c.kind, at: c.at });
        input(Event::Up { id: c.id, at: c.at });
    }
}

fn say(out: Out) {
    OUTS.with_borrow(|o| {
        if let Some(outs) = o {
            let _ = outs.send(out);
        }
    });
}

fn hide_slot() {
    let slot = SLOT.get();
    if slot != 0 {
        unsafe {
            let _ = ShowWindow(HWND(slot as _), SW_HIDE);
        }
    }
}

/// The press that holds the capsule is at a point of the screen: the window goes along, the limits
/// of the screen may correct it, and the outline shows where it would dock.
unsafe fn carry(hwnd: HWND, to: POINT) {
    let Some(mut c) = CARRY.get() else { return };
    let (dx, dy) = (to.x - c.pressed.x, to.y - c.pressed.y);
    if !c.began {
        if dx.abs().max(dy.abs()) <= c.slack {
            return;
        }
        c.began = true;
        CARRY.set(Some(c));
        push(Msg::CarryBegan);
    }
    let (x, y, w, h) = (c.from.0 + dx, c.from.1 + dy, c.from.2, c.from.3);
    let land = LANDING.with_borrow(Clone::clone).map(|landing| landing((x, y, w, h)));
    let (x, y) = land.map_or((x, y), |land| land.at);
    let _ = SetWindowPos(hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    let Some(land) = land else { return };
    let slot = HWND(SLOT.get() as _);
    if SLOT.get() == 0 {
        return;
    }
    SLOT_RGB.set(land.rgb);
    let (x, y, sw, sh) = land.slot;
    // The system owns the region after the call
    let region = CreateRoundRectRgn(0, 0, sw + 1, sh + 1, land.radius * 2, land.radius * 2);
    let _ = SetWindowRgn(slot, Some(region), true);
    let _ = SetWindowPos(slot, Some(hwnd), x, y, sw, sh, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    // Keep the capsule above its outline
    let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
}

unsafe extern "system" fn capsule_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let low = (wparam.0 & 0xffff) as u32;
    let high = ((wparam.0 >> 16) & 0xffff) as u32;
    match msg {
        WM_COMMAND_IN => push(Msg::Commands),
        WM_FRAME => push(Msg::Frame),
        WM_TIMER if wparam.0 == WAKE => {
            let _ = KillTimer(Some(hwnd), WAKE);
            push(Msg::Wake);
        }
        WM_TIMER if wparam.0 == RETRY => {
            let _ = KillTimer(Some(hwnd), RETRY);
            push(Msg::Retry);
        }
        WM_TIMECHANGE => push(Msg::Clock),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_POINTERACTIVATE => return LRESULT(PA_NOACTIVATE as isize),
        WM_TABLET_QUERYSYSTEMGESTURESTATUS => return LRESULT(NO_GESTURES),
        WM_CONTEXTMENU => return LRESULT(0),
        WM_WINDOWPOSCHANGED => {
            let pos = &*(lparam.0 as *const WINDOWPOS);
            let mut r = RECT::default();
            if GetWindowRect(hwnd, &mut r).is_ok() {
                SHARED.with_borrow(|s| {
                    if let Some(s) = s {
                        keep(s, r);
                    }
                });
                // Moved by a carry: a later frame is not put back where it was
                if !pos.flags.contains(SWP_NOMOVE) && CARRY.get().is_some() {
                    push(Msg::MovedTo((r.left, r.top, r.right - r.left, r.bottom - r.top)));
                }
            }
        }

        // ---------- the mouse
        WM_LBUTTONDOWN if !promoted() => {
            let at = in_window(point_of(lparam));
            SetCapture(hwnd);
            if !hold(hwnd, MOUSE, Pointer::Mouse, at, message_point()) {
                DOWN.with_borrow_mut(|d| d.push(MOUSE));
                input(Event::Down { id: MOUSE, kind: Pointer::Mouse, at });
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE if carries(MOUSE) => {
            carry(hwnd, message_point());
            return LRESULT(0);
        }
        WM_MOUSEMOVE if !promoted() => {
            track_leave(hwnd);
            let client = point_of(lparam);
            let at = in_window(client);
            if is_down(MOUSE) {
                input(Event::Move { id: MOUSE, at });
            }
            input(Event::Hover(within(hwnd, client).then_some(at)));
            return LRESULT(0);
        }
        WM_LBUTTONUP if !promoted() => {
            // Taken out first: letting go of the capture says it was lost
            if carries(MOUSE) {
                let_go(hwnd, false);
                let _ = ReleaseCapture();
            } else if lift(MOUSE) {
                let _ = ReleaseCapture();
                input(Event::Up { id: MOUSE, at: in_window(point_of(lparam)) });
            }
            return LRESULT(0);
        }
        WM_CAPTURECHANGED => {
            if carries(MOUSE) {
                let_go(hwnd, true);
            } else if lift(MOUSE) {
                input(Event::Lost { id: MOUSE });
            }
        }
        WM_MOUSELEAVE => input(Event::Hover(None)),
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            // Turned away from the person scrolls back; tilted to the right scrolls on
            let turned = f32::from(high as u16 as i16) / 120.0 * NOTCH;
            let at = on_screen(hwnd, point_of(lparam));
            input(Event::Wheel { at, by: if msg == WM_MOUSEWHEEL { -turned } else { turned } });
            return LRESULT(0);
        }

        // ---------- a finger and a pen
        WM_POINTERDOWN | WM_POINTERUPDATE | WM_POINTERUP => {
            let id = low;
            let mut kind = POINTER_INPUT_TYPE::default();
            let _ = GetPointerType(id, &mut kind);
            if kind != PT_TOUCH && kind != PT_PEN {
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            }
            let kind = if kind == PT_PEN { Pointer::Pen } else { Pointer::Touch };
            let at = on_screen(hwnd, point_of(lparam));
            let canceled = high & CANCELED != 0;
            let contact = high & IN_CONTACT != 0;
            if msg == WM_POINTERDOWN {
                let (mut info, mut now) = (POINTER_INFO::default(), 0);
                if GetPointerInfo(id, &mut info).is_ok() && QueryPerformanceCounter(&mut now).is_ok() {
                    push(Msg::Waited(now.saturating_sub(info.PerformanceCount as i64)));
                }
                if !hold(hwnd, id, kind, at, point_of(lparam)) {
                    DOWN.with_borrow_mut(|d| d.push(id));
                    input(Event::Down { id, kind, at });
                }
            } else if carries(id) {
                if canceled || msg == WM_POINTERUP {
                    let_go(hwnd, canceled);
                } else {
                    carry(hwnd, point_of(lparam));
                }
            } else if canceled {
                if lift(id) {
                    input(Event::Cancel { id });
                }
            } else if msg == WM_POINTERUP {
                if lift(id) {
                    input(Event::Up { id, at });
                }
            } else if is_down(id) {
                input(Event::Move { id, at });
            } else if kind == Pointer::Pen && !contact {
                input(Event::Hover(Some(at)));
            }
            return LRESULT(0);
        }
        WM_POINTERLEAVE => {
            let mut kind = POINTER_INPUT_TYPE::default();
            if GetPointerType(low, &mut kind).is_ok() && kind == PT_PEN {
                input(Event::Hover(None));
            }
        }
        WM_POINTERCAPTURECHANGED => {
            if carries(low) {
                let_go(hwnd, true);
            } else if lift(low) {
                input(Event::Lost { id: low });
            }
            return LRESULT(0);
        }

        // ---------- the screen
        WM_DPICHANGED => {
            push(Msg::Settings);
            return LRESULT(0);
        }
        WM_DISPLAYCHANGE | WM_DWMCOMPOSITIONCHANGED => {
            push(Msg::Redraw);
            push(Msg::Settings);
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED => push(Msg::Settings),
        WM_POWERBROADCAST if wparam.0 == PBT_APMRESUMEAUTOMATIC as usize => {
            push(Msg::Clock);
            push(Msg::Redraw);
            // The screen may be another than the one it fell asleep with
            push(Msg::Settings);
        }
        WM_DESTROY => {
            if !QUITTING.get() {
                say(Out::Gone);
            }
            PostQuitMessage(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe extern "system" fn slot_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_ERASEBKGND {
        // The whole slot is one colour: the accent as it is right now
        let mut rect = RECT::default();
        let _ = GetClientRect(hwnd, &mut rect);
        let rgb = SLOT_RGB.get();
        // Windows writes colours as 0x00BBGGRR
        let brush = CreateSolidBrush(COLORREF((rgb & 0xff) << 16 | rgb & 0xff00 | rgb >> 16 & 0xff));
        FillRect(HDC(wparam.0 as _), &rect, brush);
        let _ = DeleteObject(brush.into());
        return LRESULT(1);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}
