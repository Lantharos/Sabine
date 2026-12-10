use std::{path::PathBuf, process::Command};

/// CEF's own detection mistakes an `aarch64` Linux machine for x86-64.
#[cfg(target_arch = "aarch64")]
const CEF_PROJECT_ARCH: &str = "arm64";
#[cfg(target_arch = "x86_64")]
const CEF_PROJECT_ARCH: &str = "x86_64";

#[cfg(target_arch = "aarch64")]
const VISUAL_STUDIO_PLATFORM: &str = "ARM64";
#[cfg(target_arch = "x86_64")]
const VISUAL_STUDIO_PLATFORM: &str = "x64";

#[cfg(target_arch = "aarch64")]
const VISUAL_STUDIO_TOOLS: &str = "Microsoft.VisualStudio.Component.VC.Tools.ARM64";
#[cfg(target_arch = "x86_64")]
const VISUAL_STUDIO_TOOLS: &str = "Microsoft.VisualStudio.Component.VC.Tools.x86.x64";

pub(crate) fn apply_cmake_generator(configure: &mut Command) -> Result<(), String> {
    configure.arg(format!("-DPROJECT_ARCH={CEF_PROJECT_ARCH}"));
    if cfg!(target_os = "windows") {
        let generator = windows_msvc_generator()?;
        configure
            .arg("-G")
            .arg(generator)
            .arg("-A")
            .arg(VISUAL_STUDIO_PLATFORM);
        return Ok(());
    }
    if sabine_runtime::find_program("ninja").is_some() {
        configure.arg("-G").arg("Ninja");
    } else {
        configure.arg("-G").arg("Unix Makefiles");
    }
    Ok(())
}

fn windows_msvc_generator() -> Result<&'static str, String> {
    if let Some(version) = vswhere_installation_version() {
        if version.starts_with("18.") {
            return Ok("Visual Studio 18 2026");
        }
        if version.starts_with("17.") {
            return Ok("Visual Studio 17 2022");
        }
        if version.starts_with("16.") {
            return Ok("Visual Studio 16 2019");
        }
    }
    for generator in [
        "Visual Studio 17 2022",
        "Visual Studio 16 2019",
        "Visual Studio 18 2026",
    ] {
        if cmake_generator_available(generator) {
            return Ok(generator);
        }
    }
    Err(
        "building sabine-host on Windows requires Visual Studio 2019+ with the C++ workload (MSVC). \
MSYS/MinGW cannot link the official CEF runtime."
            .into(),
    )
}

fn vswhere_installation_version() -> Option<String> {
    let vswhere =
        PathBuf::from(r"C:\Program Files (x86)\Microsoft Visual Studio\Installer\vswhere.exe");
    if !vswhere.is_file() {
        return None;
    }
    let mut command = Command::new(vswhere);
    crate::configure_background_command(&mut command);
    let output = command
        .args([
            "-latest",
            "-products",
            "*",
            "-requires",
            VISUAL_STUDIO_TOOLS,
            "-property",
            "installationVersion",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let version = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (!version.is_empty()).then_some(version)
}

fn cmake_generator_available(generator: &str) -> bool {
    let year = match generator {
        "Visual Studio 18 2026" => "2026",
        "Visual Studio 17 2022" => "2022",
        "Visual Studio 16 2019" => "2019",
        _ => return false,
    };
    let roots = [
        std::env::var_os("ProgramFiles"),
        std::env::var_os("ProgramFiles(x86)"),
    ];
    let editions = ["BuildTools", "Community", "Professional", "Enterprise"];
    roots.into_iter().flatten().any(|root| {
        let base = std::path::PathBuf::from(root)
            .join("Microsoft Visual Studio")
            .join(year);
        editions.iter().any(|edition| base.join(edition).is_dir())
    })
}
