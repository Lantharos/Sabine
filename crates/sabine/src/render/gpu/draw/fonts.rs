use std::sync::{LazyLock, Mutex, MutexGuard};

use glyphon::FontSystem;

/// The system's fonts, found once for the whole process. Finding them reads
/// every font the system has, so it starts on its own thread as the window
/// host launches, and text drawn before it is done waits for it.
static FONTS: LazyLock<Mutex<FontSystem>> = LazyLock::new(|| Mutex::new(FontSystem::new()));

/// Starts finding the system's fonts in the background.
pub(crate) fn load_fonts() {
    let _ = std::thread::Builder::new()
        .name("sabine-fonts".to_string())
        .spawn(|| LazyLock::force(&FONTS));
}

pub(in crate::render::gpu) fn fonts() -> MutexGuard<'static, FontSystem> {
    FONTS.lock().unwrap()
}
