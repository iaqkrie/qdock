use crate::graphics::{Ui, BODY, HEADING, ICON, TITLE};
use crate::{graphics::text_font, settings, Lens, Spring};
use windows::Win32::Graphics::Direct2D::{Common::D2D_RECT_F, D2D1_ANTIALIAS_MODE_ALIASED};
use windows::Win32::System::SystemInformation::GetLocalTime;

const MONTHS: [&str; 12] = [
    "Январь",
    "Февраль",
    "Март",
    "Апрель",
    "Май",
    "Июнь",
    "Июль",
    "Август",
    "Сентябрь",
    "Октябрь",
    "Ноябрь",
    "Декабрь",
];
const GENITIVE: [&str; 12] = [
    "января",
    "февраля",
    "марта",
    "апреля",
    "мая",
    "июня",
    "июля",
    "августа",
    "сентября",
    "октября",
    "ноября",
    "декабря",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Date {
    year: i32,
    month: i32,
    day: i32,
}

impl Date {
    fn today() -> Self {
        let t = unsafe { GetLocalTime() };
        Self {
            year: t.wYear.into(),
            month: t.wMonth.into(),
            day: t.wDay.into(),
        }
    }
    fn days(self) -> i32 {
        match self.month {
            2 if self.year % 4 == 0 && (self.year % 100 != 0 || self.year % 400 == 0) => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        }
    }
    // 1 January 1 was Monday in the proleptic Gregorian calendar.
    fn first_column(self) -> i32 {
        let y = self.year - 1;
        let mut days = y * 365 + y / 4 - y / 100 + y / 400;
        for month in 1..self.month {
            days += Self { month, ..self }.days()
        }
        days % 7
    }
    fn shifted(self, delta: i32) -> Self {
        let month = self.month - 1 + delta;
        let mut d = Self {
            year: self.year + month.div_euclid(12),
            month: month.rem_euclid(12) + 1,
            ..self
        };
        d.day = d.day.min(d.days());
        d
    }
    fn step(&mut self, delta: i32) {
        let next = self.shifted(delta);
        if (1..=9999).contains(&next.year) {
            *self = next
        }
    }
    fn cell(self, index: i32, offset: i32) -> Self {
        let day = index - offset + 1;
        if day < 1 {
            let prev = self.shifted(-1);
            Self {
                day: prev.days() + day,
                ..prev
            }
        } else if day > self.days() {
            Self {
                day: day - self.days(),
                ..self.shifted(1)
            }
        } else {
            Self { day, ..self }
        }
    }
    fn click(&mut self, x: f32, y: f32) {
        match hit(x, y) {
            Some(42) => self.step(-1),
            Some(43) => self.step(1),
            Some(44) => *self = Self::today(),
            Some(i) => {
                let d = self.cell(i, self.first_column());
                if (1..=9999).contains(&d.year) {
                    *self = d
                }
            }
            None => {}
        }
    }
}
fn center(i: i32) -> [f32; 2] {
    [40. + (i % 7) as f32 * 40., 93. + (i / 7) as f32 * 32.]
}

pub struct Calendar {
    date: Date,
    previous: Date,
    slide: Spring,
    wheel_delta: i32,
    pulse: Spring,
    buttons: [Spring; 3],
    pub lens: Lens,
}
impl Calendar {
    pub fn new() -> Self {
        let date = Date::today();
        Self {
            date,
            previous: date,
            slide: Spring::default(),
            wheel_delta: 0,
            pulse: Spring::default(),
            buttons: Default::default(),
            lens: Lens::default(),
        }
    }
    fn shift(&self, row: i32) -> f32 {
        let slide = self.slide.v;
        slide * (296. + row as f32 * (1. - slide.abs()) * 16.)
    }
    fn direction(&self) -> f32 {
        (12 * (self.date.year - self.previous.year) + self.date.month - self.previous.month)
            .signum() as f32
    }
    pub fn click(&mut self, mut x: f32, y: f32) {
        if let Some(i @ 42..=44) = hit(x, y) {
            self.buttons[(i - 42) as usize].speed = -64.;
        }
        let mut next = self.date;
        if let Some(i @ 0..=41) = hit(x, y) {
            x -= self.shift(i / 7);
            if !(20. ..300.).contains(&x) && self.slide.v * self.direction() > 0. {
                next = self.previous;
                x += 296. * self.direction();
            }
            if !(20. ..300.).contains(&x) {
                return;
            }
        }
        next.click(x, y);
        self.select(next);
    }
    pub fn scroll(&mut self, delta: i32) {
        let months = crate::wheel_steps(&mut self.wheel_delta, delta);
        let mut next = self.date;
        next.step(-months);
        self.select(next);
    }
    fn select(&mut self, next: Date) {
        if next == self.date {
            return;
        }
        let delta = 12 * (next.year - self.date.year) + next.month - self.date.month;
        if delta != 0 {
            self.previous = self.date;
            self.slide = Spring::at(delta.signum() as f32);
        }
        self.date = next;
        self.pulse = Spring {
            v: -4.,
            speed: 250.,
        };
    }
    pub fn animate(&mut self, x: f32, y: f32, ready: bool, pressed: bool, dt: f32) -> bool {
        let mut moving =
            self.slide
                .elastic(0., 18., dt * settings::current().month_speed as f32 / 100.);
        moving |= self.pulse.elastic(0., 21., dt);
        let hover = hit(x, y);
        for (i, b) in self.buttons.iter_mut().enumerate() {
            let active = ready && hover == Some(42 + i as i32);
            moving |= b.elastic(
                if !active {
                    0.
                } else if pressed {
                    -1.
                } else {
                    1.
                },
                32.,
                dt,
            );
        }
        let target = hover
            .filter(|&i| i < 42 && ready && self.slide.v.abs() < 0.04)
            .and_then(|i| {
                let shift = self.shift(i / 7);
                let col = hit(x - shift, y)?;
                let date = self.date.cell(col, self.date.first_column());
                if !(1..=9999).contains(&date.year) || date == self.date {
                    return None;
                }
                let [cx, cy] = center(col);
                Some([cx + shift, cy])
            });
        moving
            | self
                .lens
                .update(target, [x, y], pressed && target.is_some(), dt)
    }
    pub unsafe fn draw(&self, ui: &Ui, ink: f32) {
        let today = Date::today();
        let prefs = settings::current();
        let accent = settings::color(prefs.calendar_accent);
        let selected = self.date;
        let slide = self.slide.v;

        let m = selected.month as usize - 1;
        ui.ink(ink, 1. - slide.abs());
        ui.label(
            &format!("{} {}", MONTHS[m], selected.year),
            HEADING,
            22. + slide * 28.,
            29.,
            202.,
            true,
        );
        for (i, s) in ["\u{e76b}", "\u{e76c}"].iter().enumerate() {
            let x = 245. + 40. * i as f32;
            let motion = self.buttons[i].v;
            ui.color(accent, 0.22 + motion.abs() * 0.32);
            ui.dot(x, 29., 15. + motion * 1.6);
            ui.ink(ink, 0.96);
            ui.label(s, ICON, x - 15., 29., 30., false);
        }
        for (i, s) in ["ПН", "ВТ", "СР", "ЧТ", "ПТ", "СБ", "ВС"]
            .iter()
            .enumerate()
        {
            if i >= 5 {
                ui.color(
                    settings::color(prefs.weekend_accent).map(|c| {
                        if ink < 0.5 {
                            c
                        } else {
                            0.5 + c * 0.5
                        }
                    }),
                    1.,
                )
            } else {
                ui.ink(ink, 0.63)
            }
            ui.label(s, BODY, 20. + 40. * i as f32, 63., 40., false);
        }

        ui.canvas.PushAxisAlignedClip(
            &D2D_RECT_F {
                left: 18.,
                top: 76.,
                right: 302.,
                bottom: 270.,
            },
            D2D1_ANTIALIAS_MODE_ALIASED,
        );
        // Keep both months on one moving surface, with a slight lag in the lower rows.
        let direction = self.direction();
        let grid = |month: Date, shift: f32, pulse: f32| {
            let offset = month.first_column();
            for i in 0..42 {
                let date = month.cell(i, offset);
                if !(1..=9999).contains(&date.year) {
                    continue;
                }
                let [x, y] = center(i);
                let x = x + shift + self.shift(i / 7);
                if !(-2. ..322.).contains(&x) {
                    continue;
                }

                if date == month {
                    let r = 15. + pulse;
                    ui.ink(0., 0.13);
                    ui.dot(x, y + 1.5, r);
                    ui.color(accent, 1.);
                    ui.dot(x, y, r);
                    ui.ink(1., 1.);
                } else {
                    if date == today {
                        ui.color(
                            accent.map(|c| if ink < 0.5 { c * 0.85 } else { 0.52 + c * 0.48 }),
                            1.,
                        );
                        ui.dot(x, y + 11., 1.9);
                    } else {
                        ui.ink(
                            ink,
                            if date.month != month.month {
                                0.32
                            } else if i % 7 >= 5 {
                                0.72
                            } else {
                                1.
                            },
                        )
                    }
                }
                ui.label(
                    &date.day.to_string(),
                    text_font(prefs.date_size),
                    x - 17.,
                    y,
                    34.,
                    false,
                );
            }
        };
        if slide * direction > 0. {
            grid(self.previous, -direction * 296., 0.);
        }
        grid(selected, 0., self.pulse.v);
        ui.canvas.PopAxisAlignedClip();
        let offset = selected.first_column();
        ui.ink(ink, 0.15);
        ui.rounded(22., 274., 276., 1., 0.5);
        let day =
            ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"][((offset + selected.day - 1) % 7) as usize];
        ui.ink(ink, 0.94 * (1. - slide.abs()));
        ui.label(
            &format!("{day}, {} {}", selected.day, GENITIVE[m]),
            TITLE,
            23. + slide * 18.,
            297.,
            170.,
            true,
        );
        let k = self.buttons[2].v;
        ui.color(accent, 0.22 + k.abs() * 0.32);
        ui.rounded(207. - k * 2., 283. - k, 92. + k * 4., 28. + k * 2., 14. + k);
        ui.ink(ink, 1.);
        ui.label("Сегодня", BODY, 207., 297., 92., false);
    }
}
fn hit(x: f32, y: f32) -> Option<i32> {
    if (20. ..300.).contains(&x) && (77. ..269.).contains(&y) {
        Some((x as i32 - 20) / 40 + 7 * ((y as i32 - 77) / 32))
    } else if (225. ..305.).contains(&x) && (10. ..48.).contains(&y) {
        Some(if x < 265. { 42 } else { 43 })
    } else if (204. ..302.).contains(&x) && (280. ..314.).contains(&y) {
        Some(44)
    } else {
        None
    }
}

#[test]
fn month_boundaries_and_monday_first() {
    let mut d = Date {
        year: 2024,
        month: 1,
        day: 31,
    };
    assert_eq!(d.first_column(), 0);
    d.step(1);
    assert_eq!(d.day, 29);
    assert_eq!(d.first_column(), 3);
    d.click(40., 93.);
    assert_eq!(
        d,
        Date {
            year: 2024,
            month: 1,
            day: 29
        }
    );
    d.step(-1);
    assert_eq!(
        d,
        Date {
            year: 2023,
            month: 12,
            day: 29
        }
    );
    assert_eq!(
        Date {
            year: 2100,
            month: 2,
            day: 1
        }
        .days(),
        28
    );
    assert_eq!(
        Date {
            year: 2000,
            month: 2,
            day: 1
        }
        .days(),
        29
    );
    let mut six = Date {
        year: 2026,
        month: 3,
        day: 1,
    };
    six.click(80., 253.);
    assert_eq!(six.day, 31);
    six.click(120., 253.);
    assert_eq!(
        six,
        Date {
            year: 2026,
            month: 4,
            day: 1
        }
    );
}

#[test]
fn lens_follows_dates_and_clicks_follow_the_moving_rows() {
    let mut c = Calendar::new();
    c.date = Date {
        year: 2024,
        month: 1,
        day: 1,
    };
    for _ in 0..70 {
        c.animate(80., 93., true, false, 0.01);
    }
    assert_eq!(c.lens.body[2].v, 1.);
    c.animate(120., 93., true, false, 0.01);
    assert!((80. ..120.).contains(&c.lens.body[0].v));
    assert!(c.lens.tail[0].v < c.lens.body[0].v);
    c.click(120., 93.);
    for _ in 0..80 {
        c.animate(120., 93., true, false, 0.01);
    }
    assert_eq!(c.date.day, 3);
    assert_eq!(c.lens.body[2].v, 0.);
    assert_eq!(c.pulse.v, 0.);
    c.scroll(-60);
    assert_eq!(c.date.month, 1);
    c.scroll(-60);
    c.animate(0., 0., false, false, 0.06);
    c.click(40. + c.shift(1), 125.);
    assert_eq!((c.date.month, c.date.day), (2, 5));
    for _ in 0..90 {
        c.animate(0., 0., false, false, 0.01);
    }
    assert_eq!(c.slide.v, 0.);
}
