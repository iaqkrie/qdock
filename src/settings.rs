use super::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::{Dialogs::*, WM_MOUSELEAVE};
mod schema;
pub use schema::{color, Prefs};
use schema::{Kind, Row, PAGES};

const WIDTH: i32 = 744;
const HEIGHT: i32 = 562;
const LEFT: f32 = 424.;
const RIGHT: f32 = 708.;
const TRACK_END: f32 = 630.;
const ROW_START: f32 = 116.;
const GAP: f32 = 48.;
const RESET: usize = 8;
const IMPORT: usize = 9;
const EXPORT: usize = 10;
const ALL: usize = 11;
const CANCEL: usize = 12;
const SAVE: usize = 13;
const NAV: usize = 14;
const ACTIONS: [(f32, f32, f32, &str); 6] = [
    (566., 32., 158., "Сбросить раздел"),
    (16., 477., 156., "Импорт…"),
    (16., 520., 156., "Экспорт…"),
    (208., 520., 152., "Сбросить всё"),
    (476., 520., 104., "Отмена"),
    (590., 520., 134., "Сохранить"),
];
fn nav_y(i: usize) -> f32 {
    86. + i as f32 * 36. + if i >= 6 { 32. } else { 0. }
}
#[derive(Clone, Copy, Default)]
struct Editor {
    window: HWND,
    original: Prefs,
    page: usize,
    focus: usize,
    hot: Option<usize>,
    pressed: Option<usize>,
    keyboard: bool,
}
impl Editor {
    fn rows(self) -> &'static [Row] {
        PAGES[self.page].rows
    }
    fn select(&mut self, page: usize) {
        self.page = page;
        self.focus = 0;
        self.hot = None;
    }
    fn hit(self, x: f32, y: f32) -> Option<usize> {
        for (i, (left, cy, w, _)) in ACTIONS.iter().enumerate() {
            if (*left..=left + w).contains(&x) && (y - cy).abs() <= 17. {
                return Some(RESET + i);
            }
        }
        if (10. ..=178.).contains(&x) {
            return (0..PAGES.len())
                .find(|&i| (y - nav_y(i)).abs() <= 17.)
                .map(|i| NAV + i);
        }
        self.rows().iter().enumerate().find_map(|(i, r)| {
            let range = match r.kind {
                Kind::Range(..) => LEFT - 10. ..=TRACK_END + 10.,
                _ => LEFT..=RIGHT,
            };
            (range.contains(&x) && (y - ROW_START - i as f32 * GAP).abs() <= 18.).then_some(i)
        })
    }
}
thread_local! {
    static PREFS: Cell<Prefs> = Cell::new(Prefs::default());
    static EDITOR: Cell<Editor> = Cell::new(Editor::default());
    static UI: Result<Ui> = unsafe { Ui::new() };
}
pub fn current() -> Prefs {
    PREFS.get()
}
pub fn load() -> Result<()> {
    let prefs = load_config("settings", 65536, |data| {
        Prefs::parse(std::str::from_utf8(data).ok()?)
    })?;
    PREFS.set(prefs.unwrap_or_default());
    Ok(())
}
pub unsafe fn contains(p: POINT) -> bool {
    let h = EDITOR.get().window;
    !h.is_invalid() && WindowFromPoint(p) == h
}
pub unsafe fn show() {
    if let Err(e) = open() {
        alert(&format!("Не удалось открыть настройки\n{e}"));
    }
}
unsafe fn open() -> Result<()> {
    let h = create()?;
    let _ = ShowWindow(h, SW_SHOW);
    let _ = SetForegroundWindow(h);
    Ok(())
}
unsafe fn create() -> Result<HWND> {
    let existing = EDITOR.get().window;
    if !existing.is_invalid() {
        return Ok(existing);
    }
    UI.with(|ui| ui.as_ref().map(|_| ()).map_err(Clone::clone))?;
    let class = w!("qDockPreferences");
    let instance = HINSTANCE(GetModuleHandleW(None)?.0);
    RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(procedure),
        hInstance: instance,
        lpszClassName: class,
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        ..Default::default()
    });
    let style = WS_CAPTION | WS_SYSMENU;
    let ex = WS_EX_TOOLWINDOW;
    let dpi = primary_dpi();
    let s = scale()
        .min((screen().bottom - bar_height() - 48) as f32 / HEIGHT as f32)
        .min((screen().right - 48) as f32 / WIDTH as f32);
    let mut area = rect(
        0,
        0,
        (WIDTH as f32 * s).round() as i32,
        (HEIGHT as f32 * s).round() as i32,
    );
    AdjustWindowRectExForDpi(&mut area, style, false, ex, dpi)?;
    let height = area.bottom - area.top;
    let h = CreateWindowExW(
        ex,
        class,
        w!("Настройки qDock"),
        style,
        (16. * s) as i32,
        ((screen().bottom - height) / 2).max(bar_height() + 4),
        area.right - area.left,
        height,
        None,
        None,
        Some(instance),
        None,
    )?;
    EDITOR.set(Editor {
        window: h,
        original: current(),
        ..Default::default()
    });
    Ok(h)
}

fn set_value(row: &Row, value: i32) {
    let (a, b) = row.kind.bounds();
    let mut prefs = current();
    *(row.value)(&mut prefs) = value.clamp(a as i32, b as i32) as u16;
    PREFS.set(prefs);
}
fn pointer_value(row: &Row, x: f32) {
    let (a, b) = row.kind.bounds();
    let v = match row.kind {
        Kind::Range(..) => a as f32 + ((x - LEFT) * (b - a) as f32 / (TRACK_END - LEFT)).round(),
        _ => ((x - LEFT) * (b + 1) as f32 / (RIGHT - LEFT)).floor(),
    };
    set_value(row, v as i32)
}

fn import(path: &std::path::Path) -> Result<Prefs> {
    use std::io::Read;
    let mut s = String::new();
    std::fs::File::open(path)?
        .take(65537)
        .read_to_string(&mut s)?;
    if s.len() <= 65536 {
        if let Some(p) = Prefs::parse(&s) {
            return Ok(p);
        }
    }
    Err(Error::new(
        E_INVALIDARG,
        "Файл повреждён или формат настроек не поддерживается.",
    ))
}
unsafe fn file_dialog(h: HWND, export: bool) -> Result<()> {
    let mut buf = vec![0u16; 32768];
    if export {
        for (c, v) in buf.iter_mut().zip("qDock.qdock".encode_utf16()) {
            *c = v
        }
    }
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as _,
        hwndOwner: h,
        lpstrFilter: if export {
            w!("Настройки qDock\0*.qdock\0")
        } else {
            w!("Настройки qDock\0*.qdock;*.txt\0")
        },
        lpstrDefExt: w!("qdock"),
        lpstrFile: PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as _,
        Flags: OFN_NOCHANGEDIR
            | OFN_PATHMUSTEXIST
            | OFN_EXPLORER
            | if export {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            },
        ..Default::default()
    };
    let ok = if export {
        GetSaveFileNameW(&mut dialog)
    } else {
        GetOpenFileNameW(&mut dialog)
    };
    if !ok.as_bool() {
        if CommDlgExtendedError().0 != 0 {
            return Err(Error::new(
                E_FAIL,
                "Не удалось открыть диалог выбора файла.",
            ));
        }
        return Ok(());
    }
    let path = dock::path_from(&buf);
    if export {
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("qdock"))
        {
            return Err(Error::new(
                E_INVALIDARG,
                "Выберите расширение .qdock для файла настроек.",
            ));
        }
        write_file(&path, current().encode().as_bytes())?;
    } else {
        PREFS.set(import(&path)?);
    }
    Ok(())
}
unsafe fn action(h: HWND, i: usize) {
    let mut e = EDITOR.get();
    match i {
        RESET => {
            let mut p = current();
            for row in e.rows() {
                *(row.value)(&mut p) = *(row.value)(&mut Prefs::default());
            }
            PREFS.set(p)
        }
        ALL => PREFS.set(Prefs::default()),
        IMPORT | EXPORT => {
            if let Err(err) = file_dialog(h, i == EXPORT) {
                let msg = if i == EXPORT {
                    "Не удалось экспортировать настройки"
                } else {
                    "Не удалось импортировать настройки"
                };
                MessageBoxW(
                    Some(h),
                    &HSTRING::from(format!("{msg}\n{err}")),
                    w!("qDock"),
                    MB_ICONERROR,
                );
            }
        }
        SAVE => {
            if let Err(err) = save_file("settings", current().encode().as_bytes()) {
                diagnose(&format!("Save settings: {err}"));
                alert(&format!("Не удалось сохранить настройки\n{err}"));
                return;
            }
            let _ = DestroyWindow(h);
            return;
        }
        CANCEL => {
            PREFS.set(e.original);
            let _ = DestroyWindow(h);
            return;
        }
        NAV.. => {
            e.select(i - NAV);
            EDITOR.set(e);
        }
        _ => {}
    }
    let _ = InvalidateRect(Some(h), None, false);
}
unsafe extern "system" fn procedure(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let mut e = EDITOR.get();
    let mut area = RECT::default();
    let _ = GetClientRect(h, &mut area);
    let s = area.right.max(1) as f32 / WIDTH as f32;
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            UI.with(|source| {
                if let Ok(ui) = source {
                    if ui.bind_dc(dc, area, s).is_ok() {
                        paint(ui, e);
                        let _ = ui.canvas.EndDraw(None, None);
                    }
                }
            });
            let _ = EndPaint(h, &ps);
            return LRESULT(0);
        }
        WM_DPICHANGED if lp.0 != 0 => {
            let r = *(lp.0 as *const RECT);
            let _ = SetWindowPos(
                h,
                None,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        WM_CLOSE => {
            action(h, CANCEL);
            return LRESULT(0);
        }
        WM_DESTROY => {
            EDITOR.set(Editor::default());
            return LRESULT(0);
        }
        WM_KEYDOWN if e.pressed.is_none() => {
            let key = VIRTUAL_KEY(wp.0 as u16);
            let i = e.focus;
            e.keyboard = true;
            match key {
                VK_ESCAPE => {
                    action(h, CANCEL);
                    return LRESULT(0);
                }
                VK_PRIOR | VK_NEXT => {
                    e.select(
                        (e.page + if key == VK_PRIOR { PAGES.len() - 1 } else { 1 }) % PAGES.len(),
                    );
                }
                VK_TAB | VK_UP | VK_DOWN => {
                    let back = key == VK_UP || (key == VK_TAB && down(VK_SHIFT));
                    let n = NAV + PAGES.len();
                    e.focus = (i + if back { n - 1 } else { 1 }) % n;
                    if (e.rows().len()..RESET).contains(&e.focus) {
                        e.focus = if back { e.rows().len() - 1 } else { RESET };
                    }
                }
                VK_RETURN | VK_SPACE if i >= RESET => {
                    action(h, i);
                    return LRESULT(0);
                }
                VK_RETURN => {
                    action(h, SAVE);
                    return LRESULT(0);
                }
                VK_LEFT | VK_RIGHT | VK_HOME | VK_END | VK_SPACE if i < RESET => {
                    let row = &e.rows()[i];
                    let v = *(row.value)(&mut current()) as i32;
                    let step = if matches!(row.kind, Kind::Range(..)) && !down(VK_SHIFT) {
                        5
                    } else {
                        1
                    };
                    set_value(
                        row,
                        match key {
                            VK_HOME => 0,
                            VK_END => row.kind.bounds().1 as i32,
                            VK_LEFT => v - step,
                            VK_SPACE if v == row.kind.bounds().1 as i32 => 0,
                            _ => v + step,
                        },
                    );
                }
                _ => return DefWindowProcW(h, msg, wp, lp),
            }
        }
        WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_LBUTTONUP => {
            let x = lp.0 as i16 as f32 / s;
            let y = (lp.0 >> 16) as i16 as f32 / s;
            let hot = e.hit(x, y);
            if hot.is_some() {
                SetCursor(LoadCursorW(None, IDC_HAND).ok());
            }
            if msg == WM_MOUSEMOVE && hot == e.hot && e.pressed.is_none() {
                return LRESULT(0);
            }
            let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: h,
                ..Default::default()
            });
            e.hot = hot;
            if msg == WM_LBUTTONDOWN {
                if let Some(i) = hot {
                    SetCapture(h);
                    e.pressed = Some(i);
                    e.focus = i;
                    e.keyboard = false;
                }
            }
            if let Some(i) = e.pressed {
                if i < RESET {
                    pointer_value(&e.rows()[i], x);
                }
                if msg == WM_LBUTTONUP {
                    e.pressed = None;
                    let _ = ReleaseCapture();
                    if i >= RESET && hot == Some(i) {
                        EDITOR.set(e);
                        action(h, i);
                        return LRESULT(0);
                    }
                }
            }
        }
        WM_CAPTURECHANGED => e.pressed = None,
        WM_MOUSELEAVE => e.hot = None,
        _ => return DefWindowProcW(h, msg, wp, lp),
    }
    EDITOR.set(e);
    let _ = InvalidateRect(Some(h), None, false);
    LRESULT(0)
}

unsafe fn paint(ui: &Ui, e: Editor) {
    let blue = [0.046, 0.36, 0.86];
    let text = [0.09, 0.13, 0.21];
    let muted = [0.31, 0.37, 0.46];
    let line = [0.88, 0.90, 0.94];
    let focused = |i| e.keyboard && e.focus == i;
    let hot = |i| e.hot == Some(i) || e.pressed == Some(i);
    ui.color([0.96, 0.97, 0.985], 1.);
    ui.rounded(0., 0., WIDTH as f32 + 2., HEIGHT as f32 + 2., 0.);
    ui.color([0.91, 0.935, 0.97], 1.);
    ui.rounded(0., 0., 188., HEIGHT as f32 + 2., 0.);
    ui.color(blue, 1.);
    ui.rounded(19., 13., 30., 30., 10.);
    ui.ink(1., 1.);
    ui.label("q", HEADING, 19., 26., 30., false);
    ui.color(text, 1.);
    ui.label("qDock", HEADING, 58., 28., 108., true);
    ui.color(muted, 1.);
    ui.label("Элементы", BODY, 21., 58., 140., true);
    ui.label("Оформление", BODY, 21., 301., 140., true);
    for (i, p) in PAGES.iter().enumerate() {
        let y = nav_y(i);
        let selected = e.page == i;
        if selected || hot(NAV + i) || focused(NAV + i) {
            ui.color(
                if focused(NAV + i) { blue } else { [1.; 3] },
                if selected || focused(NAV + i) {
                    1.
                } else {
                    0.6
                },
            );
            ui.rounded(10., y - 16., 168., 32., 10.);
        }
        let fg = if focused(NAV + i) {
            [1.; 3]
        } else if selected {
            blue
        } else {
            text
        };
        ui.color(fg, 1.);
        ui.label(p.icon, ICON, 15., y, 28., false);
        ui.label(p.title, BODY, 47., y, 130., true);
    }
    let page = &PAGES[e.page];
    ui.color(text, 1.);
    ui.label(page.title, HEADING, 211., 32., 340., true);
    ui.color(muted, 1.);
    ui.label(page.hint, BODY, 211., 63., 518., true);
    let height = page.rows.len() as f32 * GAP;
    ui.color(line, 1.);
    ui.rounded(207., 91., 518., height + 2., 17.);
    ui.ink(1., 1.);
    ui.rounded(208., 92., 516., height, 16.);
    let mut prefs = current();
    for (i, r) in page.rows.iter().enumerate() {
        let y = ROW_START + i as f32 * GAP;
        let v = *(r.value)(&mut prefs);
        if i > 0 {
            ui.color(line, 1.);
            ui.rounded(224., y - 24., 484., 1., 0.);
        }
        ui.color(text, 1.);
        ui.label(r.title, BODY, 224., y, 190., true);
        if focused(i) {
            ui.color(blue, 1.);
            ui.rounded(412., y - 21., 306., 42., 13.);
            ui.ink(1., 1.);
            ui.rounded(414., y - 19., 302., 38., 11.);
        }
        match r.kind {
            Kind::Range(min, max, unit) => {
                let x = LEFT + (TRACK_END - LEFT) * (v - min) as f32 / (max - min) as f32;
                ui.color(line, 1.);
                ui.rounded(LEFT, y - 2.5, TRACK_END - LEFT, 5., 2.5);
                ui.color(blue, 1.);
                ui.rounded(LEFT, y - 2.5, x - LEFT, 5., 2.5);
                if hot(i) {
                    ui.color(blue, 0.12);
                    ui.dot(x, y, 13.);
                }
                ui.color(blue, 1.);
                ui.dot(x, y, if hot(i) { 9. } else { 8. });
                ui.ink(1., 1.);
                ui.dot(x, y, 4.5);
                ui.color(if hot(i) { blue } else { muted }, 1.);
                ui.label(&format!("{v} {unit}"), BODY, 642., y, 70., false);
            }
            Kind::Choice(items) => {
                let w = (RIGHT - LEFT) / items.len() as f32;
                ui.color(line, if hot(i) { 1. } else { 0.72 });
                ui.rounded(LEFT, y - 16., RIGHT - LEFT, 32., 10.);
                ui.color(blue, 1.);
                ui.rounded(LEFT + w * v as f32 + 2., y - 14., w - 4., 28., 8.);
                for (j, caption) in items.iter().enumerate() {
                    ui.color(if j == v as usize { [1.; 3] } else { text }, 1.);
                    ui.label(caption, BODY, LEFT + w * j as f32, y, w, false);
                }
            }
            Kind::Color => {
                let n = r.kind.bounds().1 + 1;
                for j in 0..n {
                    let x = LEFT + (j as f32 + 0.5) * (RIGHT - LEFT) / n as f32;
                    ui.color(color(j), 1.);
                    ui.dot(x, y, if hot(i) { 13. } else { 12. });
                    if j == v {
                        ui.ink(1., 1.);
                        ui.label("\u{e73e}", ICON, x - 12., y, 24., false);
                    }
                }
            }
        }
    }
    let changed = prefs != e.original;
    ui.color(if changed { blue } else { muted }, 1.);
    ui.dot(218., 493., 3.);
    ui.label(
        if changed {
            "Предпросмотр  ·  Изменения ещё не сохранены"
        } else {
            "Изменения видны сразу"
        },
        BODY,
        230.,
        493.,
        475.,
        true,
    );
    ui.color(line, 1.);
    ui.rounded(16., 445., 156., 1., 0.);
    for (j, (x, y, w, label)) in ACTIONS.into_iter().enumerate() {
        let i = RESET + j;
        if focused(i) {
            ui.color(text, 1.);
            ui.rounded(x - 2., y - 19., w + 4., 38., 12.);
        }
        ui.color(
            if i == SAVE {
                blue
            } else if hot(i) {
                line
            } else {
                [1.; 3]
            },
            1.,
        );
        ui.rounded(x, y - 17., w, 34., 10.);
        if e.pressed == Some(i) || hot(i) && i == SAVE {
            ui.ink(0., if e.pressed == Some(i) { 0.14 } else { 0.06 });
            ui.rounded(x, y - 17., w, 34., 10.);
        }
        ui.color(
            if i == SAVE {
                [1.; 3]
            } else if i == RESET {
                blue
            } else {
                text
            },
            1.,
        );
        ui.label(label, TITLE, x, y, w, false);
    }
}

#[test]
fn export_and_import_keep_the_preview_separate() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("qdock-test-{}", std::process::id()));
    std::fs::create_dir(&dir)?;
    let path = dir.join("Профиль.qdock");
    let prefs = Prefs {
        dock_style: 1,
        calendar_style: 0,
        calendar_size: 125,
        clear_blur: 22,
        ..Prefs::default()
    };
    write_file(&path, Prefs::default().encode().as_bytes())?;
    write_file(&path, prefs.encode().as_bytes())?;
    assert_eq!(import(&path)?, prefs);
    write_file(&path, b"qdock=1\nzoom=1000")?;
    assert!(import(&path).is_err());
    assert_eq!(current(), Prefs::default());
    std::fs::remove_file(path)?;
    std::fs::remove_dir(dir)?;
    Ok(())
}
#[test]
fn lens_follows_configured_attraction() {
    for (attraction, expected) in [(0, 40.), (50, 43.), (100, 46.)] {
        PREFS.set(Prefs {
            attraction,
            ..Default::default()
        });
        let mut lens = Lens::default();
        lens.update(Some([40., 40.]), [50., 40.], false, 0.01);
        assert_eq!(lens.body[0].v, expected);
    }
    PREFS.set(Prefs::default());
}
#[test]
fn config_round_trip_and_migration() {
    let old =
        Prefs::parse("bar_text=2\npopup_text=1\nzoom=0\nblur=100\nspeed=2\nshadow=30").unwrap();
    assert_eq!(
        (old.tray_text, old.calendar_text, old.center_text),
        (1, 1, 1)
    );
    assert_eq!(old.clear_shadow, 30);
    let legacy = "popup_text=1\nshadow=30";
    let explicit = "tray_text=2\ncenter_text=0\ncalendar_text=2\nclear_shadow=80";
    let mixed = Prefs::parse(&format!("{explicit}\n{legacy}")).unwrap();
    assert_eq!(mixed.clear_shadow, 80);
    assert_eq!(
        (mixed.tray_text, mixed.center_text, mixed.calendar_text),
        (2, 0, 2)
    );
    assert_eq!(Prefs::parse(&format!("{legacy}\n{explicit}")), Some(mixed));
    assert_eq!(Prefs::parse(&old.encode()), Some(old));
    let v1 = old
        .encode()
        .replace("qdock=2", "qdock=1")
        .lines()
        .filter(|s| !s.starts_with("launcher_"))
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(Prefs::parse(&v1), Some(old));
    assert!(Prefs::parse(&v1.replace("qdock=1", "qdock=2")).is_none());
    let mut p = Prefs::default();
    for row in PAGES.iter().flat_map(|page| page.rows) {
        let (min, max) = row.kind.bounds();
        assert!((min..=max).contains((row.value)(&mut p)));
        *(row.value)(&mut p) = max;
    }
    assert_eq!(Prefs::parse(&p.encode()), Some(p));
    for text in [
        "",
        "bar_text=3",
        "clock_size=8",
        "blur=101",
        "speed=2\nspeed=0",
        "qdock=1\nspeed=0",
        "qdock=2",
        "extra=3",
    ] {
        assert!(Prefs::parse(text).is_none());
    }
}

#[test]
fn editor_hit_testing_and_limits() {
    let mut e = Editor::default();
    for (page, p) in PAGES.iter().enumerate() {
        assert_eq!(e.hit(70., nav_y(page)), Some(NAV + page));
        e.select(page);
        assert!(p.rows.len() <= RESET);
        for (i, r) in p.rows.iter().enumerate() {
            assert_eq!(e.hit(LEFT, ROW_START + i as f32 * GAP), Some(i));
            pointer_value(r, LEFT - 6.);
            assert_eq!(*(r.value)(&mut current()), r.kind.bounds().0);
            pointer_value(r, RIGHT + 6.);
            assert_eq!(*(r.value)(&mut current()), r.kind.bounds().1);
        }
    }
    for (j, (x, y, w, _)) in ACTIONS.iter().enumerate() {
        assert_eq!(e.hit(x + w / 2., *y), Some(RESET + j));
    }
    PREFS.set(Prefs::default());
}
#[test]
fn keyboard_preview_reset_and_cancel() -> Result<()> {
    unsafe {
        let h = create()?;
        assert_eq!(create()?, h);
        let key =
            |k: VIRTUAL_KEY| SendMessageW(h, WM_KEYDOWN, Some(WPARAM(k.0 as _)), Some(LPARAM(0)));
        key(VK_RIGHT);
        assert_eq!(current().dock_style, 1);
        key(VK_NEXT);
        key(VK_TAB);
        key(VK_END);
        assert_eq!(current().bar_text, 2);
        action(h, RESET);
        assert_eq!(current().bar_text, 0);
        assert_eq!(current().dock_style, 1);
        key(VK_ESCAPE);
        assert!(EDITOR.get().window.is_invalid());
        assert_eq!(current(), Prefs::default());
        Ok(())
    }
}
