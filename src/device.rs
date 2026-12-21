//! On-demand Windows controls. Call from a COM-initialized thread. Keep WMI off
//! the UI thread and commit a slider drag on release, not for every pixel.
use std::{
    mem::size_of,
    ptr::{null, null_mut},
};
use windows::{
    core::{w, BSTR, PCWSTR},
    Win32::{
        Media::Audio::{
            eMultimedia, eRender, Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator,
            MMDeviceEnumerator,
        },
        System::{
            Com::{
                CoCreateInstance, CoSetProxyBlanket, CLSCTX_ALL, CLSCTX_INPROC_SERVER, EOAC_NONE,
                RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
            },
            Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE},
            Variant::VARIANT,
            Wmi::{
                IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator,
                WBEM_FLAG_CONNECT_USE_MAX_WAIT, WBEM_FLAG_ENSURE_LOCATABLE, WBEM_FLAG_FORWARD_ONLY,
                WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_FLAG_RETURN_WBEM_COMPLETE,
            },
        },
        UI::Input::KeyboardAndMouse::{
            SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
            KEYEVENTF_KEYUP, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK,
        },
    },
};

// Resolve the current endpoint for each gesture. Plugging in headphones or
// switching Bluetooth outputs must not leave a cached reference to old speakers.
fn endpoint() -> Option<IAudioEndpointVolume> {
    unsafe {
        let devices: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER).ok()?;
        let output = devices.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?;
        output.Activate(CLSCTX_ALL, None).ok()
    }
}

pub fn volume() -> Option<(u8, bool)> {
    let device = endpoint()?;
    unsafe {
        let level = device.GetMasterVolumeLevelScalar().ok()?.clamp(0.0, 1.0);
        let muted = device.GetMute().ok()?.as_bool();
        Some(((level * 100.0).round() as u8, muted))
    }
}

pub fn set_volume(value: u8) -> bool {
    endpoint().is_some_and(|device| unsafe {
        let scalar = f32::from(value.min(100)) / 100.0;
        device.SetMasterVolumeLevelScalar(scalar, null()).is_ok()
    })
}

pub fn mute() -> bool {
    endpoint().is_some_and(|device| unsafe {
        device
            .GetMute()
            .and_then(|now| device.SetMute(!now.as_bool(), null()))
            .is_ok()
    })
}

// WMI exposes brightness only on supported panels. No registry edits, elevation,
// PowerShell child processes or open WMI connection while the panel is idle.
fn wmi() -> Option<IWbemServices> {
    unsafe {
        let locator: IWbemLocator =
            CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
        let blank = BSTR::new();
        let service = locator
            .ConnectServer(
                &BSTR::from(r"ROOT\WMI"),
                &blank,
                &blank,
                &blank,
                WBEM_FLAG_CONNECT_USE_MAX_WAIT.0,
                &blank,
                None,
            )
            .ok()?;
        CoSetProxyBlanket(
            &service,
            RPC_C_AUTHN_WINNT,
            RPC_C_AUTHZ_NONE,
            PCWSTR::null(),
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        )
        .ok()?;
        Some(service)
    }
}

fn first(service: &IWbemServices, query: &str) -> Option<IWbemClassObject> {
    unsafe {
        let rows = service
            .ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from(query),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY | WBEM_FLAG_ENSURE_LOCATABLE,
                None,
            )
            .ok()?;
        let mut rows_out = [None];
        let mut count = 0;
        rows.Next(1500, &mut rows_out, &mut count).ok().ok()?;
        rows_out[0].take()
    }
}

fn property(obj: &IWbemClassObject, name: PCWSTR) -> Option<VARIANT> {
    let mut out = VARIANT::default();
    unsafe { obj.Get(name, 0, &mut out, None, None).ok()? };
    Some(out)
}

pub fn brightness() -> Option<u8> {
    let panel = first(
        &wmi()?,
        "SELECT * FROM WmiMonitorBrightness WHERE Active = TRUE",
    )?;
    let level = u32::try_from(&property(&panel, w!("CurrentBrightness"))?).ok()?;
    (level <= 100).then_some(level as u8)
}

fn write_brightness(value: u8) -> Option<bool> {
    let service = wmi()?;
    let monitor = first(
        &service,
        "SELECT * FROM WmiMonitorBrightnessMethods WHERE Active = TRUE",
    )?;
    let path = BSTR::try_from(&property(&monitor, w!("__RELPATH"))?).ok()?;
    // WMI method signatures come from the class, not individual instances.
    let synchronous = WBEM_FLAG_RETURN_WBEM_COMPLETE;
    let mut class = None;
    let mut signature = None;
    let mut reply = None;
    unsafe {
        service
            .GetObject(
                &BSTR::from("WmiMonitorBrightnessMethods"),
                synchronous,
                None,
                Some(&mut class),
                None,
            )
            .ok()?;
        class?
            .GetMethod(w!("WmiSetBrightness"), 0, &mut signature, null_mut())
            .ok()?;
        let args = signature?.SpawnInstance(0).ok()?;
        // WMI maps CIM_UINT32 to VT_I4 and CIM_UINT8 to VT_UI1.
        args.Put(w!("Timeout"), 0, &VARIANT::from(0i32), 0).ok()?;
        args.Put(w!("Brightness"), 0, &VARIANT::from(value.min(100)), 0)
            .ok()?;
        service
            .ExecMethod(
                &path,
                &BSTR::from("WmiSetBrightness"),
                synchronous,
                None,
                &args,
                Some(&mut reply),
                None,
            )
            .ok()?;
    }
    let result = property(&reply?, w!("ReturnValue"))?;
    Some(u32::try_from(&result).ok()? == 0)
}

pub fn set_brightness(value: u8) -> bool {
    write_brightness(value).unwrap_or(false)
}

// Metadata is supplied by other apps. Bound work and ignore control characters
// before handing labels to the text renderer.
fn label(value: windows::core::HSTRING) -> String {
    let units = &value[..value.len().min(256)];
    String::from_utf16_lossy(units)
        .chars()
        .filter(|c| !c.is_control())
        .take(96)
        .collect()
}

/// Take one snapshot of the current session on the WinRT worker. Some media
/// apps expose transport controls but omit the track title or playback status.
pub fn playback() -> Option<(bool, String, String)> {
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };
    let manager = Manager::RequestAsync().ok()?.join().ok()?;
    let session = manager.GetCurrentSession().ok()?;
    let playing = session
        .GetPlaybackInfo()
        .and_then(|info| info.PlaybackStatus())
        .ok()
        == Some(Status::Playing);
    let properties = session
        .TryGetMediaPropertiesAsync()
        .and_then(|op| op.join())
        .ok();
    let title = properties
        .as_ref()
        .and_then(|p| p.Title().ok())
        .map(label)
        .unwrap_or_default();
    let artist = properties
        .as_ref()
        .and_then(|p| p.Artist().ok())
        .map(label)
        .unwrap_or_default();
    Some((playing, title, artist))
}

/// Forward one media key gesture to the active Windows media session.
pub fn media(command: &str) {
    let key = match command {
        "play" => VK_MEDIA_PLAY_PAUSE,
        "prev" => VK_MEDIA_PREV_TRACK,
        "next" => VK_MEDIA_NEXT_TRACK,
        _ => return,
    };
    let event = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let events = [
        event(KEYEVENTF_EXTENDEDKEY),
        event(KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP),
    ];
    unsafe {
        SendInput(&events, size_of::<INPUT>() as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_single_line_labels() {
        assert_eq!(label("a\nb\rc".into()), "abc");
        assert_eq!(label("α".repeat(1000).as_str().into()).chars().count(), 96);
    }

    // Safe for headless CI. Pure VARIANT conversion, without interacting with devices.
    #[test]
    fn wmi_value_conversions() {
        let level = VARIANT::from(75u8);
        assert_eq!(u32::try_from(&level).unwrap(), 75);
        let ok = VARIANT::from(0i32);
        assert_eq!(u32::try_from(&ok).unwrap(), 0);
        let name = VARIANT::from("instance_name");
        assert_eq!(BSTR::try_from(&name).unwrap().to_string(), "instance_name");
    }
}
