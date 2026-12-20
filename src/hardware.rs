use super::*;
use std::sync::{
    atomic::{AtomicI32, Ordering::Relaxed},
    mpsc::{channel, RecvTimeoutError, Sender},
    Arc,
};
use windows::{
    Devices::Radios::*,
    Win32::{
        Devices::Display::*,
        Globalization::*,
        Graphics::Gdi::*,
        Media::Audio::{Endpoints::*, *},
        NetworkManagement::IpHelper::*,
        System::{
            Com::{StructuredStorage::*, *},
            Power::*,
        },
        UI::Shell::*,
    },
};
use windows_future::{AsyncStatus, IAsyncOperation};

pub unsafe fn settings(uri: &str) {
    ShellExecuteW(None, w!("open"), &HSTRING::from(uri), None, None, SW_SHOW);
}
#[derive(Default)]
pub struct Hardware {
    pub volume: f32,
    pub muted: bool,
    pub mic: Option<bool>,
    pub name: String,
    devices: Option<IMMDeviceEnumerator>,
    pub output: Option<IAudioEndpointVolume>,
    pub language: String,
    pub battery: Option<u8>,
    pub wireless: bool,
    pub online: bool,
    pub brightness: Arc<AtomicI32>,
    sender: Option<Sender<i32>>,
    radios: [Option<Radio>; 2],
    pub on: [Option<bool>; 2],
    pub pending: Option<usize>,
    access: Option<IAsyncOperation<RadioAccessStatus>>,
    changing: bool,
    discover: Option<Box<dyn Fn() -> Option<Vec<Radio>>>>,
    scan: u64,
    pub refresh: u64,
}
unsafe fn device_name(device: &IMMDevice) -> Result<String> {
    let store = device.OpenPropertyStore(STGM_READ)?;
    let mut v = store.GetValue(&PROPERTYKEY {
        fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
        pid: 14,
    })?;
    let p = PropVariantToStringAlloc(&v);
    let _ = PropVariantClear(&mut v);
    let p = p?;
    let name = String::from_utf16_lossy(p.as_wide());
    CoTaskMemFree(Some(p.0.cast()));
    Ok(name)
}
// PolicyConfig has no public SDK projection. Only use the known interface and slot.
unsafe fn select_device(device: &IMMDevice) -> Result<()> {
    use std::ffi::c_void;
    const CLS: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    const IID: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
    let object: IUnknown = CoCreateInstance(&CLS, None, CLSCTX_INPROC_SERVER)?;
    let mut ptr = std::ptr::null_mut();
    object.query(&IID, &mut ptr).ok()?;
    let policy = IUnknown::from_raw(ptr);
    let table = *(policy.as_raw() as *const *const *const c_void);
    let set: unsafe extern "system" fn(*mut c_void, PCWSTR, ERole) -> HRESULT =
        std::mem::transmute(*table.add(13));
    let id = device.GetId()?;
    let result = set(ptr, PCWSTR(id.0), eMultimedia)
        .ok()
        .and_then(|_| set(ptr, PCWSTR(id.0), eConsole).ok());
    CoTaskMemFree(Some(id.0.cast()));
    result
}
unsafe fn endpoint(
    devices: &IMMDeviceEnumerator,
    flow: EDataFlow,
) -> Result<(IMMDevice, IAudioEndpointVolume)> {
    let device = devices.GetDefaultAudioEndpoint(flow, eMultimedia)?;
    let volume = device.Activate(CLSCTX_INPROC_SERVER, None)?;
    Ok((device, volume))
}
impl Hardware {
    pub fn start(&mut self) {
        self.brightness.store(-1, Relaxed);
        let value = self.brightness.clone();
        let (tx, rx) = channel::<i32>();
        self.sender = Some(tx);
        std::thread::spawn(move || unsafe {
            loop {
                let display = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
                let mut monitor = [PHYSICAL_MONITOR::default()];
                let mut n = 0;
                let found = GetNumberOfPhysicalMonitorsFromHMONITOR(display, &mut n).is_ok()
                    && n == 1
                    && GetPhysicalMonitorsFromHMONITOR(display, &mut monitor).is_ok();
                let h = monitor[0].hPhysicalMonitor;
                let (mut lo, mut cur, mut hi) = (0, 0, 0);
                let ok = found
                    && GetMonitorBrightness(h, &mut lo, &mut cur, &mut hi) != 0
                    && hi > lo
                    && cur >= lo
                    && cur <= hi;
                value.store(
                    if ok {
                        ((cur - lo) as f64 * 100. / (hi - lo) as f64).round() as i32
                    } else {
                        -1
                    },
                    Relaxed,
                );
                let disconnected = loop {
                    match rx.recv_timeout(Duration::from_secs(15)) {
                        Ok(mut target) if ok => {
                            while let Ok(next) = rx.try_recv() {
                                target = next
                            }
                            // A primary-display switch can leave the old DDC handle valid.
                            if display
                                != MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY)
                            {
                                break false;
                            }
                            if SetMonitorBrightness(
                                h,
                                lo + ((hi - lo) as f64 * target as f64 / 100.).round() as u32,
                            ) == 0
                            {
                                break false;
                            }
                            value.store(target, Relaxed);
                        }
                        Err(RecvTimeoutError::Disconnected) => break true,
                        _ => break false,
                    }
                };
                if found {
                    let _ = DestroyPhysicalMonitor(h);
                }
                if disconnected {
                    break;
                }
            }
        });
    }
    pub fn bright(&self) -> i32 {
        self.brightness.load(Relaxed)
    }
    pub fn set_bright(&self, v: f32) {
        if let Some(tx) = &self.sender {
            let _ = tx.send((v * 100.).round() as i32);
        }
    }
    unsafe fn audio(&mut self) {
        if self.devices.is_none() {
            self.devices = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER).ok()
        }
        self.output = None;
        self.mic = None;
        self.name = "Параметры звука".into();
        if let Some(dev) = &self.devices {
            if let Ok((d, out)) = endpoint(dev, eRender) {
                if let (Ok(v), Ok(m)) = (out.GetMasterVolumeLevelScalar(), out.GetMute()) {
                    self.volume = v;
                    self.muted = m.as_bool();
                    self.output = Some(out);
                    self.name = device_name(&d).unwrap_or_else(|_| "Устройство вывода".into());
                }
            }
            self.mic = endpoint(dev, eCapture)
                .and_then(|(_, input)| input.GetMute())
                .ok()
                .map(|m| !m.as_bool());
        }
    }
    pub unsafe fn mute(&mut self, mic: bool) {
        let ok = self
            .devices
            .as_ref()
            .and_then(|d| endpoint(d, if mic { eCapture } else { eRender }).ok())
            .is_some_and(|(_, v)| {
                v.GetMute()
                    .and_then(|m| v.SetMute(!m.as_bool(), std::ptr::null()))
                    .is_ok()
            });
        if !ok {
            settings("ms-settings:sound")
        }
        self.audio();
    }
    pub unsafe fn set_volume(&mut self, v: f32) {
        let v = v.clamp(0., 1.);
        if let Some(out) = &self.output {
            if out.SetMasterVolumeLevelScalar(v, std::ptr::null()).is_ok() {
                self.volume = v;
                if v > 0. && self.muted && out.SetMute(false, std::ptr::null()).is_ok() {
                    self.muted = false
                }
            }
        }
    }
    pub unsafe fn choose(&mut self, h: HWND, p: POINT) {
        let mut menu = Menu::new();
        let mut list = vec![];
        if let Some(all) = self
            .devices
            .as_ref()
            .and_then(|d| d.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE).ok())
        {
            for i in 0..all.GetCount().unwrap_or(0) {
                if let Ok(d) = all.Item(i) {
                    let label = device_name(&d).unwrap_or_else(|_| "Устройство вывода".into());
                    list.push(d);
                    menu.add(
                        list.len(),
                        &label,
                        if label == self.name {
                            MF_CHECKED
                        } else {
                            MF_STRING
                        },
                    );
                }
            }
        }
        menu.add(0, "", MF_SEPARATOR);
        menu.add(list.len() + 1, "Параметры звука", MF_STRING);
        let cmd = menu.show(h, p);
        if cmd != 0 && list.get(cmd - 1).is_none_or(|d| select_device(d).is_err()) {
            settings("ms-settings:sound")
        }
        self.audio();
    }
    pub fn toggle(&mut self, i: usize) -> bool {
        if self.pending.is_some() {
            return true;
        }
        if self.on[i].is_none() {
            return false;
        }
        self.access = Radio::RequestAccessAsync().ok();
        self.changing = false;
        if self.access.is_some() {
            self.pending = Some(i);
            true
        } else {
            false
        }
    }
    fn radio_update(&mut self, now: u64) {
        if let (Some(i), Some(op)) = (self.pending, self.access.as_ref()) {
            if op.Status().ok() == Some(AsyncStatus::Started) {
                return;
            }
            let mut ok = op.GetResults().ok() == Some(RadioAccessStatus::Allowed);
            self.access = None;
            if ok && !self.changing {
                self.changing = true;
                self.access = self.radios[i].as_ref().and_then(|r| {
                    r.SetStateAsync(if self.on[i] == Some(true) {
                        RadioState::Off
                    } else {
                        RadioState::On
                    })
                    .ok()
                });
                if self.access.is_some() {
                    return;
                }
                ok = false;
            }
            if !ok {
                unsafe {
                    settings(if i == 0 {
                        "ms-settings:network-wifi"
                    } else {
                        "ms-settings:bluetooth"
                    })
                }
            }
            self.pending = None;
            self.scan = 0;
            self.refresh = 0;
        }
        if self.discover.is_none() && now >= self.scan {
            self.scan = now + 8000;
            if let Ok(op) = Radio::GetRadiosAsync() {
                self.discover = Some(Box::new(move || {
                    if op.Status().ok() == Some(AsyncStatus::Started) {
                        return None;
                    }
                    Some(
                        op.GetResults()
                            .map(|v| v.into_iter().collect())
                            .unwrap_or_default(),
                    )
                }))
            }
        }
        if let Some(list) = self.discover.as_ref().and_then(|f| f()) {
            self.discover = None;
            self.refresh = 0;
            for (i, k) in [RadioKind::WiFi, RadioKind::Bluetooth]
                .into_iter()
                .enumerate()
            {
                self.radios[i] = list.iter().find(|r| r.Kind().ok() == Some(k)).cloned()
            }
        }
    }
    pub unsafe fn update(&mut self, now: u64, drag: bool) {
        self.radio_update(now);
        if now < self.refresh || drag {
            return;
        }
        self.refresh = now + 1200;
        self.audio();
        for i in 0..2 {
            self.on[i] = match self.radios[i].as_ref().and_then(|r| r.State().ok()) {
                Some(RadioState::On) => Some(true),
                Some(RadioState::Off) => Some(false),
                _ => None,
            }
        }
        let mut lang = [0; 16];
        let layout = GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), None));
        let n = GetLocaleInfoW(
            layout.0 as u32 & 65535,
            LOCALE_SISO639LANGNAME,
            Some(&mut lang),
        );
        if n > 0 {
            self.language = String::from_utf16_lossy(&lang[..n as usize - 1]).to_uppercase()
        }
        let mut route = MIB_IPFORWARDROW::default();
        let mut adapter = MIB_IFROW::default();
        self.online = false;
        if GetBestRoute(0x010200c0, None, &mut route) == 0 {
            adapter.dwIndex = route.dwForwardIfIndex;
            self.online = GetIfEntry(&mut adapter) == 0
                && matches!(
                    adapter.dwOperStatus,
                    IF_OPER_STATUS_OPERATIONAL | IF_OPER_STATUS_CONNECTED
                );
        }
        self.wireless = self.online && adapter.dwType == IF_TYPE_IEEE80211;
        let mut power = SYSTEM_POWER_STATUS::default();
        self.battery = (GetSystemPowerStatus(&mut power).is_ok()
            && power.BatteryFlag & 128 == 0
            && power.BatteryLifePercent <= 100)
            .then_some(power.BatteryLifePercent);
    }
}
