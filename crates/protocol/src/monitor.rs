// SPDX-License-Identifier: GPL-2.0-or-later

//! Picking the toolkit monitor that corresponds to a connector.

use serde::{Deserialize, Serialize};

/// One connected display, as the shell described it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DisplayInfo {
    /// Connector name, such as `HDMI-1`.
    pub connector: String,
    /// Left edge in compositor coordinates, in pixels.
    pub x: i32,
    /// Top edge in compositor coordinates, in pixels.
    pub y: i32,
    /// Width in logical pixels.
    pub width: u32,
    /// Height in logical pixels.
    pub height: u32,
    /// Whether the compositor calls this the primary display.
    pub primary: bool,
    /// Output scale. `1.0` means logical pixels match the mode size.
    pub scale: f64,
}

/// A monitor handle from the window toolkit, reduced to what matching needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolkitMonitor {
    /// Name reported by the toolkit. On Wayland this is often the connector.
    pub name: Option<String>,
    /// Left edge in toolkit coordinates.
    pub x: i32,
    /// Top edge in toolkit coordinates.
    pub y: i32,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
}

/// Index into `monitors` for `target`, or the primary display when `target` is
/// empty or no longer connected.
///
/// Name is tried before position, because Wayland sometimes reports every
/// output at the origin. Returns `None` when nothing matches; the caller then
/// uses the toolkit's own primary monitor.
#[must_use]
pub fn select_monitor(
    displays: &[DisplayInfo],
    target: &str,
    monitors: &[ToolkitMonitor],
) -> Option<usize> {
    let chosen = choose_display(displays, target)?;
    find_toolkit(chosen, monitors).or_else(|| {
        let primary = displays.iter().find(|display| display.primary)?;
        find_toolkit(primary, monitors)
    })
}

fn choose_display<'a>(displays: &'a [DisplayInfo], target: &str) -> Option<&'a DisplayInfo> {
    let named =
        (!target.is_empty()).then(|| displays.iter().find(|display| display.connector == target));
    named
        .flatten()
        .or_else(|| displays.iter().find(|display| display.primary))
        .or_else(|| displays.first())
}

fn find_toolkit(display: &DisplayInfo, monitors: &[ToolkitMonitor]) -> Option<usize> {
    monitors
        .iter()
        .position(|monitor| monitor.name.as_deref() == Some(display.connector.as_str()))
        .or_else(|| {
            monitors.iter().position(|monitor| {
                monitor.x == display.x
                    && monitor.y == display.y
                    && monitor.width == display.width
                    && monitor.height == display.height
            })
        })
}

#[cfg(test)]
mod tests {
    use super::{DisplayInfo, ToolkitMonitor, select_monitor};

    fn displays() -> Vec<DisplayInfo> {
        vec![
            DisplayInfo {
                connector: "HDMI-1".to_owned(),
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
                primary: true,
                scale: 1.0,
            },
            DisplayInfo {
                connector: "DP-3".to_owned(),
                x: 0,
                y: 1080,
                width: 1920,
                height: 1080,
                primary: false,
                scale: 1.0,
            },
        ]
    }

    fn monitors() -> Vec<ToolkitMonitor> {
        vec![
            ToolkitMonitor {
                name: Some("HDMI-1".to_owned()),
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            },
            ToolkitMonitor {
                name: Some("DP-3".to_owned()),
                x: 0,
                y: 1080,
                width: 1920,
                height: 1080,
            },
        ]
    }

    #[test]
    fn named_connector_wins() {
        assert_eq!(select_monitor(&displays(), "DP-3", &monitors()), Some(1));
    }

    #[test]
    fn empty_target_uses_primary() {
        assert_eq!(select_monitor(&displays(), "", &monitors()), Some(0));
    }

    #[test]
    fn a_missing_connector_falls_back_to_primary() {
        assert_eq!(select_monitor(&displays(), "HDMI-9", &monitors()), Some(0));
    }

    #[test]
    fn geometry_matches_when_names_are_absent() {
        let mut toolkit = monitors();
        for monitor in &mut toolkit {
            monitor.name = None;
        }
        assert_eq!(select_monitor(&displays(), "DP-3", &toolkit), Some(1));
    }
}
