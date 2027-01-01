// The webview can confirm a version and digest, never supply a URL, file or command.
use reqwest::{Client, StatusCode};
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tokio::{io::AsyncWriteExt, process::Command, sync::Mutex};

const LATEST: &str = "https://api.github.com/repos/prideofszeged/flareup/releases/latest";
const DOWNLOADS: &str = "https://github.com/prideofszeged/flareup/releases/download";
const MAX_BYTES: u64 = 512 * 1024 * 1024;
static UPDATED: AtomicBool = AtomicBool::new(false);
static INSTALL: Mutex<()> = Mutex::const_new(());

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    prerelease: bool,
    draft: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    digest: Option<String>,
}

#[derive(Serialize, Debug)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum Check {
    Unpublished,
    Current,
    Available {
        version: String,
        digest: String,
        size: u64,
    },
}

fn package(version: &str) -> String {
    format!("flareup_{version}_amd64.deb")
}

fn select(release: Release, current: &str) -> Result<Check, String> {
    let version = Version::parse(
        release
            .tag_name
            .strip_prefix('v')
            .ok_or("Expected a v-prefixed release tag.")?,
    )
    .map_err(|_| "Invalid GitHub release version.")?;
    if release.draft || release.prerelease || !version.pre.is_empty() || !version.build.is_empty() {
        return Err("Expected a stable FlareUp release.".into());
    }
    if version <= Version::parse(current).map_err(|_| "Invalid installed version.")? {
        return Ok(Check::Current);
    }
    let version = version.to_string();
    let name = package(&version);
    let asset = release
        .assets
        .into_iter()
        .find(|a| a.name == name)
        .ok_or("The latest release has no Ubuntu amd64 package.")?;
    let digest = asset
        .digest
        .as_deref()
        .and_then(|s| s.strip_prefix("sha256:"))
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("GitHub did not provide a valid package checksum.")?;
    if !(1..=MAX_BYTES).contains(&asset.size) {
        return Err("Unexpected package size.".into());
    }
    Ok(Check::Available {
        version,
        digest: digest.to_ascii_lowercase(),
        size: asset.size,
    })
}

fn client() -> Result<Client, String> {
    Client::builder()
        .user_agent(concat!("FlareUp/", env!("CARGO_PKG_VERSION")))
        .https_only(true)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn check_github_release() -> Result<Check, String> {
    let response = client()?
        .get(LATEST)
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|_| "Could not reach GitHub. Check your connection and try again.")?;
    match response.status() {
        StatusCode::NOT_FOUND => return Ok(Check::Unpublished),
        StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS => {
            return Err("GitHub refused the request. Try again later.".into())
        }
        StatusCode::OK => (),
        status => return Err(format!("GitHub returned {status}.")),
    }
    let release = response
        .json()
        .await
        .map_err(|_| "Invalid GitHub release details.")?;
    select(release, env!("CARGO_PKG_VERSION"))
}

fn verify(size: u64, expected: u64, hash: Sha256, digest: &str) -> Result<(), String> {
    if size != expected || format!("{:x}", hash.finalize()) != digest {
        return Err("Package verification failed. Nothing was installed.".into());
    }
    Ok(())
}

async fn validate_deb(path: &Path, version: &str) -> Result<(), String> {
    for (field, expected) in [
        ("Package", "flareup"),
        ("Version", version),
        ("Architecture", "amd64"),
    ] {
        let result = Command::new("/usr/bin/dpkg-deb")
            .arg("-f")
            .arg(path)
            .arg(field)
            .output()
            .await
            .map_err(|_| "Could not run dpkg-deb.")?;
        if !result.status.success() || String::from_utf8_lossy(&result.stdout).trim() != expected {
            return Err(format!("Invalid package {field}. Nothing was installed."));
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn install_github_release(version: String, digest: String) -> Result<(), String> {
    let _guard = INSTALL
        .try_lock()
        .map_err(|_| "An update is already running.")?;
    if !cfg!(all(target_os = "linux", target_arch = "x86_64"))
        || std::env::current_exe().ok().as_deref() != Some(Path::new("/usr/bin/flareup"))
    {
        return Err("In-app installation requires the Ubuntu amd64 package of FlareUp.".into());
    }
    let size = match check_github_release().await? {
        Check::Available {
            version: v,
            digest: d,
            size,
        } if v == version && d == digest => size,
        _ => return Err("The release changed. Check for updates again.".into()),
    };
    let dir = tempfile::Builder::new()
        .prefix("flareup-update-")
        .tempdir_in("/tmp")
        .map_err(|_| "Cannot create a temporary update directory.")?;
    let name = package(&version);
    let path = dir.path().join(&name);
    let mut response = client()?
        .get(format!("{DOWNLOADS}/v{version}/{name}"))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|_| "Could not download the Ubuntu package.")?;
    let mut file = tokio::fs::File::create_new(&path)
        .await
        .map_err(|_| "Cannot save the package.")?;
    let mut hash = Sha256::new();
    let mut received = 0;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Download interrupted.")?
    {
        received += chunk.len() as u64;
        if received > size {
            return Err("Download exceeded the expected size.".into());
        }
        hash.update(&chunk);
        file.write_all(&chunk)
            .await
            .map_err(|_| "Cannot save the update. Check free disk space.")?;
    }
    file.flush()
        .await
        .map_err(|_| "Failed to write the package.")?;
    drop(file);
    verify(received, size, hash, &digest)?;
    validate_deb(&path, &version).await?;
    let status = Command::new("/usr/bin/pkexec")
        .args(["/usr/bin/apt-get", "install", "--no-remove", "-y"])
        .arg(&path)
        .current_dir("/")
        .status()
        .await
        .map_err(|_| "Could not start the Ubuntu installer. Check that pkexec is available.")?;
    match status.code() {
        Some(0) => {
            UPDATED.store(true, Ordering::Release);
            Ok(())
        }
        Some(126 | 127) => Err("Installation cancelled or authorization denied.".into()),
        _ => Err(
            "Ubuntu could not install the package. Close other package managers and try again."
                .into(),
        ),
    }
}

#[tauri::command]
pub fn restart_after_update(app: tauri::AppHandle) -> Result<(), String> {
    if !UPDATED.load(Ordering::Acquire) {
        return Err("Install an update before restarting.".into());
    }
    app.request_restart();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Release {
        Release {
            tag_name: "v1.10.0".into(),
            draft: false,
            prerelease: false,
            assets: vec![Asset {
                name: "flareup_1.10.0_amd64.deb".into(),
                size: 123,
                digest: Some(format!("sha256:{}", "a".repeat(64))),
            }],
        }
    }
    #[test]
    fn stable_versions_only() {
        assert!(matches!(
            select(fixture(), "1.9.9"),
            Ok(Check::Available { .. })
        ));
        for v in ["1.10.0", "2.0.0"] {
            assert!(matches!(select(fixture(), v), Ok(Check::Current)))
        }
        for tag in [
            "nightly",
            "v1.10.0-beta",
            "v1.10.0+preview",
            "v1.10.0/other",
        ] {
            let mut r = fixture();
            r.tag_name = tag.into();
            assert!(select(r, "1.0.0").is_err());
        }
        let mut r = fixture();
        r.prerelease = true;
        assert!(select(r, "1.0.0").is_err());
        let mut r = fixture();
        r.draft = true;
        assert!(select(r, "1.0.0").is_err());
    }
    #[test]
    fn exact_package_and_digest_required() {
        let mut r = fixture();
        r.assets[0].name = "flareup_1.10.0_arm64.deb".into();
        assert!(select(r, "1.0.0").is_err());
        for digest in [
            None,
            Some("sha256:abc".into()),
            Some(format!("sha256:{}", "g".repeat(64))),
        ] {
            let mut r = fixture();
            r.assets[0].digest = digest;
            assert!(select(r, "1.0.0").is_err());
        }
        let mut r = fixture();
        r.assets[0].size = MAX_BYTES + 1;
        assert!(select(r, "1.0.0").is_err());
    }
    #[test]
    fn truncated_or_modified_download_is_rejected() {
        let hash = Sha256::new().chain_update(b"package");
        let digest = format!("{:x}", hash.clone().finalize());
        assert!(verify(7, 7, hash.clone(), &digest).is_ok());
        assert!(verify(7, 8, hash, &digest).is_err());
        assert!(verify(7, 7, Sha256::new().chain_update(b"changed"), &digest).is_err());
    }
    #[tokio::test]
    async fn inspect_real_deb_without_installing() {
        let root = tempfile::tempdir().unwrap();
        let pkg = root.path().join("fixture");
        std::fs::create_dir_all(pkg.join("DEBIAN")).unwrap();
        std::fs::write(pkg.join("DEBIAN/control"),"Package: flareup\nVersion: 1.10.0\nArchitecture: amd64\nMaintainer: Test <test@example.org>\nDescription: Fixture\n").unwrap();
        let deb = root.path().join("fixture.deb");
        assert!(Command::new("dpkg-deb")
            .arg("--build")
            .arg(pkg)
            .arg(&deb)
            .status()
            .await
            .unwrap()
            .success());
        assert!(validate_deb(&deb, "1.10.0").await.is_ok());
        assert!(validate_deb(&deb, "1.11.0").await.is_err());
    }
}
