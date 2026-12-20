use super::*;
use std::collections::HashMap;
use windows::Win32::{
    Graphics::{
        Direct2D::{Common::*, *},
        Imaging::*,
    },
    System::{Com::*, Registry::*, Variant::*},
    UI::Shell::*,
};
const PAGE: usize = 24;
struct Icon {
    bitmap: ID2D1Bitmap,
    monochrome: bool,
}

// WIC returns premultiplied BGRA. Only recolour neutral silhouettes, never coloured logos.
pub(super) fn monochrome(pixels: &[u8]) -> bool {
    let mut darkest = 255;
    let mut brightest = 0;
    for &[b, g, r, a] in pixels.as_chunks::<4>().0 {
        if a < 64 {
            continue;
        }
        if r.max(g).max(b) - r.min(g).min(b) > 12 {
            return false;
        }
        let value = u32::from(g) * 255 / u32::from(a);
        darkest = darkest.min(value);
        brightest = brightest.max(value);
    }
    darkest <= brightest && (darkest > 190 || brightest < 65)
}

#[test]
fn white_symbols_keep_their_alpha_and_coloured_icons_keep_their_palette() {
    assert!(monochrome(&[
        0, 0, 0, 0, 100, 100, 100, 100, 255, 255, 255, 255
    ]));
    assert!(monochrome(&[0, 0, 0, 255]));
    assert!(!monochrome(&[255, 255, 255, 255, 25, 90, 240, 255]));
    assert!(!monochrome(&[0, 0, 0, 255, 255, 255, 255, 255]));
}
struct Entry {
    label: String,
    key: u32,
    legacy: u32,
    button: IUIAutomationElement,
    bounds: RECT,
    image: Option<Icon>,
    score: (i32, u64),
}
#[derive(Default)]
pub struct Tray {
    api: Option<IUIAutomation>,
    arrow: Option<IUIAutomationElement>,
    taskbar: HWND,
    taskbar_pid: u32,
    next_check: u64,
    entries: Vec<Entry>,
    primary: usize,
    pins: Vec<u32>,
    pub open: bool,
    pub pressed: Option<usize>,
    pub progress: Spring,
    page: usize,
    wheel_delta: i32,
    hover: Option<usize>,
    since: u64,
    clipped: HWND,
    deadline: u64,
    loading: bool,
    retry: u64,
    native: bool,
    pub lens: Lens,
    rows_height: Spring,
}
fn hash(s: &str) -> u32 {
    s.encode_utf16()
        .fold(2166136261, |a, b| (a ^ b as u32).wrapping_mul(16777619))
}
fn legacy(s: &str) -> u32 {
    let end = ["—", "\r", "\n", " -", " v"]
        .iter()
        .filter_map(|suf| s.find(suf))
        .min()
        .unwrap_or(s.len());
    hash(&s[..end])
}
#[test]
fn matches_existing_tray_pins() {
    assert_eq!(legacy("App v1.2"), hash("App"));
    assert_eq!(legacy("Чат - новое сообщение"), hash("Чат"));
    assert_eq!(legacy("App—通知"), hash("App"));
}
unsafe fn invoke(el: Option<&IUIAutomationElement>) -> bool {
    el.is_some_and(|e| {
        e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
            .and_then(|p| p.Invoke())
            .is_ok()
    })
}
unsafe fn elements(
    api: &IUIAutomation,
    h: HWND,
    prop: UIA_PROPERTY_ID,
    name: &str,
) -> Result<Vec<IUIAutomationElement>> {
    let root = api.ElementFromHandle(h)?;
    let filter = api.CreatePropertyCondition(prop, &VARIANT::from(name))?;
    let nodes = root.FindAll(TreeScope_Descendants, &filter)?;
    Ok((0..nodes.Length()?)
        .filter_map(|i| nodes.GetElement(i).ok())
        .collect())
}
unsafe fn clip(host: HWND, on: bool) -> bool {
    let guard = find(GUARD);
    let mut result = 0;
    !guard.is_invalid()
        && SendMessageTimeoutW(
            guard,
            CLIP,
            WPARAM(on as _),
            LPARAM(host.0 as _),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            500,
            Some(&mut result),
        )
        .0 != 0
        && result != 0
}
fn parse_pins(data: &[u8]) -> Option<Vec<u32>> {
    let mut pins = Vec::new();
    for v in std::str::from_utf8(data).ok()?.split_whitespace() {
        let key = u32::from_str_radix(v, 16).ok()?;
        if pins.len() >= 8 || pins.contains(&key) {
            return None;
        }
        pins.push(key);
    }
    Some(pins)
}
#[test]
fn validate_tray_pins_before_applying() {
    assert_eq!(parse_pins(b"01\nff"), Some(vec![1, 255]));
    for invalid in [b"01\n!".as_slice(), b"AA aa", b"1 2 3 4 5 6 7 8 9", b"\xff"] {
        assert!(parse_pins(invalid).is_none());
    }
}
impl Tray {
    pub unsafe fn init(&mut self, ui: &Ui) -> Result<()> {
        self.pins = load_config("tray", 65536, parse_pins)?.unwrap_or_default();
        self.refresh(ui, false);
        if !self.pins.is_empty() {
            self.retry = 2000
        }
        Ok(())
    }
    pub fn pins(&self) -> usize {
        self.pins.len()
    }
    fn toggle(&mut self, key: u32) {
        if let Some(i) = self.pins.iter().position(|k| *k == key) {
            self.pins.remove(i);
        } else if self.pins.len() < 8 {
            self.pins.push(key)
        } else {
            return;
        }
        save(
            "tray",
            self.pins
                .iter()
                .map(|key| format!("{key:08x}\n"))
                .collect::<String>()
                .as_bytes(),
        );
    }
    unsafe fn read(&mut self, ui: &Ui, h: HWND, reset: bool) {
        let Some(api) = &self.api else { return };
        let Ok(items) = elements(api, h, UIA_AutomationIdPropertyId, "NotifyItemIcon") else {
            return;
        };
        if !reset {
            self.entries.truncate(self.primary);
        }
        if reset {
            self.entries.clear();
            self.page = 0;
            self.pressed = None;
            self.hover = None;
        }
        let start = self.entries.len();
        for button in items {
            let text = button.CurrentName().unwrap_or_default().to_string();
            let label = text
                .lines()
                .next()
                .filter(|s| !s.is_empty())
                .unwrap_or("Значок")
                .to_owned();
            let mut key = legacy(&label);
            while self.entries.iter().any(|e| e.legacy == key) {
                key = key.wrapping_add(1)
            }
            let bounds = button.CurrentBoundingRectangle().unwrap_or_default();
            self.entries.push(Entry {
                label,
                key,
                legacy: key,
                bounds,
                button,
                image: None,
                score: (0, 0),
            });
        }
        if reset {
            self.primary = self.entries.len()
        }
        images(ui, &mut self.entries[start..]);
        for i in start..self.entries.len() {
            let mut key = self.entries[i].key;
            if self.entries[..i].iter().any(|e| e.key == key) {
                key = self.entries[i].legacy
            }
            while self.entries[..i].iter().any(|e| e.key == key) {
                key = key.wrapping_add(1)
            }
            self.entries[i].key = key;
            if let Some(pin) = self.pins.iter_mut().find(|k| **k == self.entries[i].legacy) {
                *pin = key
            }
        }
    }
    unsafe fn refresh(&mut self, ui: &Ui, overflow: bool) {
        if !self.clipped.is_invalid() {
            return;
        }
        let taskbar = find(TASKBAR);
        let pid = owner(taskbar);
        if self.taskbar != taskbar || self.taskbar_pid != pid {
            self.taskbar = taskbar;
            self.taskbar_pid = pid;
            self.arrow = None;
            self.entries.clear();
            self.primary = 0;
            self.page = 0;
            self.hover = None;
            self.pressed = None;
            self.native = false;
        }
        if taskbar.is_invalid() || pid == 0 {
            return;
        }
        if self.api.is_none() {
            self.api = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok();
        }
        let max_width = 36. * scale();
        let arrow = self
            .api
            .as_ref()
            // Explorer's XAML button class varies between builds.
            .and_then(|api| {
                elements(api, taskbar, UIA_AutomationIdPropertyId, "SystemTrayIcon").ok()
            })
            .and_then(|list| {
                list.into_iter()
                    .filter(|b| {
                        b.CurrentBoundingRectangle().is_ok_and(|r| {
                            r.right >= r.left && (r.right - r.left) as f32 <= max_width
                        }) && b
                            .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                            .is_ok()
                    })
                    .min_by_key(|b| {
                        !b.CurrentClassName()
                            .is_ok_and(|s| s == "SystemTray.NormalButton")
                    })
            });
        // Explorer can stop exposing the chevron after its taskbar is hidden.
        if arrow.is_some() {
            self.arrow = arrow;
        }

        let host = find(OVERFLOW);
        if overflow
            && !host.is_invalid()
            && !IsWindowVisible(host).as_bool()
            && self.arrow.is_some()
            && clip(host, true)
        {
            self.clipped = host;
            if invoke(self.arrow.as_ref()) {
                self.loading = true;
                self.deadline = 0;
                self.native = false;
                return;
            } else {
                self.arrow = None;
                self.finish()
            }
        }
        self.read(ui, self.taskbar, true);
    }
    pub unsafe fn finish(&mut self) {
        if !self.clipped.is_invalid() {
            clip(self.clipped, false);
        }
        self.clipped = HWND::default();
        self.loading = false;
    }
    pub unsafe fn close(&mut self) {
        if self.native && IsWindowVisible(find(OVERFLOW)).as_bool() {
            invoke(self.arrow.as_ref());
        }
        self.finish()
    }
    pub unsafe fn tick(&mut self, ui: &Ui, now: u64) {
        if now >= self.next_check {
            self.next_check = now + 500;
            let taskbar = find(TASKBAR);
            if self.taskbar != taskbar || self.taskbar_pid != owner(taskbar) {
                self.finish();
                self.refresh(ui, false);
                self.retry = now + 2000;
            }
        }
        if self.retry > 0
            && (now >= self.retry || (self.arrow.is_some() && !find(GUARD).is_invalid()))
        {
            self.retry = 0;
            self.refresh(ui, true)
        }
        if self.clipped.is_invalid() {
            return;
        }
        if self.deadline == 0 {
            self.deadline = now + 240
        }
        if self.loading && now >= self.deadline {
            self.loading = false;
            self.read(ui, self.taskbar, true);
            if self.clipped == find(OVERFLOW) && IsWindowVisible(self.clipped).as_bool() {
                self.read(ui, self.clipped, false);
                if IsWindowVisible(self.clipped).as_bool() {
                    invoke(self.arrow.as_ref());
                }
                self.deadline = now + 400;
            } else {
                self.finish()
            }
        } else if !self.loading
            && (now >= self.deadline || !IsWindowVisible(self.clipped).as_bool())
        {
            self.finish()
        }
    }
    pub unsafe fn arrow(&mut self, ui: &Ui, h: HWND, p: POINT, right: bool) {
        if right {
            let mut menu = Menu::new();
            for (i, e) in self.entries.iter().enumerate() {
                menu.add(
                    i + 1,
                    &e.label,
                    if self.pins.contains(&e.key) {
                        MF_CHECKED
                    } else if self.pins.len() >= 8 {
                        MF_GRAYED
                    } else {
                        MF_STRING
                    },
                )
            }
            let n = self.entries.len() + 1;
            for (i, &k) in self.pins.iter().enumerate() {
                if !self.entries.iter().any(|e| e.key == k) {
                    menu.add(n + i, "Открепить недоступный значок", MF_CHECKED)
                }
            }
            let refresh = n + self.pins.len();
            menu.add(refresh, "Обновить значки", MF_STRING);
            let id = menu.show(h, p);
            if id == refresh {
                self.refresh(ui, true)
            } else if id >= n {
                self.toggle(self.pins[id - n])
            } else if id > 0 {
                self.toggle(self.entries[id - 1].key)
            }
        } else if down(VK_CONTROL) {
            self.open = false;
            if invoke(self.arrow.as_ref()) {
                self.native = !self.native
            } else {
                hardware::settings("ms-settings:taskbar")
            }
        } else {
            self.open = !self.open;
            if self.open {
                self.refresh(ui, true)
            }
        }
    }
    pub fn pinned(&self, i: usize) -> Option<usize> {
        let key = *self.pins.get(i)?;
        self.entries.iter().position(|e| e.key == key)
    }
    pub unsafe fn deliver(&mut self, ui: &Ui, index: Option<usize>, right: bool) {
        let Some(e) = index.and_then(|i| self.entries.get(i)) else {
            self.refresh(ui, true);
            return;
        };
        if down(VK_SHIFT) {
            self.toggle(e.key);
            return;
        }
        let ok = if right {
            e.button
                .cast::<IUIAutomationElement3>()
                .and_then(|b| b.ShowContextMenu())
                .is_ok()
        } else {
            self.open = false;
            invoke(Some(&e.button))
        };
        if !ok {
            self.refresh(ui, true)
        }
    }
    fn content_height(&self) -> f32 {
        24. + 40.
            * self
                .entries
                .len()
                .saturating_sub(self.page * PAGE)
                .clamp(1, PAGE)
                .div_ceil(6) as f32
    }
    pub fn height(&self) -> f32 {
        if self.rows_height.v == 0. {
            self.content_height()
        } else {
            self.rows_height.v
        }
    }
    pub fn cell(&self, x: f32, y: f32) -> Option<usize> {
        if !self.open
            || self.progress.v < 0.94
            || !(12. ..252.).contains(&x)
            || y < 12.
            || y >= self.height() - 12.
        {
            return None;
        }
        let i = self.page * PAGE + (x - 12.) as usize / 40 + (y - 12.) as usize / 40 * 6;
        (i < self.entries.len()).then_some(i)
    }
    pub fn scroll(&mut self, delta: i32) {
        let pages = self.entries.len().div_ceil(PAGE);
        if pages > 1 && self.pressed.is_none() {
            let steps = wheel_steps(&mut self.wheel_delta, delta);
            if steps == 0 {
                return;
            }
            self.page = (self.page as i32 - steps).rem_euclid(pages as i32) as _;
            self.hover = None
        }
    }
    pub fn animate(&mut self, x: f32, y: f32, dt: f32, now: u64, ready: bool) -> bool {
        let hover = self.cell(x, y);
        if hover != self.hover {
            self.hover = hover;
            self.since = now
        }
        let mut moving = self.progress.popup(self.open && ready, 14., dt);
        let height = self.content_height();
        if self.progress.v < 0.05 {
            self.rows_height = Spring::at(height)
        }
        moving |= self.rows_height.update(height, 33., dt);
        let center = hover.map(|i| {
            [
                32. + 40. * (i % 6) as f32,
                32. + 40. * (i % PAGE / 6) as f32,
            ]
        });
        moving
            | self.lens.update(
                center,
                [x, y],
                self.pressed.is_some() && self.pressed == hover,
                dt,
            )
    }
    unsafe fn icon(&self, ui: &Ui, i: Option<usize>, x: f32, y: f32, r: f32) {
        let entry = i.and_then(|i| self.entries.get(i));
        if let Some(img) = entry.and_then(|e| e.image.as_ref()) {
            let rect = D2D_RECT_F {
                left: x - r,
                top: y - r,
                right: x + r,
                bottom: y + r,
            };
            if img.monochrome {
                ui.symbol(&img.bitmap, &rect)
            } else {
                ui.canvas.DrawBitmap(
                    &img.bitmap,
                    Some(&rect),
                    1.,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                )
            }
        } else {
            let c = entry.and_then(|e| e.label.chars().next()).unwrap_or('·');
            ui.label(&c.to_string(), BODY, x - r, y, 2. * r, false)
        }
    }
    pub unsafe fn draw(&self, ui: &Ui, p: &Layout) {
        let size = settings::current().bar_icon;
        ui.label(
            if self.open { "\u{e70e}" } else { "\u{e70d}" },
            icon_font(size),
            p.anchor - 12.,
            14.,
            24.,
            false,
        );
        for i in 0..self.pins.len() {
            self.icon(
                ui,
                self.pinned(i),
                p.anchor - 26. * (i + 1) as f32,
                14.,
                size as f32 * 8. / 17.,
            )
        }
    }
    pub unsafe fn draw_popup(&self, ui: &Ui, now: u64, ink: f32) {
        let prefs = settings::current();
        ui.ink(ink, 1.);
        for (i, e) in self
            .entries
            .iter()
            .enumerate()
            .skip(self.page * PAGE)
            .take(PAGE)
        {
            let x = 32. + 40. * (i % 6) as f32;
            let y = 32. + 40. * (i % PAGE / 6) as f32;
            self.icon(ui, Some(i), x, y, prefs.tray_icon as f32 * 0.5);
            if self.pins.contains(&e.key) {
                ui.dot(x, y + 14., 1.5)
            }
        }
        if self.entries.is_empty() {
            ui.label(
                if self.loading {
                    "Загрузка…"
                } else {
                    "Нет значков"
                },
                BODY,
                12.,
                32.,
                240.,
                false,
            )
        }
        if prefs.tips == 1 && now >= self.since + prefs.tip_delay as u64 && self.pressed.is_none() {
            if let Some(e) = self.hover.and_then(|i| self.entries.get(i)) {
                // Reserve the last 40 texture rows for the tooltip, below all icons.
                let y = 205.;
                let w = (24. + 8.5 * e.label.chars().count() as f32).min(264.);
                ui.ink(0.075, 0.87);
                ui.rounded(132. - w / 2., y - 13., w, 26., 13.);
                ui.ink(1., 1.);
                ui.label(&e.label, BODY, 132. - w / 2., y, w, false);
            }
        }
    }
}

struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}
impl Key {
    unsafe fn open(parent: HKEY, path: PCWSTR) -> Option<Self> {
        let mut key = HKEY::default();
        RegOpenKeyExW(parent, path, None, KEY_READ, &mut key)
            .ok()
            .ok()
            .map(|_| Self(key))
    }
    unsafe fn bytes(&self, name: PCWSTR, kind: REG_ROUTINE_FLAGS, max: u32) -> Option<Vec<u8>> {
        let mut n = 0;
        RegGetValueW(self.0, None, name, kind, None, None, Some(&mut n))
            .ok()
            .ok()?;
        if n == 0 || n > max {
            return None;
        }
        let mut buf = vec![0; n as _];
        RegGetValueW(
            self.0,
            None,
            name,
            kind,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut n),
        )
        .ok()
        .ok()?;
        buf.truncate(n as _);
        Some(buf)
    }
    unsafe fn text(&self, name: PCWSTR) -> String {
        let mut buf = [0u16; 1024];
        let mut bytes = 2048;
        if RegGetValueW(
            self.0,
            None,
            name,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
        .is_err()
        {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..buf.iter().position(|&x| x == 0).unwrap_or(buf.len())])
    }
    unsafe fn decode(&self, ui: &Ui, factory: &IWICImagingFactory) -> Result<Icon> {
        let bytes = self
            .bytes(w!("IconSnapshot"), RRF_RT_REG_BINARY, 1024 * 1024)
            .ok_or_else(|| Error::from(E_FAIL))?;
        if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err(E_FAIL.into());
        }
        let stream = factory.CreateStream()?;
        stream.InitializeFromMemory(&bytes)?;
        let decoder = factory.CreateDecoderFromStream(
            &stream,
            std::ptr::null(),
            WICDecodeMetadataCacheOnDemand,
        )?;
        let frame = decoder.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h)?;
        if !(1..=512).contains(&w) || !(1..=512).contains(&h) {
            return Err(E_FAIL.into());
        }
        let convert = factory.CreateFormatConverter()?;
        convert.Initialize(
            &frame,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.,
            WICBitmapPaletteTypeCustom,
        )?;
        let mut pixels = vec![0; (w * h * 4) as usize];
        let monochrome = convert
            .CopyPixels(std::ptr::null(), w * 4, &mut pixels)
            .is_ok()
            && monochrome(&pixels);
        Ok(Icon {
            bitmap: ui.canvas.CreateBitmapFromWicBitmap(&convert, None)?,
            monochrome,
        })
    }
    unsafe fn locate(&self, exe: &str, owners: &HashMap<String, Vec<HWND>>) -> Option<POINT> {
        let mut id = NOTIFYICONIDENTIFIER {
            cbSize: size_of::<NOTIFYICONIDENTIFIER>() as _,
            ..Default::default()
        };
        let guid = self
            .bytes(w!("IconGuid"), RRF_RT_REG_BINARY, 16)
            .filter(|v| v.len() == 16)
            .map(|v| v.as_ptr().cast::<GUID>().read_unaligned())
            .or_else(|| {
                let text = self.text(w!("IconGuid"));
                if text.is_empty() {
                    None
                } else {
                    CLSIDFromString(&HSTRING::from(text)).ok()
                }
            });
        let r = if let Some(g) = guid.filter(|g| *g != GUID::zeroed()) {
            id.guidItem = g;
            Shell_NotifyIconGetRect(&id).ok()?
        } else {
            id.uID = u32::from_le_bytes(
                self.bytes(w!("UID"), RRF_RT_REG_DWORD, 4)?
                    .try_into()
                    .ok()?,
            );
            owners.get(exe)?.iter().find_map(|&h| {
                id.hWnd = h;
                Shell_NotifyIconGetRect(&id)
                    .ok()
                    .filter(|r| r.right > r.left && r.bottom > r.top)
            })?
        };
        (r.right > r.left && r.bottom > r.top).then_some(POINT {
            x: (r.left + r.right) / 2,
            y: (r.top + r.bottom) / 2,
        })
    }
}
unsafe extern "system" fn collect(h: HWND, p: LPARAM) -> BOOL {
    let list = &mut *(p.0 as *mut Vec<HWND>);
    list.push(h);
    TRUE
}
unsafe fn owners() -> HashMap<String, Vec<HWND>> {
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    let mut names = HashMap::new();
    if let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
        let mut proc = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as _,
            ..Default::default()
        };
        if Process32FirstW(snapshot, &mut proc).is_ok() {
            loop {
                let n = proc
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(proc.szExeFile.len());
                names.insert(
                    proc.th32ProcessID,
                    String::from_utf16_lossy(&proc.szExeFile[..n]).to_lowercase(),
                );
                if Process32NextW(snapshot, &mut proc).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
    }
    let mut handles = Vec::<HWND>::new();
    let _ = EnumWindows(Some(collect), LPARAM(&mut handles as *mut _ as _));
    let mut last = None;
    while let Ok(h) = FindWindowExW(Some(HWND_MESSAGE), last, None, None) {
        handles.push(h);
        last = Some(h)
    }
    let mut groups = HashMap::<String, Vec<HWND>>::new();
    for h in handles {
        if let Some(name) = names.get(&owner(h)) {
            groups.entry(name.clone()).or_default().push(h)
        }
    }
    groups
}
fn score(a: &str, b: &str) -> i32 {
    let prefix = |x: &str, y: &str| {
        x.len() >= 3
            && y.strip_prefix(x)
                .and_then(|s| s.chars().next())
                .is_some_and(|c| !c.is_alphanumeric())
    };
    if b.is_empty() {
        0
    } else if a == b {
        100
    } else if prefix(b, a) {
        65
    } else if prefix(a, b) {
        60
    } else {
        0
    }
}
unsafe fn images(ui: &Ui, entries: &mut [Entry]) {
    if entries.is_empty() {
        return;
    }
    let Some(root) = Key::open(HKEY_CURRENT_USER, w!("Control Panel\\NotifyIconSettings")) else {
        return;
    };
    let Ok(factory) = CoCreateInstance::<_, IWICImagingFactory>(
        &CLSID_WICImagingFactory,
        None,
        CLSCTX_INPROC_SERVER,
    ) else {
        return;
    };
    let owners = owners();
    let labels: Vec<_> = entries.iter().map(|e| e.label.to_lowercase()).collect();
    for i in 0..4096 {
        let mut name = [0u16; 128];
        let mut len = 128;
        let mut date = FILETIME::default();
        let status = RegEnumKeyExW(
            root.0,
            i,
            Some(PWSTR(name.as_mut_ptr())),
            &mut len,
            None,
            None,
            None,
            Some(&mut date),
        );
        if status == ERROR_NO_MORE_ITEMS {
            break;
        }
        if status.is_err() {
            continue;
        }
        let Some(k) = Key::open(root.0, PCWSTR(name.as_ptr())) else {
            continue;
        };
        let text = k
            .text(w!("InitialTooltip"))
            .lines()
            .next()
            .unwrap_or("")
            .to_lowercase();
        let path = k.text(w!("ExecutablePath")).to_lowercase();
        let file = path.rsplit('\\').next().unwrap_or("");
        let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
        let pos = k.locate(file, &owners);
        for (e, label) in entries.iter_mut().zip(&labels) {
            let s = if let Some(pt) = pos {
                if !(e.bounds.left..e.bounds.right).contains(&pt.x)
                    || !(e.bounds.top..e.bounds.bottom).contains(&pt.y)
                {
                    continue;
                }
                200
            } else {
                score(label, &text).max(score(label, stem) - 10)
            };
            let rank = (
                s,
                (date.dwHighDateTime as u64) << 32 | date.dwLowDateTime as u64,
            );
            if s > 0 && rank > e.score {
                if let Ok(img) = k.decode(ui, &factory) {
                    e.image = Some(img);
                    e.score = rank;
                    e.key = if s == 200 {
                        hash(&String::from_utf16_lossy(&name[..len as usize]))
                    } else {
                        e.legacy
                    };
                }
            }
        }
    }
}
