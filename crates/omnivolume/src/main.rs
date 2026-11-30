//! Keeps the Windows default output volume and the headset's hardware
//! volume in step, in both directions.
//!
//! Thin wiring only. No window: the program lives in the notification area.
//! Five threads, all blocked while nothing happens: the main thread serving
//! the icon, the two device readers (wheel and battery announcements; answers
//! to the status query), the Windows notification thread (owned by the
//! system) and the sync loop, which waits on a channel fed by the others.
#![forbid(unsafe_code)]
#![windows_subsystem = "windows"]
#![allow(
    non_snake_case,
    reason = "the executable is named after the project, OmniVolume"
)]

mod updater;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::OnceLock;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use omnivolume_core::battery_alert::LowBatteryAlert;
use omnivolume_core::config::{self, Config, TrayIcon};
use omnivolume_core::controller::{Controller, Hardware, Outcome, WindowsVolume};
use omnivolume_core::devices::{self, BatterySource, Model, Support};
use omnivolume_core::logfile::RotatingLog;
use omnivolume_core::mapping::{self, Curve, Grid};
use omnivolume_core::protocol::{self, Battery, InputEvent, VolumeCommand};
use omnivolume_core::reconnect::Reconnect;
use omnivolume_core::sync::{Clock, Engine, Millis};
use omnivolume_core::update::Version;
use omnivolume_win::audio_watch::Watcher;
use omnivolume_win::badge::{Badge, Style};
use omnivolume_win::console;
use omnivolume_win::hid::{self, Reader};
use omnivolume_win::hid_out::Writer;
use omnivolume_win::hid_watch::ArrivalWatch;
use omnivolume_win::instance::SingleInstance;
use omnivolume_win::keys::{self, VolumeKey};
use omnivolume_win::localtime;
use omnivolume_win::memory;
use omnivolume_win::output_watch::OutputWatch;
use omnivolume_win::startup;
use omnivolume_win::tray::{MenuItem, Status, Tray};

const APP_NAME: &str = "OmniVolume";
/// Identifier of the program icon in `OmniVolume.rc`.
const ICON_RESOURCE: u16 = 1;

// Menu commands.
const MENU_GRID_WINDOWS: u16 = 1;
const MENU_GRID_HEADSET: u16 = 2;
const MENU_OPEN_SETTINGS: u16 = 3;
const MENU_START_WITH_WINDOWS: u16 = 4;
const MENU_OPEN_LOG: u16 = 5;
const MENU_CURVE_LINEAR: u16 = 6;
const MENU_CURVE_GENTLE: u16 = 7;
const MENU_CURVE_STRONG: u16 = 8;
const MENU_INSTALL_UPDATE: u16 = 9;
const MENU_CHECK_UPDATES: u16 = 10;
/// The first of the tray icon choices; they follow in the order of
/// `TrayIcon::ALL`.
const MENU_TRAY_ICON: u16 = 11;
const MENU_TRAY_ICON_LAST: u16 = 15;
/// Not a command: the line that opens the tray icon choices.
const MENU_TRAY_ICON_GROUP: u16 = 16;
/// Not a command: draws a line between groups.
const MENU_SEPARATOR: u16 = 0;

/// Each of the two log files stops growing at this size.
const LOG_MAX_BYTES: u64 = 256 * 1024;

/// The log file; unset in dry-run mode, where nothing is written.
static JOURNAL: OnceLock<RotatingLog> = OnceLock::new();

/// Adds a dated line to the log file. A log that cannot be written is not
/// worth stopping for.
fn journal(text: &str) {
    if let Some(log) = JOURNAL.get() {
        let _ = log.append(&format!("{} {text}", localtime::now_text()));
    }
}

/// Prints a line and adds it to the log file: for what is worth finding
/// later, not for every volume step.
macro_rules! say {
    ($($arg:tt)*) => {{
        let text = format!($($arg)*);
        println!("{text}");
        journal(&text);
    }};
}

/// `%LOCALAPPDATA%\OmniVolume\OmniVolume.log`, when the variable is set.
fn log_path() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(base).join(APP_NAME).join("OmniVolume.log"))
}

const COMMAND_USAGE_PAGE: u16 = 0xFFC0;
const EVENT_USAGE_PAGE: u16 = 0xFF00;

/// How far a volume key moves the Windows slider.
const KEY_STEP: f32 = 0.02;
/// Windows changes are ignored this long after a wheel movement.
const HOLD_MS: Millis = 250;
const RETRY_SHORTEST_MS: Millis = 1_000;
const RETRY_LONGEST_MS: Millis = 30_000;
/// How long after the last thing that happened the memory not in use is
/// given back to Windows.
const IDLE_RELEASE_MS: Millis = 5_000;
/// How long the headset is looked for before waiting for a device to appear.
/// Long enough for all its interfaces to be there after it is plugged in.
const SEARCH_MS: Millis = 10_000;

const USAGE: &str = "usage: OmniVolume [--console | --dry-run | --after-update]
  --console     print what is done to the terminal the program was started from
  --dry-run     observe and print what would be done, change nothing
  --after-update  used by the program itself when it restarts after an update";

enum Message {
    /// A line of the icon's menu was clicked.
    Menu(u16),
    Windows {
        scalar: f32,
        own: bool,
        /// Which followed output this comes from; see `attach`.
        output: u32,
    },
    /// The default Windows output is another one, or none.
    OutputChanged,
    /// The answer to "is there a newer release?".
    UpdateChecked(Result<Option<Version>, String>),
    /// The new executable is in place at this path, or the reason it is not.
    UpdateInstalled(Result<PathBuf, String>),
    Wheel(u8),
    /// Battery levels, announced by the device or given in answer.
    Battery(Battery),
    Connected {
        model: &'static Model,
        command_path: String,
        /// Length the device declares for its output reports.
        report_len: usize,
    },
    Lost(String),
}

#[derive(Clone, Copy)]
struct MonotonicClock(Instant);

impl Clock for MonotonicClock {
    fn now(&self) -> Millis {
        Millis::try_from(self.0.elapsed().as_millis()).unwrap_or(Millis::MAX)
    }
}

/// The device's volume. `writer` is `None` in dry-run mode, where nothing
/// is sent.
struct DeviceVolume {
    writer: Option<Writer>,
    command: VolumeCommand,
    report_len: usize,
}

impl Hardware for DeviceVolume {
    type Error = String;

    fn set_volume(&mut self, raw: u8) -> Result<(), String> {
        let report = protocol::encode_volume(self.command, raw, self.report_len)
            .map_err(|err| err.to_string())?;
        match &self.writer {
            Some(writer) => writer.send(&report).map_err(|err| err.to_string()),
            None => Ok(()),
        }
    }
}

/// The slider of the followed output; `watcher` is `None` while no output
/// is followed.
struct Slider {
    watcher: Option<Watcher>,
    grid: Grid,
    dry_run: bool,
}

impl WindowsVolume for Slider {
    type Error = String;

    /// Moves the slider and makes Windows show its volume indicator, as it
    /// does for the keyboard: the slider is placed one key step away from
    /// the target, then a volume key press covers that step. On the headset
    /// grid the key may not land exactly on the target; the engine then
    /// corrects the slider once it is quiet.
    fn set_scalar(&mut self, scalar: f32) -> Result<(), String> {
        let Some(watcher) = self.watcher.as_ref().filter(|_| !self.dry_run) else {
            return Ok(());
        };
        let (start, key) = match self.grid {
            Grid::Windows => {
                let target = mapping::scalar_to_step(scalar);
                if target > 0 {
                    (mapping::step_to_scalar(target - 1), VolumeKey::Up)
                } else {
                    (mapping::step_to_scalar(1), VolumeKey::Down)
                }
            }
            Grid::Headset => {
                if scalar >= KEY_STEP {
                    (scalar - KEY_STEP, VolumeKey::Up)
                } else {
                    (scalar + KEY_STEP, VolumeKey::Down)
                }
            }
        };
        watcher.set_scalar(start).map_err(|err| err.to_string())?;
        keys::press(key).map_err(|err| err.to_string())
    }

    fn snap(&mut self, scalar: f32) -> Result<(), String> {
        let Some(watcher) = self.watcher.as_ref().filter(|_| !self.dry_run) else {
            return Ok(());
        };
        watcher.set_scalar(scalar).map_err(|err| err.to_string())
    }
}

/// A known headset, found and opened for reading its wheel.
struct Found {
    reader: Reader,
    /// The command collection, opened for reading the answer to the status
    /// query; only for a model that is asked for its battery level.
    answers: Option<Reader>,
    model: &'static Model,
    command_path: String,
    /// Length the device declares for its output reports.
    report_len: usize,
}

/// Looks for a known headset and opens its event collection for reading.
/// Any other device, of the same brand or not, is left alone.
fn connect(experimental: bool) -> Result<Found, String> {
    let mut found = None;
    let mut command_path = None;
    let mut events = None;
    for interface in hid::enumerate().map_err(|err| err.to_string())? {
        let Ok(info) = interface.info else { continue };
        if info.vendor_id != devices::VENDOR_ID {
            continue;
        }
        let Some(model) = devices::find(info.product_id, experimental) else {
            continue;
        };
        // Should two known headsets be plugged in, the first one is used.
        if **found.get_or_insert(model) != *model {
            continue;
        }
        let Ok(caps) = info.caps else { continue };
        match caps.usage_page {
            COMMAND_USAGE_PAGE => {
                command_path = Some((
                    interface.path,
                    usize::from(caps.output_report_len),
                    caps.input_report_len,
                ));
            }
            EVENT_USAGE_PAGE => events = Some((interface.path, caps.input_report_len)),
            _ => {}
        }
    }
    let (
        Some(model),
        Some((command_path, report_len, answer_len)),
        Some((event_path, input_report_len)),
    ) = (found, command_path, events)
    else {
        return Err("device not found".to_owned());
    };
    let reader = Reader::open(&event_path, input_report_len).map_err(|err| err.to_string())?;
    // Opened before the question is asked, so that the answer is not missed.
    // Without it the level is still learnt from the device's announcements.
    let answers = (model.battery == BatterySource::Query)
        .then(|| Reader::open(&command_path, answer_len).ok())
        .flatten();
    Ok(Found {
        reader,
        answers,
        model,
        command_path,
        report_len,
    })
}

/// Forwards wheel movements and battery announcements until the device
/// stops answering. Returns the reason, or `None` when the main loop is gone.
fn forward_events(mut reader: Reader, battery: bool, tx: &Sender<Message>) -> Option<String> {
    loop {
        match reader.read() {
            Ok(report) => {
                let message = match protocol::decode_input(report) {
                    Ok(InputEvent::Volume { raw }) => Message::Wheel(raw),
                    Ok(InputEvent::Battery(levels)) if battery => Message::Battery(levels),
                    _ => continue,
                };
                if tx.send(message).is_err() {
                    return None;
                }
            }
            Err(err) => return Some(err.to_string()),
        }
    }
}

/// Forwards the battery levels found in the answers to status queries,
/// ours or the vendor software's, until the device stops answering. The
/// vendor software asks many times a second while its window is open: only
/// a level that differs from the previous one is passed on.
fn forward_answers(mut reader: Reader, tx: &Sender<Message>) {
    let mut last = None;
    while let Ok(report) = reader.read() {
        let levels = protocol::decode_status_reply(report);
        if levels.is_none() || levels == last {
            continue;
        }
        last = levels;
        if let Some(levels) = levels
            && tx.send(Message::Battery(levels)).is_err()
        {
            return;
        }
    }
}

/// Looks for the headset for a short while, with a growing delay between
/// attempts. `None` when it is not there; with `give_up` unset, never stops
/// looking.
fn search(clock: MonotonicClock, experimental: bool, give_up: bool) -> Option<Found> {
    let started = clock.now();
    let mut reconnect = Reconnect::new(RETRY_SHORTEST_MS, RETRY_LONGEST_MS, started);
    loop {
        if let Some(wait) = reconnect.wait(clock.now())
            && wait > 0
        {
            thread::sleep(Duration::from_millis(wait));
        }
        if let Ok(found) = connect(experimental) {
            return Some(found);
        }
        if give_up && clock.now().saturating_sub(started) >= SEARCH_MS {
            return None;
        }
        reconnect.failed(clock.now());
    }
}

/// Finds the headset, forwards its wheel, and starts again when it is lost.
/// While the headset is away the thread sleeps until Windows reports that
/// some HID interface appeared; only then does it look again, for a few
/// seconds.
fn device_thread(tx: &Sender<Message>, clock: MonotonicClock, experimental: bool) {
    let (wake, woken) = mpsc::channel::<()>();
    let watch = ArrivalWatch::new(move || {
        // The receiver only goes away with this thread.
        let _ = wake.send(());
    });
    if let Err(err) = &watch {
        // Without the notification, fall back on looking again and again.
        say!("device arrivals will not be noticed, searching periodically: {err}");
    }
    loop {
        // Arrivals reported so far are covered by the search that follows.
        while woken.try_recv().is_ok() {}
        let Some(Found {
            reader,
            answers,
            model,
            command_path,
            report_len,
        }) = search(clock, experimental, watch.is_ok())
        else {
            if woken.recv().is_err() {
                return;
            }
            continue;
        };
        let connected = Message::Connected {
            model,
            command_path,
            report_len,
        };
        if tx.send(connected).is_err() {
            return;
        }
        if let Some(answers) = answers {
            let tx = tx.clone();
            // Ends by itself when the device goes away.
            thread::spawn(move || forward_answers(answers, &tx));
        }
        let listen = model.battery != BatterySource::Unknown;
        let Some(reason) = forward_events(reader, listen, tx) else {
            return;
        };
        if tx.send(Message::Lost(reason)).is_err() {
            return;
        }
    }
}

fn percent(scalar: f32) -> String {
    format!("{:.0} %", scalar * 100.0)
}

fn describe(outcome: &Outcome, dry_run: bool) -> Option<String> {
    let would = if dry_run { "would set" } else { "set" };
    match outcome {
        Outcome::Nothing => None,
        Outcome::WindowsSet(scalar) | Outcome::WindowsSnapped(scalar) => {
            Some(format!("{would} Windows slider to {}", percent(*scalar)))
        }
        Outcome::HardwareSet(raw) => Some(format!("{would} device volume to {raw}")),
        Outcome::WindowsFailed(err) => Some(format!("FAILED to set Windows slider: {err}")),
        Outcome::HardwareFailed(err) => Some(format!(
            "FAILED to set device volume, device dropped: {err}"
        )),
    }
}

/// `%APPDATA%\OmniVolume\config.toml`, when the variable is set.
fn config_path() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(base).join(APP_NAME).join("config.toml"))
}

/// Reads the settings file, creating it with the defaults when it does not
/// exist yet, and writing it again when it lacks a setting added since it
/// was written (never in dry-run mode). Falls back on the defaults, with
/// the reason, when the file cannot be used.
fn load_config(dry_run: bool) -> (Config, Option<String>) {
    let Some(path) = config_path() else {
        return (Config::default(), Some("APPDATA is not set".to_owned()));
    };
    match std::fs::read_to_string(&path) {
        Ok(text) => match config::parse(&text) {
            Ok(config) if dry_run || config::is_complete(&text) => (config, None),
            Ok(config) => (config, save_config(&config)),
            Err(err) => (Config::default(), Some(format!("config.toml, {err}"))),
        },
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let config = Config::default();
            if dry_run {
                return (config, None);
            }
            let written = path
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(&path, config::render(&config)));
            (
                config,
                written
                    .err()
                    .map(|err| format!("config.toml not created: {err}")),
            )
        }
        Err(err) => (
            Config::default(),
            Some(format!("config.toml not readable: {err}")),
        ),
    }
}

/// Writes the settings file. Returns the reason when it could not.
fn save_config(config: &Config) -> Option<String> {
    let Some(path) = config_path() else {
        return Some("APPDATA is not set".to_owned());
    };
    path.parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&path, config::render(config)))
        .err()
        .map(|err| format!("config.toml not saved: {err}"))
}

/// Turns "start with Windows" on or off. Returns the reason on failure.
fn set_start_with_windows(on: bool) -> Result<(), String> {
    if on {
        let exe = std::env::current_exe().map_err(|err| err.to_string())?;
        startup::enable(APP_NAME, &exe).map_err(|err| err.to_string())
    } else {
        startup::disable(APP_NAME).map_err(|err| err.to_string())
    }
}

/// Asks, on a short-lived thread, whether a newer release exists.
fn check_for_updates(tx: &Sender<Message>) {
    let tx = tx.clone();
    thread::spawn(move || {
        // The receiver only goes away when the program ends.
        let _ = tx.send(Message::UpdateChecked(updater::check()));
    });
}

fn menu_items(
    grid: Grid,
    curve: Curve,
    tray_icon: TrayIcon,
    update: Option<Version>,
) -> Vec<MenuItem> {
    let item = |id, label: &str, checked| MenuItem {
        id,
        label: label.to_owned(),
        checked,
        submenu: Vec::new(),
    };
    let icons = TrayIcon::ALL
        .iter()
        .zip(MENU_TRAY_ICON..=MENU_TRAY_ICON_LAST)
        .map(|(&choice, id)| {
            let label = match choice {
                TrayIcon::Logo => "OmniVolume icon",
                TrayIcon::Number => "Battery level, large number",
                TrayIcon::NumberSmall => "Battery level, small number",
                TrayIcon::Gauge => "Battery gauge",
                TrayIcon::GaugeNumber => "Battery gauge with number",
            };
            item(id, label, choice == tray_icon)
        })
        .collect();
    let update_line = match update {
        Some(version) => item(MENU_INSTALL_UPDATE, &format!("Update to {version}"), false),
        None => item(MENU_CHECK_UPDATES, "Check for updates", false),
    };
    vec![
        update_line,
        item(MENU_SEPARATOR, "", false),
        item(
            MENU_GRID_WINDOWS,
            "Slider on even percentages",
            grid == Grid::Windows,
        ),
        item(
            MENU_GRID_HEADSET,
            "Slider on headset levels",
            grid == Grid::Headset,
        ),
        item(MENU_SEPARATOR, "", false),
        item(
            MENU_CURVE_LINEAR,
            "Volume curve: linear",
            curve == Curve::Linear,
        ),
        item(
            MENU_CURVE_GENTLE,
            "Volume curve: louder at low levels",
            curve == Curve::Gentle,
        ),
        item(
            MENU_CURVE_STRONG,
            "Volume curve: much louder at low levels",
            curve == Curve::Strong,
        ),
        item(MENU_SEPARATOR, "", false),
        MenuItem {
            submenu: icons,
            ..item(MENU_TRAY_ICON_GROUP, "Tray icon", false)
        },
        item(
            MENU_START_WITH_WINDOWS,
            "Start with Windows",
            startup::is_enabled(APP_NAME),
        ),
        item(MENU_OPEN_SETTINGS, "Open settings file", false),
        item(MENU_OPEN_LOG, "Open log file", false),
    ]
}

enum Next {
    Message(Message),
    Tick,
    Closed,
}

/// Waits for the next message, or until the engine wants to be called back.
/// Without a deadline the wait has no time limit.
fn next(rx: &Receiver<Message>, deadline: Option<Millis>, clock: MonotonicClock) -> Next {
    let Some(deadline) = deadline else {
        return rx.recv().map_or(Next::Closed, Next::Message);
    };
    let wait = Duration::from_millis(deadline.saturating_sub(clock.now()));
    match rx.recv_timeout(wait) {
        Ok(message) => Next::Message(message),
        Err(RecvTimeoutError::Timeout) => Next::Tick,
        Err(RecvTimeoutError::Disconnected) => Next::Closed,
    }
}

/// Whether an output is one of the headset's, going by its name.
fn is_headset_output(name: &str) -> bool {
    let name = name.to_lowercase();
    ["steelseries", "sonar", "arctis"]
        .iter()
        .any(|word| name.contains(word))
}

/// What the default Windows output turned out to be.
struct Output {
    /// Present only when the output is followed.
    watcher: Option<Watcher>,
    /// For the status lines.
    label: String,
    /// Slider position of a followed output.
    scalar: Option<f32>,
}

/// Looks at the default Windows output and starts following it when it is
/// one of the headset's. `generation` tags the volume changes it reports,
/// so that those of an output followed earlier can be told apart.
fn attach(generation: u32, tx: &Sender<Message>) -> Output {
    let notify = tx.clone();
    let watcher = Watcher::default_render(move |change| {
        // The receiver only goes away when the program ends.
        let _ = notify.send(Message::Windows {
            scalar: change.scalar,
            own: change.own,
            output: generation,
        });
    });
    let none = |label: String| Output {
        watcher: None,
        label,
        scalar: None,
    };
    let watcher = match watcher {
        Ok(watcher) => watcher,
        Err(err) => {
            say!("no default output: {err}");
            return none("none".to_owned());
        }
    };
    let name = watcher.name().unwrap_or("<unnamed>").to_owned();
    // Endpoint names end with the driver's name in parentheses, which
    // only makes the menu wide.
    let short = name.split(" (").next().unwrap_or(&name).to_owned();
    if !is_headset_output(&name) {
        return none(format!("{short} (not followed)"));
    }
    match watcher.scalar() {
        Ok(scalar) => Output {
            watcher: Some(watcher),
            label: short,
            scalar: Some(scalar),
        },
        Err(err) => {
            say!("output volume not readable: {err}");
            none(format!("{short} (not readable)"))
        }
    }
}

/// What the icon shows: the battery level, its style and whether it is
/// charging, or the program icon (`None`) when that is the choice or while
/// the level is not known.
fn badge(tray_icon: TrayIcon, battery: Option<Battery>) -> Option<Badge> {
    let style = match tray_icon {
        TrayIcon::Logo => return None,
        TrayIcon::Number => Style::Number,
        TrayIcon::NumberSmall => Style::NumberSmall,
        TrayIcon::Gauge => Style::Gauge,
        TrayIcon::GaugeNumber => Style::GaugeNumber,
    };
    let charging = battery.is_some_and(|battery| battery.charging());
    level(battery).map(|percent| Badge {
        percent,
        style,
        charging,
    })
}

/// The headset's charge in percent, when it is known and can be shown.
fn level(battery: Option<Battery>) -> Option<u8> {
    battery.and_then(|battery| battery.headset_percent())
}

fn status_text(
    device: &str,
    dry_run: bool,
    output: &str,
    problem: Option<&String>,
    battery: Option<Battery>,
) -> String {
    let mode = if dry_run { " (dry run)" } else { "" };
    let charging = if battery.is_some_and(|battery| battery.charging()) {
        ", charging"
    } else {
        ""
    };
    // The base station answers for a headset that is switched off: what is
    // connected is then the base, not the headset.
    let away = battery.is_some_and(|battery| battery.headset_away());
    let device = if away {
        device.replacen("Headset connected", "Base station connected", 1)
    } else {
        device.to_owned()
    };
    let level = if away {
        "\nHeadset switched off or out of range".to_owned()
    } else {
        level(battery)
            .map(|level| format!("\nBattery: {level} %{charging}"))
            .unwrap_or_default()
    };
    let problem = problem
        .map(|problem| format!("\nSettings: {problem}"))
        .unwrap_or_default();
    format!("{device}{mode}{level}\nOutput: {output}{problem}")
}

fn run(
    dry_run: bool,
    status: &Status,
    tx: Sender<Message>,
    rx: &Receiver<Message>,
) -> Result<(), String> {
    let (mut config, mut config_problem) = load_config(dry_run);
    let mut grid = config.slider_grid;
    let mut curve = config.volume_curve;
    let mut tray_icon = config.tray_icon;
    // The last levels the connected headset gave, if any.
    let mut battery: Option<Battery> = None;
    let mut low_battery = LowBatteryAlert::new(config.low_battery_alert);
    // The newer release found, if any.
    let mut update: Option<Version> = None;
    status.set_items(menu_items(grid, curve, tray_icon, update));
    let clock = MonotonicClock(Instant::now());

    let mut generation: u32 = 0;
    let Output {
        watcher,
        label: mut output,
        scalar,
    } = attach(generation, &tx);
    let changed = tx.clone();
    // Kept until the end: dropping it would stop the notifications.
    let output_watch = OutputWatch::new(move || {
        // The receiver only goes away when the program ends.
        let _ = changed.send(Message::OutputChanged);
    });
    if let Err(err) = &output_watch {
        say!("output changes will not be noticed: {err}");
    }

    let mut device = "Headset not found";
    status.set(&status_text(
        device,
        dry_run,
        &output,
        config_problem.as_ref(),
        battery,
    ));
    say!("output: {output}");
    say!("slider grid: {grid:?}");
    say!("volume curve: {curve:?}");
    say!("tray icon: {tray_icon:?}");
    if let Some(problem) = &config_problem {
        say!("settings ignored, defaults used: {problem}");
    }
    if let Some(scalar) = scalar {
        println!(
            "Windows slider at {}; slider 0 % = device volume 56 (quietest), 100 % = 0 (loudest)",
            percent(scalar)
        );
    }
    if dry_run {
        println!("DRY RUN: nothing is sent to the device, the Windows slider is not moved");
    }

    let engine = Engine::with_grid(grid, HOLD_MS, scalar.unwrap_or(0.0)).with_curve(curve);
    let slider = Slider {
        watcher,
        grid,
        dry_run,
    };
    let mut controller = Controller::new(engine, slider, clock);
    if scalar.is_none() {
        controller.output_changed(None);
    }

    let device_tx = tx.clone();
    if config.check_updates && !dry_run {
        check_for_updates(&tx);
    }

    let experimental = config.experimental_devices;
    if experimental {
        say!("untested headset models: used");
    }
    thread::spawn(move || device_thread(&device_tx, clock, experimental));

    // Starting up and reacting to anything touches memory that is then
    // left unused; it is given back once things have been quiet for a while.
    // This is a single wake-up after the last message, not a periodic one.
    let mut release_at = Some(clock.now().saturating_add(IDLE_RELEASE_MS));
    loop {
        let deadline = match (controller.deadline(), release_at) {
            (Some(engine), Some(release)) => Some(engine.min(release)),
            (engine, release) => engine.or(release),
        };
        let message = match next(rx, deadline, clock) {
            Next::Message(message) => {
                release_at = Some(clock.now().saturating_add(IDLE_RELEASE_MS));
                message
            }
            Next::Tick => {
                if release_at.is_some_and(|at| clock.now() >= at) {
                    release_at = None;
                    memory::release_idle_pages();
                }
                if let Some(action) = describe(&controller.tick(), dry_run) {
                    let stamp = clock.0.elapsed().as_secs_f64();
                    println!("[{stamp:9.3}] slider at rest -> {action}");
                }
                continue;
            }
            Next::Closed => break,
        };
        // Whether this goes to the log file too. Volume steps do not.
        let mut notable = false;
        let (what, outcome) = match message {
            Message::Menu(MENU_OPEN_SETTINGS) => {
                if let Some(path) = config_path()
                    && let Err(err) = std::process::Command::new("notepad.exe").arg(path).spawn()
                {
                    say!("settings file not opened: {err}");
                }
                continue;
            }
            Message::Menu(MENU_CHECK_UPDATES) => {
                if dry_run {
                    println!("would look for a newer version");
                } else {
                    check_for_updates(&tx);
                }
                continue;
            }
            Message::UpdateChecked(answer) => {
                match answer {
                    Ok(Some(version)) => {
                        say!("update available: {version}");
                        update = Some(version);
                    }
                    Ok(None) => say!("no newer version"),
                    Err(err) => say!("update check failed: {err}"),
                }
                status.set_items(menu_items(grid, curve, tray_icon, update));
                continue;
            }
            Message::Menu(MENU_INSTALL_UPDATE) => {
                if dry_run {
                    println!("would download and install the update");
                } else {
                    say!("downloading the update");
                    let installed = tx.clone();
                    thread::spawn(move || {
                        // The receiver only goes away when the program ends.
                        let _ = installed.send(Message::UpdateInstalled(updater::install()));
                    });
                }
                continue;
            }
            Message::UpdateInstalled(Ok(path)) => {
                say!("update installed, restarting");
                match std::process::Command::new(&path)
                    .arg("--after-update")
                    .spawn()
                {
                    // The new copy waits for this one to be gone.
                    Ok(_) => status.quit(),
                    Err(err) => say!("the new version could not be started: {err}"),
                }
                continue;
            }
            Message::UpdateInstalled(Err(err)) => {
                say!("update failed: {err}");
                continue;
            }
            Message::Menu(MENU_OPEN_LOG) => {
                if let Some(path) = log_path()
                    && let Err(err) = std::process::Command::new("notepad.exe").arg(path).spawn()
                {
                    say!("log file not opened: {err}");
                }
                continue;
            }
            Message::Menu(MENU_START_WITH_WINDOWS) => {
                let on = !startup::is_enabled(APP_NAME);
                if dry_run {
                    println!(
                        "would turn start with Windows {}",
                        if on { "on" } else { "off" }
                    );
                } else if let Err(err) = set_start_with_windows(on) {
                    say!("start with Windows not changed: {err}");
                } else {
                    say!("start with Windows: {}", if on { "on" } else { "off" });
                }
                status.set_items(menu_items(grid, curve, tray_icon, update));
                continue;
            }
            Message::Menu(
                command @ (MENU_CURVE_LINEAR | MENU_CURVE_GENTLE | MENU_CURVE_STRONG),
            ) => {
                notable = true;
                curve = match command {
                    MENU_CURVE_GENTLE => Curve::Gentle,
                    MENU_CURVE_STRONG => Curve::Strong,
                    _ => Curve::Linear,
                };
                config.volume_curve = curve;
                config_problem = if dry_run { None } else { save_config(&config) };
                status.set_items(menu_items(grid, curve, tray_icon, update));
                status.set(&status_text(
                    device,
                    dry_run,
                    &output,
                    config_problem.as_ref(),
                    battery,
                ));
                (
                    format!("volume curve: {curve:?}"),
                    controller.set_curve(curve),
                )
            }
            Message::Menu(command @ MENU_TRAY_ICON..=MENU_TRAY_ICON_LAST) => {
                let Some(&choice) = TrayIcon::ALL.get(usize::from(command - MENU_TRAY_ICON)) else {
                    continue;
                };
                tray_icon = choice;
                config.tray_icon = tray_icon;
                config_problem = if dry_run { None } else { save_config(&config) };
                status.set_items(menu_items(grid, curve, tray_icon, update));
                status.set(&status_text(
                    device,
                    dry_run,
                    &output,
                    config_problem.as_ref(),
                    battery,
                ));
                status.set_battery(badge(tray_icon, battery));
                say!("tray icon: {tray_icon:?}");
                continue;
            }
            Message::Battery(levels) => {
                if battery == Some(levels) {
                    continue;
                }
                battery = Some(levels);
                if let Some(level) = low_battery.update(levels) {
                    status.notify(
                        "Headset battery low",
                        &format!("The headset has {level} % of battery left."),
                    );
                    say!("low battery warning at {level} %");
                }
                status.set(&status_text(
                    device,
                    dry_run,
                    &output,
                    config_problem.as_ref(),
                    battery,
                ));
                status.set_battery(badge(tray_icon, battery));
                let stamp = clock.0.elapsed().as_secs_f64();
                println!(
                    "[{stamp:9.3}] battery: headset {} %, base {} %, power state {:#04x}",
                    levels.headset, levels.base, levels.power
                );
                continue;
            }
            Message::Menu(command) => {
                grid = match command {
                    MENU_GRID_WINDOWS => Grid::Windows,
                    MENU_GRID_HEADSET => Grid::Headset,
                    _ => continue,
                };
                config.slider_grid = grid;
                config_problem = if dry_run { None } else { save_config(&config) };
                controller.set_grid(grid);
                controller.windows_mut().grid = grid;
                status.set_items(menu_items(grid, curve, tray_icon, update));
                status.set(&status_text(
                    device,
                    dry_run,
                    &output,
                    config_problem.as_ref(),
                    battery,
                ));
                say!("slider grid: {grid:?}");
                continue;
            }
            Message::OutputChanged => {
                notable = true;
                generation = generation.wrapping_add(1);
                // The previous output is let go of before the new one is
                // looked at.
                controller.windows_mut().watcher = None;
                let attached = attach(generation, &tx);
                controller.windows_mut().watcher = attached.watcher;
                output = attached.label;
                status.set(&status_text(
                    device,
                    dry_run,
                    &output,
                    config_problem.as_ref(),
                    battery,
                ));
                (
                    format!("output: {output}"),
                    controller.output_changed(attached.scalar),
                )
            }
            // Late news from an output that is no longer followed.
            Message::Windows { output: from, .. } if from != generation => continue,
            Message::Windows { scalar, own, .. } => (
                format!(
                    "Windows slider {}{}",
                    percent(scalar),
                    if own { " (own change)" } else { "" }
                ),
                controller.windows_changed(scalar, own),
            ),
            Message::Wheel(raw) => (format!("wheel {raw}"), controller.wheel(raw)),
            Message::Connected {
                model,
                command_path,
                report_len,
            } => {
                notable = true;
                let writer = if dry_run {
                    None
                } else {
                    match Writer::open(&command_path) {
                        Ok(writer) => Some(writer),
                        Err(err) => {
                            say!("device found but not writable: {err}");
                            device = "Headset not writable";
                            status.set(&status_text(
                                device,
                                dry_run,
                                &output,
                                config_problem.as_ref(),
                                battery,
                            ));
                            continue;
                        }
                    }
                };
                // The only thing ever sent besides the volume: a question
                // the device answers without changing anything.
                if model.battery == BatterySource::Query
                    && let Some(writer) = &writer
                    && let Err(err) = protocol::encode_status_query(report_len)
                        .map_err(|err| err.to_string())
                        .and_then(|report| writer.send(&report).map_err(|err| err.to_string()))
                {
                    say!("battery level not asked: {err}");
                }
                device = match model.support {
                    Support::Verified => "Headset connected",
                    Support::Experimental => "Headset connected (untested model)",
                };
                status.set(&status_text(
                    device,
                    dry_run,
                    &output,
                    config_problem.as_ref(),
                    battery,
                ));
                (
                    format!("device connected: {}", model.name),
                    controller.device_connected(DeviceVolume {
                        writer,
                        command: model.command,
                        report_len,
                    }),
                )
            }
            Message::Lost(reason) => {
                notable = true;
                device = "Headset not found";
                battery = None;
                status.set_battery(None);
                status.set(&status_text(
                    device,
                    dry_run,
                    &output,
                    config_problem.as_ref(),
                    battery,
                ));
                (format!("device lost ({reason})"), controller.device_lost())
            }
        };
        let stamp = clock.0.elapsed().as_secs_f64();
        notable |= matches!(
            outcome,
            Outcome::WindowsFailed(_) | Outcome::HardwareFailed(_)
        );
        let line = match describe(&outcome, dry_run) {
            Some(action) => format!("{what} -> {action}"),
            None => what,
        };
        println!("[{stamp:9.3}] {line}");
        if notable {
            journal(&line);
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let after_update = args.as_slice() == ["--after-update"];
    let (dry_run, to_console) = match args.as_slice() {
        [] | ["--after-update"] => (false, false),
        ["--console"] => (false, true),
        ["--dry-run"] => (true, true),
        _ => {
            console::attach_parent();
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    // Without a terminal, everything printed below goes nowhere.
    if to_console {
        console::attach_parent();
    }

    // Two copies would both write to the headset and to the slider. A
    // dry run changes nothing, so it may run next to the real one.
    let _instance = if dry_run {
        None
    } else {
        // After an update the previous copy is still closing: give it a
        // few seconds. This is the only place the program ever polls.
        let attempts = if after_update { 50 } else { 1 };
        let claim = (0..attempts).find_map(|attempt| {
            if attempt > 0 {
                thread::sleep(Duration::from_millis(100));
            }
            SingleInstance::claim(APP_NAME)
        });
        let Some(claim) = claim else {
            eprintln!("{APP_NAME} is already running");
            return ExitCode::SUCCESS;
        };
        updater::remove_leftovers();
        Some(claim)
    };

    if !dry_run && let Some(path) = log_path() {
        // Set once, here, before any other thread exists.
        let _ = JOURNAL.set(RotatingLog::new(path, LOG_MAX_BYTES));
    }
    say!("{APP_NAME} {} started", env!("CARGO_PKG_VERSION"));

    let (tx, rx) = mpsc::channel();
    let menu = tx.clone();
    let on_command = move |id| {
        // The receiver only goes away when the program ends.
        let _ = menu.send(Message::Menu(id));
    };
    // The name shown in the tooltip and at the top of the menu.
    let title = format!("{APP_NAME} {}", env!("CARGO_PKG_VERSION"));
    let (tray, status) = match Tray::new(&title, ICON_RESOURCE, "Starting", on_command) {
        Ok(created) => created,
        Err(err) => {
            eprintln!("error: {err}");
            return ExitCode::FAILURE;
        }
    };
    thread::spawn(move || {
        // The sync loop only returns on a failure; the icon stays, so that
        // the reason can be read from it.
        if let Err(err) = run(dry_run, &status, tx, &rx) {
            say!("stopped: {err}");
            status.set(&format!("Stopped\n{err}"));
        }
    });
    tray.run();
    say!("{APP_NAME} stopped");
    ExitCode::SUCCESS
}
