//! Tenrin's theme engine. A theme is one checked file of colours, and the
//! wallpapers that go with it.
//!
//! - [`theme`]: reading a theme and checking it.
//! - [`library`]: finding the themes on this computer.
//! - [`render`]: turning a theme into the files each app reads.
//! - [`wallpaper`]: which picture goes with a theme, and remembering yours.
//!
//! It chooses the wallpaper but never draws one: that is the desktop's job.

pub mod library;
pub mod render;
pub mod theme;
pub mod wallpaper;

pub use library::Library;
pub use theme::Theme;
