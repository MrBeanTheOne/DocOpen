pub mod app;
pub mod autostart;
pub mod buffer;
pub mod canvas;
pub mod editor;
pub mod file;
pub mod find;
pub mod gdi;
pub mod instance;
pub mod paint;
pub mod picture;
pub mod shell;
pub mod snip;
pub mod state;
pub mod theme;
pub mod tray;
pub mod update;

/// Name of the one window per user, for other launches to find.
pub const APP: &str = "docopen";
