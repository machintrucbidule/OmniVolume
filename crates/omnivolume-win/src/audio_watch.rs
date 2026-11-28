//! Follows the default render endpoint: change notifications in, slider
//! position out. This is the only code that changes a Windows volume.
#![allow(unsafe_code)]

use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    AUDIO_VOLUME_NOTIFICATION_DATA, IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::core::{GUID, implement};

use crate::audio::{AudioError, ComGuard, ctx, property};

/// Tag attached to the changes this program makes, so that the resulting
/// notification can be told apart from a change made by anyone else.
/// An arbitrary constant.
static OWN_CHANGE: GUID = GUID::from_u128(0x6f1d_5c0a_3b7e_4c52_9a41_d2e8_f7b3_c915);

#[derive(Debug, Clone, Copy)]
pub struct Change {
    pub scalar: f32,
    pub muted: bool,
    /// The change was made through [`Watcher::set_scalar`].
    pub own: bool,
}

#[implement(IAudioEndpointVolumeCallback)]
struct Callback {
    on_change: Box<dyn Fn(Change) + Send + Sync>,
}

#[allow(non_snake_case, reason = "COM method name imposed by the interface")]
impl IAudioEndpointVolumeCallback_Impl for Callback_Impl {
    fn OnNotify(&self, pnotify: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
        // SAFETY: Windows passes either null or a pointer to a notification
        // that stays valid for the duration of this call.
        let Some(data) = (unsafe { pnotify.as_ref() }) else {
            return Ok(());
        };
        (self.on_change)(Change {
            scalar: data.fMasterVolume,
            muted: data.bMuted.as_bool(),
            own: data.guidEventContext == OWN_CHANGE,
        });
        Ok(())
    }
}

/// Keeps the notification registered for as long as it lives.
///
/// Field order matters: COM objects are released before COM is torn down.
pub struct Watcher {
    name: Option<String>,
    volume: IAudioEndpointVolume,
    callback: IAudioEndpointVolumeCallback,
    _com: ComGuard,
}

impl Watcher {
    /// Starts following the endpoint that is the default render device now.
    /// `on_change` is called from a system thread at every volume change.
    ///
    /// # Errors
    /// Fails when there is no default render endpoint or COM is unavailable.
    pub fn default_render(
        on_change: impl Fn(Change) + Send + Sync + 'static,
    ) -> Result<Self, AudioError> {
        // SAFETY: plain COM initialisation of the calling thread, balanced
        // by `ComGuard` when it succeeds.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        ctx("CoInitializeEx", hr.ok())?;
        let com = ComGuard;

        // SAFETY: COM is initialised on this thread; the CLSID is valid.
        let enumerator: IMMDeviceEnumerator =
            ctx("CoCreateInstance(MMDeviceEnumerator)", unsafe {
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            })?;
        // SAFETY: `enumerator` is a live COM interface.
        let device = ctx("GetDefaultAudioEndpoint", unsafe {
            enumerator.GetDefaultAudioEndpoint(eRender, eConsole)
        })?;
        // SAFETY: `device` is a live COM interface; no activation parameters.
        let volume: IAudioEndpointVolume =
            ctx("IMMDevice::Activate(IAudioEndpointVolume)", unsafe {
                device.Activate(CLSCTX_ALL, None)
            })?;

        let callback: IAudioEndpointVolumeCallback = Callback {
            on_change: Box::new(on_change),
        }
        .into();
        // SAFETY: `volume` and `callback` are live COM interfaces; the
        // registration is undone in `Drop` before either is released.
        ctx("RegisterControlChangeNotify", unsafe {
            volume.RegisterControlChangeNotify(&callback)
        })?;

        Ok(Self {
            name: property(&device, &PKEY_Device_FriendlyName),
            volume,
            callback,
            _com: com,
        })
    }

    #[must_use]
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Current slider position, 0.0..=1.0.
    ///
    /// # Errors
    /// Fails when the endpoint is gone.
    pub fn scalar(&self) -> Result<f32, AudioError> {
        // SAFETY: `volume` is a live COM interface.
        ctx("GetMasterVolumeLevelScalar", unsafe {
            self.volume.GetMasterVolumeLevelScalar()
        })
    }

    /// Moves the slider. The resulting notification carries `own == true`.
    ///
    /// # Errors
    /// Fails when the endpoint is gone or refuses the value.
    pub fn set_scalar(&self, scalar: f32) -> Result<(), AudioError> {
        // SAFETY: `volume` is a live COM interface and the context GUID is a
        // constant that outlives the call.
        ctx("SetMasterVolumeLevelScalar", unsafe {
            self.volume
                .SetMasterVolumeLevelScalar(scalar, &raw const OWN_CHANGE)
        })
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        // SAFETY: both interfaces are still alive here; fields are released
        // only after this returns. A failure leaves nothing to clean up.
        let _ = unsafe { self.volume.UnregisterControlChangeNotify(&self.callback) };
    }
}
