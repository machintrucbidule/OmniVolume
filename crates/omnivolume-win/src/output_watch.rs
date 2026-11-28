//! Tells when the default render endpoint changes: another output picked in
//! Windows, or the current one appearing or going away.
#![allow(unsafe_code)]

use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::{
    DEVICE_STATE, EDataFlow, ERole, IMMDeviceEnumerator, IMMNotificationClient,
    IMMNotificationClient_Impl, MMDeviceEnumerator, eConsole, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::core::{PCWSTR, implement};

use crate::audio::{AudioError, ComGuard, ctx};

#[implement(IMMNotificationClient)]
struct Client {
    on_change: Box<dyn Fn() + Send + Sync>,
}

#[allow(non_snake_case, reason = "COM method names imposed by the interface")]
impl IMMNotificationClient_Impl for Client_Impl {
    fn OnDeviceStateChanged(
        &self,
        _id: &PCWSTR,
        _state: DEVICE_STATE,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnDeviceAdded(&self, _id: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnDeviceRemoved(&self, _id: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnDefaultDeviceChanged(
        &self,
        flow: EDataFlow,
        role: ERole,
        _id: &PCWSTR,
    ) -> windows::core::Result<()> {
        // Windows reports each role separately; the volume keys and the
        // slider act on the console role of the render side.
        if flow == eRender && role == eConsole {
            (self.on_change)();
        }
        Ok(())
    }

    fn OnPropertyValueChanged(
        &self,
        _id: &PCWSTR,
        _key: &PROPERTYKEY,
    ) -> windows::core::Result<()> {
        Ok(())
    }
}

/// Keeps the notification registered for as long as it lives.
///
/// Field order matters: COM objects are released before COM is torn down.
pub struct OutputWatch {
    enumerator: IMMDeviceEnumerator,
    client: IMMNotificationClient,
    _com: ComGuard,
}

impl OutputWatch {
    /// `on_change` is called from a system thread each time the default
    /// render endpoint changes, including when there is none any more.
    ///
    /// # Errors
    /// Fails when COM is unavailable or the registration is refused.
    pub fn new(on_change: impl Fn() + Send + Sync + 'static) -> Result<Self, AudioError> {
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
        let client: IMMNotificationClient = Client {
            on_change: Box::new(on_change),
        }
        .into();
        // SAFETY: both are live COM interfaces; the registration is undone
        // in `Drop` before either is released.
        ctx("RegisterEndpointNotificationCallback", unsafe {
            enumerator.RegisterEndpointNotificationCallback(&client)
        })?;
        Ok(Self {
            enumerator,
            client,
            _com: com,
        })
    }
}

impl Drop for OutputWatch {
    fn drop(&mut self) {
        // SAFETY: both interfaces are still alive here; fields are released
        // only after this returns. A failure leaves nothing to clean up.
        let _ = unsafe {
            self.enumerator
                .UnregisterEndpointNotificationCallback(&self.client)
        };
    }
}
