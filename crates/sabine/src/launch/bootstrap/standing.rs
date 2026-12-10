use std::process::Stdio;

use sabine_runtime::background_command;
use sabine_service::{SabineService, StoreNotice};

use super::emergency;
use crate::window::config::SabineWindowConfig;

/// Keeps a version Schelf has blocked from opening, offering to remove the
/// app, and shows Schelf's warning about a version once before it opens.
pub(super) fn check_store_standing(config: &SabineWindowConfig) {
    if config.dev_mode() {
        return;
    }
    let (Some(id), Some(version)) = (config.app_id.as_deref(), config.app_version.as_deref())
    else {
        return;
    };
    let service = SabineService::default();
    let name = &config.title;
    match service.store_notice(id, version) {
        None => {}
        Some(StoreNotice::Warning { explanation }) => {
            show_notice(
                &format!("Before you use {name}"),
                &format!("Schelf has a warning about this version of {name}: {explanation}"),
            );
            let _ = service.dismiss_store_warning(id, version);
        }
        Some(StoreNotice::Blocked {
            explanation,
            removable,
        }) => {
            let title = format!("{name} can't open");
            let stopped = format!("Schelf stopped this version of {name}: {explanation}");
            if !removable {
                show_notice(
                    &title,
                    &format!(
                        "{stopped}\n\nRemove it the way you installed it. Everything you made with it stays on this computer."
                    ),
                );
            } else if confirm_removal(
                &title,
                &format!("{stopped}\n\nRemoving it keeps everything you made with it."),
            ) {
                remove_after_exit(id);
            }
            std::process::exit(1);
        }
    }
}

fn show_notice(title: &str, message: &str) {
    let shown = sabine_service::resolve_service_executable()
        .ok()
        .is_some_and(|service| {
            background_command(service)
                .args(["dialog", "notice", "--", title, message])
                .status()
                .is_ok_and(|status| status.success())
        });
    if !shown {
        emergency::show(title, message);
    }
}

fn confirm_removal(title: &str, body: &str) -> bool {
    let Ok(service) = sabine_service::resolve_service_executable() else {
        emergency::show(title, body);
        return false;
    };
    match background_command(service)
        .args([
            "dialog",
            "confirm",
            "--cancel",
            "Close",
            "--confirm",
            "Remove",
            "--cancel-by-default",
            "--",
            title,
            body,
        ])
        .status()
        .map(|status| status.code())
    {
        Ok(Some(0)) => true,
        Ok(Some(2)) => false,
        _ => {
            emergency::show(title, body);
            false
        }
    }
}

fn remove_after_exit(id: &str) {
    let Ok(service) = sabine_service::resolve_service_executable() else {
        return;
    };
    let _ = background_command(service)
        .arg("remove")
        .arg(id)
        .arg("--wait-pid")
        .arg(std::process::id().to_string())
        .stdin(Stdio::null())
        .spawn();
}
