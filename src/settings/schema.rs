use super::GlassStyle;

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Range(u16, u16, &'static str),
    Choice(&'static [&'static str]),
    Color,
}
use Kind::*;
const PERCENT: Kind = Range(0, 100, "%");
const SIZE: Kind = Range(85, 125, "%");
const STYLE: Kind = Choice(&["Clear", "Regular"]);
const INK: Kind = Choice(&["Авто", "Светлый", "Тёмный"]);
const SWITCH: Kind = Choice(&["Выкл.", "Вкл."]);
const HUES: [[u8; 3]; 8] = [
    [6, 99, 245],
    [91, 69, 214],
    [158, 49, 188],
    [204, 36, 101],
    [204, 52, 48],
    [183, 82, 9],
    [17, 132, 79],
    [0, 121, 145],
];
pub fn color(index: u16) -> [f32; 3] {
    HUES[index as usize].map(|x| x as f32 / 255.)
}

impl Kind {
    pub fn bounds(self) -> (u16, u16) {
        match self {
            Range(a, b, _) => (a, b),
            Choice(items) => (0, items.len() as u16 - 1),
            Color => (0, HUES.len() as u16 - 1),
        }
    }
}
pub(super) struct Row {
    pub key: &'static str,
    pub title: &'static str,
    pub kind: Kind,
    pub value: fn(&mut Prefs) -> &mut u16,
}
pub(super) struct Page {
    pub title: &'static str,
    pub icon: &'static str,
    pub hint: &'static str,
    pub rows: &'static [Row],
}
// The editor, defaults and file format share keys, units and bounds.
macro_rules! options {
    ($($title:literal, $icon:literal, $hint:literal => {
        $($name:ident : $label:literal, $kind:expr, $initial:expr;)+
    })+) => {
        #[derive(Clone,Copy,Debug,PartialEq,Eq)]
        pub struct Prefs { $($(pub $name:u16,)+)+ }
        impl Default for Prefs {
            fn default()->Self {Self { $($($name:$initial,)+)+ }}
        }
        pub(super) const PAGES:&[Page]=&[$(Page {
            title:$title,icon:$icon,hint:$hint,
            rows:&[$(Row{key:stringify!($name),title:$label,kind:$kind,value:|p|&mut p.$name},)+]
        },)+];
    }
}
options! {
    "Док", "\u{e737}", "Размер дока меняет и расстояние между приложениями." => {
        dock_style: "Стекло", STYLE, 0;
        dock_size: "Размер дока", SIZE, 100;
        dock_icon: "Размер значков", Range(34, 52,"пкс"), 48;
        zoom: "Увеличение при наведении", PERCENT, 80;
        hide: "Прятать док", Choice(&["При перекрытии","Никогда"]), 0;
        reveal: "Задержка у края", Range(0, 500,"мс"), 110;
        marker: "Метка запущенных", Choice(&["Авто","Цветная","Скрыть"]), 0;
        dock_accent: "Цвет метки", Color, 0;
    }
    "Верхняя панель", "\u{e823}", "Высота панели фиксирована. Эффект касания виден у края окна." => {
        bar_style: "Стекло", STYLE, 0;
        bar_text: "Текст и значки", INK, 0;
        clock_size: "Размер часов", Range(12, 16,"пкс"), 14;
        clock_seconds: "Секунды", SWITCH, 0;
        bar_icon: "Размер значков", Range(14, 20,"пкс"), 17;
        contact: "Затемнение при касании", PERCENT, 75;
        contact_blur: "Размытие при касании", PERCENT, 85;
        status_dot: "Точка слева", SWITCH, 1;
    }
    "Трей", "\u{e70e}", "Откройте трей, чтобы оценить стекло и поведение линзы." => {
        tray_style: "Стекло", STYLE, 1;
        tray_text: "Монохромные значки", INK, 0;
        tray_size: "Размер трея", SIZE, 100;
        tray_icon: "Размер значков", Range(14, 24,"пкс"), 18;
        tray_lens: "Линза при наведении", SWITCH, 1;
        tips: "Подсказки", SWITCH, 1;
        tip_delay: "Задержка подсказки", Range(100, 1500,"мс"), 620;
    }
    "Центр управления", "\u{e9e9}", "Стиль применяется ко всем островкам центра управления." => {
        center_style: "Стекло", STYLE, 1;
        center_text: "Текст и значки", INK, 0;
        center_size: "Размер центра", SIZE, 100;
        center_icon: "Размер значков", Range(14, 20,"пкс"), 17;
        center_accent: "Активные элементы", Color, 0;
        mic_accent: "Микрофон", Color, 6;
        thumb_motion: "Растяжение ползунков", PERCENT, 60;
        button_motion: "Отклик кнопок", PERCENT, 65;
    }
    "Календарь", "\u{e787}", "Откройте календарь нажатием на часы для предпросмотра." => {
        calendar_style: "Стекло", STYLE, 1;
        calendar_text: "Текст и значки", INK, 0;
        calendar_size: "Размер календаря", SIZE, 100;
        date_size: "Размер чисел", Range(11, 16,"пкс"), 13;
        calendar_accent: "Выбранный день", Color, 0;
        weekend_accent: "Выходные", Color, 4;
        calendar_lens: "Линза при наведении", SWITCH, 1;
        month_speed: "Смена месяцев", Range(60, 150,"%"), 100;
    }
    "Приложения", "\u{e71d}", "Начните печатать для поиска. Tab переключает список приложений." => {
        launcher_style: "Стекло", STYLE, 1;
        launcher_size: "Размер меню", SIZE, 100;
        launcher_all: "При открытии", Choice(&["Закреплённые","Все"]), 0;
        launcher_search: "Строка поиска", Choice(&["При вводе","Всегда"]), 0;
        launcher_win: "Открывать клавишей Win", SWITCH, 1;
        launcher_button: "Кнопка в доке", SWITCH, 1;
    }
    "Clear", "\u{ea3a}", "Прозрачное стекло. Изменения видны на всех элементах Clear." => {
        clear_blur: "Размытие", PERCENT, 12;
        clear_refraction: "Преломление", PERCENT, 50;
        clear_thickness: "Толщина края", PERCENT, 50;
        clear_shine: "Блики", PERCENT, 50;
        clear_saturation: "Насыщенность", PERCENT, 50;
        clear_shadow: "Тень", PERCENT, 50;
        clear_tint: "Оттенок", Color, 0;
        clear_depth: "Сила оттенка", PERCENT, 0;
    }
    "Regular", "\u{e81e}", "Рассеянное стекло. Изменения видны на всех элементах Regular." => {
        blur: "Размытие", PERCENT, 50;
        refraction: "Преломление", PERCENT, 50;
        thickness: "Толщина края", PERCENT, 50;
        shine: "Блики", PERCENT, 50;
        saturation: "Насыщенность", PERCENT, 50;
        shadow: "Тень", PERCENT, 50;
        tint: "Оттенок", Color, 0;
        depth: "Сила оттенка", PERCENT, 0;
    }
    "Линза", "\u{e71e}", "Капля выделения в трее и календаре. Включается отдельно." => {
        lens_size: "Размер капли", Range(80, 110,"%"), 100;
        magnification: "Увеличение", PERCENT, 50;
        stretch: "Растяжение", PERCENT, 55;
        attraction: "Следование за курсором", PERCENT, 50;
        response: "Скорость отклика", Range(60, 155,"%"), 100;
        lens_shine: "Блики на линзе", PERCENT, 50;
        pressure: "Сжатие при нажатии", PERCENT, 60;
    }
    "Общие", "\u{e713}", "Эти параметры действуют во всём интерфейсе qDock." => {
        speed: "Скорость анимаций", Choice(&["Медленно","Обычно","Быстро"]), 1;
        glow: "Подсветка от курсора", PERCENT, 50;
        flow: "Раскрытие панелей", Choice(&["Из панели","Сразу"]), 0;
        hover: "Подсветка кнопок панели", PERCENT, 50;
    }
}

impl Prefs {
    pub fn ink(mode: u16) -> Option<bool> {
        [None, Some(false), Some(true)][mode as usize]
    }
    pub fn speed(&self) -> f32 {
        [0.72, 1., 1.38][self.speed as usize]
    }
    pub fn style(&self, style: u16) -> GlassStyle {
        let [blur, bend, edge, shine, sat, shadow, tint, depth] = if style == 0 {
            [
                self.clear_blur,
                self.clear_refraction,
                self.clear_thickness,
                self.clear_shine,
                self.clear_saturation,
                self.clear_shadow,
                self.clear_tint,
                self.clear_depth,
            ]
        } else {
            [
                self.blur,
                self.refraction,
                self.thickness,
                self.shine,
                self.saturation,
                self.shadow,
                self.tint,
                self.depth,
            ]
        };
        let [r, g, b] = color(tint);
        GlassStyle {
            optics: [
                blur as f32 / 100.,
                bend as f32 / 50.,
                0.5 + edge as f32 / 100.,
                shine as f32 / 50.,
            ],
            finish: [sat as f32 / 50., shadow as f32 / 50., 0., 0.],
            tint: [r, g, b, depth as f32 * 0.0025],
        }
    }
    pub fn appearance(&self, contact: f32) -> [f32; 4] {
        [
            self.glow as f32 / 50.,
            self.zoom as f32 / 80.,
            self.dock_icon as f32,
            contact * self.contact_blur as f32 / 85.,
        ]
    }
    pub fn selector(&self) -> [f32; 4] {
        [
            self.lens_size as f32 / 100.,
            self.magnification as f32 / 50.,
            self.stretch as f32 / 55.,
            self.lens_shine as f32 / 50.,
        ]
    }
    pub(super) fn encode(mut self) -> String {
        let mut out = String::from("qdock=2\n");
        for row in PAGES.iter().flat_map(|p| p.rows) {
            out.push_str(&format!("{}={}\n", row.key, (row.value)(&mut self)));
        }
        out
    }
    pub(super) fn parse(text: &str) -> Option<Self> {
        let mut p = Self::default();
        let text = text.trim_start_matches('\u{feff}').trim();
        let version = text.lines().next()?;
        let modern = matches!(version, "qdock=1" | "qdock=2");
        let mut seen = std::collections::HashSet::new();
        for line in text
            .lines()
            .skip(usize::from(modern))
            .filter(|s| !s.trim().is_empty())
        {
            let (key, v) = line.split_once('=')?;
            let key = key.trim();
            let v = v.trim().parse::<u16>().ok()?;
            if !seen.insert(key) {
                return None;
            }
            if !modern && key == "popup_text" && v <= 2 {
                // Explicit per-surface values override legacy defaults in either order.
                if !seen.contains("tray_text") {
                    p.tray_text = v;
                }
                if !seen.contains("center_text") {
                    p.center_text = v;
                }
                if !seen.contains("calendar_text") {
                    p.calendar_text = v;
                }
                continue;
            }
            let row = PAGES.iter().flat_map(|p| p.rows).find(|r| r.key == key)?;
            let (min, max) = row.kind.bounds();
            if !(min..=max).contains(&v) {
                return None;
            }
            *(row.value)(&mut p) = v;
            if !modern && key == "shadow" && !seen.contains("clear_shadow") {
                p.clear_shadow = v;
            }
        }
        if seen.is_empty()
            || (modern
                && PAGES.iter().flat_map(|page| page.rows).any(|row| {
                    !seen.contains(row.key)
                        && !(version == "qdock=1" && row.key.starts_with("launcher_"))
                }))
        {
            return None;
        }
        Some(p)
    }
}
