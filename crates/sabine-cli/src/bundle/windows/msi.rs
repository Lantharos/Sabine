// ☢️ WARNING: RADIOACTIVE WINDOWS SLOP BELOW ☢️
//
// MSI upgrades, per-user component key paths, and deferred/rollback action
// ordering are part of the install transaction. Keep setup after InstallFiles
// and unregister before RemoveFiles; XML that builds can still fail at install.

use crate::{desktop::types::prog_id, project::BundleApp, util::xml};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(in crate::bundle) fn wix_source(
    app: &BundleApp,
    staged_app_dir: &str,
    executable: &str,
    icon: Option<&str>,
    dialog_bitmap: Option<&str>,
    actions_binary: &str,
) -> Result<String, String> {
    let version = semver::Version::parse(&app.version).map_err(|error| error.to_string())?;
    if version.major > 255 || version.minor > 255 || version.patch > 65535 {
        return Err("MSI versions require major/minor <= 255 and patch <= 65535".into());
    }
    let version = format!("{}.{}.{}", version.major, version.minor, version.patch);
    let upgrade_code = sabine_service::installer_guid(&app.id);
    let icon_element = icon
        .map(|icon| {
            format!(
                "    <Icon Id=\"AppIcon.ico\" SourceFile=\"{}\"/>\n",
                xml(icon)
            )
        })
        .unwrap_or_default();
    let dialog_bitmap = dialog_bitmap
        .map(|path| {
            format!(
                "    <WixVariable Id=\"WixUIDialogBmp\" Value=\"{}\"/>\n",
                xml(path)
            )
        })
        .unwrap_or_default();
    let program_menu = if app.listing.listed {
        "    <StandardDirectory Id=\"ProgramMenuFolder\"/>\n"
    } else {
        ""
    };
    let root = Path::new(staged_app_dir);
    let links = super::runtime_links(root)?;
    let inventory = directory_inventory(app, root, root, &links, executable, icon.is_some())?;
    Ok(format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs" xmlns:ui="http://wixtoolset.org/schemas/v4/wxs/ui">
    <Package Name="{}" Manufacturer="{}" Version="{}" UpgradeCode="{}" Scope="perUser">
      <MediaTemplate EmbedCab="yes" CompressionLevel="high"/>
      <MajorUpgrade Schedule="afterInstallInitialize" DowngradeErrorMessage="A newer version of this application is already installed."/>
    <StandardDirectory Id="LocalAppDataFolder">
      <Directory Id="ProgramsFolder" Name="Programs">
        <Directory Id="INSTALLFOLDER" Name="{}">
{}
        </Directory>
      </Directory>
    </StandardDirectory>
{}{}{}
    <ui:WixUI Id="WixUI_InstallDir" InstallDirectory="INSTALLFOLDER"/>
    <UI>
      <Publish Dialog="WelcomeDlg" Control="Next" Event="NewDialog" Value="InstallDirDlg" Order="2" Condition="NOT Installed"/>
      <Publish Dialog="InstallDirDlg" Control="Back" Event="NewDialog" Value="WelcomeDlg" Order="2"/>
      <ProgressText Action="SabinePrepare" Message="Preparing the shared Sabine runtime" Template="[1]"/>
      <ProgressText Action="SabineUnregister" Message="Removing application registration" Template="[1]"/>
    </UI>
    <UIRef Id="WixUI_ErrorProgressText"/>
    <Binary Id="SabineSetupActions" SourceFile="{}"/>
    <CustomAction Id="SabineReserveProgress" BinaryRef="SabineSetupActions" DllEntry="SabineReserveProgress" Execute="immediate" Return="ignore"/>
{}
    <InstallExecuteSequence>
      <Custom Action="SabineReserveProgress" Before="SabinePrepare" Condition="NOT REMOVE~=&quot;ALL&quot;"/>
      <Custom Action="SabineRollbackPrepare" Before="SabinePrepare" Condition="NOT Installed"/>
      <Custom Action="SabinePrepare" After="InstallFiles" Condition="NOT REMOVE~=&quot;ALL&quot;"/>
      <Custom Action="SabineRollbackUnregister" Before="SabineUnregister" Condition="REMOVE~=&quot;ALL&quot; AND NOT UPGRADINGPRODUCTCODE"/>
      <Custom Action="SabineUnregister" Before="RemoveFiles" Condition="REMOVE~=&quot;ALL&quot; AND NOT UPGRADINGPRODUCTCODE"/>
    </InstallExecuteSequence>
  </Package>
</Wix>
"#,
        xml(&app.name),
        xml(&app.publisher),
        xml(&version),
        upgrade_code,
        xml(&app.id),
        inventory,
        program_menu,
        icon_element,
        dialog_bitmap,
        xml(actions_binary),
        actions(),
    ))
}

fn directory_inventory(
    app: &BundleApp,
    root: &Path,
    directory: &Path,
    links: &[PathBuf],
    executable: &str,
    has_icon: bool,
) -> Result<String, String> {
    let relative = directory
        .strip_prefix(root)
        .map_err(|error| error.to_string())?;
    let identity = format!(
        "{}:{}",
        app.id,
        relative.to_string_lossy().replace('\\', "/")
    );
    let guid = sabine_service::installer_guid(&identity);
    let id = format!("D{}", guid.replace('-', ""));
    let mut entries = fs::read_dir(directory)
        .map_err(|error| error.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    entries.sort_by_key(|entry| entry.file_name());
    let registry = xml(&format!("Software\\{}\\InstallerComponents", app.id));
    let mut contents = format!(
        r#"<Component Id="C{id}" Guid="{guid}">
<RegistryValue Root="HKCU" Key="{registry}" Name="{id}" Type="integer" Value="1" KeyPath="yes"/>
<CreateFolder/>
<RemoveFolder Id="R{id}" On="uninstall"/>
"#
    );
    for link in links
        .iter()
        .filter(|link| root.join(link).parent() == Some(directory))
    {
        let identity = format!("{}:{}", app.id, link.to_string_lossy().replace('\\', "/"));
        contents.push_str(&format!(
            r#"<RemoveFile Id="L{}" Name="{}" On="uninstall"/>
"#,
            sabine_service::installer_guid(&identity).replace('-', ""),
            xml(&link.file_name().unwrap().to_string_lossy())
        ));
    }
    let mut children = String::new();
    for entry in entries {
        let path = entry.path();
        let kind = entry.file_type().map_err(|error| error.to_string())?;
        if kind.is_dir() {
            children.push_str(&directory_inventory(
                app, root, &path, links, executable, has_icon,
            )?);
        } else if kind.is_file() {
            let main = directory == root && entry.file_name() == executable;
            let file_id = if main {
                r#" Id="MainExecutableFile""#
            } else {
                ""
            };
            contents.push_str(&format!(
                r#"<File{file_id} Source="{}"/>"#,
                xml(&path.display().to_string())
            ));
            if main && app.listing.listed {
                let icon = if has_icon {
                    r#" Icon="AppIcon.ico""#
                } else {
                    ""
                };
                let shortcut_name = super::sanitize_windows_filename(&app.name, &app.id);
                contents.push_str(&format!(
                    r#"<Shortcut Id="StartMenuShortcut" Directory="ProgramMenuFolder" Name="{}" Target="[#MainExecutableFile]" WorkingDirectory="INSTALLFOLDER"{icon}/>"#,
                    xml(&shortcut_name)
                ));
            }
            if main {
                contents.push_str(&handler_registrations(app));
            }
        } else {
            return Err(format!(
                "MSI payload must contain regular files and directories: {}",
                path.display()
            ));
        }
    }
    contents.push_str("</Component>\n");
    contents.push_str(&children);
    if relative.as_os_str().is_empty() {
        Ok(contents)
    } else {
        let name = xml(&directory.file_name().unwrap().to_string_lossy());
        Ok(format!(
            r#"<Directory Id="{id}" Name="{name}">{contents}</Directory>"#
        ))
    }
}

fn handler_registrations(app: &BundleApp) -> String {
    let command = "&quot;[#MainExecutableFile]&quot; &quot;%1&quot;";
    let mut registrations = app
        .associations
        .schemes()
        .map(|scheme| {
            format!(
                r#"<RegistryKey Root="HKCU" Key="Software\Classes\{scheme}"><RegistryValue Type="string" Value="URL:{scheme}"/><RegistryValue Name="URL Protocol" Type="string" Value=""/><RegistryValue Key="shell\open\command" Type="string" Value="{command}"/></RegistryKey>"#
            )
        })
        .collect::<String>();
    if app.associations.extensions().next().is_none() {
        return registrations;
    }
    let prog_id = prog_id(&app.id);
    registrations.push_str(&format!(
        r#"<RegistryKey Root="HKCU" Key="Software\Classes\{prog_id}"><RegistryValue Type="string" Value="{} document"/><RegistryValue Key="DefaultIcon" Type="string" Value="&quot;[#MainExecutableFile]&quot;,0"/><RegistryValue Key="shell\open\command" Type="string" Value="{command}"/></RegistryKey>"#,
        xml(&app.name)
    ));
    for extension in app.associations.extensions() {
        registrations.push_str(&format!(
            r#"<RegistryValue Root="HKCU" Key="Software\Classes\.{extension}\OpenWithProgids" Name="{prog_id}" Type="string" Value=""/>"#
        ));
    }
    registrations
}

fn actions() -> String {
    [
        ("SabinePrepare", "--sabine-install", "deferred", "check"),
        ("SabineRollbackPrepare", "--sabine-uninstall", "rollback", "ignore"),
        ("SabineUnregister", "--sabine-uninstall", "deferred", "check"),
        ("SabineRollbackUnregister", "--sabine-install", "rollback", "ignore"),
    ]
    .into_iter()
    .map(|(id, argument, execute, result)| format!(
        r#"    <SetProperty Id="{id}" Value="&quot;[#MainExecutableFile]&quot; {argument}" Before="{id}" Sequence="execute"/>
    <CustomAction Id="{id}" BinaryRef="SabineSetupActions" DllEntry="SabineSetup" Execute="{execute}" Impersonate="yes" Return="{result}"/>
"#
    ))
    .collect()
}
