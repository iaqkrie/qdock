use super::*;
use std::{
    collections::HashMap,
    sync::mpsc::{self, Receiver, Sender},
};
use windows::Win32::{
    Graphics::{
        Direct2D::{Common::*, *},
        Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
    },
    System::Com::CoTaskMemFree,
    UI::Shell::*,
};

pub const TOGGLE: u32 = WM_APP + 12;
pub fn is_window(h: HWND) -> bool {
    h == TARGET.get()
}
const COLS: usize = 6;
const ROWS: usize = 6;
const GUTTER: f32 = 44.;
const CELL: f32 = 98.;
const ROW: f32 = 104.;
const PAD: f32 = 18.;

thread_local! {
    static WIN: Cell<Option<VIRTUAL_KEY>> = Cell::new(None);
    static TARGET: Cell<HWND> = Cell::new(HWND::default());
}
unsafe extern "system" fn keyboard(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 {
        let event = &*(lp.0 as *const KBDLLHOOKSTRUCT);
        let key = VIRTUAL_KEY(event.vkCode as _);
        let up = event.flags.contains(LLKHF_UP);
        if matches!(key, VK_LWIN | VK_RWIN) {
            if up {
                if WIN.take() == Some(key) {
                    // Mask the shell's bare Win release without swallowing any Win shortcuts.
                    let input = |vk, flags| INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 {
                            ki: KEYBDINPUT {
                                wVk: vk,
                                dwFlags: flags,
                                ..Default::default()
                            },
                        },
                    };
                    if SendInput(
                        &[
                            input(VIRTUAL_KEY(0xe8), KEYBD_EVENT_FLAGS(0)),
                            input(VIRTUAL_KEY(0xe8), KEYEVENTF_KEYUP),
                            input(key, KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY),
                        ],
                        size_of::<INPUT>() as _,
                    ) == 3
                    {
                        let _ = PostMessageW(Some(TARGET.get()), TOGGLE, WPARAM(0), LPARAM(0));
                        return LRESULT(1);
                    }
                }
            } else if !down(key) {
                let alone = ![VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN]
                    .into_iter()
                    .any(down);
                WIN.set(alone.then_some(key));
            }
        } else if !up {
            WIN.set(None);
        }
    }
    CallNextHookEx(None, code, wp, lp)
}

#[derive(Clone)]
struct Entry {
    name: String,
    path: PathBuf,
}
impl Entry {
    fn group(&self) -> char {
        self.name
            .trim_start()
            .chars()
            .next()
            .filter(|c| c.is_alphabetic())
            .and_then(|c| c.to_uppercase().next())
            .unwrap_or('#')
    }
}
unsafe fn name(item: &IShellItem, kind: SIGDN) -> Result<String> {
    let ptr = item.GetDisplayName(kind)?;
    let value = ptr.to_string();
    CoTaskMemFree(Some(ptr.0.cast()));
    Ok(value?)
}
unsafe fn catalog() -> Result<Vec<Entry>> {
    let root: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
    let items: IEnumShellItems = root.BindToHandler(None, &BHID_EnumItems)?;
    let mut list = Vec::new();
    loop {
        let mut next = [None];
        items.Next(&mut next, None)?;
        let [Some(item)] = next else { break };
        let Ok(label) = name(&item, SIGDN_NORMALDISPLAY) else {
            continue;
        };
        let Ok(id) = name(&item, SIGDN_PARENTRELATIVEPARSING) else {
            continue;
        };
        if id.is_empty() || id.contains(['\n', '\r']) {
            continue;
        }
        let path = name(&item, SIGDN_FILESYSPATH)
            .ok()
            .map(PathBuf::from)
            .filter(|p| {
                p.extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
            })
            .unwrap_or_else(|| PathBuf::from(format!("shell:AppsFolder\\{id}")));
        list.push(Entry { name: label, path });
    }
    list.sort_by_cached_key(|e| e.name.to_lowercase());
    Ok(list)
}

fn other_layout(s: &str) -> String {
    let en = "qwertyuiop[]asdfghjkl;'zxcvbnm,.\u{60}";
    let ru = "йцукенгшщзхъфывапролджэячсмитьбюё";
    s.chars()
        .map(|ch| {
            en.chars()
                .zip(ru.chars())
                .find_map(|(a, b)| {
                    if ch == a {
                        Some(b)
                    } else if ch == b {
                        Some(a)
                    } else {
                        None
                    }
                })
                .unwrap_or(ch)
        })
        .collect()
}
fn score(label: &str, query: &str) -> Option<u8> {
    let text = label.to_lowercase();
    if text.starts_with(query) {
        Some(0)
    } else if text.contains(query) {
        Some(1)
    } else if text
        .split_whitespace()
        .filter_map(|s| s.chars().next())
        .collect::<String>()
        .starts_with(query)
    {
        Some(2)
    } else {
        None
    }
}
pub(super) fn transform(anchor: [f32; 2], center: f32, size: [f32; 2], t: f32) -> [f32; 4] {
    let sx = 0.06 + 0.94 * t * (0.6 + 0.4 * t);
    let sy = 0.08 + 0.92 * t * (1.14 - 0.14 * t);
    let x = anchor[0] + (center - anchor[0]) * (sx - 0.06) / 0.94;
    let bottom = anchor[1] - 10. * t * t * (3. - 2. * t);
    [x - size[0] * sx * 0.5, bottom - size[1] * sy, sx, sy]
}

type Pixels = (PathBuf, Vec<u32>);
type Request = (Vec<PathBuf>, Sender<Pixels>);

fn icon_worker() -> Sender<Request> {
    let (tx, rx) = mpsc::channel::<Request>();
    std::thread::spawn(move || unsafe {
        if RoInitialize(RO_INIT_MULTITHREADED).is_err() {
            return;
        }
        for (paths, reply) in rx {
            for path in paths {
                let pixels = dock::app_icon(&path, 96);
                if reply.send((path, pixels)).is_err() {
                    break;
                }
            }
        }
        RoUninitialize();
    });
    tx
}

#[derive(Default)]
pub struct Launcher {
    pub h: HWND,
    pub open: bool,
    hook: Option<HHOOK>,
    pins: Vec<PathBuf>,
    apps: Vec<Entry>,
    pending: Option<Receiver<Vec<Entry>>>,
    last_index: Option<Instant>,
    all: bool,
    query: String,
    results: Vec<Entry>,
    rows: Vec<std::ops::Range<usize>>,
    icons: HashMap<PathBuf, (ID2D1Bitmap, D2D_RECT_F, bool)>,
    requests: Option<Sender<Request>>,
    loading: Option<Receiver<Pixels>>,
    selection: Option<usize>,
    pressed: Option<usize>,
    hover: Option<usize>,
    scroll: Spring,
    target: f32,
    first: usize,
    light: f32,
    progress: Spring,
    frame: Option<Frame>,
    ui: Option<Ui>,
    lens: Lens,
    origin: POINT,
    panel: [f32; 4],
    next: u64,
    previous: POINT,
}
impl Drop for Launcher {
    fn drop(&mut self) {
        if let Some(hook) = self.hook.take() {
            unsafe {
                let _ = UnhookWindowsHookEx(hook);
            }
        }
    }
}
impl Launcher {
    pub unsafe fn new(dock: &dock::Dock, preview: bool) -> Result<Self> {
        let mut this = Self::default();
        this.pins = load_config("launcher", 4 * 1024 * 1024, |b| dock::decode(b).ok())?
            .unwrap_or_else(|| {
                let pins: Vec<_> = dock.pins().cloned().collect();
                if !preview {
                    save("launcher", &dock::encode(pins.iter()))
                }
                pins
            });
        this.h = window(w!("qDockLauncher"), false)?;
        TARGET.set(this.h);
        this.configure(preview);
        this.index();
        Ok(this)
    }
    pub unsafe fn configure(&mut self, preview: bool) {
        if !preview && settings::current().launcher_win != 0 {
            if self.hook.is_none() {
                match SetWindowsHookExW(
                    WH_KEYBOARD_LL,
                    Some(keyboard),
                    Some(HINSTANCE(GetModuleHandleW(None).unwrap_or_default().0)),
                    0,
                ) {
                    Ok(h) => self.hook = Some(h),
                    Err(e) => diagnose(&format!("Win: {e}")),
                }
            }
        } else if let Some(h) = self.hook.take() {
            WIN.set(None);
            let _ = UnhookWindowsHookEx(h);
        }
        self.next = 0;
    }
    fn index(&mut self) {
        if self.pending.is_some()
            || self
                .last_index
                .is_some_and(|t| t.elapsed() < Duration::from_secs(30))
        {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.last_index = Some(Instant::now());
        std::thread::spawn(move || unsafe {
            if let Err(e) = RoInitialize(RO_INIT_MULTITHREADED) {
                diagnose(&format!("AppsFolder COM: {e}"));
                return;
            }
            match catalog() {
                Ok(list) => {
                    let _ = tx.send(list);
                }
                Err(e) => diagnose(&format!("AppsFolder: {e}")),
            }
            RoUninitialize();
        });
    }
    pub unsafe fn toggle(&mut self, all: bool) {
        if self.open && !all {
            self.open = false;
            return;
        }
        self.index();
        self.open = true;
        self.all = all || settings::current().launcher_all != 0;
        self.query.clear();
        self.rebuild();
        if IsWindowVisible(self.h).as_bool() {
            let _ = SetForegroundWindow(self.h);
            let _ = SetFocus(Some(self.h));
        }
    }
    fn rebuild(&mut self) {
        self.scroll = Spring::default();
        self.target = 0.;
        self.first = 0;
        self.lens = Lens::default();
        self.pressed = None;
        self.hover = None;
        self.loading = None;
        self.next = 0;
        let q = self.query.to_lowercase();
        let alternate = other_layout(&q);
        let rank =
            |e: &Entry| score(&e.name, &q).or_else(|| score(&e.name, &alternate).map(|s| s + 3));
        let pinned = self.pins.iter().map(|path| {
            self.apps
                .iter()
                .find(|e| e.path == *path)
                .cloned()
                .unwrap_or_else(|| Entry {
                    name: path
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string(),
                    path: path.clone(),
                })
        });
        self.results = if q.is_empty() && !self.all {
            pinned.collect()
        } else {
            let mut list: Vec<_> = self
                .apps
                .iter()
                .filter_map(|e| rank(e).map(|s| (s, e.clone())))
                .collect();
            for entry in pinned {
                if !self.apps.iter().any(|e| e.path == entry.path) {
                    if let Some(s) = rank(&entry) {
                        list.push((s, entry))
                    }
                }
            }
            list.sort_by_key(|(s, _)| *s);
            list.into_iter().map(|(_, e)| e).collect()
        };
        let grouped = self.grouped();
        if grouped {
            self.results.sort_by_cached_key(|e| {
                let letter = e.group();
                let order = if letter == 'Ё' {
                    ('Е', true)
                } else {
                    (letter, false)
                };
                (order, e.name.trim_start().to_lowercase())
            });
        }
        self.rows.clear();
        for (i, e) in self.results.iter().enumerate() {
            if let Some(row) = self.rows.last_mut() {
                if row.len() < COLS && (!grouped || self.results[row.start].group() == e.group()) {
                    row.end += 1;
                    continue;
                }
            }
            self.rows.push(i..i + 1);
        }
        self.selection = (!q.is_empty() && !self.results.is_empty()).then_some(0);
    }
    fn grouped(&self) -> bool {
        self.all && self.query.is_empty()
    }
    fn max_scroll(&self) -> f32 {
        self.rows.len().saturating_sub(ROWS) as f32 * ROW
    }
    fn scroll_by(&mut self, dy: f32) {
        self.target = (self.target + dy).clamp(0., self.max_scroll());
        self.pressed = None;
        self.selection = None;
    }
    fn row_of(&self, i: usize) -> usize {
        self.rows.partition_point(|r| r.end <= i)
    }
    fn gutter(&self) -> f32 {
        if self.grouped() {
            GUTTER
        } else {
            0.
        }
    }
    fn header(&self) -> f32 {
        if !self.query.is_empty() || settings::current().launcher_search != 0 {
            50.
        } else {
            0.
        }
    }
    fn size(&self) -> [f32; 2] {
        let n = self.results.len().clamp(
            if self.header() != 0. || self.results.is_empty() {
                3
            } else {
                1
            },
            COLS * ROWS,
        );
        [
            2. * PAD + self.gutter() + CELL * n.min(COLS) as f32,
            2. * PAD + self.header() + ROW * self.rows.len().clamp(1, ROWS) as f32,
        ]
    }
    fn local(&self, p: POINT) -> [f32; 2] {
        let [x, y, w, h] = self.panel;
        [
            ((p.x - self.origin.x) as f32 - x) / w.max(0.01),
            ((p.y - self.origin.y) as f32 - y) / h.max(0.01),
        ]
    }
    fn hit(&self, p: POINT) -> Option<usize> {
        let [x, y] = self.local(p);
        let [w, h] = self.size();
        if !(PAD..w - PAD).contains(&x) || !(PAD + self.header()..h - PAD).contains(&y) {
            return None;
        }
        let row = self
            .rows
            .get(((y - PAD - self.header() + self.scroll.v) / ROW) as usize)?;
        let dx = x - PAD - self.gutter();
        let i = row.start + (dx / CELL) as usize;
        (dx >= 0. && i < row.end).then_some(i)
    }
    fn select(&mut self, i: usize) {
        if self.results.is_empty() {
            return;
        }
        let i = i.min(self.results.len() - 1);
        let top = self.row_of(i) as f32 * ROW;
        self.target = self.target.clamp(top - (ROWS - 1) as f32 * ROW, top);
        self.pressed = None;
        self.selection = Some(i);
    }
    unsafe fn action(
        &mut self,
        i: usize,
        context: bool,
        p: POINT,
        dock: &mut dock::Dock,
        preview: bool,
    ) {
        let Some(entry) = self.results.get(i) else {
            return;
        };
        let path = entry.path.clone();
        let pin = self.pins.iter().position(|v| *v == path);
        let cmd = if context {
            let mut m = Menu::new();
            m.add(1, "Запустить", MF_STRING);
            m.add(
                2,
                if pin.is_some() {
                    "Открепить от меню"
                } else {
                    "Закрепить в меню"
                },
                MF_STRING,
            );
            if !dock.pins().any(|v| *v == path) {
                m.add(3, "Закрепить в доке", MF_STRING)
            }
            m.show(self.h, p)
        } else {
            1
        };
        match cmd {
            1 => {
                self.open = false;
                dock::launch(self.h, &path)
            }
            2 => {
                if let Some(n) = pin {
                    self.pins.remove(n);
                } else {
                    self.pins.push(path)
                }
                save("launcher", &dock::encode(self.pins.iter()));
                self.rebuild()
            }
            3 => dock.pin_from_menu(path, preview),
            _ => {}
        }
    }
    pub unsafe fn input(&mut self, m: &MSG, dock: &mut dock::Dock, preview: bool) {
        if m.message == TOGGLE {
            self.toggle(false);
            return;
        }
        if !self.open {
            DispatchMessageW(m);
            return;
        }
        let key = VIRTUAL_KEY(m.wParam.0 as _);
        let i = self.selection.unwrap_or_else(|| {
            self.rows
                .get((self.scroll.v / ROW).round() as usize)
                .map_or(0, |r| r.start)
        });
        match m.message {
            WM_KEYDOWN => match key {
                VK_ESCAPE => self.open = false,
                VK_TAB => {
                    self.query.clear();
                    self.all = !self.all;
                    self.rebuild()
                }
                VK_BACK => {
                    self.query.pop();
                    self.rebuild()
                }
                VK_RETURN => self.action(i, false, m.pt, dock, preview),
                VK_APPS => self.action(i, true, m.pt, dock, preview),
                VK_NEXT => self.scroll_by(ROW * ROWS as f32),
                VK_PRIOR => self.scroll_by(-ROW * ROWS as f32),
                VK_UP | VK_DOWN if self.selection.is_some() => {
                    let row = self.row_of(i);
                    let next = row.saturating_add_signed(if key == VK_UP { -1 } else { 1 });
                    if let Some(r) = self.rows.get(next) {
                        self.select((r.start + i - self.rows[row].start).min(r.end - 1))
                    }
                }
                VK_LEFT | VK_UP | VK_RIGHT | VK_DOWN | VK_HOME | VK_END => {
                    let step = match key {
                        VK_LEFT => -1,
                        VK_RIGHT => 1,
                        VK_HOME => -(i as isize),
                        _ => self.results.len() as isize,
                    };
                    self.select(
                        if self.selection.is_none()
                            && matches!(key, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN)
                        {
                            i
                        } else {
                            i.saturating_add_signed(step)
                        },
                    )
                }
                _ => {
                    let _ = TranslateMessage(m);
                }
            },
            WM_CHAR => {
                if let Some(c) = char::from_u32(m.wParam.0 as u32).filter(|c| !c.is_control()) {
                    if self.query.len() < 128 {
                        self.query.push(c);
                        self.rebuild()
                    }
                }
            }
            WM_MOUSEWHEEL => self.scroll_by(-wheel(m.wParam) as f32 * ROW / 120.),
            WM_LBUTTONDOWN => self.pressed = self.hit(m.pt),
            WM_LBUTTONUP | WM_RBUTTONUP => {
                let right = m.message == WM_RBUTTONUP;
                let from = self.pressed.take();
                if let Some(i) = self.hit(m.pt).filter(|&i| right || from == Some(i)) {
                    self.action(i, right, m.pt, dock, preview)
                }
            }
            _ => {
                DispatchMessageW(m);
            }
        }
    }
}

impl Launcher {
    pub unsafe fn draw(
        &mut self,
        g: &Glass,
        dock: &dock::Dock,
        cursor: POINT,
        tick: Tick,
    ) -> Result<bool> {
        if self.open {
            if let Some(rx) = &self.pending {
                match rx.try_recv() {
                    Ok(list) => {
                        self.apps = list;
                        self.pending = None;
                        self.rebuild()
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.pending = None;
                        self.next = 0;
                    }
                    _ => {}
                }
            }
            if IsWindowVisible(self.h).as_bool()
                && (GetForegroundWindow() != self.h
                    || ((down(VK_LBUTTON) || down(VK_RBUTTON))
                        && WindowFromPoint(cursor) != self.h
                        && !dock.on_button(cursor)))
            {
                self.open = false;
            }
        }
        let mut moving = self.progress.popup(self.open, 12.5, tick.dt);
        let t = self.progress.v.min(1.);
        if t <= 0. {
            if IsWindowVisible(self.h).as_bool() {
                let _ = ShowWindow(self.h, SW_HIDE);
                self.frame = None;
                self.loading = None;
                self.icons.clear();
                self.lens = Lens::default();
            }
            return Ok(moving);
        }
        let prefs = settings::current();
        let [w, h] = self.size();
        let width = screen().right as f32;
        let s = scale();
        let anchor = dock.anchor();
        let z = (prefs.launcher_size as f32 / 100.)
            .min((width / s - 44.) / w)
            .min(((anchor.y - bar_height()) as f32 / s - 42.) / h)
            .max(0.1);
        let left = (width / 2. - w * z * s / 2.).min(anchor.x as f32 - 0.03 * w * z * s) - 22. * s;
        let top = anchor.y as f32 - (h * z + 34.) * s;
        let origin = POINT {
            x: left.round() as _,
            y: top.round() as _,
        };
        let ax = (anchor.x - origin.x) as f32 / s;
        let ay = (anchor.y - origin.y) as f32 / s;
        let center = (width / 2. - origin.x as f32) / s;
        let [x, y, sx, sy] = transform([ax, ay], center, [w * z, h * z], t);
        let fresh = origin != self.origin || self.next <= tick.now;
        moving |= self.scroll.update(self.target, 32., tick.dt);
        self.scroll.v = self.scroll.v.clamp(0., self.max_scroll());
        // Keep one spare row on each side so fractional scrolls only move the texture.
        let count = self.rows.len().min(ROWS + 2);
        let first = ((self.scroll.v / ROW) as usize)
            .saturating_sub(1)
            .min(self.rows.len() - count);
        let shifted = first != self.first;
        if shifted {
            self.first = first;
            self.loading = None;
        }
        let offset = self.scroll.v - first as f32 * ROW;
        self.origin = origin;
        self.panel = [x * s, y * s, sx * z * s, sy * z * s];
        let hover = self.hit(cursor);
        if cursor != self.previous {
            self.selection = None;
            self.previous = cursor;
        }
        let dirty = self.hover != hover;
        self.hover = hover;
        let local = self.local(cursor);
        let header = self.header();
        let gutter = self.gutter();
        let rows = &self.rows[first..first + count];
        let start = rows.first().map_or(0, |r| r.start);
        let end = rows.last().map_or(0, |r| r.end);
        let cell = |i: usize| {
            let row = rows.partition_point(|r| r.end <= i);
            [
                PAD + gutter + (i - rows[row].start) as f32 * CELL + CELL * 0.5,
                PAD + header + row as f32 * ROW + 40.,
            ]
        };
        let focus = self
            .selection
            .or(hover)
            .filter(|i| (start..end).contains(i))
            .map(|i| {
                let [x, y] = cell(i);
                [x, y - offset]
            })
            .filter(|[_, y]| *y >= PAD + header && *y < h - PAD && t > 0.95);
        let attraction = focus.map_or(local, |[x, y]| {
            [
                x + (local[0] - x).clamp(-6., 6.),
                y + (local[1] - y).clamp(-6., 6.),
            ]
        });
        moving |= self.lens.update(
            focus,
            if self.selection.is_some() {
                focus.unwrap_or(local)
            } else {
                attraction
            },
            down(VK_LBUTTON),
            tick.dt,
        );
        let received = self.loading.as_ref().and_then(|rx| rx.try_recv().ok());
        if !dirty && !moving && !fresh && received.is_none() {
            return Ok(false);
        }
        let mut repaint = self.next == 0 || shifted;
        if fresh {
            self.next = tick.now + 250
        }
        let mut layout = Layout {
            width: ((center + w * z * 0.5 + 22.) * s).ceil(),
            height: ((ay + 32.) * s).ceil(),
            scale: s,
            bar: 1.,
            open: t,
            calendar: 1.,
            popup_scale: z,
            glass: prefs.style(prefs.launcher_style),
            launcher: [w, h, ax, ay],
            light: self.light,
            motion: [header, count.saturating_sub(ROWS) as f32 * ROW, 0., offset],
            selector: prefs.selector(),
            panel: [x, y, sx * z, sy * z],
            pointer: [(cursor.x - origin.x) as f32, (cursor.y - origin.y) as f32],
            ..Default::default()
        };
        self.lens.write(&mut layout, local[0], local[1]);
        if self.ui.is_none() {
            self.ui = Some(Ui::new()?)
        }
        let ui = self.ui.as_mut().unwrap();
        let entries = &self.results[start..end];
        if self.loading.is_none() {
            self.icons
                .retain(|path, _| entries.iter().any(|e| e.path == *path));
            let paths: Vec<_> = entries
                .iter()
                .filter(|e| !self.icons.contains_key(&e.path))
                .map(|e| e.path.clone())
                .collect();
            let (tx, rx) = mpsc::channel();
            if !paths.is_empty() {
                let _ = self
                    .requests
                    .get_or_insert_with(icon_worker)
                    .send((paths, tx));
            }
            self.loading = Some(rx);
        }
        for (path, pixels) in received
            .into_iter()
            .chain(self.loading.as_ref().unwrap().try_iter())
        {
            let [x, y, size] = icon_crop(&pixels);
            repaint = true;

            let src = D2D_RECT_F {
                left: x * 256.,
                top: y * 256.,
                right: (x + size) * 256.,
                bottom: (y + size) * 256.,
            };
            let bitmap = ui.canvas.CreateBitmap(
                D2D_SIZE_U {
                    width: 256,
                    height: 256,
                },
                Some(pixels.as_ptr().cast()),
                1024,
                &D2D1_BITMAP_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.,
                    dpiY: 96.,
                },
            )?;
            let bytes = std::slice::from_raw_parts(
                pixels.as_ptr().cast(),
                std::mem::size_of_val(pixels.as_slice()),
            );
            self.icons
                .insert(path, (bitmap, src, tray::monochrome(bytes)));
        }
        let frame = g.prepare(&mut self.frame, &mut layout, origin, fresh)?;
        if !repaint && frame.has_content() && layout.light == self.light {
            g.draw(frame, &layout, None)?.present(self.h, origin)?;
            return Ok(moving);
        }
        self.light = layout.light;
        let ink = ink(layout.light);
        g.popup(frame, ui, &layout, |ui| {
            if header != 0. {
                ui.ink(ink, 0.10);
                ui.rounded(PAD, PAD, w - 2. * PAD, 38., 19.);
                ui.ink(ink, 0.8);
                ui.label("\u{e721}", ICON, PAD + 6., PAD + 19., 30., false);
                ui.label(
                    if self.query.is_empty() {
                        "Поиск"
                    } else {
                        &self.query
                    },
                    TITLE,
                    PAD + 40.,
                    PAD + 19.,
                    w - 2. * PAD - 52.,
                    true,
                );
            }
            if entries.is_empty() {
                ui.ink(ink, 0.9);
                let text = if self.pending.is_some() {
                    "Загрузка…"
                } else if self.query.is_empty() {
                    "Tab — все приложения"
                } else {
                    "Ничего не найдено"
                };
                ui.label(text, TITLE, PAD, h / 2. + header / 2., w - 2. * PAD, false);
            }
            if gutter > 0. {
                for (j, r) in rows.iter().enumerate() {
                    let letter = self.results[r.start].group();
                    if r.start == 0 || self.results[r.start - 1].group() != letter {
                        let y = PAD + header + j as f32 * ROW;
                        if r.start > 0 {
                            ui.ink(ink, 0.16);
                            ui.rounded(PAD, y - 1., w - 2. * PAD, 1., 0.5);
                        }
                        ui.ink(ink, 0.87);
                        ui.label(&letter.to_string(), HEADING, PAD, y + 40., gutter, false);
                    }
                }
            }
            for (n, entry) in entries.iter().enumerate() {
                let [cx, cy] = cell(start + n);
                let rect = D2D_RECT_F {
                    left: cx - 26.,
                    top: cy - 26.,
                    right: cx + 26.,
                    bottom: cy + 26.,
                };
                if let Some((bitmap, src, mono)) = self.icons.get(&entry.path) {
                    if *mono {
                        ui.ink(ink, 1.);
                        ui.symbol(bitmap, &rect);
                    } else {
                        ui.canvas.DrawBitmap(
                            bitmap,
                            Some(&rect),
                            1.,
                            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                            Some(src),
                        );
                    }
                } else {
                    ui.ink(ink, 0.65);
                    ui.label(
                        &entry.name.chars().take(1).collect::<String>(),
                        HEADING,
                        cx - 24.,
                        cy,
                        48.,
                        false,
                    );
                }
                ui.ink(ink, 1.);
                let mut label = entry.name.chars().take(12).collect::<String>();
                if label.len() < entry.name.len() {
                    label.push('…')
                }
                ui.label(&label, BODY, cx - 47., cy + 52., 94., false);
            }
        })?;
        let show = !IsWindowVisible(self.h).as_bool();
        g.draw(frame, &layout, None)?.present(self.h, origin)?;
        if show {
            let _ = SetForegroundWindow(self.h);
            let _ = SetFocus(Some(self.h));
        }
        Ok(moving)
    }
}

#[test]
fn popup_grows_from_button_and_finishes_centered() {
    for x in [52., 324., 960.] {
        let start = transform([x, 500.], 960., [624., 312.], 0.);
        let end = transform([x, 500.], 960., [624., 312.], 1.);
        assert!((start[0] + 312. * start[2] - x).abs() < 0.001);
        assert!((end[0] - 648.).abs() < 0.001 && (end[1] - 178.).abs() < 0.001);
    }
}

#[test]
fn search_and_scrolling_leave_pins_intact() {
    let mut m = Launcher::default();
    m.apps = (0..41)
        .map(|i| Entry {
            name: format!("Program {i}"),
            path: PathBuf::from(format!("app{i}.exe")),
        })
        .collect();
    m.apps[0].name = "Visual Studio Code".into();
    m.apps[1].name = "Калькулятор".into();
    m.pins.push(m.apps[1].path.clone());
    m.rebuild();
    assert_eq!(m.header(), 0.);
    assert_eq!(m.results.len(), 1);
    for (q, name) in [
        ("VSC", "Visual Studio Code"),
        ("мшыр", ""),
        ("мшыгфд", "Visual Studio Code"),
        ("каль", "Калькулятор"),
    ] {
        m.query = q.into();
        m.rebuild();
        assert!(m.header() > 0.);
        assert_eq!(m.results.first().map_or("", |e| e.name.as_str()), name);
    }
    m.query.clear();
    m.all = true;
    m.rebuild();
    assert_eq!(m.rows[0], 0..COLS);
    assert_eq!(m.rows.last().unwrap().len(), 1);
    m.panel = [0., 0., 1.5, 1.5];
    m.scroll_by(ROW * 0.75);
    assert_eq!(m.hit(POINT { x: 160, y: 76 }), Some(0));
    m.scroll.v = m.target;
    assert_eq!(m.hit(POINT { x: 160, y: 76 }), Some(COLS));
    m.scroll_by(ROW * 20.);
    assert_eq!(m.target, m.max_scroll());
    m.scroll.v = m.target;
    assert_eq!(m.hit(POINT { x: 160, y: 900 }), Some(40));
    assert_eq!(m.hit(POINT { x: 60, y: 76 }), None);
    assert_eq!(m.hit(POINT { x: 840, y: 900 }), None);
    m.select(COLS * 2);
    assert_eq!(m.target, ROW * 2.);
    m.select(0);
    assert_eq!(m.target, 0.);
    m.select(40);
    assert_eq!(m.target, m.max_scroll());
    m.all = false;
    m.rebuild();
    assert_eq!(m.results[0].name, "Калькулятор");
    assert_eq!((m.scroll.v, m.target), (0., 0.));
    assert_eq!(m.header(), 0.);
}

#[test]
fn groups_start_on_new_rows_and_skip_empty_cells() {
    let mut m = Launcher::default();
    m.all = true;
    m.apps = ["Журнал", "ёж", "Еда", "3D", "alpha", "Atom"]
        .into_iter()
        .map(|s| Entry {
            name: s.into(),
            path: PathBuf::from(s),
        })
        .collect();
    m.rebuild();
    assert_eq!(
        m.rows
            .iter()
            .map(|r| m.results[r.start].group())
            .collect::<String>(),
        "#AЕЁЖ"
    );
    assert_eq!(m.rows[1], 1..3);
    m.panel = [0., 0., 1., 1.];
    assert_eq!(m.hit(POINT { x: 200, y: 60 }), None);
    assert_eq!(m.hit(POINT { x: 200, y: 160 }), Some(2));
    assert_eq!(
        m.hit(POINT {
            x: 105,
            y: 60 + 4 * 104
        }),
        Some(5)
    );
}
#[test]
#[ignore = "requires an interactive Windows installation with apps"]
fn windows_catalog() -> Result<()> {
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
        let apps = catalog()?;
        let resolved = apps
            .iter()
            .filter(|e| {
                SHCreateItemFromParsingName::<_, _, IShellItem>(
                    &HSTRING::from(e.path.as_path()),
                    None,
                )
                .is_ok()
            })
            .count();
        eprintln!("{} apps, {resolved} resolvable", apps.len());
        assert!(resolved > 0 && resolved * 10 >= apps.len() * 9);
        RoUninitialize();
        Ok(())
    }
}

#[test]
#[ignore = "interactive desktop only, sends two Win taps"]
fn desktop_menu() -> Result<()> {
    unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        let g = Glass::new()?;
        let mut dock = dock::Dock::default();
        dock.layout(true);
        let mut menu = Launcher::default();
        menu.h = window(w!("qDockLauncher"), false)?;
        menu.pins.push(PathBuf::from(r"C:\Windows\explorer.exe"));
        TARGET.set(menu.h);
        menu.configure(false);
        assert!(menu.hook.is_some());
        let key = |flags| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_LWIN,
                    dwFlags: flags | KEYEVENTF_EXTENDEDKEY,
                    ..Default::default()
                },
            },
        };
        let mut msg = MSG::default();
        for n in 0..110 {
            if n == 0 || n == 100 {
                assert_eq!(
                    SendInput(
                        &[key(KEYBD_EVENT_FLAGS(0)), key(KEYEVENTF_KEYUP)],
                        size_of::<INPUT>() as _
                    ),
                    2
                );
            }
            if n == 45 {
                PostMessageW(Some(menu.h), WM_KEYDOWN, WPARAM(VK_TAB.0 as _), LPARAM(0))?;
            }
            if n == 75 {
                PostMessageW(Some(menu.h), WM_CHAR, WPARAM('a' as _), LPARAM(0))?;
            }
            if matches!(n, 60 | 85) {
                PostMessageW(
                    Some(menu.h),
                    WM_MOUSEWHEEL,
                    WPARAM((-330i32 << 16) as _),
                    LPARAM(0),
                )?;
            }
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.hwnd == menu.h {
                    menu.input(&msg, &mut dock, true)
                } else {
                    DispatchMessageW(&msg);
                }
            }
            menu.draw(
                &g,
                &dock,
                POINT::default(),
                Tick {
                    now: n * 16,
                    dt: 0.016,
                    idle: false,
                },
            )?;
            if [44, 74, 99, 109].contains(&n) {
                eprintln!(
                    "{n} visible {} focused {} results {} query {}",
                    menu.open,
                    GetForegroundWindow() == menu.h,
                    menu.results.len(),
                    menu.query.len()
                );
                assert_eq!(menu.open, n != 109);
                if matches!(n, 74 | 99) {
                    assert_eq!(menu.target, (2.75 * ROW).min(menu.max_scroll()));
                    assert!((menu.scroll.v - menu.target).abs() < 3.);
                }
                if n == 44 {
                    assert_eq!(menu.results.len(), 1);
                    assert_eq!(menu.header(), 0.);
                }
                if n == 74 {
                    assert!(menu.all && !menu.results.is_empty())
                }
                if n == 99 {
                    assert_eq!(menu.query, "a")
                }
            }
            std::thread::sleep(Duration::from_millis(16));
        }
        DestroyWindow(menu.h)?;
        Ok(())
    }
}
