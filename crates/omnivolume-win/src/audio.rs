//! Read-only inventory of Windows audio endpoints and their volume ranges.
//!
//! Nothing here changes a volume, a mute state or a default device; the
//! only code that sets a volume is in `audio_watch`.
#![allow(unsafe_code)]

use windows::Win32::Devices::FunctionDiscovery::{
    PKEY_Device_FriendlyName, PKEY_DeviceInterface_FriendlyName,
};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, EDataFlow, IMMDevice, IMMDeviceEnumerator, IMMEndpoint,
    MMDeviceEnumerator, eAll, eCapture, eConsole, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize, STGM_READ,
};
use windows::core::Interface;

#[derive(Debug, thiserror::Error)]
#[error("{call} failed: {source}")]
pub struct AudioError {
    pub call: &'static str,
    #[source]
    pub source: windows::core::Error,
}

pub(crate) fn ctx<T>(
    call: &'static str,
    result: windows::core::Result<T>,
) -> Result<T, AudioError> {
    result.map_err(|source| AudioError { call, source })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Render,
    Capture,
    Other,
}

/// Volume characteristics of an endpoint, as exposed by `IAudioEndpointVolume`.
#[derive(Debug, Clone, Copy)]
pub struct Volume {
    pub min_db: f32,
    pub max_db: f32,
    pub increment_db: f32,
    /// Current step index, in `0..step_count`.
    pub step: u32,
    pub step_count: u32,
    pub level_db: f32,
    /// Current level on the 0.0..=1.0 scale used by the Windows slider.
    pub level_scalar: f32,
    pub muted: bool,
    /// `ENDPOINT_HARDWARE_SUPPORT_*` mask: 1 volume, 2 mute, 4 meter.
    pub hardware_support: u32,
}

#[derive(Debug)]
pub struct Endpoint {
    /// Endpoint id. Machine-specific.
    pub id: String,
    pub flow: Flow,
    pub name: Option<String>,
    /// Name of the audio adapter the endpoint belongs to.
    pub adapter: Option<String>,
    /// Default endpoint of its flow for the console role.
    pub is_default: bool,
    pub volume: Result<Volume, AudioError>,
}

/// Balances a successful `CoInitializeEx` on drop.
pub(crate) struct ComGuard;

impl Drop for ComGuard {
    fn drop(&mut self) {
        // SAFETY: only constructed after `CoInitializeEx` succeeded on this
        // thread; every COM object of `endpoints` is dropped before it.
        unsafe { CoUninitialize() };
    }
}

/// Lists the active audio endpoints (render and capture).
///
/// # Errors
/// Fails when COM or the device enumerator is unavailable, or when an
/// endpoint cannot be identified. A failure limited to one endpoint's volume
/// interface is reported in that endpoint's `volume`.
pub fn endpoints() -> Result<Vec<Endpoint>, AudioError> {
    // SAFETY: plain COM initialisation of the calling thread, balanced by
    // `ComGuard` when it succeeds.
    let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    ctx("CoInitializeEx", hr.ok())?;
    let _com = ComGuard;

    // SAFETY: COM is initialised on this thread; the CLSID reference is valid.
    let enumerator: IMMDeviceEnumerator = ctx("CoCreateInstance(MMDeviceEnumerator)", unsafe {
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
    })?;

    let default_ids: Vec<String> = [eRender, eCapture]
        .into_iter()
        .filter_map(|flow| {
            // SAFETY: `enumerator` is a live COM interface.
            let device = unsafe { enumerator.GetDefaultAudioEndpoint(flow, eConsole) }.ok()?;
            endpoint_id(&device).ok()
        })
        .collect();

    // SAFETY: `enumerator` is a live COM interface.
    let collection = ctx("EnumAudioEndpoints", unsafe {
        enumerator.EnumAudioEndpoints(eAll, DEVICE_STATE_ACTIVE)
    })?;
    // SAFETY: `collection` is a live COM interface.
    let count = ctx("IMMDeviceCollection::GetCount", unsafe {
        collection.GetCount()
    })?;

    let mut out = Vec::new();
    for index in 0..count {
        // SAFETY: `collection` is live and `index` is below its count.
        let device = ctx("IMMDeviceCollection::Item", unsafe {
            collection.Item(index)
        })?;
        let id = endpoint_id(&device)?;
        out.push(Endpoint {
            is_default: default_ids.contains(&id),
            id,
            flow: flow(&device),
            name: property(&device, &PKEY_Device_FriendlyName),
            adapter: property(&device, &PKEY_DeviceInterface_FriendlyName),
            volume: volume(&device),
        });
    }
    Ok(out)
}

fn endpoint_id(device: &IMMDevice) -> Result<String, AudioError> {
    // SAFETY: `device` is a live COM interface.
    let raw = ctx("IMMDevice::GetId", unsafe { device.GetId() })?;
    // SAFETY: on success `GetId` returns a valid NUL-terminated UTF-16
    // string, which stays allocated until freed just below.
    let id = String::from_utf16_lossy(unsafe { raw.as_wide() });
    // SAFETY: the string was allocated by COM for the caller to free, is
    // freed exactly once and is not used afterwards.
    unsafe { CoTaskMemFree(Some(raw.0.cast_const().cast())) };
    Ok(id)
}

fn flow(device: &IMMDevice) -> Flow {
    let Ok(endpoint) = device.cast::<IMMEndpoint>() else {
        return Flow::Other;
    };
    // SAFETY: `endpoint` is a live COM interface.
    match unsafe { endpoint.GetDataFlow() } {
        Ok(EDataFlow(f)) if f == eRender.0 => Flow::Render,
        Ok(EDataFlow(f)) if f == eCapture.0 => Flow::Capture,
        _ => Flow::Other,
    }
}

pub(crate) fn property(device: &IMMDevice, key: &PROPERTYKEY) -> Option<String> {
    // SAFETY: `device` is a live COM interface; the store is opened read-only.
    let store = unsafe { device.OpenPropertyStore(STGM_READ) }.ok()?;
    // SAFETY: `store` is live and `key` points to a valid property key.
    let value = unsafe { store.GetValue(key) }.ok()?;
    let text = value.to_string();
    (!text.is_empty()).then_some(text)
}

fn volume(device: &IMMDevice) -> Result<Volume, AudioError> {
    // SAFETY: `device` is a live COM interface; no activation parameters.
    let vol: IAudioEndpointVolume = ctx("IMMDevice::Activate(IAudioEndpointVolume)", unsafe {
        device.Activate(CLSCTX_ALL, None)
    })?;

    let (mut min_db, mut max_db, mut increment_db) = (0f32, 0f32, 0f32);
    // SAFETY: `vol` is live and the three pointers are valid for writes.
    ctx("GetVolumeRange", unsafe {
        vol.GetVolumeRange(&raw mut min_db, &raw mut max_db, &raw mut increment_db)
    })?;

    let (mut step, mut step_count) = (0u32, 0u32);
    // SAFETY: `vol` is live and both pointers are valid for writes.
    ctx("GetVolumeStepInfo", unsafe {
        vol.GetVolumeStepInfo(&raw mut step, &raw mut step_count)
    })?;

    Ok(Volume {
        min_db,
        max_db,
        increment_db,
        step,
        step_count,
        // SAFETY: `vol` is a live COM interface (same for the calls below).
        level_db: ctx("GetMasterVolumeLevel", unsafe {
            vol.GetMasterVolumeLevel()
        })?,
        // SAFETY: see above.
        level_scalar: ctx("GetMasterVolumeLevelScalar", unsafe {
            vol.GetMasterVolumeLevelScalar()
        })?,
        // SAFETY: see above.
        muted: ctx("GetMute", unsafe { vol.GetMute() })?.as_bool(),
        // SAFETY: see above.
        hardware_support: ctx("QueryHardwareSupport", unsafe {
            vol.QueryHardwareSupport()
        })?,
    })
}
