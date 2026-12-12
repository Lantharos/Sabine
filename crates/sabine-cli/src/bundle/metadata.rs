use crate::{project::BundleApp, util::xml};
use sabine_service::{AppArtifactKind, AppInstallMode, AppUpdateSource};

pub(super) fn runtime_manifest(
    app: &BundleApp,
    web_directory: &str,
    install_mode: AppInstallMode,
    package_kind: Option<AppArtifactKind>,
) -> Result<String, String> {
    let mut manifest = format!(
        "[app]\nid = \"{}\"\nname = \"{}\"\nversion = \"{}\"\n",
        quote(&app.id),
        quote(&app.name),
        quote(&app.version),
    );
    let associations = &app.associations;
    if !associations.mime_types.is_empty() {
        manifest.push_str(&format!(
            "mime_types = {}\n",
            serde_json::to_string(&associations.mime_types).map_err(|error| error.to_string())?
        ));
    }
    if !associations.extensions.is_empty() {
        manifest.push_str("\n[app.extensions]\n");
        for (mime, extensions) in &associations.extensions {
            manifest.push_str(&format!(
                "\"{}\" = {}\n",
                quote(mime),
                serde_json::to_string(extensions).map_err(|error| error.to_string())?
            ));
        }
    }
    manifest.push_str(&format!(
        "\n[sabine]\nversion = \"{}\"\n",
        sabine_service::SabineVersion::app_interface().label()
    ));
    if !app.shared_runtime {
        manifest.push_str("shared_runtime = false\n");
    }
    if app.standalone {
        manifest.push_str("standalone = true\n");
    }
    if let Some(web) = &app.web {
        manifest.push_str("\n[web]\n");
        if let Some((_, relative_entry)) = web.assets()? {
            let entry = std::path::Path::new(web_directory).join(relative_entry);
            manifest.push_str(&format!(
                "entry = \"{}\"\n",
                quote(&entry.display().to_string())
            ));
        } else if let Some(url) = &web.url {
            manifest.push_str(&format!("url = \"{}\"\n", quote(url)));
        }
        if !web.allowed_origins.is_empty() {
            let origins = web
                .allowed_origins
                .iter()
                .map(|origin| format!("\"{}\"", quote(origin)))
                .collect::<Vec<_>>()
                .join(", ");
            manifest.push_str(&format!("allowed_origins = [{origins}]\n"));
        }
        if web.local_files {
            manifest.push_str("local_files = true\n");
        }
    }
    if !app.resources.is_empty() {
        manifest.push_str("\n[resources]\n");
        for (name, _) in &app.resources {
            manifest.push_str(&format!(
                "{name} = \"{}/{name}\"\n",
                super::stage::RESOURCE_FOLDER
            ));
        }
    }
    if let Some(sandbox) = &app.sandbox {
        manifest.push_str(&sandbox.manifest());
    }
    if !app.permissions.is_empty() {
        manifest.push_str("\n[permissions]\n");
        for declared in &app.permissions {
            let value = declared.reason.as_ref().map_or_else(
                || "true".to_string(),
                |reason| format!("\"{}\"", quote(reason)),
            );
            manifest.push_str(&format!("{} = {value}\n", declared.permission.as_str()));
        }
    }
    let spellcheck = &app.spellcheck;
    if spellcheck.enabled.is_some() || spellcheck.languages.is_some() {
        manifest.push_str("\n[spellcheck]\n");
        if let Some(enabled) = spellcheck.enabled {
            manifest.push_str(&format!("enabled = {enabled}\n"));
        }
        if let Some(languages) = &spellcheck.languages {
            manifest.push_str(&format!(
                "languages = {}\n",
                serde_json::to_string(languages).map_err(|error| error.to_string())?
            ));
        }
    }
    if app.window.splash {
        manifest.push_str("\n[window]\nsplash = true\n");
        if let Some(delay) = app.window.splash_delay_ms {
            manifest.push_str(&format!("splash_delay_ms = {delay}\n"));
        }
    }
    if let Some(updates) = &app.updates {
        manifest.push_str("\n[updates]\n");
        match &updates.source {
            AppUpdateSource::Github { repository } => manifest.push_str(&format!(
                "provider = \"github\"\nrepository = \"{}\"\n",
                quote(repository)
            )),
            AppUpdateSource::Http { url } => {
                manifest.push_str(&format!("provider = \"http\"\nurl = \"{}\"\n", quote(url)))
            }
            AppUpdateSource::Schelf => manifest.push_str("provider = \"schelf\"\n"),
        }
        manifest.push_str(&format!(
            "channel = \"{}\"\npolicy = \"{}\"\ninstall_mode = \"{}\"\n",
            quote(&updates.channel),
            match updates.policy {
                sabine_service::UpdatePolicy::Manual => "manual",
                sabine_service::UpdatePolicy::Automatic => "automatic",
            },
            match install_mode {
                AppInstallMode::Managed => "managed",
                AppInstallMode::Package => "package",
                AppInstallMode::Store => "store",
            },
        ));
        if updates.source != AppUpdateSource::Schelf {
            manifest.push_str(&format!(
                "public_key = \"{}\"\n",
                quote(&updates.public_key)
            ));
        }
        if let Some(kind) = package_kind {
            manifest.push_str(&format!("package_kind = \"{}\"\n", kind.config_value()));
        }
    }
    Ok(manifest)
}

pub(super) fn desktop_entry(app: &BundleApp, executable: &str, icon: Option<&str>) -> String {
    crate::desktop::entry::Entry {
        id: &app.id,
        name: &app.name,
        exec: executable,
        icon,
        mime_types: &app.associations.mime_types,
        listing: &app.listing,
    }
    .render()
}

pub(super) fn app_run(executable: &str) -> String {
    format!(
        "#!/bin/sh\nHERE=\"$(dirname \"$(readlink -f \"$0\")\")\"\nif [ -n \"${{{program}}}\" ]; then\n  PROGRAM=\"$HERE/${program}\"\n  unset {program}\n  exec \"$PROGRAM\" \"$@\"\nfi\nexec \"$HERE/usr/bin/{executable}\" \"$@\"\n",
        program = sabine_service::APPIMAGE_PROGRAM_ENV
    )
}

pub(super) fn windows_manifest(app: &BundleApp) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity version="{}" processorArchitecture="*" name="{}" type="win32"/>
  <description>{}</description>
  <dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/></dependentAssembly></dependency>
</assembly>
"#,
        windows_version(&app.version),
        xml(&app.id),
        xml(&app.name)
    )
}

pub(super) fn sanitize_path(value: &str) -> String {
    value
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_') {
                ch
            } else {
                '-'
            }
        })
        .collect()
}

fn quote(value: &str) -> String {
    let encoded = serde_json::to_string(value).expect("string serialization");
    encoded[1..encoded.len() - 1].to_string()
}

fn windows_version(version: &str) -> String {
    let version = semver::Version::parse(version).expect("validated app version");
    format!("{}.{}.{}.0", version.major, version.minor, version.patch)
}
