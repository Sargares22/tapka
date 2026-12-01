//! Ten checks of the real window with an injected finger and pen, frames eight ms apart, and then
//! two with the mouse and its wheel.
//!
//! It may press only its own windows: a press went to the owner's capsule once and ran dictation
//! thirty-four times. So before every frame with a finger or a pen down the window under the point
//! is asked and must be of this process; nowhere near the right half of the screen is touched; it
//! waits until nobody has used the machine for two minutes and stops at the first real input.

use crate::capsule::core::Core;
use crate::capsule::paint::{Measure, Part, Style};
use crate::capsule::view::{Effect, Event, Pointer};
use crate::capsule::window::Bounds;
use crate::live::{Frame, Host, FOLDED, OPEN};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::CreateSolidBrush;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Controls::{CreateSyntheticPointerDevice, HSYNTHETICPOINTERDEVICE, POINTER_FEEDBACK_NONE, POINTER_TYPE_INFO, POINTER_TYPE_INFO_0};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, SendInput, INPUT, INPUT_0, INPUT_MOUSE, LASTINPUTINFO, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEINPUT, MOUSE_EVENT_FLAGS};
use windows::Win32::UI::Input::Pointer::*;
use windows::Win32::UI::Input::{GetRawInputData, GetRawInputDeviceInfoW, RegisterRawInputDevices, HRAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RIDEV_INPUTSINK, RIDI_DEVICENAME, RID_HEADER};
use windows::Win32::UI::WindowsAndMessaging::*;

/// A press of a finger starts only after this long without anybody's input, and waits this long.
const IDLE_MS: u32 = 120_000;
const WAIT: Duration = Duration::from_secs(30 * 60);
/// A frame of the sensor.
const FRAME: Duration = Duration::from_millis(8);
/// The time of the probe's own core.
const NOW: u64 = 1_700_000_000_000;

static REAL: AtomicBool = AtomicBool::new(false);
static BACKDROP_PRESSES: AtomicUsize = AtomicUsize::new(0);
static BACKDROP: AtomicIsize = AtomicIsize::new(0);

/// A point of the screen.
type At = (i32, i32);

enum Fail {
    /// The check did not hold.
    No(String),
    /// The probe must not go on.
    Stop(String),
}

type Check = Result<String, Fail>;

fn no<T>(why: impl Into<String>) -> Result<T, Fail> {
    Err(Fail::No(why.into()))
}

// ---------- who else is at the machine

unsafe extern "system" fn watch_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_INPUT {
        let mut header = RAWINPUTHEADER::default();
        let mut size = std::mem::size_of::<RAWINPUTHEADER>() as u32;
        let got = GetRawInputData(HRAWINPUT(lparam.0 as _), RID_HEADER, Some(std::ptr::from_mut(&mut header).cast()), &mut size, size);
        // Injected keys and mouse have no device behind them; an injected finger and pen come from
        // the injector's own, which Windows names so
        if got != u32::MAX && !header.hDevice.is_invalid() {
            let mut name = [0u16; 256];
            let mut length = name.len() as u32;
            let n = GetRawInputDeviceInfoW(Some(header.hDevice), RIDI_DEVICENAME, Some(name.as_mut_ptr().cast()), &mut length);
            let name = String::from_utf16_lossy(&name[..if n == u32::MAX { 0 } else { (n as usize).min(256) }]);
            let name = name.split('\0').next().unwrap_or_default();
            // The finger's and the pen's
            let injector = [r"\\?\VIRTUAL_DIGITIZER", r"\\?\Microsoft HID RID\"].iter().any(|of| name.starts_with(of));
            if !injector && !REAL.swap(true, Ordering::SeqCst) {
                println!("input of a device: kind {}, {name}", header.dwType);
            }
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// Hears every real mouse, keyboard, touch screen, pen and touch pad from here on.
fn watch_real_input() -> Result<(), String> {
    let (ready, wait) = std::sync::mpsc::channel();
    std::thread::spawn(move || unsafe {
        let made = || -> windows::core::Result<()> {
            let module = GetModuleHandleW(None)?;
            let class = WNDCLASSW { lpfnWndProc: Some(watch_proc), hInstance: module.into(), lpszClassName: w!("TapkaStandWatch"), ..Default::default() };
            RegisterClassW(&class);
            let hwnd = CreateWindowExW(WINDOW_EX_STYLE(0), w!("TapkaStandWatch"), w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(module.into()), None)?;
            for (page, usage) in [(1, 2), (1, 6), (0x0D, 0x04), (0x0D, 0x02), (0x0D, 0x05)] {
                let device = RAWINPUTDEVICE { usUsagePage: page, usUsage: usage, dwFlags: RIDEV_INPUTSINK, hwndTarget: hwnd };
                RegisterRawInputDevices(&[device], std::mem::size_of::<RAWINPUTDEVICE>() as u32)?;
            }
            Ok(())
        };
        let done = made().map_err(|e| e.to_string());
        let failed = done.is_err();
        let _ = ready.send(done);
        if failed {
            return;
        }
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            DispatchMessageW(&message);
        }
    });
    wait.recv().map_err(|e| e.to_string())?
}

fn idle_ms() -> u32 {
    let mut info = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe {
        if !GetLastInputInfo(&mut info).as_bool() {
            return 0;
        }
        GetTickCount().wrapping_sub(info.dwTime)
    }
}

fn wait_for_nobody() -> Result<(), String> {
    let began = Instant::now();
    let mut said = false;
    while idle_ms() < IDLE_MS {
        if began.elapsed() > WAIT {
            return Err("somebody used the machine all the time for 30 minutes: the probe did not start".into());
        }
        if !said {
            println!("waiting until nobody has touched the machine for {} s", IDLE_MS / 1000);
            said = true;
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    REAL.store(false, Ordering::SeqCst);
    Ok(())
}

// ---------- the backdrop

/// An opaque window of the probe's own under the capsule: where the capsule lets a press through,
/// it lands here and nowhere else.
unsafe extern "system" fn backdrop_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_POINTERACTIVATE => return LRESULT(PA_NOACTIVATE as isize),
        WM_POINTERDOWN => {
            BACKDROP_PRESSES.fetch_add(1, Ordering::SeqCst);
            return LRESULT(0);
        }
        WM_POINTERUPDATE | WM_POINTERUP => return LRESULT(0),
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn backdrop(at: Bounds) -> Result<(), String> {
    let (ready, wait) = std::sync::mpsc::channel();
    std::thread::spawn(move || unsafe {
        let made = || -> windows::core::Result<HWND> {
            let module = GetModuleHandleW(None)?;
            let class = WNDCLASSW { lpfnWndProc: Some(backdrop_proc), hInstance: module.into(), lpszClassName: w!("TapkaStandBack"), hbrBackground: CreateSolidBrush(COLORREF(0x0040_4040)), ..Default::default() };
            RegisterClassW(&class);
            let style = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
            CreateWindowExW(style, w!("TapkaStandBack"), w!(""), WS_POPUP | WS_VISIBLE, at.0, at.1, at.2, at.3, None, None, Some(module.into()), None)
        };
        match made() {
            Ok(hwnd) => {
                BACKDROP.store(hwnd.0 as isize, Ordering::SeqCst);
                let _ = ready.send(Ok(()));
                let mut message = MSG::default();
                while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                    DispatchMessageW(&message);
                }
            }
            Err(e) => {
                let _ = ready.send(Err(e.to_string()));
            }
        }
    });
    wait.recv().map_err(|e| e.to_string())?
}

// ---------- what is under a point

fn class_at(at: At) -> Option<String> {
    unsafe {
        let hwnd = WindowFromPoint(POINT { x: at.0, y: at.1 });
        let mut process = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut process));
        if hwnd.is_invalid() || process != GetCurrentProcessId() {
            return None;
        }
        let mut name = [0u16; 64];
        let n = GetClassNameW(hwnd, &mut name);
        Some(String::from_utf16_lossy(&name[..n.max(0) as usize]))
    }
}

/// Whether a finger or a pen may be there.
fn safe(at: At) -> Result<(), Fail> {
    if REAL.load(Ordering::SeqCst) {
        return Err(Fail::Stop("somebody used the machine".into()));
    }
    if at.0 >= unsafe { GetSystemMetrics(SM_CXSCREEN) } / 2 {
        return Err(Fail::Stop(format!("{at:?} is on the right half of the screen")));
    }
    if class_at(at).is_none() {
        return Err(Fail::Stop(format!("{at:?} is not over a window of the probe")));
    }
    Ok(())
}

// ---------- the finger and the pen

const DOWN: POINTER_FLAGS = POINTER_FLAGS(POINTER_FLAG_DOWN.0 | POINTER_FLAG_INRANGE.0 | POINTER_FLAG_INCONTACT.0);
const MOVE: POINTER_FLAGS = POINTER_FLAGS(POINTER_FLAG_UPDATE.0 | POINTER_FLAG_INRANGE.0 | POINTER_FLAG_INCONTACT.0);
const HOVER: POINTER_FLAGS = POINTER_FLAGS(POINTER_FLAG_UPDATE.0 | POINTER_FLAG_INRANGE.0);

struct Probe {
    host: Host,
    pen: HSYNTHETICPOINTERDEVICE,
    front: HWND,
    focus_kept: bool,
}

impl Probe {
    fn inject(&self, pen: bool, at: At, flags: POINTER_FLAGS) -> Result<(), Fail> {
        let info = POINTER_INFO { pointerType: if pen { PT_PEN } else { PT_TOUCH }, pointerFlags: flags, ptPixelLocation: POINT { x: at.0, y: at.1 }, ..Default::default() };
        let done = unsafe {
            if pen {
                let p = POINTER_PEN_INFO { pointerInfo: info, penMask: PEN_MASK_PRESSURE, pressure: 512, ..Default::default() };
                let i = POINTER_TYPE_INFO { r#type: PT_PEN, Anonymous: POINTER_TYPE_INFO_0 { penInfo: p } };
                InjectSyntheticPointerInput(self.pen, &[i])
            } else {
                let i = POINTER_TOUCH_INFO {
                    pointerInfo: info,
                    touchMask: TOUCH_MASK_CONTACTAREA | TOUCH_MASK_ORIENTATION | TOUCH_MASK_PRESSURE,
                    rcContact: RECT { left: at.0 - 4, top: at.1 - 4, right: at.0 + 4, bottom: at.1 + 4 },
                    orientation: 90,
                    pressure: 32000,
                    ..Default::default()
                };
                InjectTouchInput(&[i])
            }
        };
        done.map_err(|e| Fail::Stop(format!("Windows did not take the injected input: {e}")))
    }

    /// One frame with the finger or pen down; where it may not be, it is taken away first.
    fn contact(&mut self, pen: bool, at: At, flags: POINTER_FLAGS) -> Result<(), Fail> {
        if let Err(stop) = safe(at) {
            if flags != DOWN {
                let _ = self.inject(pen, at, POINTER_FLAGS(POINTER_FLAG_UP.0 | POINTER_FLAG_CANCELED.0));
            }
            return Err(stop);
        }
        self.inject(pen, at, flags)?;
        std::thread::sleep(FRAME);
        self.host.pump(Duration::ZERO);
        Ok(())
    }

    fn lift(&mut self, pen: bool, at: At) -> Result<(), Fail> {
        if let Err(stop) = safe(at) {
            let _ = self.inject(pen, at, POINTER_FLAGS(POINTER_FLAG_UP.0 | POINTER_FLAG_CANCELED.0));
            return Err(stop);
        }
        self.inject(pen, at, POINTER_FLAG_UP)?;
        if pen {
            // The pen leaves the screen
            std::thread::sleep(FRAME);
            self.inject(pen, at, POINTER_FLAG_UPDATE)?;
        }
        self.host.pump(Duration::from_millis(250));
        let front = unsafe { GetForegroundWindow() };
        self.focus_kept &= front == self.front;
        Ok(())
    }

    /// Down at `from`, held for `hold`, moved to `to` in `steps` frames, and let go.
    fn press(&mut self, pen: bool, from: At, hold: Duration, to: At, steps: i32) -> Result<(), Fail> {
        if pen {
            safe(from)?;
            self.inject(pen, from, HOVER)?;
            std::thread::sleep(Duration::from_millis(30));
        }
        self.contact(pen, from, DOWN)?;
        let held = Instant::now();
        while held.elapsed() < hold {
            self.contact(pen, from, MOVE)?;
        }
        let mut last = from;
        for i in 1..=steps {
            last = (from.0 + (to.0 - from.0) * i / steps, from.1 + (to.1 - from.1) * i / steps);
            self.contact(pen, last, MOVE)?;
        }
        self.lift(pen, last)
    }

    fn tap(&mut self, pen: bool, at: At) -> Result<(), Fail> {
        self.press(pen, at, Duration::from_millis(30), at, 0)
    }

    /// One thing of the mouse at a point, the move there in the same call, so a cursor moved
    /// meanwhile does not take the press elsewhere.
    fn mouse(&mut self, at: At, flags: MOUSE_EVENT_FLAGS, turned: i32) -> Result<(), Fail> {
        if let Err(stop) = safe(at) {
            if flags == MOUSEEVENTF_LEFTUP {
                let _ = send_mouse(at, flags, 0);
            }
            return Err(stop);
        }
        send_mouse(at, flags, turned)?;
        std::thread::sleep(FRAME);
        self.host.pump(Duration::ZERO);
        Ok(())
    }

    fn click(&mut self, at: At) -> Result<(), Fail> {
        self.mouse(at, MOUSE_EVENT_FLAGS(0), 0)?;
        self.mouse(at, MOUSEEVENTF_LEFTDOWN, 0)?;
        self.mouse(at, MOUSEEVENTF_LEFTUP, 0)?;
        self.host.pump(Duration::from_millis(250));
        self.focus_kept &= unsafe { GetForegroundWindow() } == self.front;
        Ok(())
    }

    /// The capsule drawn anew, as after a change of the settings: lists unscrolled.
    fn anew(&mut self) {
        self.host.capsule.event(Event::Reload);
        self.host.pump(Duration::from_millis(200));
    }

    /// The effects asked for since `mark`.
    fn since(&self, mark: usize) -> &[Effect] {
        &self.host.asked[mark..]
    }

    /// Where on the screen the part of the capsule is, with the signs open or not: asked of a core
    /// of its own that was shown the same view, in logical px of the window.
    fn where_is(&self, part: Part, signs: bool) -> Result<At, Fail> {
        let size = self.size();
        let mut core = self.second()?;
        if signs {
            let plus = find(&core, size, Part::Plus)?;
            core.event(NOW, Event::Down { id: 1, kind: Pointer::Touch, at: plus }, &Letters);
            core.event(NOW, Event::Up { id: 1, at: plus }, &Letters);
        }
        Ok(self.on_screen(find(&core, size, part)?))
    }

    fn size(&self) -> (f32, f32) {
        if self.host.folded { FOLDED } else { OPEN }
    }

    /// A core of the probe's own that was shown the same view.
    fn second(&self) -> Result<Core, Fail> {
        let size = self.size();
        let mut core = Core::new();
        for event in [Event::Calm(true), Event::Size(size.0, size.1), Event::Reload] {
            core.event(NOW, event, &Letters);
        }
        let view = self.host.current_view().map_err(Fail::No)?;
        core.event(NOW, Event::View { view: Box::new(view), set: false, note: None }, &Letters);
        Ok(core)
    }

    fn on_screen(&self, at: (f32, f32)) -> At {
        let rect = self.host.capsule.rect();
        (rect.0 + (f64::from(at.0) * self.host.k).round() as i32, rect.1 + (f64::from(at.1) * self.host.k).round() as i32)
    }

    /// Logical px of the capsule as dots.
    fn px(&self, logical: f64) -> i32 {
        (logical * self.host.k).round() as i32
    }
}

/// The move to `at` and `flags` there, in one call.
fn send_mouse(at: At, flags: MOUSE_EVENT_FLAGS, turned: i32) -> Result<(), Fail> {
    let (x, y, w, h) = unsafe { (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN)) };
    let across = |v: i32, from: i32, long: i32| (i64::from(v - from) * 65535 + i64::from(long - 1) / 2) as i32 / (long - 1).max(1);
    let one = |flags, data: i32| INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: across(at.0, x, w), dy: across(at.1, y, h), mouseData: data as u32, dwFlags: flags, ..Default::default() } } };
    let moved = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
    let inputs = [one(moved, 0), one(flags | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK, turned)];
    let count = if flags.0 == 0 { 1 } else { 2 };
    if unsafe { SendInput(&inputs[..count], std::mem::size_of::<INPUT>() as i32) } as usize != count {
        return Err(Fail::Stop("Windows did not take the injected mouse".into()));
    }
    Ok(())
}

struct Letters;
impl Measure for Letters {
    fn text(&self, text: &str, _: Style, max_w: f32, _: u32) -> (f32, f32) {
        ((text.chars().count() as f32 * 6.0).min(max_w), 16.0)
    }
}

/// The middle of what of the window answers as the part.
fn find(core: &Core, size: (f32, f32), part: Part) -> Result<(f32, f32), Fail> {
    let (mut low, mut high) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
    for y in (1..size.1 as i32).step_by(2) {
        for x in (1..size.0 as i32).step_by(2) {
            let at = (x as f32, y as f32);
            if core.part_at(at) == part {
                low = (low.0.min(at.0), low.1.min(at.1));
                high = (high.0.max(at.0), high.1.max(at.1));
            }
        }
    }
    if low.0 > high.0 {
        return no(format!("no {part} anywhere in the window"));
    }
    Ok(((low.0 + high.0) / 2.0, (low.1 + high.1) / 2.0))
}

// ---------- the checks

fn tap_key(p: &mut Probe, pen: bool, key: usize) -> Check {
    p.anew();
    let at = p.where_is(Part::Key(key), false)?;
    let mark = p.host.asked.len();
    p.tap(pen, at)?;
    let wanted = if pen { Pointer::Pen } else { Pointer::Touch };
    let taps: Vec<_> = p.since(mark).iter().filter(|e| matches!(e, Effect::Tap { .. })).collect();
    match taps[..] {
        [Effect::Tap { index: Some(i), pointer }] if *i == key && *pointer == wanted => Ok(format!("key {i}, {pointer:?}")),
        _ => no(format!("asked {:?}", p.since(mark))),
    }
}

fn scroll(p: &mut Probe) -> Check {
    p.anew();
    // The probe's own core is scrolled by the same finger and says where a key has come to
    let mut core = p.second()?;
    let size = p.size();
    let (from, was) = (find(&core, size, Part::Key(2))?, find(&core, size, Part::Key(3))?);
    core.event(NOW, Event::Down { id: 1, kind: Pointer::Touch, at: from }, &Letters);
    for i in 1..=14 {
        core.event(NOW, Event::Move { id: 1, at: (from.0, from.1 - 108.0 * i as f32 / 14.0) }, &Letters);
    }
    core.event(NOW, Event::Up { id: 1, at: (from.0, from.1 - 108.0) }, &Letters);
    let now = find(&core, size, Part::Key(3))?;
    let by = was.1 - now.1;
    if by < 10.0 {
        return no(format!("the probe's own core scrolled by {by}"));
    }
    let from = p.on_screen(from);
    let mark = p.host.asked.len();
    p.press(false, from, Duration::ZERO, (from.0, from.1 - p.px(108.0)), 14)?;
    if p.since(mark).iter().any(|e| matches!(e, Effect::Tap { .. } | Effect::MoveItem { .. })) {
        return no(format!("a scroll asked {:?}", p.since(mark)));
    }
    let mark = p.host.asked.len();
    let at = p.on_screen(now);
    p.tap(false, at)?;
    match p.since(mark).iter().find_map(|e| match e {
        Effect::Tap { index, .. } => *index,
        _ => None,
    }) {
        Some(3) => Ok(format!("key 3 came up by {by}")),
        got => no(format!("by {by}, a tap where key 3 should be gave {got:?}")),
    }
}

fn carry_key(p: &mut Probe) -> Check {
    p.anew();
    let from = p.where_is(Part::Key(1), false)?;
    let mark = p.host.asked.len();
    p.press(false, from, Duration::from_millis(600), (from.0, from.1 + p.px(108.0)), 30)?;
    match p.since(mark).iter().find(|e| matches!(e, Effect::MoveItem { .. })) {
        Some(Effect::MoveItem { from, to, name }) if from != to => Ok(format!("{name}: {from} to {to}")),
        _ => no(format!("asked {:?}", p.since(mark))),
    }
}

fn divider(p: &mut Probe) -> Check {
    p.anew();
    let from = p.where_is(Part::Divider, false)?;
    let mark = p.host.asked.len();
    p.press(false, from, Duration::ZERO, (from.0, from.1 + p.px(70.0)), 20)?;
    match p.since(mark).iter().find_map(|e| match e {
        Effect::SetDivider(share) => Some(*share),
        _ => None,
    }) {
        Some(share) => Ok(format!("saved {share:.2}")),
        None => no(format!("asked {:?}", p.since(mark))),
    }
}

fn end_grip(p: &mut Probe) -> Check {
    p.anew();
    let plus = p.where_is(Part::Plus, false)?;
    let mark = p.host.asked.len();
    p.tap(false, plus)?;
    if !p.since(mark).contains(&Effect::Foot(true)) {
        return no(format!("the plus asked {:?}", p.since(mark)));
    }
    let from = p.where_is(Part::Stretch, true)?;
    let mark = p.host.asked.len();
    p.press(false, from, Duration::ZERO, (from.0, from.1 - p.px(108.0)), 30)?;
    let saved = p.since(mark).iter().find_map(|e| match e {
        Effect::SetLength(cells) => Some(*cells),
        _ => None,
    });
    match saved {
        Some(cells) => Ok(format!("saved {cells} cells")),
        None => no(format!("asked {:?}", p.since(mark))),
    }
}

/// Drags the part by `by` dots and says where the window ended up against where it should.
fn drag_window(p: &mut Probe, part: Part, by: At) -> Check {
    let from = p.where_is(part, false)?;
    let was = p.host.capsule.rect();
    let (began, carried, mark) = (p.host.began, p.host.carried.len(), p.host.asked.len());
    p.press(false, from, Duration::ZERO, (from.0 + by.0, from.1 + by.1), 30)?;
    if p.host.began == began {
        return no("Windows did not carry the window");
    }
    let Some(&at) = p.host.carried.get(carried) else { return no("the carry was never said to end") };
    let got = (at.0 - was.0, at.1 - was.1);
    if (got.0 - by.0).abs() > 12 || (got.1 - by.1).abs() > 12 {
        return no(format!("moved by {got:?} for a finger moved by {by:?}"));
    }
    if p.since(mark).iter().any(|e| matches!(e, Effect::Tap { .. } | Effect::Unfold)) {
        return no(format!("the carry asked {:?}", p.since(mark)));
    }
    Ok(format!("moved by {got:?} for {by:?}"))
}

fn grip(p: &mut Probe) -> Check {
    p.anew();
    let by = (p.px(30.0), p.host.work.3 / 25);
    drag_window(p, Part::Grip, by)
}

fn folded(p: &mut Probe) -> Check {
    p.host.fold(true);
    p.host.pump(Duration::from_millis(250));
    // A touch without a move reaches the core as a press and unfolds
    let at = p.where_is(Part::Unfold, false)?;
    let mark = p.host.asked.len();
    p.tap(false, at)?;
    if !p.since(mark).contains(&Effect::Unfold) {
        return no(format!("a touch of the folded key asked {:?}", p.since(mark)));
    }
    p.host.fold(true);
    p.host.pump(Duration::from_millis(250));
    let by = (p.px(20.0), p.host.work.3 / 25);
    let done = drag_window(p, Part::Unfold, by);
    p.host.fold(false);
    p.host.pump(Duration::from_millis(250));
    done.map(|moved| format!("a touch unfolds; {moved}"))
}

fn empty(p: &mut Probe) -> Check {
    p.anew();
    let rect = p.host.capsule.rect();
    let at = (rect.0 + p.px(250.0), rect.1 + rect.3 - p.px(60.0));
    let under = class_at(at);
    if under.as_deref() != Some("TapkaStandBack") {
        return no(format!("the empty place of the window answers as {under:?}"));
    }
    let (before, mark) = (BACKDROP_PRESSES.load(Ordering::SeqCst), p.host.asked.len());
    p.tap(false, at)?;
    let got = BACKDROP_PRESSES.load(Ordering::SeqCst) - before;
    if got != 1 || !p.since(mark).is_empty() {
        return no(format!("the window behind got {got} presses, the capsule asked {:?}", p.since(mark)));
    }
    Ok("the press went to the window behind".into())
}

fn mouse_tap(p: &mut Probe) -> Check {
    p.anew();
    let at = p.where_is(Part::Key(1), false)?;
    let mark = p.host.asked.len();
    p.click(at)?;
    let taps: Vec<_> = p.since(mark).iter().filter(|e| matches!(e, Effect::Tap { .. })).collect();
    match taps[..] {
        [Effect::Tap { index: Some(1), pointer: Pointer::Mouse }] => Ok("key 1".into()),
        _ => no(format!("asked {:?}", p.since(mark))),
    }
}

fn wheel(p: &mut Probe) -> Check {
    p.anew();
    let first = p.where_is(Part::Key(0), false)?;
    p.mouse(first, MOUSE_EVENT_FLAGS(0), 0)?;
    // One notch towards the person scrolls on
    p.mouse(first, MOUSEEVENTF_WHEEL, -120)?;
    p.host.pump(Duration::from_millis(400));
    let mark = p.host.asked.len();
    p.click(first)?;
    match p.since(mark).iter().find_map(|e| match e {
        Effect::Tap { index, .. } => *index,
        _ => None,
    }) {
        Some(i) if i > 0 => Ok(format!("key {i} now where key 0 was")),
        got => no(format!("a click where key 0 was gave {got:?}")),
    }
}

pub fn middle(values: &mut [f32], share: usize) -> f32 {
    values.sort_by(f32::total_cmp);
    values.get((values.len() * share / 100).min(values.len().saturating_sub(1))).copied().unwrap_or(f32::NAN)
}

pub fn report(frames: &[Frame]) {
    let mut ms: Vec<f32> = frames.iter().filter_map(|f| f.ms).collect();
    let n = ms.len();
    println!("from a message of Windows to the picture: {n} frames, median {:.1} ms, 95% {:.1} ms, worst {:.1} ms", middle(&mut ms, 50), middle(&mut ms, 95), middle(&mut ms, 100));
    // Gaps between frames of one motion
    let moving: Vec<&Frame> = frames.iter().filter(|f| f.moving).collect();
    let mut gaps: Vec<f32> = moving.windows(2).map(|w| w[1].at.duration_since(w[0].at).as_secs_f32() * 1000.0).filter(|&g| g < 100.0).collect();
    println!("in motion: {} frames, {:.1} ms apart at the median, 95% {:.1} ms", moving.len(), middle(&mut gaps, 50), middle(&mut gaps, 95));
}

pub fn run() -> Result<(), String> {
    watch_real_input()?;
    wait_for_nobody()?;
    let host = Host::new(false)?;
    let (work, k) = (host.work, host.k);
    // Wider than the capsule's window and as tall as the work area: every press of the probe stays on it
    backdrop((work.0, work.1, (f64::from(OPEN.0) * k) as i32 + 120, work.3))?;
    let pen = unsafe {
        InitializeTouchInjection(1, TOUCH_FEEDBACK_NONE).map_err(|e| e.to_string())?;
        CreateSyntheticPointerDevice(PT_PEN, 1, POINTER_FEEDBACK_NONE).map_err(|e| e.to_string())?
    };
    let mut p = Probe { host, pen, front: unsafe { GetForegroundWindow() }, focus_kept: true };
    p.host.start();
    p.host.capsule.raise();
    p.host.pump(Duration::from_millis(400));
    let began = Instant::now();

    let checks: [(&str, fn(&mut Probe) -> Check); 9] = [
        ("a finger taps a key", |p| tap_key(p, false, 1)),
        ("a pen taps a key", |p| tap_key(p, true, 2)),
        ("a finger scrolls the keys", scroll),
        ("a held key is carried", carry_key),
        ("the line is pulled", divider),
        ("the end grip is dragged", end_grip),
        ("the handle drags the capsule", grip),
        ("the folded capsule is dragged", folded),
        ("an empty place lets a press through", empty),
    ];
    let mut passed = 0;
    let mut stopped = None;
    for (i, (what, check)) in checks.iter().enumerate() {
        match check(&mut p) {
            Ok(how) => {
                passed += 1;
                println!("ok   {:2} {what}: {how}", i + 1);
            }
            Err(Fail::No(why)) => println!("FAIL {:2} {what}: {why}", i + 1),
            Err(Fail::Stop(why)) => {
                stopped = Some(why);
                break;
            }
        }
    }
    // The mouse after them, and its cursor put back where it was
    let mut cursor = POINT::default();
    let had = unsafe { GetCursorPos(&mut cursor) }.is_ok();
    let mut mouse = 0;
    if stopped.is_none() {
        let extra: [(&str, fn(&mut Probe) -> Check); 2] = [("the mouse clicks a key", mouse_tap), ("the wheel scrolls the keys", wheel)];
        for (what, check) in extra {
            match check(&mut p) {
                Ok(how) => {
                    mouse += 1;
                    println!("ok   m  {what}: {how}");
                }
                Err(Fail::No(why)) => println!("FAIL m  {what}: {why}"),
                Err(Fail::Stop(why)) => {
                    stopped = Some(why);
                    break;
                }
            }
        }
        if had && !REAL.load(Ordering::SeqCst) {
            unsafe {
                let _ = SetCursorPos(cursor.x, cursor.y);
            }
        }
    }
    if let Some(why) = stopped {
        return Err(format!("the probe stopped: {why}"));
    }
    if p.focus_kept && unsafe { GetForegroundWindow() } == p.front {
        passed += 1;
        println!("ok   10 the focus stayed where it was");
    } else {
        println!("FAIL 10 the focus moved");
    }
    println!("{passed} of 10 and {mouse} of 2 of the mouse in {:.1} s", began.elapsed().as_secs_f64());
    report(&p.host.frames);

    // At rest: the capsule as it stands, five seconds without anything
    p.host.pump(Duration::from_secs(4));
    let frames = p.host.frames.len();
    p.host.pump(Duration::from_secs(1));
    let memory = crate::private_bytes()? as f64 / (1024.0 * 1024.0);
    println!("at rest: {} frames in the last second of five, private memory {memory:.1} MB", p.host.frames.len() - frames);
    if let Some(why) = p.host.troubles.first() {
        println!("trouble: {why}");
    }
    if passed < 10 || mouse < 2 {
        return Err(format!("{passed} of 10, {mouse} of 2 of the mouse"));
    }
    Ok(())
}
