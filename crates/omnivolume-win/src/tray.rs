//! Notification-area icon with a small menu, and the message loop behind it.
//!
//! The icon belongs to a hidden window that is never shown. The thread that
//! creates the [`Tray`] must also run it: a window only receives messages on
//! the thread that created it. Other threads talk to it through [`Status`].
#![allow(unsafe_code)]

use std::cell::Cell;
use std::ptr;
use std::sync::{Arc, Mutex};

use windows_sys::Win32::Foundation::{GetLastError, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_WARNING, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GWLP_USERDATA, GetCursorPos, GetMessageW, GetSystemMetrics,
    GetWindowLongPtrW, HICON, HMENU, IDI_APPLICATION, IMAGE_ICON, IsWindow, LR_SHARED, LoadIconW,
    LoadImageW, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MSG, PostMessageW,
    PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SM_CXSMICON, SM_CYSMICON,
    SetForegroundWindow, SetWindowLongPtrW, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    TrackPopupMenu, TranslateMessage, WM_APP, WM_CLOSE, WM_DESTROY, WM_LBUTTONUP, WM_RBUTTONUP,
    WM_SETTINGCHANGE, WNDCLASSW,
};

use crate::badge::{self, Badge, Icon};

/// Sent by the shell to the hidden window when the icon is clicked.
const WM_TRAY: u32 = WM_APP + 1;
/// Sent by [`Status::set`] to refresh the tooltip.
const WM_STATUS: u32 = WM_APP + 2;
/// Sent by [`Status::set_battery`] to redraw the icon.
const WM_NUMBER: u32 = WM_APP + 3;
/// Sent by [`Status::notify`] to show a notification.
const WM_BALLOON: u32 = WM_APP + 4;
const ICON_ID: u32 = 1;
const MENU_QUIT: usize = 1;
/// Menu identifier of the caller's item with id 0; the item with id `n` is
/// `MENU_ITEMS + n`.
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
    /// When not empty, the line opens these lines as a submenu instead of
    /// being a command itself.
    pub submenu: Vec<MenuItem>,
}

/// Adds `items` to `menu`, submenus included.
///
/// # Safety
/// `menu` must be a live menu handle.
unsafe fn append(menu: HMENU, items: &[MenuItem]) {
    for item in items {
        let label = wide(&item.label);
        let check = if item.checked { MF_CHECKED } else { 0 };
        // SAFETY: `menu` is live by contract; `label` is null-terminated
        // and copied by the call; a submenu handle that could not be
        // created is skipped, and one that is attached is destroyed with
        // its parent.
        unsafe {
            if item.label.is_empty() {
                AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
            } else if item.submenu.is_empty() {
                let id = MENU_ITEMS + usize::from(item.id);
                AppendMenuW(menu, MF_STRING | check, id, label.as_ptr());
            } else {
                let child = CreatePopupMenu();
                if child.is_null() {
                    continue;
                }
                append(child, &item.submenu);
                AppendMenuW(menu, MF_POPUP | check, child as usize, label.as_ptr());
            }
        }
    }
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

/// Copies `text` into a fixed-size, null-terminated UTF-16 field, cut if
/// it does not fit. The last slot stays zero.
fn fill(field: &mut [u16], text: &str) {
    let room = field.len().saturating_sub(1);
    for (slot, unit) in field.iter_mut().zip(text.encode_utf16().take(room)) {
        *slot = unit;
    }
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
    /// The battery level to show instead of the program icon, and how.
    battery: Arc<Mutex<Option<Badge>>>,
    /// The icon drawn for that level; it must outlive its use by the shell.
    /// Never borrowed, only taken and put back: the window procedure can be
    /// entered again while it is running.
    drawn: Cell<Option<Icon>>,
    /// The title and text of the notification to show next.
    balloon: Arc<Mutex<Option<(String, String)>>>,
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
        let drawn = self.drawn.take();
        data.hIcon = drawn.as_ref().map_or(self.icon, Icon::handle);
        self.drawn.set(drawn);
        fill(
            &mut data.szTip,
            &format!("{}\n{}", self.app_name, self.status()),
        );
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

    /// Shows the waiting notification, if any, as a Windows notification
    /// coming from the icon. Ignored by the shell when notifications are
    /// turned off or in "do not disturb".
    fn balloon(&self, hwnd: HWND) {
        let Some((title, text)) = self.balloon.lock().ok().and_then(|mut next| next.take()) else {
            return;
        };
        // SAFETY: NOTIFYICONDATAW is plain data made of integers, handles
        // and arrays, for which the all-zero pattern is a valid value.
        let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        data.cbSize = u32::try_from(size_of::<NOTIFYICONDATAW>()).unwrap_or(0);
        data.hWnd = hwnd;
        data.uID = ICON_ID;
        data.uFlags = NIF_INFO;
        data.dwInfoFlags = NIIF_WARNING;
        fill(&mut data.szInfoTitle, &title);
        fill(&mut data.szInfo, &text);
        // SAFETY: `data` is a fully initialised NOTIFYICONDATAW with its
        // size set, alive for the duration of the call.
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &raw const data) };
    }

    /// Draws the icon for the battery level to show, or goes back to the program
    /// icon, and hands the result to the shell.
    fn redraw(&self, hwnd: HWND) {
        let battery = self.battery.lock().map(|battery| *battery).unwrap_or(None);
        let icon = battery.and_then(|shown| {
            // SAFETY: no preconditions.
            let size = unsafe { GetSystemMetrics(SM_CXSMICON) };
            badge::battery_icon(
                shown,
                u16::try_from(size).unwrap_or(16),
                badge::taskbar_is_light(),
            )
        });
        let previous = self.drawn.replace(icon);
        self.notify(hwnd, NIM_MODIFY);
        // Only now is the previous icon no longer shown.
        drop(previous);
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
            append(menu, &items);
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
        } else if let Some(id) = command
            .checked_sub(MENU_ITEMS)
            .and_then(|id| u16::try_from(id).ok())
        {
            (self.on_command)(id);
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
        WM_NUMBER => {
            state.redraw(hwnd);
            0
        }
        WM_BALLOON => {
            state.balloon(hwnd);
            0
        }
        WM_SETTINGCHANGE => {
            // The taskbar may have turned light or dark, or changed scale.
            state.redraw(hwnd);
            // SAFETY: forwards the arguments this procedure was called with.
            unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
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
    battery: Arc<Mutex<Option<Badge>>>,
    balloon: Arc<Mutex<Option<(String, String)>>>,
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

    /// Shows a battery level in place of the program icon, or the program
    /// icon again with `None`.
    pub fn set_battery(&self, battery: Option<Badge>) {
        if let Ok(mut current) = self.battery.lock() {
            if *current == battery {
                return;
            }
            *current = battery;
        }
        // SAFETY: posting to a window handle is allowed from any thread and
        // fails cleanly when the window no longer exists.
        unsafe { PostMessageW(self.hwnd as HWND, WM_NUMBER, 0, 0) };
    }

    /// Shows a Windows notification coming from the icon.
    pub fn notify(&self, title: &str, text: &str) {
        if let Ok(mut next) = self.balloon.lock() {
            *next = Some((title.to_owned(), text.to_owned()));
        }
        // SAFETY: posting to a window handle is allowed from any thread and
        // fails cleanly when the window no longer exists.
        unsafe { PostMessageW(self.hwnd as HWND, WM_BALLOON, 0, 0) };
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
        let battery = Arc::new(Mutex::new(None));
        let balloon = Arc::new(Mutex::new(None));
        let state = Box::into_raw(Box::new(State {
            app_name: app_name.to_owned(),
            status: Arc::clone(&text),
            items: Arc::clone(&items),
            on_command: Box::new(on_command),
            icon,
            battery: Arc::clone(&battery),
            drawn: Cell::new(None),
            balloon: Arc::clone(&balloon),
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
                battery,
                balloon,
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
