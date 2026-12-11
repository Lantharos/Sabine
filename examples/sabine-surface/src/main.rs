#[cfg(target_os = "linux")]
mod buffers;
#[cfg(target_os = "linux")]
mod producer;
#[cfg(target_os = "linux")]
mod scene;

#[cfg(target_os = "linux")]
const TITLEBAR: i32 = 38;

#[cfg(target_os = "linux")]
fn main() {
    use std::sync::{Arc, OnceLock};

    use sabine::BridgeCommand;
    use sabine::prelude::*;

    let memory = if std::env::args().any(|arg| arg == "--shm") {
        buffers::Memory::Shared
    } else {
        buffers::Memory::Gpu
    };
    let handle = Arc::new(OnceLock::<SabineProcessHandle>::new());
    let claims = Arc::clone(&handle);
    SabineWindow::main_with_process(
        move |window| {
            Ok(window
                .app()
                .transparent(true)
                .app_chrome(AppChrome::new(TITLEBAR, 0))
                .size(960, 640)
                .min_size(480, 360)
                .bridge_handler("surface.show", move |command: BridgeCommand| {
                    let surface = command.params["surface"]
                        .as_u64()
                        .ok_or_else(|| BridgeError::new("surface.show needs a surface id"))?;
                    let window = command.window.ok_or_else(|| {
                        BridgeError::new("only a window's page can show a surface")
                    })?;
                    let process = claims
                        .get()
                        .ok_or_else(|| BridgeError::new("still launching"))?;
                    let surface = process
                        .native_surface(window, surface)
                        .map_err(|error| BridgeError::new(error.to_string()))?;
                    std::thread::spawn(move || producer::run(surface, memory));
                    Ok(BridgeResponse::json(serde_json::Value::Null))
                }))
        },
        |process| {
            let _ = handle.set(process.handle());
        },
    );
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("Native surfaces show dma-bufs and shared memory, which only Linux has.");
}
