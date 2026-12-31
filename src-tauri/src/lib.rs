mod piserver_cmd;

use flash_core::{catalog, checksum, devices, direct, signature};
use futures_util::StreamExt;
use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

#[derive(Clone, Serialize)]
struct Progress { phase: String, done: u64, total: u64 }

fn err<E: std::fmt::Display>(e: E) -> String { e.to_string() }

#[tauri::command]
fn list_distros() -> Result<Vec<catalog::Distro>, String> { catalog::load_catalog().map_err(err) }

#[tauri::command]
async fn list_devices() -> Result<Vec<devices::UsbDevice>, String> {
    let out = tokio::process::Command::new("lsblk").args(devices::LSBLK_ARGS).output().await.map_err(err)?;
    devices::parse_and_filter(&String::from_utf8_lossy(&out.stdout)).map_err(err)
}

/// Direct-install mode: the GRUB loopback entry for a downloaded ISO (shown to the user, never written by the app).
#[tauri::command]
fn direct_entry(id: String, iso_path: String) -> Result<String, String> {
    let d = catalog::load_catalog().map_err(err)?.into_iter().find(|d| d.id == id).ok_or("unknown distro")?;
    direct::grub_entry(&d.id, &format!("{} {}", d.name, d.version), &iso_path)
        .ok_or_else(|| "Direct install is not available for this image (or its path has unusual characters); use USB or SD.".into())
}

#[derive(Serialize)]
struct DownloadResult { path: String, sha256: String, verified: bool, gpg: String }

#[tauri::command]
async fn download_iso(app: AppHandle, id: String) -> Result<DownloadResult, String> {
    let d = catalog::load_catalog().map_err(err)?.into_iter().find(|d| d.id == id).ok_or("unknown distro")?;
    let dir = dirs::download_dir().unwrap_or(std::env::temp_dir()).join("victorious-flash");
    tokio::fs::create_dir_all(&dir).await.map_err(err)?;
    let path = dir.join(&d.iso_filename);

    let client = reqwest::Client::builder().user_agent("victorious-flash/0.1").build().map_err(err)?;
    let resp = client.get(&d.iso_url).send().await.map_err(err)?.error_for_status().map_err(err)?;
    let total = resp.content_length().unwrap_or(0);
    let mut file = tokio::fs::File::create(&path).await.map_err(err)?;
    let mut stream = resp.bytes_stream();
    let mut done = 0u64; let mut last = 0u64;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(err)?;
        file.write_all(&chunk).await.map_err(err)?;
        done += chunk.len() as u64;
        if done - last > 4 << 20 || done == total { last = done;
            let _ = app.emit("progress", Progress { phase: "download".into(), done, total }); }
    }
    file.flush().await.map_err(err)?;

    let p2 = path.clone(); let app2 = app.clone();
    let actual = tokio::task::spawn_blocking(move || {
        checksum::sha256_reader(std::fs::File::open(&p2)?, |n| { if n % (64 << 20) == 0 {
            let _ = app2.emit("progress", Progress { phase: "hash".into(), done: n, total }); } })
    }).await.map_err(err)?.map_err(err)?;

    // Any failure from here on deletes the download, so an unverified image is never offered for writing.
    match verify_download(&app, &client, &d, &path, &actual).await {
        Ok(gpg) => Ok(DownloadResult { path: path.to_string_lossy().into(), sha256: actual, verified: true, gpg }),
        Err(e) => { let _ = tokio::fs::remove_file(&path).await; Err(format!("{e} The download was deleted.")) }
    }
}

async fn fetch(client: &reqwest::Client, url: &str) -> Result<Vec<u8>, String> {
    let r = client.get(url).send().await.map_err(err)?.error_for_status().map_err(err)?;
    Ok(r.bytes().await.map_err(err)?.to_vec())
}

/// Vendor signature first (so the checksum file is trusted only once it is signed), then the SHA-256.
async fn verify_download(app: &AppHandle, client: &reqwest::Client, d: &catalog::Distro, path: &std::path::Path, actual: &str) -> Result<String, String> {
    let sums = if d.sha256.is_none() || (d.signature_target == catalog::SignatureTarget::ChecksumFile && d.signature_policy() == catalog::SignaturePolicy::Required) {
        Some(fetch(client, &d.checksum_url).await?)
    } else { None };
    let sig = match (&d.signature_url, d.signature_policy()) {
        (Some(u), catalog::SignaturePolicy::Required) => Some(fetch(client, u).await.map_err(|e| format!("Could not download the vendor signature: {e}."))?),
        _ => None,
    };
    let _ = app.emit("progress", Progress { phase: "signature".into(), done: 0, total: 0 });
    let outcome = match d.signature_target {
        catalog::SignatureTarget::ChecksumFile => signature::verify_entry(d, sig.as_deref(), sums.as_deref()),
        catalog::SignatureTarget::Image => {
            let (d2, p2) = (d.clone(), path.to_path_buf());
            tokio::task::spawn_blocking(move || {
                let f = std::fs::File::open(&p2).map_err(|e| signature::SignatureError::BadSignature(e.to_string()))?;
                signature::verify_entry(&d2, sig.as_deref(), Some(std::io::BufReader::new(f)))
            }).await.map_err(err)?
        }
    }.map_err(|e| format!("Signature check FAILED: {e}."))?;

    match &d.sha256 {
        Some(pinned) if pinned.eq_ignore_ascii_case(actual) => {}
        Some(pinned) => return Err(format!("Checksum FAILED: expected {pinned}, got {actual}.")),
        None => {
            let text = String::from_utf8_lossy(sums.as_deref().unwrap_or_default()).into_owned();
            checksum::verify(actual, &text, &d.iso_filename).map_err(|e| format!("Checksum FAILED: {e}."))?;
        }
    }
    Ok(outcome.describe())
}

#[tauri::command]
async fn flash(app: AppHandle, iso: String, device: String, typed_confirmation: String, sha256: String, boot_files: Option<String>) -> Result<String, String> {
    let devs = list_devices().await?;
    let target = devs.iter().find(|d| d.path == device).ok_or("device is not an eligible removable disk")?;
    if !devices::confirmation_matches(target, &typed_confirmation) { return Err("confirmation text does not match device name".into()) }
    let helper = std::env::var("VFLASH_HELPER").unwrap_or_else(|_| "/usr/lib/victorious-flash/victorious-flash-helper".into());
    let mut cmd = tokio::process::Command::new("pkexec");
    cmd.arg(helper).args(["write", &iso, &device, &sha256]);
    if let Some(dir) = &boot_files { cmd.args(["--boot-files", dir]); }
    let mut child = cmd
        .stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().map_err(err)?;
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut result = String::new();
    while let Ok(Some(l)) = lines.next_line().await {
        let p: Vec<&str> = l.split_whitespace().collect();
        if p.len() == 4 && p[0] == "PROGRESS" {
            let _ = app.emit("progress", Progress { phase: p[1].into(), done: p[2].parse().unwrap_or(0), total: p[3].parse().unwrap_or(0) });
        } else if p.first() == Some(&"DONE") { result = l.clone(); }
    }
    let out = child.wait_with_output().await.map_err(err)?;
    if !out.status.success() { return Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
    if let Some(dir) = &boot_files { piserver_cmd::forget_card_files(dir); }
    Ok(result)
}

#[derive(Serialize, Default, PartialEq, Debug)]
struct StartupOptions { pi_server: bool, device: Option<String>, finish: bool, rustdesk: bool, pi_zero: bool }

/// `victorious-flash --pi-server [--device /dev/sdX]`: open straight in Pi server mode (VictorLinux's
/// "Set up a Pi server" button and its SD-card prompt use this). `--device` only preselects a card;
/// it must still be an eligible removable disk, and the typed device name is still required.
/// `--rustdesk` preselects the RustDesk server and `--pi-zero` the Pi Zero (VictorLinux's RustDesk server button).
/// `--pi-server --finish` opens on finishing a Pi this PC already made a card for (for a Pi plugged in by USB cable).
fn parse_startup(args: &[String]) -> StartupOptions {
    let mut o = StartupOptions::default();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--pi-server" => o.pi_server = true,
            "--finish" => o.finish = true,
            "--rustdesk" => o.rustdesk = true,
            "--pi-zero" => o.pi_zero = true,
            "--device" => o.device = it.next().filter(|d| devices::is_safe_device_path(d)).cloned(),
            _ => {}
        }
    }
    o
}

#[tauri::command]
fn startup_options() -> StartupOptions { parse_startup(&std::env::args().skip(1).collect::<Vec<_>>()) }

#[cfg(test)]
mod tests {
    use super::*;
    fn s(v: &[&str]) -> Vec<String> { v.iter().map(|x| x.to_string()).collect() }
    #[test]
    fn startup_flags() {
        assert_eq!(parse_startup(&s(&[])), StartupOptions::default());
        assert_eq!(parse_startup(&s(&["--pi-server", "--device", "/dev/sdb"])), StartupOptions { pi_server: true, device: Some("/dev/sdb".into()), ..Default::default() });
        assert!(parse_startup(&s(&["--pi-server", "--finish"])).finish);
        let z = parse_startup(&s(&["--pi-server", "--rustdesk", "--pi-zero"]));
        assert!(z.pi_server && z.rustdesk && z.pi_zero);
        // Anything that is not a plain /dev/<name> is dropped.
        assert_eq!(parse_startup(&s(&["--pi-server", "--device", "/dev/../etc/x"])).device, None);
        assert_eq!(parse_startup(&s(&["--device"])).device, None);
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![list_distros, list_devices, download_iso, flash, direct_entry, startup_options, piserver_cmd::prepare_pi_server, piserver_cmd::finish_pi_server, piserver_cmd::list_pi_servers, piserver_cmd::pi_usb_links, piserver_cmd::share_with_pi, piserver_cmd::stop_sharing_with_pi])
        .run(tauri::generate_context!())
        .expect("error while running Victorious Flash");
}
