//! The settings file: `key = "value"` lines, `#` comments.
//!
//! Only the text format lives here; where the file is and how it is read
//! is up to the caller. A file with a mistake is refused as a whole, with
//! the line number, rather than half applied.

use crate::mapping::{Curve, Grid};

const SLIDER_GRID: &str = "slider_grid";
const GRID_WINDOWS: &str = "windows";
const GRID_HEADSET: &str = "headset";
const VOLUME_CURVE: &str = "volume_curve";
const CURVE_LINEAR: &str = "linear";
const CURVE_GENTLE: &str = "gentle";
const CURVE_STRONG: &str = "strong";
const EXPERIMENTAL_DEVICES: &str = "experimental_devices";
const CHECK_UPDATES: &str = "check_updates";
const TRAY_ICON: &str = "tray_icon";
const ICON_LOGO: &str = "logo";
const ICON_BATTERY: &str = "battery";
const ICON_BATTERY_SMALL: &str = "battery_small";
const ICON_GAUGE: &str = "gauge";
const ICON_GAUGE_NUMBER: &str = "gauge_number";
const LOW_BATTERY_ALERT: &str = "low_battery_alert";
const OFF: &str = "off";
const ON: &str = "on";

/// What the icon in the notification area shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrayIcon {
    /// The program's own icon.
    #[default]
    Logo,
    /// The headset's battery level as a number, as large as the icon
    /// allows. Like the three that follow, only while the level is known.
    Number,
    /// The same number, smaller.
    NumberSmall,
    /// A battery that empties, green when full and turning red.
    Gauge,
    /// A battery in the colour of the level, with the number inside.
    GaugeNumber,
}

impl TrayIcon {
    pub const ALL: [Self; 5] = [
        Self::Logo,
        Self::Number,
        Self::NumberSmall,
        Self::Gauge,
        Self::GaugeNumber,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config {
    pub slider_grid: Grid,
    pub volume_curve: Curve,
    /// Also use the models that were never checked on real hardware.
    pub experimental_devices: bool,
    /// Look for a newer release when the program starts.
    pub check_updates: bool,
    pub tray_icon: TrayIcon,
    /// Warn once per discharge when the headset's battery is at or below
    /// this percentage; `None` never warns.
    pub low_battery_alert: Option<u8>,
}

/// The level at which the low-battery warning is given by default: where
/// the battery number turns orange.
pub const LOW_BATTERY_DEFAULT: u8 = 20;

impl Default for Config {
    fn default() -> Self {
        Self {
            slider_grid: Grid::default(),
            volume_curve: Curve::default(),
            experimental_devices: true,
            check_updates: true,
            tray_icon: TrayIcon::default(),
            low_battery_alert: Some(LOW_BATTERY_DEFAULT),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    #[error("line {line}: expected `key = \"value\"`")]
    Malformed { line: usize },
    #[error("line {line}: unknown setting `{key}`")]
    UnknownKey { line: usize, key: String },
    #[error("line {line}: `{value}` is not a valid value for `{key}`")]
    InvalidValue {
        line: usize,
        key: String,
        value: String,
    },
    #[error("line {line}: `{key}` is set twice")]
    Duplicate { line: usize, key: String },
}

/// Reads the settings. Settings that are absent keep their default value.
///
/// # Errors
/// Fails on the first line that is not a comment, not blank, and not a
/// known setting with a valid value.
pub fn parse(text: &str) -> Result<Config, ConfigError> {
    let mut config = Config::default();
    let mut grid_seen = false;
    let mut curve_seen = false;
    let mut experimental_seen = false;
    let mut updates_seen = false;
    let mut icon_seen = false;
    let mut alert_seen = false;
    // Some editors put a byte order mark at the start of the file.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for (index, raw_line) in text.lines().enumerate() {
        let line = index + 1;
        let content = raw_line.trim();
        if content.is_empty() || content.starts_with('#') {
            continue;
        }
        let (key, value) = content
            .split_once('=')
            .ok_or(ConfigError::Malformed { line })?;
        let key = key.trim();
        let value = value
            .trim()
            .strip_prefix('"')
            .and_then(|rest| rest.strip_suffix('"'))
            .ok_or(ConfigError::Malformed { line })?;
        match key {
            SLIDER_GRID => {
                if grid_seen {
                    return Err(ConfigError::Duplicate {
                        line,
                        key: key.to_owned(),
                    });
                }
                grid_seen = true;
                config.slider_grid = match value {
                    GRID_WINDOWS => Grid::Windows,
                    GRID_HEADSET => Grid::Headset,
                    _ => {
                        return Err(ConfigError::InvalidValue {
                            line,
                            key: key.to_owned(),
                            value: value.to_owned(),
                        });
                    }
                };
            }
            VOLUME_CURVE => {
                if curve_seen {
                    return Err(ConfigError::Duplicate {
                        line,
                        key: key.to_owned(),
                    });
                }
                curve_seen = true;
                config.volume_curve = match value {
                    CURVE_LINEAR => Curve::Linear,
                    CURVE_GENTLE => Curve::Gentle,
                    CURVE_STRONG => Curve::Strong,
                    _ => {
                        return Err(ConfigError::InvalidValue {
                            line,
                            key: key.to_owned(),
                            value: value.to_owned(),
                        });
                    }
                };
            }
            EXPERIMENTAL_DEVICES => {
                if experimental_seen {
                    return Err(ConfigError::Duplicate {
                        line,
                        key: key.to_owned(),
                    });
                }
                experimental_seen = true;
                config.experimental_devices = match value {
                    OFF => false,
                    ON => true,
                    _ => {
                        return Err(ConfigError::InvalidValue {
                            line,
                            key: key.to_owned(),
                            value: value.to_owned(),
                        });
                    }
                };
            }
            CHECK_UPDATES => {
                if updates_seen {
                    return Err(ConfigError::Duplicate {
                        line,
                        key: key.to_owned(),
                    });
                }
                updates_seen = true;
                config.check_updates = match value {
                    OFF => false,
                    ON => true,
                    _ => {
                        return Err(ConfigError::InvalidValue {
                            line,
                            key: key.to_owned(),
                            value: value.to_owned(),
                        });
                    }
                };
            }
            TRAY_ICON => {
                if icon_seen {
                    return Err(ConfigError::Duplicate {
                        line,
                        key: key.to_owned(),
                    });
                }
                icon_seen = true;
                config.tray_icon = match value {
                    ICON_LOGO => TrayIcon::Logo,
                    ICON_BATTERY => TrayIcon::Number,
                    ICON_BATTERY_SMALL => TrayIcon::NumberSmall,
                    ICON_GAUGE => TrayIcon::Gauge,
                    ICON_GAUGE_NUMBER => TrayIcon::GaugeNumber,
                    _ => {
                        return Err(ConfigError::InvalidValue {
                            line,
                            key: key.to_owned(),
                            value: value.to_owned(),
                        });
                    }
                };
            }
            LOW_BATTERY_ALERT => {
                if alert_seen {
                    return Err(ConfigError::Duplicate {
                        line,
                        key: key.to_owned(),
                    });
                }
                alert_seen = true;
                config.low_battery_alert = match value {
                    OFF => None,
                    percent => Some(
                        percent
                            .parse::<u8>()
                            .ok()
                            .filter(|percent| (1..=99).contains(percent))
                            .ok_or_else(|| ConfigError::InvalidValue {
                                line,
                                key: key.to_owned(),
                                value: value.to_owned(),
                            })?,
                    ),
                };
            }
            _ => {
                return Err(ConfigError::UnknownKey {
                    line,
                    key: key.to_owned(),
                });
            }
        }
    }
    Ok(config)
}

/// Every setting the file can hold.
const KEYS: [&str; 6] = [
    SLIDER_GRID,
    VOLUME_CURVE,
    EXPERIMENTAL_DEVICES,
    CHECK_UPDATES,
    TRAY_ICON,
    LOW_BATTERY_ALERT,
];

/// Whether the file sets every setting. A file written by an older version
/// lacks the settings added since; it is then written again, with the
/// values it had and the defaults for the others, so that the new
/// settings appear in it with their explanation.
#[must_use]
pub fn is_complete(text: &str) -> bool {
    KEYS.iter().all(|wanted| {
        text.lines().any(|line| {
            let line = line.trim().trim_start_matches('\u{feff}');
            !line.starts_with('#')
                && line
                    .split_once('=')
                    .is_some_and(|(key, _)| key.trim() == *wanted)
        })
    })
}

/// The settings as a commented file, ready to be written.
#[must_use]
pub fn render(config: &Config) -> String {
    let grid = match config.slider_grid {
        Grid::Windows => GRID_WINDOWS,
        Grid::Headset => GRID_HEADSET,
    };
    let curve = match config.volume_curve {
        Curve::Linear => CURVE_LINEAR,
        Curve::Gentle => CURVE_GENTLE,
        Curve::Strong => CURVE_STRONG,
    };
    let experimental = if config.experimental_devices { ON } else { OFF };
    let updates = if config.check_updates { ON } else { OFF };
    let icon = match config.tray_icon {
        TrayIcon::Logo => ICON_LOGO,
        TrayIcon::Number => ICON_BATTERY,
        TrayIcon::NumberSmall => ICON_BATTERY_SMALL,
        TrayIcon::Gauge => ICON_GAUGE,
        TrayIcon::GaugeNumber => ICON_GAUGE_NUMBER,
    };
    let alert = config
        .low_battery_alert
        .map_or_else(|| OFF.to_owned(), |percent| percent.to_string());
    format!(
        "# OmniVolume settings. Restart OmniVolume after changing this file.\n\
         \n\
         # Where the Windows volume slider is placed.\n\
         #   \"{GRID_WINDOWS}\": on even percentages, the step of the volume keys.\n\
         #              About one wheel notch in nine does not move the slider.\n\
         #   \"{GRID_HEADSET}\": on the headset's own 57 levels. Every wheel notch moves\n\
         #              the slider and every key press is one level; the\n\
         #              percentages shown are uneven (61, 63, 64...).\n\
         {SLIDER_GRID} = \"{grid}\"\n\
         \n\
         # How the headset's own volume follows the slider.\n\
         #   \"{CURVE_LINEAR}\": the same fraction of both ranges.\n\
         #   \"{CURVE_GENTLE}\": the headset stays somewhat louder in the lower part of\n\
         #             the slider, where the sound is otherwise faint.\n\
         #   \"{CURVE_STRONG}\": the same, more markedly.\n\
         {VOLUME_CURVE} = \"{curve}\"\n\
         \n\
         # Headsets other than the Arctis Nova Pro Omni (Nova Elite, Nova Pro\n\
         # Wireless, Nova Pro with GameDAC Gen 2) were never tried on real\n\
         # hardware: what is sent to them comes from public sources.\n\
         #   \"{ON}\":  they are used like the Omni.\n\
         #   \"{OFF}\": they are ignored, and nothing is sent to them.\n\
         {EXPERIMENTAL_DEVICES} = \"{experimental}\"\n\
         \n\
         # Look for a newer version on GitHub each time OmniVolume starts.\n\
         # Nothing is installed without a click in the menu.\n\
         #   \"{ON}\":  one small request at start.\n\
         #   \"{OFF}\": never, unless asked from the menu.\n\
         {CHECK_UPDATES} = \"{updates}\"\n\
         \n\
         # What the icon next to the clock shows.\n\
         #   \"{ICON_LOGO}\":          the OmniVolume icon.\n\
         #   \"{ICON_BATTERY}\":       the headset's battery level, as a large number.\n\
         #   \"{ICON_BATTERY_SMALL}\": the same number, smaller.\n\
         #   \"{ICON_GAUGE}\":         a battery that empties, green when full and\n\
         #                    turning red.\n\
         #   \"{ICON_GAUGE_NUMBER}\":  a battery in the colour of the level (green\n\
         #                    to red), with the number inside.\n\
         # The battery is only shown while its level is known; the OmniVolume\n\
         # icon the rest of the time.\n\
         {TRAY_ICON} = \"{icon}\"\n\
         \n\
         # A Windows notification when the headset's battery runs low, once per\n\
         # discharge: another one only comes after a charge.\n\
         #   \"{LOW_BATTERY_DEFAULT}\":  at {LOW_BATTERY_DEFAULT} % or less (any number from 1 to 99).\n\
         #   \"{OFF}\": never.\n\
         {LOW_BATTERY_ALERT} = \"{alert}\"\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_read_back_the_same() {
        for slider_grid in [Grid::Windows, Grid::Headset] {
            for volume_curve in [Curve::Linear, Curve::Gentle, Curve::Strong] {
                for experimental_devices in [false, true] {
                    for check_updates in [false, true] {
                        for tray_icon in TrayIcon::ALL {
                            for low_battery_alert in [None, Some(1), Some(20), Some(99)] {
                                let config = Config {
                                    slider_grid,
                                    volume_curve,
                                    experimental_devices,
                                    check_updates,
                                    tray_icon,
                                    low_battery_alert,
                                };
                                assert_eq!(parse(&render(&config)), Ok(config));
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_file_lacking_a_setting_is_incomplete() {
        let full = render(&Config::default());
        assert!(is_complete(&full));
        // As written by version 0.2.2, before the low battery warning.
        let older: String = full
            .lines()
            .filter(|line| !line.starts_with("low_battery_alert"))
            .map(|line| format!("{line}\n"))
            .collect();
        assert!(!is_complete(&older));
        assert!(!is_complete(&format!(
            "{older}# low_battery_alert = \"20\"\n"
        )));
        assert!(is_complete(&format!(
            "{older}low_battery_alert=\"off\"\r\n"
        )));
        assert!(!is_complete(""));
    }

    #[test]
    fn an_empty_file_means_the_defaults() {
        assert_eq!(parse(""), Ok(Config::default()));
        assert_eq!(Config::default().slider_grid, Grid::Windows);
        assert_eq!(Config::default().volume_curve, Curve::Linear);
        assert!(Config::default().experimental_devices);
        assert!(Config::default().check_updates);
        assert_eq!(Config::default().tray_icon, TrayIcon::Logo);
        assert_eq!(Config::default().low_battery_alert, Some(20));
        // A file written before a setting existed keeps working.
        assert_eq!(
            parse("slider_grid = \"headset\"\n"),
            Ok(Config {
                slider_grid: Grid::Headset,
                volume_curve: Curve::Linear,
                experimental_devices: true,
                check_updates: true,
                tray_icon: TrayIcon::Logo,
                low_battery_alert: Some(20),
            })
        );
    }

    #[test]
    fn each_tray_icon_has_its_own_word_and_the_first_one_kept_its_meaning() {
        // "battery" was the only choice besides the logo in version 0.2.0.
        for (word, tray_icon) in [
            ("logo", TrayIcon::Logo),
            ("battery", TrayIcon::Number),
            ("battery_small", TrayIcon::NumberSmall),
            ("gauge", TrayIcon::Gauge),
            ("gauge_number", TrayIcon::GaugeNumber),
        ] {
            assert_eq!(
                parse(&format!(
                    "tray_icon = \"{word}\"
"
                ))
                .map(|config| config.tray_icon),
                Ok(tray_icon)
            );
        }
    }

    #[test]
    fn what_a_text_editor_adds_is_tolerated() {
        // Byte order mark, Windows line ends, stray spaces.
        let text = "\u{feff}# note\r\n\r\n  slider_grid=  \"headset\"  \r\n";
        assert_eq!(
            parse(text),
            Ok(Config {
                slider_grid: Grid::Headset,
                volume_curve: Curve::Linear,
                experimental_devices: true,
                check_updates: true,
                tray_icon: TrayIcon::Logo,
                low_battery_alert: Some(20),
            })
        );
    }

    #[test]
    fn mistakes_are_refused_with_their_line() {
        assert_eq!(
            parse("# ok\nslider_grid = \"hedset\"\n"),
            Err(ConfigError::InvalidValue {
                line: 2,
                key: "slider_grid".to_owned(),
                value: "hedset".to_owned(),
            })
        );
        assert_eq!(
            parse("volume_curve = \"loud\"\n"),
            Err(ConfigError::InvalidValue {
                line: 1,
                key: "volume_curve".to_owned(),
                value: "loud".to_owned(),
            })
        );
        assert_eq!(
            parse("tray_icon = \"batery\"\n"),
            Err(ConfigError::InvalidValue {
                line: 1,
                key: "tray_icon".to_owned(),
                value: "batery".to_owned(),
            })
        );
        for wrong in ["0", "100", "twenty", "-5", ""] {
            assert_eq!(
                parse(&format!("low_battery_alert = \"{wrong}\"\n")),
                Err(ConfigError::InvalidValue {
                    line: 1,
                    key: "low_battery_alert".to_owned(),
                    value: wrong.to_owned(),
                })
            );
        }
        assert_eq!(
            parse("slider_gird = \"headset\"\n"),
            Err(ConfigError::UnknownKey {
                line: 1,
                key: "slider_gird".to_owned(),
            })
        );
        assert_eq!(
            parse("\nslider_grid = headset\n"),
            Err(ConfigError::Malformed { line: 2 })
        );
        assert_eq!(
            parse("slider_grid\n"),
            Err(ConfigError::Malformed { line: 1 })
        );
        assert_eq!(
            parse("slider_grid = \"windows\"\nslider_grid = \"headset\"\n"),
            Err(ConfigError::Duplicate {
                line: 2,
                key: "slider_grid".to_owned(),
            })
        );
    }
}
