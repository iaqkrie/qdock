use qdock::rect;
use std::{ptr, slice};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *},
            Direct3D::{Fxc::*, *},
            Direct3D11::*,
            DirectWrite::*,
            Dxgi::Common::*,
            Gdi::*,
        },
        UI::WindowsAndMessaging::*,
    },
};
// Center and half-size in popup coordinates, shared by rendering and hit testing.
pub const ISLANDS: [[f32; 4]; 4] = [
    [124., 40., 124., 40.],
    [288., 40., 32., 32.],
    [160., 161., 160., 71.],
    [160., 283., 160., 41.],
];

#[repr(C)]
pub struct GlassStyle {
    pub optics: [f32; 4],
    pub finish: [f32; 4],
    pub tint: [f32; 4],
}
#[repr(C)]
pub struct Layout {
    pub width: f32,
    pub height: f32,
    pub scale: f32,
    pub slide: f32,
    pub pointer: [f32; 2],
    pub pitch: f32,
    pub count: u32,
    pub bar: f32,
    pub matte: f32,
    pub open: f32,
    pub hot: f32,
    pub light: f32,
    pub mic: f32,
    pub buttons: [f32; 10],
    pub islands: [[f32; 4]; 4],
    pub island_light: [f32; 4],
    pub sound: f32,
    pub brightness: f32,
    pub sound_drag: f32,
    pub brightness_drag: f32,
    pub sound_stretch: f32,
    pub brightness_stretch: f32,
    pub mic_press: f32,
    pub muted: f32,
    pub wifi: f32,
    pub bluetooth: f32,
    pub mic_ok: f32,
    pub audio_ok: f32,
    pub tray: f32,
    pub center: f32,
    pub tray_height: f32,
    pub anchor: f32,
    pub calendar: f32,
    pub clock_hot: f32,
    pub mic_motion: f32,
    pub track_width: f32,
    pub panel: [f32; 4], // popup origin and XY scale in logical pixels
    pub lens: [f32; 4],  // local center, depth and pressure
    pub wake: [f32; 4],  // trailing displacement and pointer relative to lens
    pub appearance: [f32; 4],
    pub glass: GlassStyle,
    pub strip: GlassStyle,
    pub selector: [f32; 4],
    pub accent: [f32; 3],
    pub popup_scale: f32,
    pub mic_color: [f32; 3],
    pub clock_radius: f32,
    pub launcher: [f32; 4],
    pub motion: [f32; 4], // Dock crest x, lift, extra pixels, unused. Menu header, extra rows in pixels, unused, scroll offset.
    pub items: [[f32; 4]; 128],
    pub origins: [[f32; 4]; 128],
}
impl Default for Layout {
    fn default() -> Self {
        let prefs = crate::settings::Prefs::default();
        Self {
            islands: ISLANDS,
            appearance: prefs.appearance(0.),
            glass: prefs.style(prefs.center_style),
            strip: prefs.style(prefs.bar_style),
            selector: prefs.selector(),
            accent: [0.015, 0.39, 0.97],
            popup_scale: 1.,
            mic_color: [0.05, 0.76, 0.35],
            clock_radius: 30.,
            ..unsafe { std::mem::zeroed() }
        }
    }
}
const _: () = assert!(size_of::<Layout>() == 4592);
pub struct Dib {
    dc: HDC,
    image: HBITMAP,
    old: HGDIOBJ,
    data: *mut u32,
    pub w: i32,
    pub h: i32,
}
fn info(w: i32, h: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as _,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    }
}
impl Dib {
    unsafe fn new(w: i32, h: i32) -> Result<Self> {
        if !(1..=32768).contains(&w) || !(1..=8192).contains(&h) {
            return Err(E_INVALIDARG.into());
        }
        let mut data = ptr::null_mut();
        let image = CreateDIBSection(None, &info(w, h), DIB_RGB_COLORS, &mut data, None, 0)?;
        let dc = CreateCompatibleDC(None);
        let old = SelectObject(dc, image.into());
        let result = Self {
            dc,
            image,
            old,
            data: data.cast(),
            w,
            h,
        };
        if old.is_invalid() {
            return Err(Error::from_thread());
        }
        Ok(result)
    }
    pub fn pixels(&mut self) -> &mut [u32] {
        unsafe { slice::from_raw_parts_mut(self.data, (self.w * self.h) as usize) }
    }
    unsafe fn capture(&mut self, p: POINT) -> Result<()> {
        let dc = GetDC(None);
        let ok = BitBlt(
            self.dc,
            0,
            0,
            self.w,
            self.h,
            Some(dc),
            p.x,
            p.y,
            SRCCOPY | CAPTUREBLT,
        );
        let _ = GdiFlush();
        ReleaseDC(None, dc);
        ok
    }
    pub unsafe fn present(&self, hwnd: HWND, p: POINT) -> Result<()> {
        let blend = BLENDFUNCTION {
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as _,
            ..Default::default()
        };
        UpdateLayeredWindow(
            hwnd,
            None,
            Some(&p),
            Some(&SIZE {
                cx: self.w,
                cy: self.h,
            }),
            Some(self.dc),
            Some(&POINT::default()),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        )?;
        if !IsWindowVisible(hwnd).as_bool() {
            SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOMOVE | SWP_NOSIZE,
            )?
        }
        Ok(())
    }
}
impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.image.into());
            let _ = DeleteDC(self.dc);
        }
    }
}
pub unsafe fn native_icon(icon: HICON) -> Option<Vec<u32>> {
    let mut dib = Dib::new(256, 256).ok()?;
    dib.pixels().fill(0);
    DrawIconEx(dib.dc, 0, 0, icon, 256, 256, 0, None, DI_NORMAL).ok()?;
    let _ = GdiFlush();
    let pixels = dib.pixels();
    pixels.iter().any(|c| c >> 24 > 32).then(|| pixels.to_vec())
}
pub unsafe fn icon_pixels(icon: HBITMAP) -> Vec<u32> {
    let mut bitmap = BITMAP::default();
    let mut pixels = vec![0u32; 256 * 256];
    if !icon.is_invalid()
        && GetObjectW(
            icon.into(),
            size_of::<BITMAP>() as _,
            Some((&mut bitmap as *mut BITMAP).cast()),
        ) != 0
    {
        let n = bitmap.bmWidth;
        if n == bitmap.bmHeight && (1..=256).contains(&n) {
            let dc = GetDC(None);
            GetDIBits(
                dc,
                icon,
                0,
                n as _,
                Some(pixels.as_mut_ptr().cast()),
                &mut info(n, n),
                DIB_RGB_COLORS,
            );
            ReleaseDC(None, dc);
            let n = n as usize;
            if n < 256 {
                for y in (0..256).rev() {
                    for x in (0..256).rev() {
                        pixels[y * 256 + x] = pixels[(y * n / 256) * n + x * n / 256]
                    }
                }
            }
        }
    }
    if !icon.is_invalid() {
        let _ = DeleteObject(icon.into());
    }
    if !pixels.iter().any(|c| c >> 24 > 5) {
        if let (Ok(mut dib), Ok(default)) = (Dib::new(256, 256), LoadIconW(None, IDI_APPLICATION)) {
            dib.pixels().fill(0);
            let _ = DrawIconEx(dib.dc, 0, 0, default, 256, 256, 0, None, DI_NORMAL);
            let _ = GdiFlush();
            pixels.copy_from_slice(dib.pixels());
        }
    }
    pixels
}
struct Texture {
    input: ID3D11Texture2D,
    source: ID3D11ShaderResourceView,
}
pub struct Glass {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    effect: ID3D11ComputeShader,
    params: ID3D11Buffer,
    sampler: ID3D11SamplerState,
}
pub struct Frame {
    pub dib: Dib,
    contrast: [Contrast; 4],
    desktop: Texture,
    popup: Option<(Dib, Texture)>,
    output: ID3D11Buffer,
    stage: ID3D11Buffer,
    target: ID3D11UnorderedAccessView,
}
impl Frame {
    pub fn has_content(&self) -> bool {
        self.popup.is_some()
    }
}
#[derive(Default)]
pub struct Atlas {
    texture: Option<Texture>,
    loaded: Vec<(u64, [f32; 3])>,
}
pub fn icon_crop(buf: &[u32]) -> [f32; 3] {
    assert_eq!(buf.len(), 65536);
    let (mut l, mut r, mut top, mut b) = (256i32, 0i32, 256i32, 0i32);
    for (j, &color) in buf.iter().enumerate() {
        if color >> 24 >= 6 {
            let (x, y) = (j as i32 % 256, j as i32 / 256);
            l = l.min(x);
            r = r.max(x + 1);
            top = top.min(y);
            b = b.max(y + 1);
        }
    }
    let n = (r - l).max(b - top);
    if (1..167).contains(&n) {
        [
            ((l + r - n) / 2).clamp(0, 256 - n) as f32 / 256.,
            ((top + b - n) / 2).clamp(0, 256 - n) as f32 / 256.,
            n as f32 / 256.,
        ]
    } else {
        [0., 0., 1.]
    }
}
impl Atlas {
    pub unsafe fn update<'a>(
        &mut self,
        g: &Glass,
        p: &mut Layout,
        icons: impl Iterator<Item = (u64, &'a [u32], f32, f32)>,
    ) -> Result<()> {
        if self.loaded.len() < p.count as usize {
            let layers = p.count.next_multiple_of(8);
            self.texture = Some(g.texture(256, 256, layers, true)?);
            self.loaded = vec![(0, [0.; 3]); layers as _];
        }
        let Some(t) = &self.texture else {
            return Ok(());
        };
        let mut dirty = false;
        for (i, (id, buf, zoom, running)) in icons.enumerate() {
            let (serial, crop) = &mut self.loaded[i];
            if *serial != id {
                *crop = icon_crop(buf);
                g.ctx
                    .UpdateSubresource(&t.input, i as u32 * 9, None, buf.as_ptr().cast(), 1024, 0);
                *serial = id;
                dirty = true;
            }
            p.items[i] = [zoom, running, crop[2], crop[2]];
            p.origins[i] = [crop[0], crop[1], 0., 0.];
        }
        if dirty {
            g.ctx.GenerateMips(&t.source)
        }
        Ok(())
    }
}
const SHADER: &[u8] = include_bytes!("../shaders/material.hlsl");
unsafe fn compile() -> Result<ID3DBlob> {
    let (mut code, mut errors) = (None, None);
    if let Err(e) = D3DCompile(
        SHADER.as_ptr().cast(),
        SHADER.len(),
        None,
        None,
        None,
        s!("main"),
        s!("cs_5_0"),
        0,
        0,
        &mut code,
        Some(&mut errors),
    ) {
        if let Some(msg) = errors {
            let bytes = slice::from_raw_parts(msg.GetBufferPointer().cast(), msg.GetBufferSize());
            return Err(Error::new(e.code(), String::from_utf8_lossy(bytes)));
        }
        return Err(e);
    }
    Ok(code.unwrap())
}
impl Glass {
    pub unsafe fn new() -> Result<Self> {
        Self::with_driver(D3D_DRIVER_TYPE_HARDWARE)
    }
    unsafe fn with_driver(driver: D3D_DRIVER_TYPE) -> Result<Self> {
        let (mut device, mut ctx) = (None, None);
        D3D11CreateDevice(
            None,
            driver,
            HMODULE::default(),
            Default::default(),
            Some(&[D3D_FEATURE_LEVEL_11_0]),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut ctx),
        )?;
        let device = device.unwrap();
        let code = compile()?;
        let (mut effect, mut sampler) = (None, None);
        device.CreateComputeShader(
            slice::from_raw_parts(code.GetBufferPointer().cast(), code.GetBufferSize()),
            None,
            Some(&mut effect),
        )?;
        device.CreateSamplerState(
            &D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MaxLOD: f32::MAX,
                ..Default::default()
            },
            Some(&mut sampler),
        )?;
        let params = Self::buffer(
            &device,
            D3D11_BUFFER_DESC {
                ByteWidth: size_of::<Layout>() as _,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as _,
                ..Default::default()
            },
        )?;
        Ok(Self {
            device,
            ctx: ctx.unwrap(),
            effect: effect.unwrap(),
            params,
            sampler: sampler.unwrap(),
        })
    }
    unsafe fn buffer(device: &ID3D11Device, desc: D3D11_BUFFER_DESC) -> Result<ID3D11Buffer> {
        let mut buf = None;
        device.CreateBuffer(&desc, None, Some(&mut buf))?;
        Ok(buf.unwrap())
    }
    unsafe fn texture(&self, w: u32, h: u32, layers: u32, mips: bool) -> Result<Texture> {
        let mut desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: layers,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as _,
            ..Default::default()
        };
        if mips {
            desc.MipLevels = 0;
            desc.BindFlags |= D3D11_BIND_RENDER_TARGET.0 as u32;
            desc.MiscFlags = D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as _;
        }
        let (mut input, mut source) = (None, None);
        self.device.CreateTexture2D(&desc, None, Some(&mut input))?;
        let input = input.unwrap();
        self.device
            .CreateShaderResourceView(&input, None, Some(&mut source))?;
        Ok(Texture {
            input,
            source: source.unwrap(),
        })
    }
    unsafe fn frame(&self, w: u32, h: u32) -> Result<Frame> {
        let dib = Dib::new(w as _, h as _)?;
        let desktop = self.texture(w, h, 1, true)?;
        let output = Self::buffer(
            &self.device,
            D3D11_BUFFER_DESC {
                ByteWidth: w * h * 4,
                BindFlags: D3D11_BIND_UNORDERED_ACCESS.0 as _,
                MiscFlags: D3D11_RESOURCE_MISC_BUFFER_STRUCTURED.0 as _,
                StructureByteStride: 4,
                ..Default::default()
            },
        )?;
        let stage = Self::buffer(
            &self.device,
            D3D11_BUFFER_DESC {
                ByteWidth: w * h * 4,
                Usage: D3D11_USAGE_STAGING,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as _,
                ..Default::default()
            },
        )?;
        let mut target = None;
        self.device
            .CreateUnorderedAccessView(&output, None, Some(&mut target))?;
        Ok(Frame {
            dib,
            contrast: Default::default(),
            desktop,
            popup: None,
            output,
            stage,
            target: target.unwrap(),
        })
    }
    pub unsafe fn prepare<'a>(
        &self,
        frame: &'a mut Option<Frame>,
        p: &mut Layout,
        origin: POINT,
        fresh: bool,
    ) -> Result<&'a mut Frame> {
        let (w, h) = (p.width as u32, p.height as u32);
        let resize = frame
            .as_ref()
            .is_none_or(|f| f.dib.w != w as i32 || f.dib.h != h as i32);
        if resize {
            *frame = Some(self.frame(w, h)?)
        }
        let f = frame.as_mut().unwrap();
        let c = &self.ctx;
        if fresh || resize {
            f.dib.capture(origin)?;
            c.UpdateSubresource(&f.desktop.input, 0, None, f.dib.data.cast(), w * 4, 0);
            c.GenerateMips(&f.desktop.source);
            if p.tray > 0. || p.open > 0. {
                p.update_contrast(&mut f.dib, &mut f.contrast);
            }
        }
        Ok(f)
    }

    pub unsafe fn popup(
        &self,
        f: &mut Frame,
        ui: &mut Ui,
        p: &Layout,
        paint: impl FnOnce(&Ui),
    ) -> Result<()> {
        // Supersample small labels and icons seen through the moving lens.
        let density = p.scale * p.popup_scale;
        let s = if p.tray > 0. || p.calendar > 0. {
            density.max(2.)
        } else {
            density
        };
        let (w, h) = if p.launcher[0] > 0. {
            (p.launcher[0], p.launcher[1] + p.motion[1])
        } else if p.tray > 0. {
            (264., 224.)
        } else {
            (320., 324.)
        };
        let (w, h) = ((w * s).ceil() as i32, (h * s).ceil() as i32);
        if f.popup.as_ref().is_none_or(|(d, _)| d.w != w || d.h != h) {
            f.popup = Some((Dib::new(w, h)?, self.texture(w as _, h as _, 1, true)?));
        }
        let (d, tex) = f.popup.as_ref().unwrap();
        ui.bind(d, s)?;
        paint(ui);
        ui.canvas.EndDraw(None, None)?;
        let _ = GdiFlush();
        self.ctx
            .UpdateSubresource(&tex.input, 0, None, d.data.cast(), w as u32 * 4, 0);
        self.ctx.GenerateMips(&tex.source);
        Ok(())
    }

    pub unsafe fn draw<'a>(
        &self,
        f: &'a mut Frame,
        p: &Layout,
        atlas: Option<&Atlas>,
    ) -> Result<&'a mut Dib> {
        let (w, h) = (f.dib.w as u32, f.dib.h as u32);
        let c = &self.ctx;
        c.UpdateSubresource(&self.params, 0, None, (p as *const Layout).cast(), 0, 0);
        c.CSSetShader(&self.effect, None);
        c.CSSetConstantBuffers(0, Some(&[Some(self.params.clone())]));
        c.CSSetShaderResources(
            0,
            Some(&[
                Some(f.desktop.source.clone()),
                atlas
                    .and_then(|a| a.texture.as_ref())
                    .map(|t| t.source.clone()),
                f.popup.as_ref().map(|(_, tex)| tex.source.clone()),
            ]),
        );
        c.CSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
        c.CSSetUnorderedAccessViews(0, 1, Some(&Some(f.target.clone())), None);
        c.Dispatch(w.div_ceil(8), h.div_ceil(8), 1);
        c.CopyResource(&f.stage, &f.output);
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        c.Map(&f.stage, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
        ptr::copy_nonoverlapping(mapped.pData.cast::<u32>(), f.dib.data, (w * h) as usize);
        c.Unmap(&f.stage, 0);
        Ok(&mut f.dib)
    }
}
impl Layout {
    fn update_contrast(&mut self, d: &mut Dib, contrast: &mut [Contrast; 4]) {
        if self.launcher[0] > 0. {
            // Choose ink from the final footprint, even on the first small opening frame.
            let w = self.popup_scale * self.launcher[0];
            let h = self.popup_scale * self.launcher[1];
            self.light = contrast[0].sample(
                d,
                self.scale,
                [
                    self.width / self.scale - 22. - w,
                    self.launcher[3] - 10. - h,
                    w,
                    h,
                ],
                None,
                1.,
            );
            return;
        }
        let width = self.width / self.scale;
        let prefs = crate::settings::current();
        let mode = crate::settings::Prefs::ink(if self.tray > 0. {
            prefs.tray_text
        } else if self.calendar > 0. {
            prefs.calendar_text
        } else {
            prefs.center_text
        });
        let z = self.popup_scale;
        if self.tray > 0. || self.calendar > 0. {
            let rect = if self.tray > 0. {
                [self.center - 132. * z, 36., 264. * z, self.tray_height * z]
            } else {
                [width * 0.5 - 160. * z, 36., 320. * z, 324. * z]
            };
            self.light = contrast[0].sample(d, self.scale, rect, mode, 1.);
        } else {
            for (i, [x, y, w, h]) in self.islands.into_iter().enumerate() {
                self.island_light[i] = contrast[i].sample(
                    d,
                    self.scale,
                    [
                        width - 10. + (x - w - 320.) * z,
                        36. + (y - h) * z,
                        2. * w * z,
                        2. * h * z,
                    ],
                    mode,
                    1.,
                );
            }
        }
    }
}

pub fn ink(light: f32) -> f32 {
    if light > 0.5 {
        0.06
    } else {
        1.
    }
}

#[derive(Default, Clone, Copy)]
pub struct Contrast {
    light: Option<bool>,
    pending: bool,
}
impl Contrast {
    pub fn sample(
        &mut self,
        d: &mut Dib,
        s: f32,
        [x, y, w, h]: [f32; 4],
        mode: Option<bool>,
        gain: f32,
    ) -> f32 {
        if let Some(light) = mode {
            *self = Self::default();
            return crate::flag(light);
        }
        let (cols, rows) = ((w / 16.).ceil() as i32, (h / 16.).ceil() as i32);
        let (dx, dy) = (w / cols as f32, h / rows as f32);
        let mut score = 0.;
        for row in 0..rows {
            for col in 0..cols {
                let l = tone(d, s, x + col as f32 * dx, y + row as f32 * dy, dx, dy);
                score += ((l * gain - 130.) / 48.).clamp(-1., 1.);
            }
        }
        // Confirm a marginal change on the next capture, never keep the old colour indefinitely.
        let light = score > 0.;
        if let Some(old) = self.light {
            if old != light && !self.pending && score.abs() < 0.18 * (cols * rows) as f32 {
                self.pending = true;
                return crate::flag(old);
            }
        }
        self.pending = false;
        self.light = Some(light);
        crate::flag(light)
    }
}

fn luma(pixel: u32) -> f32 {
    0.2126 * ((pixel >> 16) & 255) as f32
        + 0.7152 * ((pixel >> 8) & 255) as f32
        + 0.0722 * (pixel & 255) as f32
}
pub fn tone(d: &mut Dib, s: f32, x: f32, y: f32, w: f32, h: f32) -> f32 {
    let mut sum = 0.;
    let mut n = 0;
    let (width, height) = (d.w, d.h);
    let pixels = d.pixels();
    let step = if h > 16. { 4 } else { 2 };
    for j in (0..h as i32).step_by(step) {
        for i in (0..w as i32).step_by(step) {
            let (a, b) = (((x + i as f32) * s) as i32, ((y + j as f32) * s) as i32);
            if (0..width).contains(&a) && (0..height).contains(&b) {
                let c = pixels[(b * width + a) as usize];
                sum += luma(c);
                n += 1;
            }
        }
    }
    sum / n.max(1) as f32
}

pub struct Ui {
    pub canvas: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    fonts: Vec<IDWriteTextFormat>,
    mask: Option<Dib>,
}
pub const BODY: usize = text_font(13);
pub const TITLE: usize = text_font(14);
pub const ICON: usize = icon_font(17);
pub const HEADING: usize = text_font(18);
pub const fn text_font(size: u16) -> usize {
    (size - 11) as usize
}
pub const fn icon_font(size: u16) -> usize {
    8 + (size - 14) as usize
}
impl Ui {
    pub unsafe fn new() -> Result<Self> {
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let canvas = factory.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            ..Default::default()
        })?;
        let brush = canvas.CreateSolidColorBrush(
            &D2D1_COLOR_F {
                r: 1.,
                g: 1.,
                b: 1.,
                a: 1.,
            },
            None,
        )?;
        let text: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let font = |family: PCWSTR, size| -> Result<_> {
            let f = text.CreateTextFormat(
                family,
                None,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("ru-RU"),
            )?;
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            Ok(f)
        };
        let mut fonts = Vec::with_capacity(15);
        for size in 11..=18 {
            fonts.push(font(w!("Segoe UI"), size as f32)?);
        }
        for size in 14..=20 {
            fonts.push(font(w!("Segoe Fluent Icons"), size as f32)?);
        }
        Ok(Self {
            canvas,
            brush,
            fonts,
            mask: None,
        })
    }
    pub unsafe fn begin(&mut self, d: &Dib, s: f32) -> Result<()> {
        let height = qdock::bar_height().min(d.h);
        if self
            .mask
            .as_ref()
            .is_none_or(|m| m.w != d.w || m.h != height)
        {
            self.mask = Some(Dib::new(d.w, height)?)
        }
        self.bind(self.mask.as_ref().unwrap(), s)
    }
    unsafe fn bind(&self, d: &Dib, s: f32) -> Result<()> {
        self.bind_dc(d.dc, rect(0, 0, d.w, d.h), s)
    }
    pub unsafe fn bind_dc(&self, dc: HDC, area: RECT, s: f32) -> Result<()> {
        self.canvas.BindDC(dc, &area)?;
        self.canvas.SetDpi(s * 96., s * 96.);
        self.canvas.BeginDraw();
        self.canvas.Clear(None);
        self.canvas
            .SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        Ok(())
    }
    pub unsafe fn ink(&self, c: f32, a: f32) {
        self.color([c; 3], a)
    }
    pub unsafe fn symbol(&self, bitmap: &ID2D1Bitmap, bounds: &D2D_RECT_F) {
        let mode = self.canvas.GetAntialiasMode();
        self.canvas.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
        self.canvas.FillOpacityMask(
            bitmap,
            &self.brush,
            D2D1_OPACITY_MASK_CONTENT_GRAPHICS,
            Some(bounds),
            None,
        );
        self.canvas.SetAntialiasMode(mode);
    }
    pub unsafe fn color(&self, [r, g, b]: [f32; 3], a: f32) {
        self.brush.SetColor(&D2D1_COLOR_F { r, g, b, a })
    }
    pub unsafe fn label(&self, value: &str, font: usize, x: f32, y: f32, width: f32, left: bool) {
        let f = &self.fonts[font];
        let _ = f.SetTextAlignment(if left {
            DWRITE_TEXT_ALIGNMENT_LEADING
        } else {
            DWRITE_TEXT_ALIGNMENT_CENTER
        });
        self.canvas.DrawText(
            &value.encode_utf16().collect::<Vec<_>>(),
            f,
            &D2D_RECT_F {
                left: x,
                top: y - 14.,
                right: x + width,
                bottom: y + 14.,
            },
            &self.brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
    pub unsafe fn rounded(&self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        self.canvas.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x + w,
                    bottom: y + h,
                },
                radiusX: r,
                radiusY: r,
            },
            &self.brush,
        )
    }
    pub unsafe fn dot(&self, x: f32, y: f32, r: f32) {
        self.rounded(x - r, y - r, 2. * r, 2. * r, r)
    }
    pub unsafe fn finish(&mut self, d: &mut Dib, matte: f32) -> Result<()> {
        self.canvas.EndDraw(None, None)?;
        let _ = GdiFlush();
        // The lower bevel stays visible even when the center is nearly transparent.
        let mask = self.mask.as_mut().unwrap();
        let (w, h) = (mask.w as usize, mask.h as usize);
        let glyphs = mask.pixels();
        for (row, line) in d.pixels().chunks_exact_mut(w).take(h).enumerate() {
            let depth = (h as f32 - row as f32 - 0.5) * 28. / h as f32;
            let edge = (1. - depth / 7.).clamp(0., 1.);
            let alpha = (105. + 139. * matte + 150. * edge * edge).clamp(1., 255.) as u32;
            for c in line {
                *c = premultiply(*c, alpha)
            }
        }
        for (i, (&src, dst)) in glyphs.iter().zip(d.pixels()).enumerate() {
            let alpha = src >> 24;
            // Keep the strip transparent except at strokes that would disappear into the desktop.
            if alpha < 240 && i >= w && i + w < glyphs.len() && (1..w - 1).contains(&(i % w)) {
                let edge = glyphs[i - w]
                    .max(glyphs[i + w])
                    .max(glyphs[i - 1])
                    .max(glyphs[i + 1]);
                let a = edge >> 24;
                if a > 90 {
                    let light = luma(edge) > a as f32 * 0.5;
                    let bg = luma(*dst) / (*dst >> 24).max(1) as f32;
                    let need = if light { bg } else { 1. - bg };
                    let halo = (a as f32 * (need - 0.42).max(0.) * 1.2) as u32;
                    if halo > 0 {
                        *dst = over(premultiply(if light { 0 } else { 0xffffff }, halo), *dst);
                    }
                }
            }
            if alpha > 0 {
                *dst = over(src, *dst);
            }
        }
        Ok(())
    }
}

fn over(src: u32, dst: u32) -> u32 {
    let remaining = 255 - (src >> 24);
    let mut result = src;
    for shift in [0, 8, 16, 24] {
        result += ((((dst >> shift) & 255) * remaining + 127) / 255) << shift;
    }
    result
}

fn premultiply(pixel: u32, a: u32) -> u32 {
    let mut value = a << 24;
    for shift in [0, 8, 16] {
        value |= ((((pixel >> shift) & 255) * a + 127) / 255) << shift
    }
    value
}
#[test]
#[ignore = "process-wide counters require a separate test run"]
fn resize_stress() -> Result<()> {
    use windows::Win32::System::Threading::*;
    unsafe {
        let g = Glass::with_driver(D3D_DRIVER_TYPE_WARP)?;
        let mut ui = Ui::new()?;
        let mut handles = 0;
        let mut baseline = None;
        for i in 0..=200 {
            let scale = [1., 1.25, 1.5, 1.75, 2.][i % 5];
            let p = Layout {
                width: 320. * scale,
                height: 64. * scale,
                scale,
                bar: 1.,
                popup_scale: 1.,
                tray: (i % 2) as f32,
                ..Default::default()
            };
            let mut f = g.frame(p.width as _, p.height as _)?;
            g.popup(&mut f, &mut ui, &p, |_| {})?;
            g.draw(&mut f, &p, None)?;
            drop(f);
            if i == 20 || i == 200 {
                g.ctx.ClearState();
                g.ctx.Flush();
                GetProcessHandleCount(GetCurrentProcess(), &mut handles)?;
                let gdi = GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS);
                eprintln!("Resize {i}: {handles} handles, {gdi} GDI objects");
                let (h, n) = *baseline.get_or_insert((handles, gdi));
                assert!(handles <= h + 8 && gdi <= n + 2);
            }
        }
        Ok(())
    }
}
#[test]
fn strip_colors_use_premultiplied_alpha() {
    assert_eq!(premultiply(0xffffff, 1), 0x01010101);
    assert_eq!(premultiply(0x123456, 255), 0xff123456);
    assert_eq!(premultiply(0xff8000, 128), 0x80804000);
}

#[test]
fn popup_style_does_not_change_the_strip() -> Result<()> {
    unsafe {
        let g = Glass::with_driver(D3D_DRIVER_TYPE_WARP)?;
        let mut f = g.frame(420, 480)?;
        let bg: Vec<u32> = (0..420 * 480)
            .map(|i| {
                if i % 420 / 7 % 2 == 0 {
                    0xff479bc5
                } else {
                    0xffb93c1a
                }
            })
            .collect();
        g.ctx
            .UpdateSubresource(&f.desktop.input, 0, None, bg.as_ptr().cast(), 420 * 4, 0);
        g.ctx.GenerateMips(&f.desktop.source);
        let prefs = crate::settings::Prefs::default();
        let mut p = Layout {
            width: 420.,
            height: 480.,
            scale: 1.,
            bar: 1.,
            open: 1.,
            calendar: 1.,
            panel: [10., 36., 1.25, 1.25],
            popup_scale: 1.25,
            ..Default::default()
        };
        let regular = g.draw(&mut f, &p, None)?.pixels().to_vec();
        p.glass = prefs.style(0);
        let clear = g.draw(&mut f, &p, None)?.pixels().to_vec();
        assert!(regular[..420 * 28] == clear[..420 * 28]);
        let center = 420 * 240 + 180;
        assert!(regular[center..center + 60] != clear[center..center + 60]);
        p.strip = prefs.style(1);
        let strip = g.draw(&mut f, &p, None)?.pixels();
        assert!(clear[..420 * 28] != strip[..420 * 28]);
        assert!(clear[420 * 28..] == strip[420 * 28..]);
        Ok(())
    }
}
#[test]
fn material_changes_without_moving_strip() -> Result<()> {
    unsafe {
        // WARP runs the actual shader on synthetic input, independent of the desktop.
        let g = Glass::with_driver(D3D_DRIVER_TYPE_WARP)?;
        let mut frame = g.frame(640, 96)?;
        let white = vec![0xffffffffu32; 640 * 96];
        g.ctx.UpdateSubresource(
            &frame.desktop.input,
            0,
            None,
            white.as_ptr().cast(),
            640 * 4,
            0,
        );
        g.ctx.GenerateMips(&frame.desktop.source);
        let mut p = Layout {
            width: 640.,
            height: 96.,
            bar: 1.,
            ..Default::default()
        };
        for s in [1., 1.25, 1.5, 2.] {
            p.scale = s;
            let edge = (28. * s) as usize * 640;
            for matte in [0., 1.] {
                p.matte = matte;
                p.open = 0.;
                let d = g.draw(&mut frame, &p, None)?;
                let pixels = d.pixels();
                assert!(pixels[..edge].iter().all(|v| v >> 24 == 255));
                assert!(pixels[edge..].iter().all(|v| *v == 0));
                assert_eq!((pixels[0] & 255) > 235, matte == 0.);
                let strip = pixels[..edge].to_vec();
                p.panel = [640. / s - 330., 36., 1., 1.];
                p.open = 1.;
                let d = g.draw(&mut frame, &p, None)?;
                assert!(strip == d.pixels()[..edge]);
                p.open = 0.;
                p.panel = [28., 36., 1., 1.];
                p.tray = 1.;
                p.tray_height = 64.;
                p.center = 160.;
                let d = g.draw(&mut frame, &p, None)?;
                assert!(strip == d.pixels()[..edge]);
                p.tray = 0.;
                // There must be a neck below the active button only during the transition.
                p.anchor = 160.;
                for (open, tray, cal, anchor, offset) in [
                    (0.55, 0., 0., 640. / s - 24., 153.),
                    (0., 0.55, 0., p.anchor, 66.),
                    (0.55, 0., 1., 320. / s, 80.),
                ] {
                    p.open = open;
                    p.tray = tray;
                    p.calendar = cal;
                    p.panel = [anchor - offset, 32., 0.5, 0.6];
                    let pixels = g.draw(&mut frame, &p, None)?.pixels();
                    assert!(strip == pixels[..edge]);
                    let x = (anchor * s) as usize;
                    assert_eq!(pixels[edge + x] >> 24, 255);
                    p.open = if tray > 0. { 0. } else { 1. };
                    p.tray = if tray > 0. { 1. } else { 0. };
                    p.panel[1] = 36.;
                    assert!(g.draw(&mut frame, &p, None)?.pixels()[edge + x] >> 24 < 128);
                }
                p.calendar = 0.;
            }
        }
        Ok(())
    }
}

#[test]
fn white_glass_edges_and_dock_wave() -> Result<()> {
    unsafe {
        let g = Glass::with_driver(D3D_DRIVER_TYPE_WARP)?;
        let mut frame = g.frame(360, 112)?;
        let white = vec![0xffffffffu32; 360 * 112];
        g.ctx.UpdateSubresource(
            &frame.desktop.input,
            0,
            None,
            white.as_ptr().cast(),
            360 * 4,
            0,
        );
        g.ctx.GenerateMips(&frame.desktop.source);
        let mut p = Layout {
            width: 360.,
            height: 112.,
            scale: 1.,
            motion: [112., 0., 16., 0.],
            glass: crate::settings::Prefs::default().style(0),
            ..Default::default()
        };
        let rest = g.draw(&mut frame, &p, None)?.pixels().to_vec();
        let at = |x: usize, y: usize| y * 360 + x;
        assert!(luma(rest[at(112, 60)]) > 245.);
        assert!(rest[at(112, 21)] >> 24 < 80);
        p.motion[1] = 10.;
        let raised = g.draw(&mut frame, &p, None)?.pixels();
        assert_eq!(raised[at(112, 21)] >> 24, 255);
        assert_eq!(raised[at(265, 21)], rest[at(265, 21)]);
        assert_eq!(raised[at(112, 101)], rest[at(112, 101)]);
        p.motion = [0.; 4];
        p.bar = 1.;
        p.calendar = 1.;
        p.open = 1.;
        p.launcher = [320., 76., 0., 0.];
        p.panel = [20., 26., 1., 1.];
        p.glass = crate::settings::Prefs::default().style(1);
        let menu = g.draw(&mut frame, &p, None)?.pixels();
        assert!((luma(menu[at(112, 60)]) - luma(rest[at(112, 60)])).abs() < 6.);
        assert!(luma(menu[at(112, 27)]) < 235.);
        assert!(menu[at(112, 25)] >> 24 > 15);
        Ok(())
    }
}

#[test]
fn launcher_opens_without_clipping_or_detached_glass() -> Result<()> {
    unsafe {
        let g = Glass::with_driver(D3D_DRIVER_TYPE_WARP)?;
        let mut f = g.frame(440, 240)?;
        let mut p = Layout {
            width: 440.,
            height: 240.,
            scale: 1.,
            popup_scale: 1.,
            bar: 1.,
            calendar: 1.,
            launcher: [160., 140., 44., 208.],
            glass: crate::settings::Prefs::default().style(1),
            ..Default::default()
        };
        for step in 1..=20 {
            p.open = step as f32 / 20.;
            p.panel = crate::launcher::transform([44., 208.], 330., [160., 140.], p.open);
            let pixels = g.draw(&mut f, &p, None)?.pixels();
            let mut last = None;
            for (y, row) in pixels.as_chunks::<440>().0.iter().enumerate() {
                assert_eq!(row[0] | row[439], 0);
                if y == 0 || y == 239 {
                    assert!(row.iter().all(|&pixel| pixel == 0));
                }
                let solid = |pixel: &u32| pixel >> 24 > 96;
                if let Some(left) = row.iter().position(solid) {
                    let right = row.iter().rposition(solid).unwrap();
                    assert!(row[left..=right].iter().all(solid));
                    if let Some((prev_y, a, b)) = last {
                        assert!(prev_y + 1 == y && left <= b && right >= a);
                    }
                    last = Some((y, left, right));
                }
            }
            assert!(last.is_some());
            if p.open >= 0.8 {
                let bottom = p.panel[1] + p.launcher[1] * p.panel[3];
                assert!(pixels[bottom.ceil() as usize * 440..]
                    .iter()
                    .all(|p| p >> 24 < 80));
            }
        }
        Ok(())
    }
}

#[test]
fn launcher_scrolls_rows_without_moving_search() -> Result<()> {
    unsafe {
        let g = Glass::with_driver(D3D_DRIVER_TYPE_WARP)?;
        let mut ui = Ui::new()?;
        let mut f = g.frame(320, 220)?;
        let bg = vec![0xffdddddd_u32; 320 * 220];
        g.ctx
            .UpdateSubresource(&f.desktop.input, 0, None, bg.as_ptr().cast(), 320 * 4, 0);
        g.ctx.GenerateMips(&f.desktop.source);
        let mut p = Layout {
            width: 320.,
            height: 220.,
            scale: 1.,
            bar: 1.,
            calendar: 1.,
            open: 1.,
            launcher: [280., 180., 0., 0.],
            motion: [50., 104., 0., 0.],
            panel: [20., 20., 1., 1.],
            ..Default::default()
        };
        g.popup(&mut f, &mut ui, &p, |ui| {
            ui.ink(0., 1.);
            ui.rounded(20., 20., 240., 30., 15.);
            ui.rounded(60., 90., 52., 52., 10.);
            ui.rounded(160., 194., 52., 52., 10.);
        })?;
        for offset in [0, 13, 26, 52, 78, 104] {
            p.motion[3] = offset as f32;
            let pixels = g.draw(&mut f, &p, None)?.pixels();
            assert_eq!(pixels[55 * 320 + 100], 0xff000000);
            if offset <= 52 {
                assert_eq!(pixels[(148 - offset) * 320 + 106], 0xff000000);
            }
            if offset >= 52 {
                assert_eq!(pixels[(224 - offset) * 320 + 206], 0xff000000);
            }
            assert!(luma(pixels[81 * 320 + 106]) > 120.);
        }
        Ok(())
    }
}

#[test]
fn lens_tracks_fractional_pixels_without_moving_the_icons() -> Result<()> {
    unsafe {
        let g = Glass::with_driver(D3D_DRIVER_TYPE_WARP)?;
        let mut ui = Ui::new()?;
        let mut f = g.frame(320, 128)?;
        let bg = vec![0xff263548u32; 320 * 128];
        g.ctx
            .UpdateSubresource(&f.desktop.input, 0, None, bg.as_ptr().cast(), 320 * 4, 0);
        g.ctx.GenerateMips(&f.desktop.source);
        let mut p = Layout {
            width: 320.,
            height: 128.,
            bar: 1.,
            scale: 1.,
            tray: 1.,
            tray_height: 64.,
            panel: [28., 36., 1., 1.],
            ..Default::default()
        };
        g.popup(&mut f, &mut ui, &p, |ui| {
            ui.ink(1., 1.);
            ui.rounded(23., 23., 18., 18., 4.);
        })?;
        let render = |f: &mut Frame, p: &Layout| -> Result<Vec<u32>> {
            Ok(g.draw(f, p, None)?.pixels().to_vec())
        };
        let plain = render(&mut f, &p)?;
        assert_eq!(plain[68 * 320 + 60], 0xffffffff);
        p.lens = [32., 32., 1., 0.];
        let first = render(&mut f, &p)?;
        p.lens[0] += 0.25;
        let second = render(&mut f, &p)?;
        assert_ne!(first[68 * 320 + 78], second[68 * 320 + 78]);
        assert_eq!(first[68 * 320 + 160], plain[68 * 320 + 160]);
        assert_eq!(second[68 * 320 + 60], 0xffffffff);
        Ok(())
    }
}

#[test]
fn pressed_lenses_are_local_to_controls() -> Result<()> {
    unsafe {
        let g = Glass::with_driver(D3D_DRIVER_TYPE_WARP)?;
        let mut f = g.frame(360, 388)?;
        let bg = vec![0xff203241u32; 360 * 388];
        g.ctx
            .UpdateSubresource(&f.desktop.input, 0, None, bg.as_ptr().cast(), 360 * 4, 0);
        g.ctx.GenerateMips(&f.desktop.source);
        let mut p = Layout {
            width: 360.,
            height: 388.,
            scale: 1.,
            bar: 1.,
            panel: [20., 36., 1., 1.],
            open: 1.,
            audio_ok: 1.,
            sound: 0.5,
            track_width: 180.,
            mic_ok: 1.,
            mic: 1.,
            brightness: 0.5,
            ..Default::default()
        };
        let rest = g.draw(&mut f, &p, None)?.pixels().to_vec();
        p.sound_drag = 1.;
        p.mic_press = 1.;
        let pressed = g.draw(&mut f, &p, None)?.pixels().to_vec();
        let sound = 153 * 360 + 178;
        let mic = 241 * 360 + 306;
        let brightness = 197 * 360 + 178;
        assert_ne!(pressed[sound], rest[sound]);
        assert_ne!(pressed[mic], rest[mic]);
        assert_eq!(pressed[brightness], rest[brightness]);
        p.sound_stretch = 0.9;
        let moving = g.draw(&mut f, &p, None)?.pixels();
        assert_ne!(moving[sound - 23], pressed[sound - 23]);
        assert_eq!(moving[brightness], rest[brightness]);
        p.calendar = 1.;
        let calendar = g.draw(&mut f, &p, None)?.pixels().to_vec();
        assert_ne!(calendar[brightness], rest[brightness]);
        assert_eq!(calendar[sound], calendar[brightness]);
        p.lens = [158., 117., 1., 0.];
        let hover = g.draw(&mut f, &p, None)?.pixels();
        assert_ne!(calendar[sound], hover[sound]);
        assert_eq!(calendar[brightness], hover[brightness]);
        Ok(())
    }
}

#[test]
fn pointer_lights_glass_without_displacing_the_backdrop() -> Result<()> {
    unsafe {
        let g = Glass::with_driver(D3D_DRIVER_TYPE_WARP)?;
        let mut f = g.frame(360, 388)?;
        let bg: Vec<u32> = (0..360 * 388)
            .map(|i| {
                if (i % 360) / 22 % 2 == 0 {
                    0xff203870
                } else {
                    0xff982143
                }
            })
            .collect();
        g.ctx
            .UpdateSubresource(&f.desktop.input, 0, None, bg.as_ptr().cast(), 360 * 4, 0);
        g.ctx.GenerateMips(&f.desktop.source);
        let mut p = Layout {
            width: 360.,
            height: 388.,
            scale: 1.,
            bar: 1.,
            open: 1.,
            calendar: 1.,
            panel: [20., 36., 1., 1.],
            ..Default::default()
        };
        p.pointer = [-500., 500.];
        let left = g.draw(&mut f, &p, None)?.pixels().to_vec();
        p.pointer = [900., 500.];
        let right = g.draw(&mut f, &p, None)?.pixels();
        assert!(left == right);
        let center = 198 * 360 + 180;
        p.pointer = [180., 198.];
        let lit = g.draw(&mut f, &p, None)?.pixels();
        assert!(lit[center] > left[center]);
        assert_eq!(lit[72 * 360 + 55], left[72 * 360 + 55]);
        let shadow = 198 * 360 + 17;
        assert!(lit[shadow] >> 24 > 0);
        p.glass.finish[1] = 0.;
        p.appearance[0] = 0.;
        let disabled = g.draw(&mut f, &p, None)?.pixels();
        assert_eq!(disabled[center], left[center]);
        assert_eq!(disabled[shadow], 0);
        p.glass.optics[0] = 1.;
        let blurred = g.draw(&mut f, &p, None)?.pixels();
        assert_ne!(blurred[center], left[center]);
        Ok(())
    }
}

#[test]
fn contrast_tracks_each_group_independently() -> Result<()> {
    unsafe {
        let mut d = Dib::new(320, 388)?;
        d.pixels().fill(0xff171832);
        for row in d
            .pixels()
            .as_chunks_mut::<320>()
            .0
            .iter_mut()
            .skip(36)
            .take(80)
        {
            row[..248].fill(0xffffdd42);
        }
        let mut p = Layout {
            width: 330.,
            scale: 1.,
            open: 1.,
            ..Default::default()
        };
        p.update_contrast(&mut d, &mut Default::default());
        assert_eq!(p.island_light, [1., 0., 0., 0.]);
        Ok(())
    }
}

#[test]
fn white_icon_becomes_dark_on_white_without_filling_transparent_pixels() -> Result<()> {
    unsafe {
        let ui = Ui::new()?;
        let mut d = Dib::new(16, 16)?;
        let mut source = [0xffffffffu32; 256];
        source[0] = 0;
        source[1] = 0x80808080;
        let icon = ui.canvas.CreateBitmap(
            D2D_SIZE_U {
                width: 16,
                height: 16,
            },
            Some(source.as_ptr().cast()),
            64,
            &D2D1_BITMAP_PROPERTIES {
                pixelFormat: ui.canvas.GetPixelFormat(),
                dpiX: 96.,
                dpiY: 96.,
            },
        )?;
        ui.bind(&d, 1.)?;
        ui.ink(0.06, 1.);
        ui.symbol(
            &icon,
            &D2D_RECT_F {
                left: 0.,
                top: 0.,
                right: 16.,
                bottom: 16.,
            },
        );
        ui.canvas.EndDraw(None, None)?;
        let _ = GdiFlush();
        let pixels = d.pixels();
        assert_eq!(pixels[0], 0);
        assert_eq!(pixels[1] >> 24, 128);
        assert_eq!(pixels[2] >> 24, 255);
        assert!(pixels[2] & 255 < 24);
        Ok(())
    }
}

#[test]
fn calendar_ink_ignores_a_single_marginal_change_but_recovers() -> Result<()> {
    unsafe {
        let mut d = Dib::new(320, 388)?;
        let mut p = Layout {
            width: 320.,
            scale: 1.,
            calendar: 1.,
            ..Default::default()
        };
        let mut contrast = Default::default();
        for (cols, expected) in [(11, 1.), (9, 1.), (11, 1.), (7, 0.), (11, 0.), (11, 1.)] {
            for row in d.pixels().as_chunks_mut::<320>().0 {
                row.fill(0xff171832);
                row[..cols * 16].fill(0xffffffff);
            }
            p.update_contrast(&mut d, &mut contrast);
            assert_eq!(p.light, expected, "{cols} of 20 columns are bright");
        }
        Ok(())
    }
}
#[test]
fn clock_ink_returns_after_a_window_leaves() -> Result<()> {
    unsafe {
        let mut d = Dib::new(42, 28)?;
        d.pixels().fill(0xff868686);
        let mut c = Contrast::default();
        let mut sample = |gain, mode| ink(c.sample(&mut d, 1., [0., 6., 42., 16.], mode, gain));
        assert_eq!(sample(1., None), 0.06);
        assert_eq!(sample(0.765, None), 1.);
        assert_eq!(sample(1., None), 1.);
        assert_eq!(sample(1., None), 0.06);
        assert_eq!(sample(1., Some(false)), 1.);
        assert_eq!(sample(1., None), 0.06);
        Ok(())
    }
}

#[test]
fn low_contrast_ink_keeps_its_color_and_lifts_only_the_edge() -> Result<()> {
    unsafe {
        let g = Glass::with_driver(D3D_DRIVER_TYPE_WARP)?;
        let mut ui = Ui::new()?;
        let mut f = g.frame(360, 388)?;
        let bg = vec![0xff080808u32; 360 * 388];
        g.ctx
            .UpdateSubresource(&f.desktop.input, 0, None, bg.as_ptr().cast(), 360 * 4, 0);
        g.ctx.GenerateMips(&f.desktop.source);
        let p = Layout {
            width: 360.,
            height: 388.,
            scale: 1.,
            bar: 1.,
            open: 1.,
            calendar: 1.,
            light: 1.,
            panel: [20., 36., 1., 1.],
            ..Default::default()
        };
        let plain = g.draw(&mut f, &p, None)?.pixels().to_vec();
        g.popup(&mut f, &mut ui, &p, |ui| {
            ui.ink(ink(p.light), 1.);
            ui.rounded(150., 150., 20., 20., 0.);
        })?;
        let drawn = g.draw(&mut f, &p, None)?.pixels();
        let center = 196 * 360 + 180;
        assert!(drawn[center] & 255 < 24);
        assert!((drawn[center + 10] & 255) > (plain[center + 10] & 255) + 40);
        assert_eq!(drawn[center + 24], plain[center + 24]);
        Ok(())
    }
}
