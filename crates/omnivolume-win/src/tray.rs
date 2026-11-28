//! Notification-area icon with a small menu, and the message loop behind it.
//!
//! The icon belongs to a hidden window that is never shown. The thread that
//! creates the [`Tray`] must also run it: a window only receives messages on
//! the thread that created it. Other threads talk to it through [`Status`].
#![allow(unsafe_code)]

use std::ptr;
use std::sync::{Arc, Mutex};

use windows_sys::Win32::Foundation::{GetLastError, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GWLP_USERDATA, GetCursorPos, GetMessageW, GetSystemMetrics,
    GetWindowLongPtrW, HICON, IDI_APPLICATION, IMAGE_ICON, IsWindow, LR_SHARED, LoadIconW,
    LoadImageW, MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING, MSG, PostMessageW, PostQuitMessage,
    RegisterClassW, RegisterWindowMessageW, SM_CXSMICON, SM_CYSMICON, SetForegroundWindow,
    SetWindowLongPtrW, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu,
    TranslateMessage, WM_APP, WM_CLOSE, WM_DESTROY, WM_LBUTTONUP, WM_RBUTTONUP, WNDCLASSW,
};

/// Sent by the shell to the hidden window when the icon is clicked.
const WM_TRAY: u32 = WM_APP + 1;
/// Sent by [`Status::set`] to refresh the tooltip.
const WM_STATUS: u32 = WM_APP + 2;
const ICON_ID: u32 = 1;
const MENU_QUIT: usize = 1;
/// Menu identifier of the caller's item 0; item `n` is `MENU_ITEMS + n`.
const MENU_ITEMS: usize = 100;

/// A clickable line of the menu, defined by the caller. An empty label
/// stands for a separator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuItem {
    /// Passed back to the command handler when the line is clicked.
    pub id: u16,
    pub label: String,
    /// Shown with a check mark.
    pub checked: bool,
}

#[derive(Debug, thiserror::Error)]
#[error("{call} failed with Windows error {code}")]
pub struct TrayError {
    pub call: &'static str,
    pub code: u32,
}

fn last_error(call: &'static str) -> TrayError {
    // SAFETY: reads the calling thread's last-error value; no preconditions.
    let code = unsafe { GetLastError() };
    TrayError { call, code }
}

/// Null-terminated UTF-16 copy of `text`.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// What the window procedure needs; owned by [`Tray`], reached from the
/// window through its user data slot.
struct State {
    app_name: String,
    status: Arc<Mutex<String>>,
    items: Arc<Mutex<Vec<MenuItem>>>,
    /// Called on the window's thread with the id of the clicked item.
    on_command: Box<dyn Fn(u16)>,
    icon: HICON,
    /// Broadcast by the shell when the taskbar is (re)created, for instance
    /// after Explorer restarts: icons must be added again.
    taskbar_created: u32,
}

impl State {
    fn status(&self) -> String {
        self.status
            .lock()
            .map(|text| text.clone())
            .unwrap_or_default()
    }

    fn icon_data(&self, hwnd: HWND) -> NOTIFYICONDATAW {
        // SAFETY: NOTIFYICONDATAW is plain data made of integers, handles
        // and arrays, for which the all-zero pattern is a valid value.
        let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        data.cbSize = u32::try_from(size_of::<NOTIFYICONDATAW>()).unwrap_or(0);
        data.hWnd = hwnd;
        data.uID = ICON_ID;
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = WM_TRAY;
        data.hIcon = self.icon;
        let tip = format!("{}\n{}", self.app_name, self.status());
        // The last slot stays zero: the tooltip must be null-terminated.
        let room = data.szTip.len() - 1;
        for (slot, unit) in data.szTip.iter_mut().zip(tip.encode_utf16().take(room)) {
            *slot = unit;
        }
        data
    }

    /// Adds, refreshes or removes the icon. Failures are ignored on purpose:
    /// at logon the taskbar may not exist yet, and the icon is added again
    /// when the shell announces it.
    fn notify(&self, hwnd: HWND, action: u32) {
        let data = self.icon_data(hwnd);
        // SAFETY: `data` is a fully initialised NOTIFYICONDATAW with its
        // size set, alive for the duration of the call.
        unsafe { Shell_NotifyIconW(action, &raw const data) };
    }

    fn show_menu(&self, hwnd: HWND) {
        // SAFETY: no preconditions; a null result is handled below.
        let menu = unsafe { CreatePopupMenu() };
        if menu.is_null() {
            return;
        }
        // Greyed, informative entries: the program's name, then one per
        // line of the status.
        let text = self.status();
        let status: Vec<Vec<u16>> = std::iter::once(self.app_name.as_str())
            .chain(text.lines())
            .map(wide)
            .collect();
        let items = self
            .items
            .lock()
            .map(|items| items.clone())
            .unwrap_or_default();
        let labels: Vec<Vec<u16>> = items.iter().map(|item| wide(&item.label)).collect();
        let quit = wide("Quit");
        let mut cursor = POINT { x: 0, y: 0 };
        // SAFETY: `menu` is a live menu handle destroyed at the end of this
        // block; the strings are null-terminated and outlive the calls, the
        // menu copies them; `cursor` is a valid POINT to write to; `hwnd` is
        // the window this procedure is running for.
        let command = unsafe {
            for line in &status {
                AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, line.as_ptr());
            }
            AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
            for (index, (item, label)) in items.iter().zip(&labels).enumerate() {
                if item.label.is_empty() {
                    AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
                    continue;
                }
                let check = if item.checked { MF_CHECKED } else { 0 };
                AppendMenuW(menu, MF_STRING | check, MENU_ITEMS + index, label.as_ptr());
            }
            if !items.is_empty() {
                AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
            }
            AppendMenuW(menu, MF_STRING, MENU_QUIT, quit.as_ptr());
            GetCursorPos(&raw mut cursor);
            // Required for the menu to close when the user clicks elsewhere.
            SetForegroundWindow(hwnd);
            let command = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                cursor.x,
                cursor.y,
                0,
                hwnd,
                ptr::null(),
            );
            DestroyMenu(menu);
            command
        };
        let Ok(command) = usize::try_from(command) else {
            return;
        };
        if command == MENU_QUIT {
            // SAFETY: `hwnd` is the live window this procedure runs for.
            unsafe { DestroyWindow(hwnd) };
        } else if let Some(item) = command
            .checked_sub(MENU_ITEMS)
            .and_then(|index| items.get(index))
        {
            (self.on_command)(item.id);
        }
    }
}

extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: the user data slot holds either zero (before `Tray::new`
    // stores the pointer, and after `Tray::drop` clears it) or a pointer to
    // the `State` owned by the `Tray`, which outlives the window.
    let state = unsafe { (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const State).as_ref() };
    let Some(state) = state else {
        // SAFETY: forwards the arguments this procedure was called with.
        return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
    };
    match message {
        WM_TRAY => {
            // Without a version negotiation, `lparam` is the mouse message.
            let mouse = u32::try_from(lparam & 0xFFFF).unwrap_or(0);
            if mouse == WM_RBUTTONUP || mouse == WM_LBUTTONUP {
                state.show_menu(hwnd);
            }
            0
        }
        WM_STATUS => {
            state.notify(hwnd, NIM_MODIFY);
            0
        }
        WM_DESTROY => {
            state.notify(hwnd, NIM_DELETE);
            // SAFETY: no preconditions; ends this thread's message loop.
            unsafe { PostQuitMessage(0) };
            0
        }
        other if other == state.taskbar_created => {
            state.notify(hwnd, NIM_ADD);
            0
        }
        // SAFETY: forwards the arguments this procedure was called with.
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

/// Lets any thread change the status shown in the tooltip and the menu.
/// Each line of the text becomes one line of both.
#[derive(Clone)]
pub struct Status {
    text: Arc<Mutex<String>>,
    items: Arc<Mutex<Vec<MenuItem>>>,
    /// The window handle as an integer, so that the value can cross threads.
    hwnd: isize,
}

impl Status {
    /// Removes the icon and ends [`Tray::run`], as picking Quit does.
    pub fn quit(&self) {
        // SAFETY: posting to a window handle is allowed from any thread and
        // fails cleanly when the window no longer exists.
        unsafe { PostMessageW(self.hwnd as HWND, WM_CLOSE, 0, 0) };
    }

    /// Replaces the clickable lines of the menu. Takes effect the next
    /// time the menu is opened.
    pub fn set_items(&self, items: Vec<MenuItem>) {
        if let Ok(mut current) = self.items.lock() {
            *current = items;
        }
    }

    pub fn set(&self, text: &str) {
        if let Ok(mut current) = self.text.lock() {
            text.clone_into(&mut current);
        }
        // SAFETY: posting to a window handle is allowed from any thread and
        // fails cleanly when the window no longer exists.
        unsafe { PostMessageW(self.hwnd as HWND, WM_STATUS, 0, 0) };
    }
}

/// The icon and its hidden window. Dropping it removes both.
pub struct Tray {
    hwnd: HWND,
    state: *mut State,
}

impl Tray {
    /// Creates the hidden window and shows the icon. `icon_resource` is the
    /// identifier of an icon in the executable's resources; the stock
    /// application icon is used when there is none. `on_command` is called
    /// on this thread with the id of a clicked [`MenuItem`].
    ///
    /// # Errors
    /// Fails when the window class or the window cannot be created.
    pub fn new(
        app_name: &str,
        icon_resource: u16,
        status: &str,
        on_command: impl Fn(u16) + 'static,
    ) -> Result<(Self, Status), TrayError> {
        let name = wide(app_name);
        let taskbar_created_name = wide("TaskbarCreated");
        // SAFETY: a null module name asks for the handle of this executable.
        let instance = unsafe { GetModuleHandleW(ptr::null()) };
        // SAFETY: `instance` is this executable; a pointer whose value is a
        // 16-bit number designates a resource by identifier, as documented
        // for MAKEINTRESOURCE; no preconditions for GetSystemMetrics. The
        // icon is shared (LR_SHARED): the system owns and frees it. A null
        // result is handled just below.
        let mut icon = unsafe {
            LoadImageW(
                instance,
                usize::from(icon_resource) as *const u16,
                IMAGE_ICON,
                GetSystemMetrics(SM_CXSMICON),
                GetSystemMetrics(SM_CYSMICON),
                LR_SHARED,
            )
        };
        if icon.is_null() {
            // SAFETY: a null instance with IDI_APPLICATION loads the stock
            // application icon, which is shared and never needs to be freed.
            icon = unsafe { LoadIconW(ptr::null_mut(), IDI_APPLICATION) };
        }
        // SAFETY: the string is null-terminated and alive for the call.
        let taskbar_created = unsafe { RegisterWindowMessageW(taskbar_created_name.as_ptr()) };

        // SAFETY: WNDCLASSW is plain data (integers, handles, pointers, an
        // optional function pointer) for which all-zero is a valid value.
        let mut class: WNDCLASSW = unsafe { std::mem::zeroed() };
        class.lpfnWndProc = Some(window_proc);
        class.hInstance = instance;
        class.lpszClassName = name.as_ptr();
        // SAFETY: `class` is initialised and `name` outlives the call.
        if unsafe { RegisterClassW(&raw const class) } == 0 {
            return Err(last_error("RegisterClassW"));
        }
        // SAFETY: the class was registered above; both strings are
        // null-terminated and alive for the call; no parent, menu or
        // creation parameter. The window is never shown.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                name.as_ptr(),
                name.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                instance,
                ptr::null(),
            )
        };
        if hwnd.is_null() {
            return Err(last_error("CreateWindowExW"));
        }

        let text = Arc::new(Mutex::new(status.to_owned()));
        let items = Arc::new(Mutex::new(Vec::new()));
        let state = Box::into_raw(Box::new(State {
            app_name: app_name.to_owned(),
            status: Arc::clone(&text),
            items: Arc::clone(&items),
            on_command: Box::new(on_command),
            icon,
            taskbar_created,
        }));
        // SAFETY: `hwnd` is the live window created above; `state` points to
        // a live `State` that is freed only in `Drop`, after the slot has
        // been cleared.
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, state as isize);
            (*state).notify(hwnd, NIM_ADD);
        }
        Ok((
            Self { hwnd, state },
            Status {
                text,
                items,
                hwnd: hwnd as isize,
            },
        ))
    }

    /// Serves the icon until the user picks Quit.
    pub fn run(self) {
        // SAFETY: MSG is plain data for which all-zero is a valid value.
        let mut message: MSG = unsafe { std::mem::zeroed() };
        // SAFETY: `message` is a valid MSG to write to and then read from;
        // a null window means every message of this thread. GetMessageW
        // returns 0 on WM_QUIT and -1 on error; both end the loop.
        while unsafe { GetMessageW(&raw mut message, ptr::null_mut(), 0, 0) } > 0 {
            // SAFETY: `message` was filled by GetMessageW just above.
            unsafe {
                TranslateMessage(&raw const message);
                DispatchMessageW(&raw const message);
            }
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        // SAFETY: `hwnd` was created on this thread (`Tray` cannot be sent
        // to another one). If the window still exists it is destroyed while
        // `state` is still alive, which removes the icon; the slot is then
        // cleared so that nothing can reach `state` once it is freed.
        // `state` came from `Box::into_raw` in `new` and is freed only here.
        unsafe {
            if IsWindow(self.hwnd) != 0 {
                DestroyWindow(self.hwnd);
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            }
            drop(Box::from_raw(self.state));
        }
    }
}
