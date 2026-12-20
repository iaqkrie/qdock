use super::*;
use hardware::{settings, Hardware};
use tray::Tray;
use windows::Win32::System::SystemInformation::GetLocalTime;
const CLOCK: usize = 100;
const TRACK: f32 = 180.;
const MID: f32 = BAR as f32 / 2.;
const CARD: f32 = BAR as f32 + 8.;
#[derive(Clone, Copy, Default)]
pub struct Hit {
    pub hwnd: HWND,
    s: f32,
    width: f32,
    battery: bool,
    pins: usize,
    controls: bool,
    calendar: bool,
    tray: bool,
    height: f32,
    panel: [f32; 4],
}
impl Hit {
    fn button(self) -> f32 {
        self.width - 24.
    }
    fn anchor(self) -> f32 {
        self.button() - if self.battery { 176. } else { 136. }
    }
    fn left(self, z: f32) -> f32 {
        (self.anchor() - 132. * z)
            .min(self.width - 10. - 264. * z)
            .max(10.)
    }
    fn clock_radius(self) -> f32 {
        let prefs = settings::current();
        (if prefs.clock_seconds == 1 { 40. } else { 30. })
            + (prefs.clock_size as f32 - 14.).max(0.) * 2.
    }
    fn indicator(self, x: f32, y: f32) -> usize {
        if !(0. ..BAR as f32).contains(&y) {
            return 0;
        }
        if (x - self.width * 0.5).abs() <= self.clock_radius() + 2. {
            return CLOCK;
        }
        let d = self.button() - x;
        if (-20. ..20.).contains(&d) {
            return 1;
        }
        if (20. ..49.).contains(&d) {
            return 2;
        }
        if (49. ..79.).contains(&d) {
            return 3;
        }
        if (79. ..119.).contains(&d) {
            return 4;
        }
        if self.battery && (119. ..159.).contains(&d) {
            return 5;
        }
        let index = ((self.anchor() - x + 13.) / 26.).floor() as i32;
        if (0..=self.pins as i32).contains(&index) {
            6 + index as usize
        } else {
            0
        }
    }
    fn highlight(self, id: usize) -> (f32, f32) {
        let b = self.button();
        match id {
            CLOCK => (self.width * 0.5, self.clock_radius()),
            1 => (b, 17.),
            2 => (b - 34., 13.),
            3 => (b - 64., 13.),
            4 => (b - 99., 19.),
            5 => (b - 139., 19.),
            6..=14 => (self.anchor() - (id - 6) as f32 * 26., 12.),
            _ => (0., 0.),
        }
    }
    // The mask, optics and input all use this same transform.
    fn transform(self, tray: bool, t: f32, z: f32) -> [f32; 4] {
        let (origin, left) = if tray {
            (self.anchor(), self.left(z))
        } else if self.calendar {
            (self.width * 0.5, self.width * 0.5 - 160. * z)
        } else {
            (self.button(), self.width - 10. - 320. * z)
        };
        // The droplet extends down first, then spreads out and detaches.
        let sx = 0.07 + 0.93 * t * (0.60 + 0.40 * t);
        let sy = 0.045 + 0.955 * t * (1.14 - 0.14 * t);
        [
            origin + (left - origin) * sx,
            BAR as f32 + (CARD - BAR as f32) * t * t * (3. - 2. * t),
            sx * z,
            sy * z,
        ]
    }
    fn local(self, x: f32, y: f32) -> (f32, f32) {
        let [left, top, sx, sy] = self.panel;
        ((x - left) / sx.max(0.01), (y - top) / sy.max(0.01))
    }
    fn in_tray(self, x: f32, y: f32) -> bool {
        let (x, y) = self.local(x, y);
        self.tray && (0. ..264.).contains(&x) && (0. ..self.height).contains(&y)
    }
    fn in_card(self, x: f32, y: f32) -> bool {
        let (x, y) = self.local(x, y);
        self.controls
            && if self.calendar {
                (0. ..320.).contains(&x) && (0. ..324.).contains(&y)
            } else {
                island(x, y).is_some()
            }
    }
    pub fn accept(self, x: f32, y: f32) -> bool {
        let (x, y) = (x / self.s, y / self.s);
        self.indicator(x, y) > 0 || self.in_card(x, y) || self.in_tray(x, y)
    }
}
#[test]
fn scaled_popups_match_input_at_different_dpi() {
    for z in [0.85, 1., 1.25] {
        for s in [1., 1.25, 1.5, 1.75, 2.] {
            let mut h = Hit {
                width: 1280.,
                s,
                height: 184.,
                tray: true,
                ..Default::default()
            };
            h.panel = h.transform(true, 1., z);
            assert!(h.accept((h.left(z) + 244. * z) * s, (CARD + 164. * z) * s));
            assert!(!h.accept((h.left(z) - 1.) * s, (CARD + 164. * z) * s));
            h.tray = false;
            h.controls = true;
            h.panel = h.transform(false, 1., z);
            let x = (h.width - 10. - 160. * z) * s;
            assert!(h.accept(x, (CARD + 117. * z) * s));
            assert!(!h.accept(x, (CARD + 85. * z) * s));
            h.calendar = true;
            h.panel = h.transform(false, 1., z);
            assert!(h.accept(h.width * s / 2., (CARD + 316. * z) * s));
            assert!(!h.accept(h.width * s / 2., (CARD + 325. * z) * s));
        }
    }
}
#[test]
fn fixed_strip() {
    for s in [1., 1.25, 1.5, 1.75, 2.] {
        let h = Hit {
            s,
            width: 1920. / s,
            pins: 3,
            ..Default::default()
        };
        assert!(h.accept(h.button() * s, 28. * s - 1.));
        assert!(!h.accept(h.button() * s, 28. * s));
        assert_eq!(h.indicator(h.width * 0.5, 14.), CLOCK);
        let mut calendar = Hit {
            calendar: true,
            controls: true,
            ..h
        };
        calendar.panel = calendar.transform(false, 1., 1.);
        assert_eq!(calendar.local(h.width * 0.5, CARD), (160., 0.));
        assert!(calendar.accept(960., (CARD + 93.) * s));
        assert_eq!(h.indicator(h.anchor() - 26., 14.), 7);
        assert_eq!(h.indicator(h.anchor(), 14.), 6);
        assert_eq!(h.indicator(h.button() - 34., 14.), 2);
    }
}
#[test]
fn panel_motion_keeps_input_aligned_and_settles() {
    for tray in [false, true] {
        let mut h = Hit {
            width: 1536.,
            ..Default::default()
        };
        let mut progress = Spring::default();
        let rate = if tray { 14. } else { 12.5 };
        let mut peak = 0f32;
        for i in 0..100 {
            progress.popup(i < 48, rate, 0.01);
            peak = peak.max(progress.v);
            h.panel = h.transform(tray, progress.v, if tray { 1.25 } else { 0.85 });
            let [x, y, sx, sy] = h.panel;
            assert!(y >= BAR as f32 && sx > 0. && sy > 0.);
            let (a, b) = h.local(x + 112. * sx, y + 32. * sy);
            assert!((a - 112.).abs() < 0.002 && (b - 32.).abs() < 0.002);
        }
        assert!((1.01..1.04).contains(&peak));
        assert_eq!(progress.v, 0.);
        assert_eq!(progress.speed, 0.);
    }
}
fn island(x: f32, y: f32) -> Option<usize> {
    ISLANDS.iter().position(|&[cx, cy, w, h]| {
        let r = 32_f32.min(h);
        let dx = ((x - cx).abs() - w + r).max(0.);
        let dy = ((y - cy).abs() - h + r).max(0.);
        dx * dx + dy * dy <= r * r
    })
}
fn control(x: f32, y: f32) -> usize {
    match island(x, y) {
        Some(0) => {
            if x < 117. {
                1
            } else {
                2
            }
        }
        Some(1) => 10,
        Some(2) => {
            if y < 139. {
                3
            } else if y < 183. {
                4
            } else {
                5
            }
        }
        Some(3) if y < 280. => 6,
        Some(3) => (0..3)
            .find(|i| (x - 160. - (*i as f32 - 1.) * 62.).abs() <= 25.)
            .map_or(0, |i| 7 + i),
        _ => 0,
    }
}
#[test]
fn glass_gaps_are_transparent_to_clicks() {
    for (x, y, key) in [
        (31., 40., 1),
        (141., 40., 2),
        (252., 40., 0),
        (288., 40., 10),
        (160., 85., 0),
        (158., 117., 3),
        (158., 161., 4),
        (274., 205., 5),
        (160., 237., 0),
        (160., 262., 6),
        (98., 298., 7),
        (160., 298., 8),
        (222., 298., 9),
    ] {
        assert_eq!(control(x, y), key);
    }
}
pub struct Bar {
    ui: Ui,
    hw: Hardware,
    tray: Tray,
    frame: Option<Frame>,
    p: Layout,
    requested: usize,
    calendar: Option<calendar::Calendar>,
    clock_hot: Spring,
    strip: [Contrast; 4],
    strip_ink: [f32; 4],
    highlight: (f32, f32),
    hover: Spring,
    progress: Spring,
    matte: Spring,
    hot: Spring,
    level: Spring,
    brightness: Spring,
    mic: Spring,
    radio: [Spring; 2],
    grip: [Spring; 3],
    trail: [Spring; 3],
    feedback: [Spring; 10],
    pressed: usize,
    drag: bool,
    start: f32,
    grab_offset: f32,
    switch: Option<f32>,
    target: f32,
    last_down: bool,
    pub(super) next: u64,
    previous: POINT,
}
impl Bar {
    pub unsafe fn new() -> Result<Self> {
        Ok(Self {
            ui: Ui::new()?,
            hw: Hardware::default(),
            tray: Tray::default(),
            frame: None,
            p: Layout {
                bar: 1.,
                track_width: TRACK,
                ..Default::default()
            },
            requested: 0,
            calendar: None,
            clock_hot: Spring::default(),
            strip: Default::default(),
            strip_ink: [1.; 4],
            highlight: (0., 0.),
            hover: Spring::default(),
            progress: Spring::default(),
            matte: Spring::default(),
            hot: Spring::default(),
            level: Spring::default(),
            brightness: Spring::default(),
            mic: Spring::default(),
            radio: Default::default(),
            grip: Default::default(),
            trail: Default::default(),
            feedback: Default::default(),
            pressed: 0,
            drag: false,
            start: 0.,
            grab_offset: 0.,
            switch: None,
            target: 0.,
            last_down: false,
            next: 0,
            previous: POINT::default(),
        })
    }
    pub unsafe fn init(&mut self) -> Result<()> {
        self.tray.init(&self.ui)?;
        self.hw.start();
        Ok(())
    }
    pub unsafe fn close(&mut self) {
        self.tray.close()
    }
    pub fn interactive(&self) -> bool {
        self.requested != 0 || self.tray.open || self.drag
    }
    pub fn cancel(&mut self) {
        self.drag = false;
        self.switch = None;
        self.pressed = 0;
        self.tray.pressed = None
    }
    pub unsafe fn hide(&mut self, h: HWND) {
        self.requested = 0;
        self.tray.open = false;
        self.progress = Spring::default();
        self.tray.progress = Spring::default();
        self.tray.finish();
        self.cancel();
        self.next = 0;
        if GetCapture() == h {
            let _ = ReleaseCapture();
        }
        if IsWindowVisible(h).as_bool() {
            let _ = ShowWindow(h, SW_HIDE);
        }
    }
    unsafe fn drag(&mut self, x: f32) {
        let value = ((x - self.grab_offset - 158.) / TRACK + 0.5).clamp(0., 1.);
        match self.pressed {
            3 if (value - self.hw.volume).abs() > f32::EPSILON => self.hw.set_volume(value),
            4 => {
                self.target = value;
                self.hw.set_bright(value)
            }
            5 if self.switch.is_some() || (x - self.start).abs() > 4. => {
                self.switch = Some(((x - self.grab_offset - 262.) / 24.).clamp(0., 1.))
            }
            _ => {}
        }
    }
    unsafe fn click(&mut self, h: HWND, p: POINT, x: f32, y: f32) {
        let action = self.pressed;
        let drag = self.drag;
        let switch = self.switch;
        self.cancel();
        if GetCapture() == h {
            let _ = ReleaseCapture();
        }
        if !drag && action != control(x, y) {
            return;
        }
        let uri = match action {
            1 | 2 => {
                let i = action - 1;
                if (self.start - (31. + 110. * i as f32)).abs() <= 24. && self.hw.toggle(i) {
                    return;
                }
                if i == 0 {
                    "ms-availablenetworks:"
                } else {
                    "ms-settings:bluetooth"
                }
            }
            3 if !drag => {
                self.hw.mute(false);
                return;
            }
            4 if !drag => "ms-settings:display",
            5 => {
                if let Some(on) = self.hw.mic {
                    if switch.is_none_or(|v| (v > 0.5) != on) {
                        self.hw.mute(true)
                    }
                    return;
                }
                "ms-settings:sound"
            }
            6 => {
                self.hw.choose(h, p);
                return;
            }
            7..=9 => {
                // WM_APPCOMMAND media IDs for previous, play/pause and next.
                let cmd = [12, 14, 11][action - 7];
                let _ = PostMessageW(
                    Some(h),
                    WM_APPCOMMAND,
                    WPARAM(h.0 as _),
                    LPARAM((cmd as isize) << 16),
                );
                return;
            }
            10 => "ms-settings:",
            _ => return,
        };
        self.requested = 0;
        settings(uri)
    }
    pub unsafe fn input(&mut self, h: HWND, msg: u32, wp: WPARAM, p: POINT) {
        let hit = HIT.get();
        let (x, y) = (p.x as f32 / hit.s, p.y as f32 / hit.s);
        let id = hit.indicator(x, y);
        let right = msg == WM_RBUTTONUP;
        let (lx, ly) = hit.local(x, y);
        let index = self.tray.cell(lx, ly);
        if msg == WM_MOUSEMOVE {
            if self.drag {
                self.drag(lx)
            }
            return;
        }
        self.next = 0;
        match msg {
            WM_MOUSEWHEEL if hit.in_card(x, y) && hit.calendar => {
                if let Some(date) = &mut self.calendar {
                    date.scroll(wheel(wp))
                }
            }
            WM_MOUSEWHEEL if hit.in_tray(x, y) => self.tray.scroll(wheel(wp)),
            WM_MOUSEWHEEL if id == 2 => self
                .hw
                .set_volume(self.hw.volume + 0.02 * wheel(wp) as f32 / 120.),
            WM_LBUTTONDOWN | WM_RBUTTONUP if hit.in_tray(x, y) => {
                if index.is_some() {
                    if right {
                        self.tray.deliver(&self.ui, index, true)
                    } else {
                        self.tray.pressed = index;
                        SetCapture(h);
                    }
                }
            }
            WM_LBUTTONDOWN | WM_RBUTTONUP if id > 0 => {
                if id != 1 && id != CLOCK {
                    self.requested = 0
                }
                match id {
                    1 | CLOCK if !right => {
                        self.tray.open = false;
                        self.requested = if self.requested == id { 0 } else { id };
                        self.hw.refresh = 0;
                    }
                    CLOCK | 1 => {}
                    2 if right => self.hw.choose(h, p),
                    2 => self.hw.mute(false),
                    3 => settings("ms-availablenetworks:"),
                    4 if right => settings("ms-settings:regionlanguage"),
                    4 => {
                        let fg = GetForegroundWindow();
                        if !fg.is_invalid() && fg != h {
                            let _ = PostMessageW(
                                Some(fg),
                                WM_INPUTLANGCHANGEREQUEST,
                                WPARAM(INPUTLANGCHANGE_FORWARD as _),
                                LPARAM(0),
                            );
                        }
                    }
                    5 => settings("ms-settings:batterysaver"),
                    6 => self.tray.arrow(&self.ui, h, p, right),
                    7.. => self.tray.deliver(&self.ui, self.tray.pinned(id - 7), right),
                    _ => {}
                }
            }
            WM_LBUTTONDOWN if hit.in_card(x, y) && self.progress.v >= 0.95 => {
                if let Some(date) = &mut self.calendar {
                    date.click(lx, ly);
                    return;
                }
                let x = lx;
                self.pressed = control(lx, ly);
                self.start = x;
                if self.pressed > 0 {
                    self.feedback[self.pressed - 1].speed = -64.;
                    self.drag = match self.pressed {
                        3 => x > 48. && self.hw.output.is_some(),
                        4 => self.hw.bright() >= 0,
                        5 => x >= 242. && self.hw.mic.is_some(),
                        _ => false,
                    };
                    SetCapture(h);
                    if self.drag || self.pressed == 5 {
                        self.grip[self.pressed - 3].speed = 38.;
                    }
                    if self.drag {
                        let center = match self.pressed {
                            3 => 158. + (self.hw.volume - 0.5) * TRACK,
                            4 => {
                                self.target = self.hw.bright() as f32 / 100.;
                                158. + (self.target - 0.5) * TRACK
                            }
                            _ => 262. + 24. * flag(self.hw.mic == Some(true)),
                        };
                        self.grab_offset = x - center;
                        if self.grab_offset.abs() > 14. {
                            self.grab_offset = 0.;
                            self.drag(x)
                        }
                    }
                }
            }
            WM_LBUTTONUP if self.tray.pressed.is_some() => {
                let pressed = self.tray.pressed.take();
                let _ = ReleaseCapture();
                if pressed == index {
                    self.tray.deliver(&self.ui, index, false)
                }
            }
            WM_LBUTTONUP => self.click(h, p, lx, ly),
            _ => {}
        }
    }
    fn animate(&mut self, x: f32, y: f32, dt: f32) -> bool {
        let hw = &self.hw;
        let p = &mut self.p;
        let mut moving = false;
        let hover = control(x, y);
        for (i, b) in self.feedback.iter_mut().enumerate() {
            let target = if self.pressed == i + 1 {
                -1.
            } else {
                flag(hover == i + 1)
            };
            moving |= b.elastic(target, 32., dt);
            p.buttons[i] = b.v * settings::current().button_motion as f32 / 65.;
        }
        let bright = hw.bright();
        moving |= self
            .level
            .update(hw.volume, if self.drag { 85. } else { 35. }, dt);
        moving |= self.brightness.update(
            if self.drag && self.pressed == 4 {
                self.target
            } else {
                bright.max(0) as f32 / 100.
            },
            75.,
            dt,
        );
        moving |= self
            .mic
            .elastic(self.switch.unwrap_or(flag(hw.mic == Some(true))), 31., dt);
        for i in 0..2 {
            moving |= self.radio[i].elastic(flag(hw.on[i] == Some(true)), 24., dt);
            moving |= self.grip[i].elastic(
                if self.drag && self.pressed == 3 + i {
                    1.
                } else if hover == 3 + i && (x - 158.).abs() < TRACK / 2. + 15. {
                    0.18
                } else {
                    0.
                },
                25.,
                dt,
            );
        }
        moving |= self.grip[2].elastic(
            if self.pressed == 5 {
                1.
            } else if hover == 5 && x > 240. {
                0.18
            } else {
                0.
            },
            25.,
            dt,
        );
        p.mic = self.mic.v;
        p.sound = self.level.v;
        p.brightness = if bright < 0 { -1. } else { self.brightness.v };
        p.sound_drag = self.grip[0].v;
        p.brightness_drag = self.grip[1].v;
        p.mic_press = self.grip[2].v;
        // A trailing edge keeps moving for a moment when the pointer stops or reverses.
        for (lag, (value, range, stretch)) in self.trail.iter_mut().zip([
            (self.level.v, TRACK, &mut p.sound_stretch),
            (self.brightness.v, TRACK, &mut p.brightness_stretch),
            (self.mic.v, 32., &mut p.mic_motion),
        ]) {
            moving |= lag.elastic(value, 24., dt);
            *stretch = ((value - lag.v) * range / 22.).tanh()
                * settings::current().thumb_motion as f32
                / 60.;
        }
        p.wifi = self.radio[0].v;
        p.bluetooth = self.radio[1].v;
        p.muted = flag(hw.muted);
        p.mic_ok = flag(hw.mic.is_some());
        p.audio_ok = flag(hw.output.is_some());
        moving
    }
    pub unsafe fn draw(
        &mut self,
        h: HWND,
        g: &Glass,
        cursor: POINT,
        Tick { now, dt, idle }: Tick,
        matte: Option<bool>,
    ) -> Result<bool> {
        let initial = matte.is_none();
        if !initial {
            self.tray.tick(&self.ui, now);
            self.hw.update(now, self.drag)
        }
        let s = scale();
        let width = screen().right as f32;
        // Keep the outgoing panel's anchor until it has flowed back into the bar.
        if self.progress.v < 0.025 && self.calendar.is_some() != (self.requested == CLOCK) {
            self.progress = Spring::default();
            self.calendar = (self.requested == CLOCK).then(calendar::Calendar::new);
        }
        let current = if self.calendar.is_some() { CLOCK } else { 1 };
        let mut hit = Hit {
            hwnd: h,
            s,
            width: width / s,
            battery: self.hw.battery.is_some(),
            pins: self.tray.pins(),
            calendar: self.calendar.is_some(),
            controls: self.requested == current && self.progress.v > 0.92,
            panel: self.p.panel,
            tray: self.tray.open && self.tray.progress.v > 0.92,
            height: self.tray.height(),
        };
        let (x, y) = (cursor.x as f32 / s, cursor.y as f32 / s);
        let pressed = down(VK_LBUTTON) || down(VK_RBUTTON);
        let outside = pressed && !self.last_down && !settings::contains(cursor);
        self.last_down = pressed;
        if !self.drag
            && (down(VK_ESCAPE)
                || (outside && !hit.in_card(x, y) && hit.indicator(x, y) != self.requested))
        {
            self.requested = 0
        }
        if down(VK_ESCAPE) || (outside && !hit.in_tray(x, y) && hit.indicator(x, y) != 6) {
            self.tray.open = false
        }
        let mut moving = self.matte.update(flag(matte.unwrap_or_default()), 26., dt);
        let id = hit.indicator(x, y);
        if id != 0 {
            let target = hit.highlight(id);
            if target != self.highlight {
                self.highlight = target;
                self.hover = Spring::at(0.35);
            }
        }
        moving |= self.hover.elastic(
            if id == 0 {
                0.
            } else if pressed {
                0.65
            } else {
                1.
            },
            38.,
            dt,
        );
        moving |= self.hot.update(flag(self.requested == 1), 35., dt);
        moving |= self
            .clock_hot
            .update(flag(self.requested == CLOCK), 35., dt);
        moving |= self.progress.popup(
            self.requested == current && self.tray.progress.v < 0.08,
            12.5,
            dt,
        );
        let (lx, ly) = hit.local(x, y);
        moving |= self.tray.animate(lx, ly, dt, now, self.progress.v < 0.08);
        if self.progress.v > 0. {
            if let Some(cal) = &mut self.calendar {
                moving |= cal.animate(lx, ly, hit.controls, pressed, dt);
            } else {
                moving |= self.animate(lx, ly, dt)
            }
        }
        let light = cursor != self.previous
            && cursor.y.min(self.previous.y) < (420. * s) as i32
            && (self.requested != 0
                || self.tray.open
                || cursor.y.min(self.previous.y) < (45. * s) as i32);
        self.previous = cursor;
        let fresh = initial
            || now >= self.next
            || !MOVING.get().is_invalid()
            || self.p.width != width
            || self.p.scale != s
            || (!initial && !IsWindowVisible(h).as_bool());
        if !fresh && !moving && !light {
            return Ok(false);
        }
        let time = GetLocalTime();
        if fresh {
            self.next = now
                + if self.requested != 0 || self.tray.open {
                    66
                } else if idle {
                    500.min(1000 - u64::from(time.wMilliseconds))
                } else {
                    250
                }
        }
        let p = &mut self.p;
        p.width = width;
        p.scale = s;
        let prefs = settings::current();
        p.matte = self.matte.v * (prefs.contact as f32 / 75.);
        p.appearance = prefs.appearance(self.matte.v);
        p.strip = prefs.style(prefs.bar_style);
        p.selector = prefs.selector();
        p.accent = settings::color(prefs.center_accent);
        p.mic_color = settings::color(prefs.mic_accent);
        p.clock_radius = hit.clock_radius();
        p.hot = self.hot.v;
        p.clock_hot = self.clock_hot.v;
        let tray = self.tray.progress.v > self.progress.v;
        p.open = if tray { 0. } else { self.progress.v };
        p.tray = if tray { self.tray.progress.v } else { 0. };
        p.calendar = flag(hit.calendar && !tray && p.open > 0.);
        let (style, size) = if tray {
            (prefs.tray_style, prefs.tray_size)
        } else if hit.calendar {
            (prefs.calendar_style, prefs.calendar_size)
        } else {
            (prefs.center_style, prefs.center_size)
        };
        let z = (size as f32 / 100.)
            .min((hit.width - 20.) / 320.)
            .min((screen().bottom as f32 / s - 64.) / 324.)
            .max(0.1);
        p.popup_scale = z;
        p.glass = prefs.style(style);
        p.panel = hit.transform(tray, p.open.max(p.tray), z);
        hit.panel = p.panel;
        hit.height = self.tray.height();
        hit.controls = self.requested == current && p.open > 0.92;
        hit.tray = self.tray.open && p.tray > 0.92;
        HIT.set(hit);
        let (lx, ly) = hit.local(x, y);
        if tray {
            self.tray.lens.write(p, lx, ly);
        } else if let Some(cal) = &self.calendar {
            cal.lens.write(p, lx, ly);
        } else {
            p.lens = [0.; 4];
        }
        p.pointer = [cursor.x as f32, cursor.y as f32];
        if (tray && prefs.tray_lens == 0) || (hit.calendar && prefs.calendar_lens == 0) {
            p.lens = [0.; 4];
        }
        p.center = hit.left(z) + 132. * z;
        p.anchor = hit.anchor();
        p.tray_height = hit.height;
        p.height = if p.tray > 0. {
            ((56. + 224. * z) * s).ceil()
        } else if p.open > 0. {
            ((64. + 324. * z) * s).ceil()
        } else {
            bar_height() as f32
        };
        let frame = g.prepare(&mut self.frame, p, POINT::default(), fresh)?;
        let b = hit.button();
        if fresh {
            // Use the desktop before cursor highlights and the animated clock backdrop.
            let first = b - if hit.battery { 156. } else { 115. };
            let pinned = hit.anchor() - 26. * hit.pins as f32;
            let groups = [
                (19., 10.),
                (
                    hit.width / 2. - p.clock_radius + 9.,
                    2. * (p.clock_radius - 9.),
                ),
                (first, b + 10. - first),
                (pinned - 9., hit.anchor() - pinned + 18.),
            ];
            let gain = 1. - 0.235 * p.matte;
            for (i, (x, w)) in groups.into_iter().enumerate() {
                self.strip_ink[i] = ink(self.strip[i].sample(
                    &mut frame.dib,
                    s,
                    [x, 6., w, 16.],
                    settings::Prefs::ink(prefs.bar_text),
                    gain,
                ));
            }
        }
        let ui = &mut self.ui;
        if p.open > 0. || p.tray > 0. {
            g.popup(frame, ui, p, |ui| {
                if p.tray > 0. {
                    self.tray.draw_popup(ui, now, ink(p.light))
                } else if let Some(date) = &self.calendar {
                    date.draw(ui, ink(p.light))
                } else {
                    controls(ui, &self.hw, p)
                }
            })?;
        }
        let d = g.draw(frame, p, None)?;
        ui.begin(d, s)?;
        let k = self.hover.v;
        if k > 0. {
            let (cx, w) = self.highlight;
            let ink = if tone(d, s, cx - w, 4., w * 2., 20.) > 145. {
                0.
            } else {
                1.
            };
            let w = w * (0.78 + 0.22 * k);
            let r = 8. + 3. * k;
            ui.ink(ink, k * 0.19 * prefs.hover as f32 / 50.);
            ui.rounded(cx - w, MID - r, 2. * w, 2. * r, r);
        }
        let [status, clock, system, tray_ink] = self.strip_ink;
        ui.ink(status, 1.);
        if prefs.status_dot == 1 {
            ui.dot(24., MID, 4.);
        }
        ui.ink(clock, 1.);
        ui.label(
            &if prefs.clock_seconds == 1 {
                format!("{:02}:{:02}:{:02}", time.wHour, time.wMinute, time.wSecond)
            } else {
                format!("{:02}:{:02}", time.wHour, time.wMinute)
            },
            text_font(prefs.clock_size),
            hit.width / 2. - 48.,
            MID,
            96.,
            false,
        );
        ui.ink(system, 1.);
        for sign in [-1., 1.] {
            let row = MID + sign * 3.8;
            ui.rounded(b - 8., row - 0.85, 16., 1.7, 0.85);
            ui.dot(b - sign * 3.2, row, 2.65)
        }
        let hw = &self.hw;

        ui.label(
            if hw.output.is_none() || hw.muted || hw.volume < 0.01 {
                "\u{e74f}"
            } else if hw.volume < 0.5 {
                "\u{e994}"
            } else {
                "\u{e767}"
            },
            icon_font(prefs.bar_icon),
            b - 47.,
            MID,
            26.,
            false,
        );

        ui.label(
            if hw.wireless { "\u{e701}" } else { "\u{e839}" },
            icon_font(prefs.bar_icon),
            b - 77.,
            MID,
            26.,
            false,
        );
        if !hw.online {
            ui.label("×", BODY, b - 61., MID + 3., 15., false)
        }

        ui.label(&hw.language, BODY, b - 119., MID, 40., false);
        if let Some(v) = hw.battery {
            ui.label(&format!("{v}%"), BODY, b - 159., MID, 40., false)
        }
        ui.ink(tray_ink, 1.);
        self.tray.draw(ui, p);
        ui.finish(d, p.matte)?;
        if !initial {
            d.present(h, POINT::default())?
        }
        Ok(moving || light)
    }
}
unsafe fn controls(ui: &Ui, hw: &Hardware, p: &Layout) {
    let font = icon_font(settings::current().center_icon);
    let [network, settings, levels, media] = p.island_light.map(ink);
    ui.ink(settings, 1.);
    ui.label("\u{e713}", font, 270., 40., 36., false);
    for i in 0..2 {
        let left = 110. * i as f32;
        ui.ink(if hw.on[i] == Some(true) { 1. } else { network }, 1.);
        ui.label(
            ["\u{e701}", "\u{e702}"][i],
            font,
            left + 14.,
            40.,
            34.,
            false,
        );
        ui.ink(network, 1.);
        ui.label(["Wi-Fi", "Bluetooth"][i], BODY, left + 56., 31., 78., true);
        let status = if hw.pending == Some(i) {
            "Ожидание"
        } else {
            match hw.on[i] {
                None => "Открыть",
                Some(true) => "Вкл.",
                _ => "Выкл.",
            }
        };
        ui.ink(network, 0.78);
        ui.label(status, BODY, left + 56., 50., 78., true);
        let row = 117. + 44. * i as f32;
        ui.ink(levels, 1.);
        ui.label(
            if i == 1 {
                "\u{e706}"
            } else if hw.muted {
                "\u{e74f}"
            } else {
                "\u{e767}"
            },
            font,
            17.,
            row,
            30.,
            false,
        );
        if [p.audio_ok > 0., p.brightness >= 0.][i] {
            ui.label(
                &format!("{:.0}", 100. * [p.sound, p.brightness][i]),
                BODY,
                267.,
                row,
                36.,
                false,
            )
        } else {
            ui.label(
                ["Параметры звука", "Параметры экрана"][i],
                BODY,
                52.,
                row,
                238.,
                true,
            );
            ui.label("\u{e76c}", font, 273., row, 25., false)
        }
    }
    ui.label(
        if hw.mic == Some(false) {
            "\u{f781}"
        } else {
            "\u{e720}"
        },
        font,
        17.,
        205.,
        30.,
        false,
    );
    ui.label(
        if hw.mic.is_some() {
            "Микрофон"
        } else {
            "Параметры микрофона"
        },
        BODY,
        52.,
        205.,
        200.,
        true,
    );
    ui.ink(media, 1.);
    ui.label("\u{e7f5}", font, 17., 262., 30., false);
    ui.label(&hw.name, BODY, 52., 262., 215., true);
    ui.label("\u{e76c}", font, 273., 262., 25., false);
    for (i, s) in ["\u{e892}", "\u{e768}", "\u{e893}"].into_iter().enumerate() {
        ui.ink(if i == 1 { 1. } else { media }, 1.);
        ui.label(s, font, 75. + 62. * i as f32, 298., 46., false)
    }
}
