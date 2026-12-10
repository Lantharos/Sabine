use clap::{Parser, Subcommand};
use sabine_runtime::RuntimeConfig;
use sabine_service::{
    AppManifest, AppUpdateStatus, SabineService, ensure_ready, load_policy,
    prepare_machine_with_progress, set_login_autostart,
};
use serde::Deserialize;
use std::{path::PathBuf, process::ExitCode};

/// Exit code returned by `sabine-service dialog failure --reopen` when the
/// user chose to reopen the app.
const REOPEN_CODE: u8 = 10;

#[derive(Parser)]
#[command(
    name = "sabine-service",
    version = sabine_service::SABINE_VERSION,
    about = "Sabine runtime and app service"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Remove shared Sabine components after uninstalling registered apps.
    Uninstall,
    /// Disable login autostart; apps will start the service on demand instead.
    PreferOnDemand,
    /// Start the Sabine service at login.
    PreferLogin,
    EnsureRuntime,
    /// Ensure the daemon is running, refresh the runtime, and report status.
    Ensure,
    Maintain,
    Register {
        manifest: PathBuf,
    },
    Unregister {
        id: String,
    },
    Update {
        id: String,
    },
    ApplyUpdate {
        id: String,
        #[arg(long)]
        wait_pid: Option<u32>,
        #[arg(long)]
        relaunch: Option<PathBuf>,
    },
    /// Install an app from the Linux archive a store downloaded and checked,
    /// leaving its updates to the store.
    #[cfg(target_os = "linux")]
    InstallStore {
        archive: PathBuf,
        #[arg(long)]
        id: String,
    },
    /// Remove an app from this computer, keeping its data.
    Remove {
        id: String,
        #[arg(long)]
        wait_pid: Option<u32>,
    },
    #[command(hide = true)]
    CompleteSystemUpdate {
        #[arg(long)]
        from_pid: u32,
        #[arg(long)]
        version: String,
    },
    List {
        #[arg(long)]
        json: bool,
    },
    /// Fail when this Sabine would not run an app installed for every user.
    CheckApps,
    /// Native-like dialog helpers invoked by Sabine apps.
    #[command(hide = true)]
    Dialog {
        #[command(subcommand)]
        command: DialogCommand,
    },
}

#[derive(Subcommand)]
enum DialogCommand {
    Notice {
        title: String,
        message: String,
    },
    Failure {
        title: String,
        error: String,
        #[arg(long)]
        reopen: bool,
    },
    Confirm {
        title: String,
        body: String,
        #[arg(long, default_value = "Cancel")]
        cancel: String,
        #[arg(long, default_value = "OK")]
        confirm: String,
        #[arg(long)]
        cancel_by_default: bool,
    },
    Bootstrap,
}

#[derive(Deserialize)]
struct BootstrapRequest {
    runtime: RuntimeConfig,
    register: Option<AppManifest>,
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode, Box<dyn std::error::Error>> {
    let service = SabineService::default();
    match cli.command {
        Command::Uninstall => {
            sabine_service::uninstall_system(false)?;
            println!("uninstalled Sabine components; app data was kept");
        }
        Command::PreferOnDemand => {
            set_login_autostart(false)?;
            println!("Sabine will start with the first app instead of at login");
        }
        Command::PreferLogin => {
            set_login_autostart(true)?;
            println!("Sabine will start at login");
        }
        Command::EnsureRuntime => {
            let mut log = sabine_runtime::ProgressLog::default();
            let runtime = service.ensure_runtime_with_progress(|progress| {
                if let Some(line) = log.line(&progress.message, progress.fraction) {
                    eprintln!("{line}");
                }
            })?;
            println!("{}", runtime.location.path().display());
        }
        Command::Ensure => {
            let report = ensure_ready(None)?;
            let policy = load_policy();
            println!(
                "runtime={} daemon={} login_autostart={}",
                report.runtime_version, report.daemon_running, policy.login_autostart
            );
        }
        Command::Maintain => {
            let report = service.maintain()?;
            println!(
                "runtime={} apps={} updating_apps={} pruned_runtimes={}",
                report
                    .runtime
                    .as_ref()
                    .map(|runtime| runtime.version.as_str())
                    .unwrap_or("unavailable"),
                report.registered_apps,
                report.updating_apps,
                report.pruned_runtimes
            );
            if let Some(held) = sabine_service::held_system_update() {
                let apps = held
                    .apps
                    .iter()
                    .map(|app| app.id.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                println!("Sabine {} is waiting for {apps}", held.version);
            }
            if !report.update_failures.is_empty() {
                return Err(report.update_failures.join("; ").into());
            }
        }
        Command::Register { manifest } => {
            let app = serde_json::from_slice::<AppManifest>(&std::fs::read(manifest)?)?;
            println!("{}", service.register(app)?.manifest.id);
        }
        Command::Unregister { id } => {
            println!("{}", service.unregister(&id)?.manifest.id);
        }
        Command::Update { id } => match service.update_app(&id)? {
            AppUpdateStatus::Current => println!("{id} already up to date"),
            AppUpdateStatus::Deferred { version } => {
                println!("{id} {version} is waiting for the update soak period")
            }
            AppUpdateStatus::RequiresSystem {
                app_version,
                sabine,
            } => {
                println!(
                    "{id} {app_version} is ready after Sabine {} is installed",
                    sabine.label()
                )
            }
            AppUpdateStatus::Installed { version } => {
                println!("updated {id} to {version}")
            }
            AppUpdateStatus::Staged(update) => println!(
                "update {} for {id} is downloaded; the app installs it",
                update.version
            ),
            AppUpdateStatus::StoreManaged => {
                println!("{id} is updated by its application store")
            }
            AppUpdateStatus::Withdrawn => {
                println!("{id} no longer gets updates from Schelf")
            }
        },
        Command::ApplyUpdate {
            id,
            wait_pid,
            relaunch,
        } => {
            if let Some(pid) = wait_pid {
                sabine_runtime::wait_for_exit(pid);
            }
            if service.apply_pending_app_update(&id, relaunch.as_deref())? {
                println!("applied pending update for {id}");
            }
            if let Some(executable) = relaunch {
                sabine_runtime::background_command(executable).spawn()?;
            }
        }
        #[cfg(target_os = "linux")]
        Command::InstallStore { archive, id } => {
            let app = service.install_store_app(&archive, &id)?;
            println!("installed {id} {}", app.manifest.version);
        }
        Command::Remove { id, wait_pid } => {
            if let Some(pid) = wait_pid {
                sabine_runtime::wait_for_exit(pid);
            }
            service.remove_app(&id)?;
            println!("removed {id}");
        }
        Command::CompleteSystemUpdate { from_pid, version } => {
            sabine_service::complete_system_update(from_pid, &version)?;
        }
        Command::CheckApps => {
            let unsupported = sabine_service::unsupported_system_apps();
            if !unsupported.is_empty() {
                let apps = unsupported
                    .iter()
                    .map(|app| format!("{} (Sabine {})", app.id, app.sabine.label()))
                    .collect::<Vec<_>>()
                    .join(", ");
                return Err(format!(
                    "Sabine {} does not run {apps}",
                    sabine_service::SABINE_VERSION
                )
                .into());
            }
        }
        Command::List { json } => {
            let apps = service.apps()?;
            if json {
                println!("{}", serde_json::to_string_pretty(&apps)?);
            } else if apps.is_empty() {
                println!("no registered apps");
            } else {
                for app in apps {
                    println!(
                        "{}\t{}\t{}",
                        app.manifest.id, app.manifest.version, app.manifest.name
                    );
                }
            }
        }
        Command::Dialog { command } => return run_dialog(command),
    }
    Ok(ExitCode::SUCCESS)
}

fn sabine_icon(attributes: sabine_dialog::WindowAttributes) -> sabine_dialog::WindowAttributes {
    sabine_dialog::with_sabine_icon(attributes, sabine_service::icon_png)
}

fn run_dialog(command: DialogCommand) -> Result<ExitCode, Box<dyn std::error::Error>> {
    match command {
        DialogCommand::Notice { title, message } => {
            sabine_dialog::show_notice(&title, &message, sabine_icon)?;
            Ok(ExitCode::SUCCESS)
        }
        DialogCommand::Failure {
            title,
            error,
            reopen,
        } => {
            let chosen_reopen = sabine_dialog::show_failure(sabine_dialog::Failure {
                title: &title,
                error: &error,
                icon: sabine_icon,
                reopen,
            })?;
            Ok(if chosen_reopen {
                ExitCode::from(REOPEN_CODE)
            } else {
                ExitCode::SUCCESS
            })
        }
        DialogCommand::Confirm {
            title,
            body,
            cancel,
            confirm,
            cancel_by_default,
        } => {
            let confirmed = sabine_dialog::confirm(sabine_dialog::Prompt {
                title,
                body,
                cancel,
                confirm,
                cancel_by_default,
                icon: sabine_icon,
            })?;
            Ok(if confirmed {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(2)
            })
        }
        DialogCommand::Bootstrap => {
            let BootstrapRequest { runtime, register } =
                serde_json::from_reader(std::io::stdin().lock())
                    .map_err(|error| format!("invalid Sabine setup request: {error}"))?;
            let result = sabine_dialog::run_progress_window(
                "Preparing Sabine",
                sabine_icon,
                move |state, proxy| {
                    let result = prepare_machine_with_progress(runtime, register, |progress| {
                        sabine_dialog::set_progress(
                            &state,
                            &proxy,
                            progress.message,
                            progress.fraction,
                        );
                    });
                    if let Err(error) = &result {
                        sabine_runtime::report_error("setup", error);
                    }
                    sabine_dialog::finish(
                        &state,
                        &proxy,
                        result.map(|_| ()).map_err(|error| error.to_string()),
                    );
                },
            );
            match result {
                Ok(sabine_dialog::ProgressOutcome::Complete) => Ok(ExitCode::SUCCESS),
                Ok(sabine_dialog::ProgressOutcome::Cancelled) => Ok(ExitCode::from(2)),
                Ok(sabine_dialog::ProgressOutcome::Failed(error)) => {
                    let _ = sabine_dialog::show_failure(sabine_dialog::Failure {
                        title: "Sabine setup failed",
                        error: &error,
                        icon: sabine_icon,
                        reopen: false,
                    });
                    Ok(ExitCode::from(3))
                }
                Err(error) => {
                    let _ = sabine_dialog::show_failure(sabine_dialog::Failure {
                        title: "Sabine setup could not continue",
                        error: &error,
                        icon: sabine_icon,
                        reopen: false,
                    });
                    Ok(ExitCode::FAILURE)
                }
            }
        }
    }
}
