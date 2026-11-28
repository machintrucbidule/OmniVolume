//! Tells when a HID interface appears, so that a missing headset can be
//! waited for instead of being looked for again and again.
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::ptr;

use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_NOTIFY_ACTION, CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL, CM_NOTIFY_EVENT_DATA,
    CM_NOTIFY_FILTER, CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE, CM_Register_Notification,
    CM_Unregister_Notification, CR_SUCCESS, HCMNOTIFICATION,
};
use windows_sys::Win32::Devices::HumanInterfaceDevice::GUID_DEVINTERFACE_HID;

use crate::hid::QueryError;

type Callback = Box<dyn Fn() + Send + Sync>;

/// Called by Windows, on one of its own threads, for every event of the
/// registration.
unsafe extern "system" fn on_event(
    _notification: HCMNOTIFICATION,
    context: *const c_void,
    action: CM_NOTIFY_ACTION,
    _data: *const CM_NOTIFY_EVENT_DATA,
    _data_size: u32,
) -> u32 {
    if action == CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL {
        // SAFETY: `context` is the pointer given at registration: a
        // `Callback` that `ArrivalWatch` frees only after the registration
        // has been removed, which waits for running callbacks to return.
        let callback = unsafe { &*context.cast::<Callback>() };
        callback();
    }
    // ERROR_SUCCESS.
    0
}

/// Keeps the notification registered for as long as it lives.
pub struct ArrivalWatch {
    notification: HCMNOTIFICATION,
    callback: *mut Callback,
}

impl ArrivalWatch {
    /// `on_arrival` is called from a system thread each time a HID
    /// interface, of any device, becomes available.
    ///
    /// # Errors
    /// Fails when Windows refuses the registration.
    pub fn new(on_arrival: impl Fn() + Send + Sync + 'static) -> Result<Self, QueryError> {
        let callback: *mut Callback = Box::into_raw(Box::new(Box::new(on_arrival)));
        // SAFETY: CM_NOTIFY_FILTER is plain data (integers, a GUID, a
        // fixed array), for which the all-zero pattern is a valid value.
        let mut filter: CM_NOTIFY_FILTER = unsafe { std::mem::zeroed() };
        filter.cbSize = u32::try_from(size_of::<CM_NOTIFY_FILTER>()).unwrap_or(0);
        filter.FilterType = CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE;
        filter.u.DeviceInterface.ClassGuid = GUID_DEVINTERFACE_HID;

        let mut notification: HCMNOTIFICATION = ptr::null_mut();
        // SAFETY: `filter` is initialised with its size; `callback` points
        // to a live `Callback` that outlives the registration (see `Drop`);
        // `on_event` has the signature the function expects; `notification`
        // is a valid place to write the handle.
        let cr = unsafe {
            CM_Register_Notification(
                &raw const filter,
                callback.cast::<c_void>(),
                Some(on_event),
                &raw mut notification,
            )
        };
        if cr != CR_SUCCESS {
            // SAFETY: the registration failed, so nothing else holds the
            // pointer made by `Box::into_raw` just above.
            drop(unsafe { Box::from_raw(callback) });
            return Err(QueryError {
                call: "CM_Register_Notification",
                code: cr,
            });
        }
        Ok(Self {
            notification,
            callback,
        })
    }
}

impl Drop for ArrivalWatch {
    fn drop(&mut self) {
        // SAFETY: the handle came from a successful registration and is
        // removed only here, never from inside the callback. Removal waits
        // for running callbacks to finish, so nothing can reach `callback`
        // afterwards; it came from `Box::into_raw` and is freed only here.
        unsafe {
            CM_Unregister_Notification(self.notification);
            drop(Box::from_raw(self.callback));
        }
    }
}
