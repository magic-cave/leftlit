//! The "view larger" window: every server of a Host in a sortable table.

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};

use crate::host::LocalHost;
use crate::popover;

pub const TABLE_LABEL: &str = "table";
const WIDTH: f64 = 1120.0;
const HEIGHT: f64 = 680.0;
const MIN_WIDTH: f64 = 760.0;
const MIN_HEIGHT: f64 = 420.0;

/// The same frontend renders the table because it reads this window's label.
pub fn open(app: &AppHandle) -> tauri::Result<()> {
    popover::hide_popover(app);
    let window = match app.get_webview_window(TABLE_LABEL) {
        Some(window) => window,
        None => {
            let window =
                WebviewWindowBuilder::new(app, TABLE_LABEL, WebviewUrl::App("index.html".into()))
                    .title("Leftlit")
                    .inner_size(WIDTH, HEIGHT)
                    .min_inner_size(MIN_WIDTH, MIN_HEIGHT)
                    .build()?;
            let handle = app.clone();
            window.on_window_event(move |event| {
                if matches!(event, WindowEvent::Destroyed) {
                    handle.state::<LocalHost>().set_table_open(false);
                }
            });
            window
        }
    };
    app.state::<LocalHost>().set_table_open(true);
    window.show()?;
    window.set_focus()
}

pub fn close(app: &AppHandle) -> tauri::Result<()> {
    match app.get_webview_window(TABLE_LABEL) {
        Some(window) => window.close(),
        None => Ok(()),
    }
}
