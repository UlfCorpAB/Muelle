//! The speakers and headphones Windows can play to, and making one of them
//! the default, as the output menu in the menu bar's player does.
//!
//! Windows has no public API to change the default output. Like EarTrumpet
//! and SoundSwitch, this uses the undocumented `IPolicyConfig` interface
//! that the Sound control panel itself uses. Should a Windows update ever
//! remove it, `set_default` fails and the caller opens Sound settings.

use std::ffi::c_void;

use windows::{
    Win32::{
        Foundation::PROPERTYKEY,
        Media::Audio::{
            DEVICE_STATE_ACTIVE, ERole, IMMDeviceEnumerator, MMDeviceEnumerator, eCommunications,
            eConsole, eMultimedia, eRender,
        },
        System::Com::{
            CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
            CoUninitialize, STGM_READ,
            StructuredStorage::{PropVariantClear, PropVariantToStringAlloc, PropVariantToUInt32},
        },
    },
    core::{GUID, HRESULT, HSTRING, IUnknown, IUnknown_Vtbl, PCWSTR, interface},
};

/// An output device that is plugged in and enabled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    /// Windows' endpoint id: stable for a device across restarts.
    pub id: String,
    /// The name Windows shows, such as "Speakers (Realtek Audio)".
    pub name: String,
    /// Whether sound plays here now.
    pub default: bool,
    /// Worn on the head, going by what it tells Windows.
    pub headphones: bool,
}

/// `PKEY_Device_FriendlyName`.
const FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 14,
};

/// `PKEY_AudioEndpoint_FormFactor`: 3 for headphones, 5 for a headset.
const FORM_FACTOR: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x1da5d803_d492_4edd_8c23_e0c0ffee7f0e),
    pid: 0,
};

/// `CPolicyConfigClient`.
const POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

/// The Sound control panel's own interface. Only `set_default_endpoint` is
/// called; the others are listed to keep the slots in order.
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn get_mix_format(&self, device: PCWSTR, format: *mut *mut c_void) -> HRESULT;
    fn get_device_format(&self, device: PCWSTR, default: i32, format: *mut *mut c_void) -> HRESULT;
    fn reset_device_format(&self, device: PCWSTR) -> HRESULT;
    fn set_device_format(&self, device: PCWSTR, endpoint: *mut c_void, mix: *mut c_void)
    -> HRESULT;
    fn get_processing_period(
        &self,
        device: PCWSTR,
        default: i32,
        period: *mut i64,
        minimum: *mut i64,
    ) -> HRESULT;
    fn set_processing_period(&self, device: PCWSTR, period: *mut i64) -> HRESULT;
    fn get_share_mode(&self, device: PCWSTR, mode: *mut c_void) -> HRESULT;
    fn set_share_mode(&self, device: PCWSTR, mode: *mut c_void) -> HRESULT;
    fn get_property_value(
        &self,
        device: PCWSTR,
        store: i32,
        key: *const PROPERTYKEY,
        value: *mut c_void,
    ) -> HRESULT;
    fn set_property_value(
        &self,
        device: PCWSTR,
        store: i32,
        key: *const PROPERTYKEY,
        value: *mut c_void,
    ) -> HRESULT;
    fn set_default_endpoint(&self, device: PCWSTR, role: ERole) -> HRESULT;
    fn set_endpoint_visibility(&self, device: PCWSTR, visible: i32) -> HRESULT;
}

/// The active outputs, in Windows' order. Needs COM on this thread (the
/// dock's UI thread has it); see `list_anywhere` otherwise.
#[must_use]
pub fn list() -> Vec<Output> {
    // SAFETY: Core Audio enumeration on a COM thread. Each string Windows
    // allocates is freed, and the property variant cleared, before leaving.
    unsafe {
        let Ok(enumerator) =
            CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return Vec::new();
        };
        let default = enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .ok()
            .and_then(|device| take_string(device.GetId().ok()?));
        let Ok(devices) = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else {
            return Vec::new();
        };
        let count = devices.GetCount().unwrap_or(0);
        (0..count)
            .filter_map(|index| {
                let device = devices.Item(index).ok()?;
                let id = take_string(device.GetId().ok()?)?;
                let store = device.OpenPropertyStore(STGM_READ).ok()?;
                let mut value = store.GetValue(&FRIENDLY_NAME).ok()?;
                let name = PropVariantToStringAlloc(&value)
                    .ok()
                    .and_then(|name| take_string(name));
                let _ = PropVariantClear(&mut value);
                let form = store.GetValue(&FORM_FACTOR).ok();
                let form = form.and_then(|form| PropVariantToUInt32(&form).ok());
                Some(Output {
                    headphones: matches!(form, Some(3 | 5)),
                    default: default.as_deref() == Some(id.as_str()),
                    name: name.unwrap_or_else(|| id.clone()),
                    id,
                })
            })
            .collect()
    }
}

/// `list` from any thread, such as a worker in the Settings app.
#[must_use]
pub fn list_anywhere() -> Vec<Output> {
    // SAFETY: Balanced with CoUninitialize when this call initialized COM.
    let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
    let outputs = list();
    if initialized {
        // SAFETY: Pairs the successful CoInitializeEx above.
        unsafe { CoUninitialize() };
    }
    outputs
}

/// Makes `id` the default output for everything: media, system sounds and
/// calls. Needs COM on this thread.
pub fn set_default(id: &str) -> windows::core::Result<()> {
    let device = HSTRING::from(id);
    // SAFETY: The interface comes from Windows' own class; `device` outlives
    // each call.
    unsafe {
        let policy: IPolicyConfig = CoCreateInstance(&POLICY_CONFIG, None, CLSCTX_ALL)?;
        for role in [eConsole, eMultimedia, eCommunications] {
            policy
                .set_default_endpoint(PCWSTR(device.as_ptr()), role)
                .ok()?;
        }
    }
    Ok(())
}

/// Copies a string Windows allocated, then frees it.
unsafe fn take_string(text: windows::core::PWSTR) -> Option<String> {
    if text.is_null() {
        return None;
    }
    // SAFETY: `text` is a valid, nul-terminated string from Windows, freed
    // here exactly once.
    unsafe {
        let copy = text.to_string().ok();
        CoTaskMemFree(Some(text.0 as *const c_void));
        copy
    }
}
