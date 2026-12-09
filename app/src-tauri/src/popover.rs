//! The menu bar icon and the panel it opens.

// The `tauri_panel!` event syntax requires an explicit `-> ()`.
#![allow(clippy::unused_unit)]

use std::error::Error;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::hosts::Hosts;
use crate::placement::{self, Frame, Screen};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, LogicalPosition, Manager, Monitor, Rect, WebviewWindow};
use tauri_nspanel::{
    CollectionBehavior, ManagerExt, PanelLevel, StyleMask, WebviewWindowExt, tauri_panel,
};

const POPOVER_LABEL: &str = "popover";
const TRAY_ID: &str = "leftlit";
const SCREEN_MARGIN: f64 = 8.0;
const CORNER_RADIUS: f64 = 12.0;
// Clicking the icon while the panel is open first resigns key (hiding it), then delivers the click;
// without this window the click would reopen the panel the user meant to close.
const REOPEN_GUARD: Duration = Duration::from_millis(250);

tauri_panel! {
    panel!(PopoverPanel {
        config: {
            can_become_key_window: true,
            is_floating_panel: true
        }
    })

    panel_event!(PopoverEvents {
        window_did_resign_key(notification: &NSNotification) -> ()
    })
}

#[derive(Default)]
struct LastHidden(Mutex<Option<Instant>>);

pub fn install(app: &AppHandle) -> Result<(), Box<dyn Error>> {
    app.manage(LastHidden::default());
    convert_to_panel(app)?;
    TrayIconBuilder::with_id(TRAY_ID)
        .icon_templated(tauri::include_image!("icons/tray.png"))
        .tooltip("Leftlit")
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                rect,
                ..
            } = event
            {
                toggle(tray.app_handle(), rect);
            }
        })
        .build(app)?;
    Ok(())
}

fn convert_to_panel(app: &AppHandle) -> Result<(), Box<dyn Error>> {
    let window = popover_window(app)?;
    let panel = window.to_panel::<PopoverPanel>()?;
    panel.set_level(PanelLevel::Status.value());
    panel.add_style_mask(StyleMask::empty().nonactivating_panel().into())?;
    panel.set_collection_behavior(
        CollectionBehavior::new()
            .full_screen_auxiliary()
            .can_join_all_spaces()
            .into(),
    );
    // The corner radius rounds only the content; a clear window keeps the corners it cuts from
    // showing the panel's square background.
    panel.set_transparent(true);
    panel.set_corner_radius(CORNER_RADIUS);

    let events = PopoverEvents::new();
    let handle = app.clone();
    events.window_did_resign_key(move |_| hide(&handle));
    panel.set_event_handler(Some(events.as_ref()));
    Ok(())
}

fn popover_window(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    app.get_webview_window(POPOVER_LABEL)
        .ok_or(tauri::Error::WindowNotFound)
}

fn toggle(app: &AppHandle, icon: Rect) {
    let Ok(panel) = app.get_webview_panel(POPOVER_LABEL) else {
        eprintln!("leftlit: the popover panel is missing");
        return;
    };
    if panel.is_visible() {
        hide(app);
        return;
    }
    let last_hidden = app.state::<LastHidden>();
    let was_just_hidden = last_hidden
        .0
        .lock()
        .map(|hidden_at| hidden_at.is_some_and(|at| at.elapsed() < REOPEN_GUARD))
        .unwrap_or(false);
    if was_just_hidden {
        return;
    }
    show_under(app, icon);
}

/// Opens the popover under the menu bar icon, as clicking the icon does.
pub fn show(app: &AppHandle) {
    match app.tray_by_id(TRAY_ID).map(|tray| tray.rect()) {
        Some(Ok(Some(icon))) => show_under(app, icon),
        Some(Ok(None)) | None => eprintln!("leftlit: the menu bar icon has no position yet"),
        Some(Err(error)) => {
            eprintln!("leftlit: reading the menu bar icon position failed: {error}")
        }
    }
}

fn show_under(app: &AppHandle, icon: Rect) {
    let Ok(panel) = app.get_webview_panel(POPOVER_LABEL) else {
        eprintln!("leftlit: the popover panel is missing");
        return;
    };
    if let Err(error) = place_under_icon(app, icon) {
        eprintln!("leftlit: placing the popover failed: {error}");
    }
    panel.show_and_make_key();
    app.state::<Hosts>().set_popover_open(true);
}

pub fn hide_popover(app: &AppHandle) {
    hide(app);
}

fn hide(app: &AppHandle) {
    if let Ok(panel) = app.get_webview_panel(POPOVER_LABEL) {
        panel.hide();
    }
    app.state::<Hosts>().set_popover_open(false);
    if let Ok(mut hidden_at) = app.state::<LastHidden>().0.lock() {
        *hidden_at = Some(Instant::now());
    }
}

fn place_under_icon(app: &AppHandle, icon: Rect) -> tauri::Result<()> {
    let window = popover_window(app)?;
    let width = window
        .outer_size()?
        .to_logical::<f64>(window.scale_factor()?)
        .width;
    let icon_pixels = icon.position.to_physical::<f64>(1.0);
    let screens: Vec<Screen> = app.available_monitors()?.iter().map(to_screen).collect();
    let screen = placement::find_icon_screen((icon_pixels.x, icon_pixels.y), &screens);
    let scale = match screen {
        Some(screen) => screen.scale,
        None => window.scale_factor()?,
    };
    let icon_position = icon.position.to_logical::<f64>(scale);
    let icon_size = icon.size.to_logical::<f64>(scale);
    let icon_frame = Frame {
        x: icon_position.x,
        y: icon_position.y,
        width: icon_size.width,
        height: icon_size.height,
    };
    let (x, y) = placement::popover_origin(
        icon_frame,
        width,
        screen.map(|screen| screen.frame_in_points()),
        SCREEN_MARGIN,
    );
    window.set_position(LogicalPosition::new(x, y))
}

fn to_screen(monitor: &Monitor) -> Screen {
    Screen {
        frame: Frame {
            x: f64::from(monitor.position().x),
            y: f64::from(monitor.position().y),
            width: f64::from(monitor.size().width),
            height: f64::from(monitor.size().height),
        },
        scale: monitor.scale_factor(),
    }
}

/// Shows how many servers are running next to the menu bar icon; nothing when none or unknown.
pub fn show_server_count(app: &AppHandle, count: Option<u32>) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };
    let title = count
        .filter(|count| *count > 0)
        .map(|count| count.to_string());
    if let Err(error) = tray.set_title(title) {
        eprintln!("leftlit: updating the menu bar count failed: {error}");
    }
}
