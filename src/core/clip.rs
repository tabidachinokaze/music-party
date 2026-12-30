//! 把图片放进剪贴板
#[cfg_attr(windows, path = "clip_win.rs")]
#[cfg_attr(not(windows), path = "clip_linux.rs")]
mod sys;
pub use sys::picture;
