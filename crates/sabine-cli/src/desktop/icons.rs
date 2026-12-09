use std::{
    fs,
    io::Cursor,
    path::{Path, PathBuf},
};

use image::{DynamicImage, ImageFormat, ImageReader, RgbaImage, imageops};

const ICON_SIZES: &[u32] = &[16, 24, 32, 48, 64, 128, 256, 512, 1024];

pub fn install_user_icon(app_id: &str, icon: Option<&Path>) -> Result<Option<String>, String> {
    let Some(icon) = icon.filter(|icon| icon.is_file()) else {
        return Ok(None);
    };
    #[cfg(target_os = "linux")]
    {
        let hicolor = sabine_runtime::data_home()
            .map_err(|error| error.to_string())?
            .join("icons/hicolor");
        install_icon_set(app_id, icon, &hicolor)?;
        sabine_service::refresh_icon_cache(&hicolor);
        Ok(Some(app_id.to_string()))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = app_id;
        Ok(Some(icon.display().to_string()))
    }
}

pub fn stage_icon_set(app_id: &str, icon: &Path, destination: &Path) -> Result<(), String> {
    if !icon.is_file() {
        return Ok(());
    }
    install_icon_set(app_id, icon, destination)
}

/// `sabine icon`: the icon set of the project in `source`, from `image` or
/// the project's own icon.
pub fn export(
    image: Option<PathBuf>,
    source: &Path,
    out: &Path,
) -> Result<std::process::ExitCode, String> {
    let app = crate::project::read_sabine_file(source)?.app;
    let image = image
        .or_else(|| app.icon.map(|icon| source.join(icon)))
        .or_else(|| crate::project::detect_icon(source))
        .ok_or("name an image, or set [app] icon in Sabine.toml")?;
    let id = app.id.unwrap_or_else(|| "icon".to_string());
    export_icon_set(&id, &image, out)?;
    println!(
        "Wrote the icons of {} to {}",
        image.display(),
        out.display()
    );
    Ok(std::process::ExitCode::SUCCESS)
}

/// Writes every icon Sabine makes from `image` into `out`: the PNG sizes
/// in the freedesktop layout, a Windows `.ico` and a macOS `.icns`.
fn export_icon_set(app_id: &str, image: &Path, out: &Path) -> Result<(), String> {
    if !image.is_file() {
        return Err(format!("icon image was not found: {}", image.display()));
    }
    let hicolor = out.join("hicolor");
    install_icon_set(app_id, image, &hicolor)?;
    stage_windows_icon(app_id, image, &hicolor, &out.join(format!("{app_id}.ico")))?;
    stage_macos_icon(app_id, &hicolor, &out.join(format!("{app_id}.icns")))
}

pub fn stage_windows_icon(
    app_id: &str,
    icon: &Path,
    icon_set: &Path,
    destination: &Path,
) -> Result<(), String> {
    if icon
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("ico"))
    {
        return copy_file(icon, destination);
    }
    let sizes = [16_u32, 24, 32, 48, 64, 128, 256];
    let images = sizes
        .iter()
        .map(|size| {
            fs::read(icon_set.join(format!("{size}x{size}/apps/{app_id}.png")))
                .map_err(|error| error.to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut offset = 6 + 16 * sizes.len() as u32;
    let mut ico = Vec::new();
    ico.extend_from_slice(&[0, 0, 1, 0]);
    ico.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    for (size, png) in sizes.iter().zip(&images) {
        ico.extend_from_slice(&[*size as u8, *size as u8, 0, 0, 1, 0, 32, 0]);
        ico.extend_from_slice(&(png.len() as u32).to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += png.len() as u32;
    }
    for png in images {
        ico.extend_from_slice(&png);
    }

    copy_bytes(&ico, destination)
}

/// Writes the icon into a Windows executable as its main icon, which Explorer,
/// shortcuts and the app's own windows show.
pub fn embed_windows_icon(executable: &Path, ico: &Path) -> Result<(), String> {
    let mut image = editpe::Image::parse_file(executable).map_err(|error| error.to_string())?;
    let mut resources = image.resource_directory().cloned().unwrap_or_default();
    resources
        .set_main_icon(fs::read(ico).map_err(|error| error.to_string())?)
        .map_err(|error| error.to_string())?;
    image
        .set_resource_directory(resources)
        .map_err(|error| error.to_string())?;
    image
        .write_file(executable)
        .map_err(|error| error.to_string())
}

pub fn stage_macos_icon(app_id: &str, icon_set: &Path, destination: &Path) -> Result<(), String> {
    let entries: &[(u32, [u8; 4])] = &[
        (16, *b"icp4"),
        (32, *b"icp5"),
        (32, *b"ic11"),
        (64, *b"ic12"),
        (128, *b"ic07"),
        (256, *b"ic13"),
        (256, *b"ic08"),
        (512, *b"ic14"),
        (512, *b"ic09"),
        (1024, *b"ic10"),
    ];
    let mut cached = std::collections::BTreeMap::<u32, Vec<u8>>::new();
    for &(size, _) in entries {
        if let std::collections::btree_map::Entry::Vacant(slot) = cached.entry(size) {
            let source = icon_set.join(format!("{size}x{size}/apps/{app_id}.png"));
            let bytes = fs::read(&source).map_err(|error| error.to_string())?;
            slot.insert(bytes);
        }
    }
    let total_len: usize = 8 + entries
        .iter()
        .map(|(size, _)| 8 + cached[size].len())
        .sum::<usize>();
    let total_len =
        u32::try_from(total_len).map_err(|_| "macOS icon exceeds ICNS size limit".to_string())?;
    let mut data = Vec::with_capacity(total_len as usize);
    data.extend_from_slice(b"icns");
    data.extend_from_slice(&total_len.to_be_bytes());
    for &(size, tag) in entries {
        let png = &cached[&size];
        let chunk_len = (8 + png.len()) as u32;
        data.extend_from_slice(&tag);
        data.extend_from_slice(&chunk_len.to_be_bytes());
        data.extend_from_slice(png);
    }
    copy_bytes(&data, destination)
}

fn install_icon_set(app_id: &str, icon: &Path, root: &Path) -> Result<(), String> {
    let image = if extension(icon)?.eq_ignore_ascii_case("svg") {
        copy_file(
            icon,
            &root.join("scalable/apps").join(format!("{app_id}.svg")),
        )?;
        render_svg(icon)?
    } else {
        load_raster(icon)?
    };
    for size in ICON_SIZES {
        let destination = root.join(format!("{size}x{size}/apps/{app_id}.png"));
        copy_bytes(&encode_png(&square_icon(&image, *size))?, &destination)?;
    }
    Ok(())
}

fn render_svg(path: &Path) -> Result<DynamicImage, String> {
    use resvg::{tiny_skia, usvg};
    let source = path.canonicalize().map_err(|error| error.to_string())?;
    let options = usvg::Options {
        resources_dir: source.parent().map(Path::to_path_buf),
        ..usvg::Options::default()
    };
    let fonts = usvg::FontdbResolver::new(|| {
        let mut database = usvg::fontdb::Database::new();
        load_svg_fonts(&mut database);
        database
    });
    let resolvers = usvg::Resolvers {
        font: &fonts,
        ..usvg::Resolvers::default()
    };
    let tree = usvg::Tree::from_data(
        &fs::read(&source).map_err(|error| error.to_string())?,
        &options,
        &resolvers,
    )
    .map_err(|error| format!("failed to parse SVG icon {}: {error}", source.display()))?;
    let size = tree.size();
    let scale = 1024.0 / size.width().max(size.height());
    let transform = tiny_skia::Transform::from_row(
        scale,
        0.0,
        0.0,
        scale,
        (1024.0 - size.width() * scale) / 2.0,
        (1024.0 - size.height() * scale) / 2.0,
    );
    let mut pixmap = tiny_skia::Pixmap::new(1024, 1024)
        .ok_or_else(|| "could not allocate the SVG icon canvas".to_string())?;
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    let mut image = RgbaImage::new(1024, 1024);
    for (destination, source) in image.pixels_mut().zip(pixmap.pixels()) {
        let color = source.demultiply();
        *destination = image::Rgba([color.red(), color.green(), color.blue(), color.alpha()]);
    }
    Ok(DynamicImage::ImageRgba8(image))
}

fn load_svg_fonts(database: &mut resvg::usvg::fontdb::Database) {
    database.load_system_fonts();
    #[cfg(target_os = "linux")]
    if let Some(config) = fontconfig::Fontconfig::new() {
        if let Some(family) = svg_font_family(&config, c"serif") {
            database.set_serif_family(family);
        }
        if let Some(family) = svg_font_family(&config, c"sans-serif") {
            database.set_sans_serif_family(family);
        }
        if let Some(family) = svg_font_family(&config, c"monospace") {
            database.set_monospace_family(family);
        }
        if let Some(family) = svg_font_family(&config, c"cursive") {
            database.set_cursive_family(family);
        }
        if let Some(family) = svg_font_family(&config, c"fantasy") {
            database.set_fantasy_family(family);
        }
    }
}

#[cfg(target_os = "linux")]
fn svg_font_family(config: &fontconfig::Fontconfig, family: &std::ffi::CStr) -> Option<String> {
    let mut pattern = fontconfig::Pattern::new(config).ok()?;
    pattern.add_string(fontconfig::FC_FAMILY, family).ok()?;
    let matched = pattern.font_match().ok()?;
    matched
        .get_string(fontconfig::FC_FAMILY)
        .ok()
        .map(str::to_owned)
}

pub fn load_raster(path: &Path) -> Result<DynamicImage, String> {
    ImageReader::open(path)
        .map_err(|error| format!("failed to open image {}: {error}", path.display()))?
        .with_guessed_format()
        .map_err(|error| format!("failed to identify image {}: {error}", path.display()))?
        .decode()
        .map_err(|error| format!("failed to decode image {}: {error}", path.display()))
}

fn square_icon(image: &DynamicImage, size: u32) -> DynamicImage {
    if image.width() == size && image.height() == size {
        return image.clone();
    }
    let image = image
        .resize(size, size, imageops::FilterType::Lanczos3)
        .into_rgba8();
    let mut canvas = RgbaImage::new(size, size);
    imageops::overlay(
        &mut canvas,
        &image,
        i64::from((size - image.width()) / 2),
        i64::from((size - image.height()) / 2),
    );
    DynamicImage::ImageRgba8(canvas)
}

fn encode_png(image: &DynamicImage) -> Result<Vec<u8>, String> {
    let mut output = Cursor::new(Vec::new());
    image
        .write_to(&mut output, ImageFormat::Png)
        .map_err(|error| format!("failed to encode icon: {error}"))?;
    Ok(output.into_inner())
}

fn copy_file(source: &Path, destination: &Path) -> Result<(), String> {
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    fs::copy(source, destination).map_err(|error| error.to_string())?;
    Ok(())
}

fn copy_bytes(bytes: &[u8], destination: &Path) -> Result<(), String> {
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    fs::write(destination, bytes).map_err(|error| error.to_string())
}

fn extension(path: &Path) -> Result<String, String> {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_string)
        .ok_or_else(|| format!("icon path has no extension: {}", path.display()))
}
