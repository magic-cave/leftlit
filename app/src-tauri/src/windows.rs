//! The app's windows besides the popover: the "view larger" table, settings, and a Preset's log.
//! The same frontend renders each one by reading the window's label.

use tauri::{
    AppHandle, Manager, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};

use crate::host::LocalHost;
use crate::log_follow::LogFollows;
use crate::popover;

pub const TABLE_LABEL: &str = "table";
pub const SETTINGS_LABEL: &str = "settings";
pub const LOG_LABEL: &str = "log";
// Constraint: matches the query parameter the log view reads in app/src/main.tsx.
const PRESET_QUERY_KEY: &str = "preset";
const PAGE: &str = "index.html";

struct WindowSize {
    width: f64,
    height: f64,
    min_width: f64,
    min_height: f64,
}

const TABLE_SIZE: WindowSize = WindowSize {
    width: 1120.0,
    height: 680.0,
    min_width: 760.0,
    min_height: 420.0,
};
const SETTINGS_SIZE: WindowSize = WindowSize {
    width: 720.0,
    height: 620.0,
    min_width: 560.0,
    min_height: 420.0,
};
const LOG_SIZE: WindowSize = WindowSize {
    width: 900.0,
    height: 600.0,
    min_width: 480.0,
    min_height: 320.0,
};

pub fn open_table(app: &AppHandle) -> tauri::Result<()> {
    popover::hide_popover(app);
    let window = find_or_build(app, TABLE_LABEL, PAGE, &TABLE_SIZE)?;
    focus(&window)
}

pub fn close_table(app: &AppHandle) -> tauri::Result<()> {
    match app.get_webview_window(TABLE_LABEL) {
        Some(window) => window.close(),
        None => Ok(()),
    }
}

pub fn open_settings(app: &AppHandle) -> tauri::Result<()> {
    popover::hide_popover(app);
    let window = find_or_build(app, SETTINGS_LABEL, PAGE, &SETTINGS_SIZE)?;
    focus(&window)
}

/// One log window: opening another Preset's log points the open window at it.
pub fn open_log(app: &AppHandle, name: &str) -> tauri::Result<()> {
    popover::hide_popover(app);
    let page = format!("{PAGE}?{}", preset_query(name));
    let window = match app.get_webview_window(LOG_LABEL) {
        Some(window) => {
            // The old page cannot unfollow once it is replaced, so its stream ends here.
            app.state::<LogFollows>().stop(LOG_LABEL);
            let mut url: Url = window.url()?;
            url.set_query(Some(&preset_query(name)));
            window.navigate(url)?;
            window
        }
        None => find_or_build(app, LOG_LABEL, &page, &LOG_SIZE)?,
    };
    window.set_title(&format!("{name} — Leftlit"))?;
    focus(&window)
}

fn preset_query(name: &str) -> String {
    Url::parse("leftlit:/")
        .map(|mut url| {
            url.query_pairs_mut().append_pair(PRESET_QUERY_KEY, name);
            url.query().unwrap_or_default().to_string()
        })
        .unwrap_or_default()
}

fn find_or_build(
    app: &AppHandle,
    label: &str,
    page: &str,
    size: &WindowSize,
) -> tauri::Result<WebviewWindow> {
    if let Some(window) = app.get_webview_window(label) {
        return Ok(window);
    }
    let window = WebviewWindowBuilder::new(app, label, WebviewUrl::App(page.into()))
        .title("Leftlit")
        .inner_size(size.width, size.height)
        .min_inner_size(size.min_width, size.min_height)
        .build()?;
    let handle = app.clone();
    let closed_label = label.to_string();
    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::Destroyed) {
            handle
                .state::<LocalHost>()
                .set_window_open(&closed_label, false);
            handle.state::<LogFollows>().stop(&closed_label);
        }
    });
    app.state::<LocalHost>().set_window_open(label, true);
    Ok(window)
}

fn focus(window: &WebviewWindow) -> tauri::Result<()> {
    window.show()?;
    window.set_focus()
}
