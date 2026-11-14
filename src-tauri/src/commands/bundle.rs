// ManajFlat — commands/bundle.rs
// Version 1.0.0 — Saturday 14 November 2026
// Runtime check for .flatpak bundles before install.
// End-of-life advice: flatpak's own end-of-life warning, shown before a
// first install, plus newer runtime branches and any Flathub build of the app.
// A bundle's metadata names the runtime it needs (runtime=<id>/<arch>/<branch>).
// Installing a bare bundle does not reliably fetch that runtime, so ManajFlat reads
// it, checks the system installation, and offers to install it — from Flathub only.
//
// Trust anchor: Flathub's signing key, not its URL. The system "flathub" remote is
// trusted only if it is enabled, has GPG verification on, and its keyring holds
// exactly one primary key whose fingerprint is FLATHUB_FINGERPRINT. The URL is
// reported but does not decide trust, so a Flathub URL move keeps working; a key
// replacement needs a deliberate code change here.

use crate::commands::permissions::parse_keyfile;
use crate::error::{AppError, Result};
use crate::validate;
use libflatpak::gio::prelude::*;
use libflatpak::prelude::*;
use libflatpak::{BundleRef, Installation, RefKind, RemoteRef};
use serde::Serialize;
use std::cmp::Ordering;
use std::path::Path;
use std::process::Command;
use tauri::command;

/// Flathub Repo Signing Key <flathub@flathub.org>, rsa4096, created 2017-06-16,
/// expires 2027-06-14 (an expiry extension keeps this fingerprint). Checked on
/// Friday 13 November 2026 against /var/lib/flatpak/repo/flathub.trustedkeys.gpg
/// and https://dl.flathub.org/repo/flathub.gpg — identical.
const FLATHUB_FINGERPRINT: &str = "6E5C05D979C76DAF93C081354184DD4D907A7CAE";
const FLATHUB_REMOTE: &str = "flathub";
const FLATHUB_URL: &str = "https://dl.flathub.org/repo/";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RuntimeRef {
    pub id: String,
    pub arch: String,
    pub branch: String,
}

#[derive(Debug, Serialize)]
pub struct SourceStatus {
    /// "trusted" | "disabled" | "missing" | "untrusted"
    pub state: String,
    pub url: String,
    /// true when trusted but the URL is not the usual Flathub URL
    pub url_changed: bool,
    pub message: String,
}

#[derive(Debug, Serialize)]
pub struct BundleInfo {
    pub app_id: String,
    pub runtime: Option<RuntimeRef>,
    pub runtime_installed: bool,
    pub flathub_page: Option<String>,
    pub source: SourceStatus,
}

/// The Flathub build of the bundle's app, when there is one.
#[derive(Debug, Serialize)]
pub struct FlathubBuild {
    pub runtime: Option<RuntimeRef>,
    pub runtime_eol: bool,
}

/// End-of-life advice for a bundle's runtime. Advice only — never grants an install.
#[derive(Debug, Serialize)]
pub struct RuntimeAdvice {
    /// false when no flathub remote could be read and no installed copy says
    pub checked: bool,
    pub eol: bool,
    /// flatpak's own end-of-life warning, line by line
    pub warning: Vec<String>,
    /// newest current branch in the same series, if newer than the bundle's
    pub newest_in_series: Option<String>,
    /// newest current branch overall, if newer than the bundle's
    pub newest: Option<String>,
    /// None when the app is not on Flathub (or Flathub could not be read)
    pub flathub_app: Option<FlathubBuild>,
    pub app_on_flathub_checked: bool,
}

// ── Pure helpers (unit-tested) ────────────────────────────────────────────────

/// Numeric sort key for a runtime branch: "5.15-24.08" → [5, 15, 24, 8].
/// None for branches that are not version numbers ("stable", "master", "beta").
fn branch_key(branch: &str) -> Option<Vec<u64>> {
    if !branch.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let key: Vec<u64> = branch
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .map(|s| s.parse().ok())
        .collect::<Option<_>>()?;
    (!key.is_empty()).then_some(key)
}

fn cmp_branch(a: &str, b: &str) -> Ordering {
    branch_key(a).cmp(&branch_key(b))
}

/// Series of a branch: the part before '-' when there is one ("5.15-24.08" →
/// "5.15"), otherwise the major number ("6.9" → "6", "24.08" → "24").
fn branch_series(branch: &str) -> &str {
    match branch.split_once('-') {
        Some((s, _)) => s,
        None => branch.split('.').next().unwrap_or(branch),
    }
}

/// From the current (not end-of-life) branches of a runtime, the newest in the
/// bundle branch's series and the newest overall — each only if newer than it.
fn newer_branches(current: &[String], branch: &str) -> (Option<String>, Option<String>) {
    let newer = |b: &&String| branch_key(b).is_some() && cmp_branch(b, branch) == Ordering::Greater;
    let series = branch_series(branch);
    let in_series = current
        .iter()
        .filter(newer)
        .filter(|b| branch_series(b) == series)
        .max_by(|a, b| cmp_branch(a, b))
        .cloned();
    let newest = current
        .iter()
        .filter(newer)
        .max_by(|a, b| cmp_branch(a, b))
        .cloned();
    (in_series, newest)
}

/// flatpak's end-of-life warning, in flatpak 1.14's wording:
///   Info: runtime <id> branch <b> is end-of-life, with reason:
///      <reason>
///   Info: runtime <id> branch <b> is end-of-life, in favor of <id2> branch <b2>
///   Info: applications using this runtime:
///      <app id>
fn eol_warning(
    r: &RuntimeRef,
    reason: Option<&str>,
    rebase: Option<&str>,
    app_id: &str,
) -> Vec<String> {
    let mut lines = Vec::new();
    match rebase.filter(|s| !s.is_empty()) {
        Some(rb) => {
            // A rebase is a ref ("runtime/<id>/<arch>/<branch>") or a bare ID.
            let parts: Vec<&str> = rb.split('/').collect();
            let target = match parts.as_slice() {
                [_, id, _, b] => format!("{id} branch {b}"),
                _ => format!("{rb} branch {}", r.branch),
            };
            lines.push(format!(
                "Info: runtime {} branch {} is end-of-life, in favor of {target}",
                r.id, r.branch
            ));
        }
        None => {
            lines.push(format!(
                "Info: runtime {} branch {} is end-of-life, with reason:",
                r.id, r.branch
            ));
            lines.push(format!("   {}", reason.unwrap_or("").trim()));
        }
    }
    if !app_id.is_empty() {
        lines.push("Info: applications using this runtime:".to_string());
        lines.push(format!("   {app_id}"));
    }
    lines
}

/// Reads `runtime=<id>/<arch>/<branch>` from the [Application] group of bundle
/// metadata. sdk= and base= are build-time only and ignored.
fn parse_runtime(metadata: &str) -> Option<RuntimeRef> {
    let kf = parse_keyfile(metadata);
    let value = kf.get("Application")?.get("runtime")?;
    let mut parts = value.split('/');
    let (id, arch, branch) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || id.is_empty() || arch.is_empty() || branch.is_empty() {
        return None;
    }
    Some(RuntimeRef {
        id: id.to_string(),
        arch: arch.to_string(),
        branch: branch.to_string(),
    })
}

/// Primary-key fingerprints from `gpg --with-colons` output: the `fpr` record that
/// follows each `pub` record (subkey fingerprints are skipped).
fn primary_fingerprints(colons: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut after_pub = false;
    for line in colons.lines() {
        let fields: Vec<&str> = line.split(':').collect();
        match fields.first().copied() {
            Some("pub") => after_pub = true,
            Some("sub") => after_pub = false,
            Some("fpr") if after_pub => {
                if let Some(fp) = fields.get(9) {
                    out.push(fp.to_uppercase());
                }
                after_pub = false;
            }
            _ => {}
        }
    }
    out
}

/// Trusted only if the keyring holds exactly one primary key and it is Flathub's.
/// An extra key alongside Flathub's would let a second signer in, so it fails.
fn keyring_is_flathub(colons: &str) -> bool {
    primary_fingerprints(colons) == [FLATHUB_FINGERPRINT]
}

// ── System checks ─────────────────────────────────────────────────────────────

/// Runs gpg on a keyring file with a throwaway home folder (gpg writes files
/// into its home), then removes that folder.
fn keyring_colons(keyring: &Path) -> Result<String> {
    let home = std::env::temp_dir().join(format!(
        "manajflat-gpg-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir(&home).map_err(|e| AppError::Io(e.to_string()))?;
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&home, std::fs::Permissions::from_mode(0o700));
    }
    let output = Command::new("gpg")
        .arg("--homedir")
        .arg(&home)
        .args([
            "--no-options",
            "--batch",
            "--show-keys",
            "--with-colons",
            "--",
        ])
        .arg(keyring)
        .output();
    let _ = std::fs::remove_dir_all(&home);
    let output = output.map_err(|e| AppError::Io(format!("gpg not available: {e}")))?;
    if !output.status.success() {
        return Err(AppError::Io(
            String::from_utf8_lossy(&output.stderr).to_string(),
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

fn source_status(state: &str, url: &str, url_changed: bool, message: &str) -> SourceStatus {
    SourceStatus {
        state: state.to_string(),
        url: url.to_string(),
        url_changed,
        message: message.to_string(),
    }
}

/// Checks the system "flathub" remote against the trust rules above.
fn check_flathub_source(installation: &Installation) -> SourceStatus {
    let cancel = libflatpak::gio::Cancellable::NONE;
    let Ok(remote) = installation.remote_by_name(FLATHUB_REMOTE, cancel) else {
        return source_status(
            "missing",
            "",
            false,
            "There is no system flathub remote. Add Flathub on the Remotes page.",
        );
    };
    let url = remote.url().map(|s| s.to_string()).unwrap_or_default();
    if remote.is_disabled() {
        return source_status(
            "disabled",
            &url,
            false,
            "The system flathub remote is disabled. Enable it on the Remotes page.",
        );
    }
    if !remote.is_gpg_verify() {
        return source_status(
            "untrusted",
            &url,
            false,
            "The flathub remote has signature checking turned off — not the official Flathub source.",
        );
    }
    let keyring = installation.path().and_then(|f| f.path()).map(|p| {
        p.join("repo")
            .join(format!("{FLATHUB_REMOTE}.trustedkeys.gpg"))
    });
    let trusted = keyring
        .filter(|k| k.is_file())
        .and_then(|k| keyring_colons(&k).ok())
        .map(|c| keyring_is_flathub(&c))
        .unwrap_or(false);
    if !trusted {
        return source_status(
            "untrusted",
            &url,
            false,
            "The flathub remote's signing key is not Flathub's — not the official Flathub source.",
        );
    }
    let url_changed = url != FLATHUB_URL;
    let message = if url_changed {
        format!("Flathub source URL: {url} — verified by Flathub's signing key.")
    } else {
        "Flathub — verified by Flathub's signing key.".to_string()
    };
    source_status("trusted", &url, url_changed, &message)
}

fn check_bundle_path(path: &str) -> Result<()> {
    let p = Path::new(path);
    if !p.is_absolute() || !path.ends_with(".flatpak") || !p.is_file() {
        return Err(AppError::Io(format!("Not a .flatpak bundle file: {path}")));
    }
    Ok(())
}

// ── Commands ──────────────────────────────────────────────────────────────────

/// Reads a bundle's required runtime and reports whether it is installed in the
/// system installation, plus the trust state of the system flathub remote.
/// Read-only — no elevation.
#[command]
pub async fn inspect_bundle(path: String) -> Result<BundleInfo> {
    tauri::async_runtime::spawn_blocking(move || {
        check_bundle_path(&path)?;
        let cancel = libflatpak::gio::Cancellable::NONE;
        let file = libflatpak::gio::File::for_path(&path);
        let bundle = BundleRef::new(&file).map_err(|e| AppError::Flatpak(e.to_string()))?;
        let app_id = bundle.name().map(|s| s.to_string()).unwrap_or_default();
        let runtime = bundle
            .metadata()
            .and_then(|b| String::from_utf8(b.to_vec()).ok())
            .and_then(|m| parse_runtime(&m))
            // Only well-formed values are reported or used.
            .filter(|r| {
                validate::app_id(&r.id).is_ok()
                    && validate::token(&r.arch).is_ok()
                    && validate::token(&r.branch).is_ok()
            });

        let installation =
            Installation::new_system(cancel).map_err(|e| AppError::Flatpak(e.to_string()))?;
        // A system-wide app can only use a system-wide runtime.
        let runtime_installed = runtime.as_ref().is_some_and(|r| {
            installation
                .installed_ref(
                    RefKind::Runtime,
                    &r.id,
                    Some(&r.arch),
                    Some(&r.branch),
                    cancel,
                )
                .is_ok()
        });

        Ok(BundleInfo {
            app_id,
            flathub_page: runtime
                .as_ref()
                .map(|r| format!("https://flathub.org/apps/{}", r.id)),
            runtime,
            runtime_installed,
            source: check_flathub_source(&installation),
        })
    })
    .await
    .map_err(|e| AppError::Unknown(e.to_string()))?
}

/// Installs a runtime from the system flathub remote via pkexec — polkit dialog.
/// The remote name and the "runtime/" ref prefix are fixed here; the trust check
/// is repeated at install time and never taken from the frontend.
#[command]
pub async fn install_runtime(id: String, arch: String, branch: String) -> Result<()> {
    tauri::async_runtime::spawn_blocking(move || {
        validate::app_id(&id)?;
        validate::token(&arch)?;
        validate::token(&branch)?;
        let host_arch = libflatpak::default_arch().map(|s| s.to_string());
        if host_arch.as_deref() != Some(arch.as_str()) {
            return Err(AppError::Flatpak(format!(
                "Runtime architecture {arch} does not match this system"
            )));
        }

        let installation = Installation::new_system(libflatpak::gio::Cancellable::NONE)
            .map_err(|e| AppError::Flatpak(e.to_string()))?;
        let source = check_flathub_source(&installation);
        if source.state != "trusted" {
            return Err(AppError::Flatpak(source.message));
        }

        let ref_str = format!("runtime/{id}/{arch}/{branch}");
        // "--" ends option parsing — remote and ref can never be read as flags.
        let output = Command::new("pkexec")
            .args([
                "flatpak",
                "install",
                "--system",
                "-y",
                "--",
                FLATHUB_REMOTE,
                &ref_str,
            ])
            .output()
            .map_err(|e| AppError::Io(e.to_string()))?;
        if !output.status.success() {
            return Err(AppError::Flatpak(
                String::from_utf8_lossy(&output.stderr).to_string(),
            ));
        }
        Ok(())
    })
    .await
    .map_err(|e| AppError::Unknown(e.to_string()))?
}

/// The installation whose flathub remote can be read for advice: the system one
/// if its flathub is enabled, otherwise the user one. Read-only use.
fn advice_installation() -> Option<Installation> {
    let cancel = libflatpak::gio::Cancellable::NONE;
    [
        Installation::new_system(cancel),
        Installation::new_user(cancel),
    ]
    .into_iter()
    .flatten()
    .find(|inst| {
        inst.remote_by_name(FLATHUB_REMOTE, cancel)
            .is_ok_and(|r| !r.is_disabled())
    })
}

fn eol_text(r: &RemoteRef) -> (Option<String>, Option<String>) {
    (
        r.eol().map(|s| s.to_string()),
        r.eol_rebase().map(|s| s.to_string()),
    )
}

/// End-of-life advice for a bundle's runtime: flatpak's warning, newer branches,
/// and whether the app has a Flathub build. Reads Flathub metadata only — no
/// elevation, nothing installed. Called after inspect_bundle so the card shows
/// at once and the advice follows.
#[command]
pub async fn runtime_advice(
    app_id: String,
    id: String,
    arch: String,
    branch: String,
) -> Result<RuntimeAdvice> {
    tauri::async_runtime::spawn_blocking(move || {
        validate::app_id(&id)?;
        validate::token(&arch)?;
        validate::token(&branch)?;
        let app_ok = validate::app_id(&app_id).is_ok();
        let cancel = libflatpak::gio::Cancellable::NONE;
        let rt = RuntimeRef {
            id: id.clone(),
            arch: arch.clone(),
            branch: branch.clone(),
        };

        let mut advice = RuntimeAdvice {
            checked: false,
            eol: false,
            warning: Vec::new(),
            newest_in_series: None,
            newest: None,
            flathub_app: None,
            app_on_flathub_checked: false,
        };

        let refs = advice_installation().and_then(|inst| {
            inst.list_remote_refs_sync(FLATHUB_REMOTE, cancel)
                .ok()
                .map(|refs| (inst, refs))
        });

        let (mut reason, mut rebase) = (None, None);
        if let Some((inst, refs)) = &refs {
            advice.checked = true;
            let same_runtime: Vec<&RemoteRef> = refs
                .iter()
                .filter(|r| {
                    r.kind() == RefKind::Runtime
                        && r.name().as_deref() == Some(id.as_str())
                        && r.arch().as_deref() == Some(arch.as_str())
                })
                .collect();
            if let Some(this) = same_runtime
                .iter()
                .find(|r| r.branch().as_deref() == Some(branch.as_str()))
            {
                (reason, rebase) = eol_text(this);
            }
            let current: Vec<String> = same_runtime
                .iter()
                .filter(|r| r.eol().is_none() && r.eol_rebase().is_none())
                .filter_map(|r| r.branch().map(|b| b.to_string()))
                .collect();
            (advice.newest_in_series, advice.newest) = newer_branches(&current, &branch);

            if app_ok {
                advice.app_on_flathub_checked = true;
                advice.flathub_app = inst
                    .fetch_remote_ref_sync(
                        FLATHUB_REMOTE,
                        RefKind::App,
                        &app_id,
                        Some(&arch),
                        Some("stable"),
                        cancel,
                    )
                    .ok()
                    .map(|app| {
                        let runtime = app
                            .metadata()
                            .and_then(|b| String::from_utf8(b.to_vec()).ok())
                            .and_then(|m| parse_runtime(&m));
                        let runtime_eol = runtime.as_ref().is_some_and(|ar| {
                            refs.iter().any(|r| {
                                r.kind() == RefKind::Runtime
                                    && r.name().as_deref() == Some(ar.id.as_str())
                                    && r.arch().as_deref() == Some(ar.arch.as_str())
                                    && r.branch().as_deref() == Some(ar.branch.as_str())
                                    && (r.eol().is_some() || r.eol_rebase().is_some())
                            })
                        });
                        FlathubBuild {
                            runtime,
                            runtime_eol,
                        }
                    });
            }
        } else if let Ok(installed) = Installation::new_system(cancel).and_then(|inst| {
            inst.installed_ref(RefKind::Runtime, &id, Some(&arch), Some(&branch), cancel)
        }) {
            // No flathub reachable — an installed copy still carries its EOL mark.
            advice.checked = true;
            reason = installed.eol().map(|s| s.to_string());
            rebase = installed.eol_rebase().map(|s| s.to_string());
        }

        if reason.is_some() || rebase.is_some() {
            advice.eol = true;
            let shown_app = if app_ok { app_id.as_str() } else { "" };
            advice.warning = eol_warning(&rt, reason.as_deref(), rebase.as_deref(), shown_app);
        }
        Ok(advice)
    })
    .await
    .map_err(|e| AppError::Unknown(e.to_string()))?
}

/// Opens the Flathub page for a runtime in the default browser.
/// The URL is built here from a validated ID — nothing from the bundle or the
/// page goes into it.
#[command]
pub async fn open_flathub_page(id: String) -> Result<()> {
    validate::app_id(&id)?;
    let url = format!("https://flathub.org/apps/{id}");
    Command::new("xdg-open")
        .arg(&url)
        .spawn()
        .map_err(|e| AppError::Io(e.to_string()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Real [Application] group read from CosmicScout-1.1.0-x86_64.flatpak.
    const COSMICSCOUT: &str = "[Application]\nname=org.cosmicscout.app\n\
        runtime=org.kde.Platform/x86_64/6.11\nsdk=org.kde.Sdk/x86_64/6.11\n\
        base=app/com.riverbankcomputing.PyQt.BaseApp/x86_64/6.11\n\
        command=cosmicscout.sh\n\n[Context]\nshared=network;ipc;\n";

    #[test]
    fn reads_runtime_not_sdk_or_base() {
        let r = parse_runtime(COSMICSCOUT).unwrap();
        assert_eq!(
            r,
            RuntimeRef {
                id: "org.kde.Platform".into(),
                arch: "x86_64".into(),
                branch: "6.11".into()
            }
        );
    }

    #[test]
    fn branch_with_dash_and_dot() {
        let r =
            parse_runtime("[Application]\nruntime=org.kde.Platform/x86_64/5.15-24.08\n").unwrap();
        assert_eq!(r.branch, "5.15-24.08");
    }

    #[test]
    fn rejects_malformed_runtime() {
        assert!(parse_runtime("[Application]\nname=x\n").is_none());
        assert!(parse_runtime("[Application]\nruntime=org.kde.Platform\n").is_none());
        assert!(parse_runtime("[Application]\nruntime=a/b/c/d\n").is_none());
        assert!(parse_runtime("[Context]\nruntime=a/b/c\n").is_none());
    }

    // Real `gpg --show-keys --with-colons` output for flathub.trustedkeys.gpg.
    const FLATHUB_COLONS: &str =
        "pub:-:4096:1:4184DD4D907A7CAE:1497619136:1812979136::-:::scSC::::::23::0:\n\
        fpr:::::::::6E5C05D979C76DAF93C081354184DD4D907A7CAE:\n\
        sub:-:4096:1:562702E9E3ED7EE8:1497619180:1812979180:::::s::::::23:\n\
        fpr:::::::::54A6CDDD8919FB204200D8AC562702E9E3ED7EE8:\n";

    #[test]
    fn flathub_keyring_is_trusted() {
        assert_eq!(
            primary_fingerprints(FLATHUB_COLONS),
            vec![FLATHUB_FINGERPRINT.to_string()]
        );
        assert!(keyring_is_flathub(FLATHUB_COLONS));
    }

    #[test]
    fn other_or_extra_keys_are_not_trusted() {
        let other = "pub:-:4096:1:AAAA:1:2::-:::scSC:\nfpr:::::::::0123456789ABCDEF0123456789ABCDEF01234567:\n";
        assert!(!keyring_is_flathub(other));
        let both = format!("{FLATHUB_COLONS}{other}");
        assert!(!keyring_is_flathub(&both));
        assert!(!keyring_is_flathub(""));
    }

    fn kde() -> RuntimeRef {
        RuntimeRef {
            id: "org.kde.Platform".into(),
            arch: "x86_64".into(),
            branch: "5.15-24.08".into(),
        }
    }

    #[test]
    fn branches_sort_as_versions() {
        assert_eq!(cmp_branch("6.10", "6.9"), Ordering::Greater);
        assert_eq!(cmp_branch("5.15-25.08", "5.15-24.08"), Ordering::Greater);
        assert_eq!(cmp_branch("6.2", "5.15-25.08"), Ordering::Greater);
        assert!(branch_key("stable").is_none());
    }

    #[test]
    fn series_of_branch() {
        assert_eq!(branch_series("5.15-24.08"), "5.15");
        assert_eq!(branch_series("6.9"), "6");
        assert_eq!(branch_series("24.08"), "24");
    }

    // Current org.kde.Platform x86_64 branches on Flathub, Friday 13 November 2026.
    fn kde_current() -> Vec<String> {
        ["5.15-25.08", "6.10", "6.11"].map(String::from).to_vec()
    }

    #[test]
    fn newer_for_eol_qt5_runtime() {
        let (series, newest) = newer_branches(&kde_current(), "5.15-24.08");
        assert_eq!(series.as_deref(), Some("5.15-25.08"));
        assert_eq!(newest.as_deref(), Some("6.11"));
    }

    #[test]
    fn newer_for_eol_qt6_runtime() {
        let (series, newest) = newer_branches(&kde_current(), "6.9");
        assert_eq!(series.as_deref(), Some("6.11"));
        assert_eq!(newest.as_deref(), Some("6.11"));
    }

    #[test]
    fn nothing_newer_for_newest() {
        assert_eq!(newer_branches(&kde_current(), "6.11"), (None, None));
    }

    #[test]
    fn eol_warning_with_reason_matches_flatpak() {
        let w = eol_warning(
            &kde(),
            Some(
                "We strongly recommend moving to the latest stable version of the Platform and SDK",
            ),
            None,
            "org.cosmicscout.app",
        );
        assert_eq!(
            w,
            vec![
                "Info: runtime org.kde.Platform branch 5.15-24.08 is end-of-life, with reason:",
                "   We strongly recommend moving to the latest stable version of the Platform and SDK",
                "Info: applications using this runtime:",
                "   org.cosmicscout.app",
            ]
        );
    }

    #[test]
    fn eol_warning_with_rebase_matches_flatpak() {
        let w = eol_warning(
            &kde(),
            None,
            Some("runtime/org.kde.Platform/x86_64/5.15-25.08"),
            "",
        );
        assert_eq!(
            w,
            vec!["Info: runtime org.kde.Platform branch 5.15-24.08 is end-of-life, in favor of org.kde.Platform branch 5.15-25.08"]
        );
    }

    #[test]
    fn bundle_path_must_be_absolute_flatpak_file() {
        assert!(check_bundle_path("relative.flatpak").is_err());
        assert!(check_bundle_path("/etc/passwd").is_err());
        assert!(check_bundle_path("/nonexistent/x.flatpak").is_err());
    }
}
