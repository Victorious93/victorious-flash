//! Tauri commands for Pi server cards. The card's files are rendered by `flash_core::piserver`;
//! this file makes the keys, saves them owner-only, fetches the Headscale package, and later fetches
//! the WireGuard server key from the booted Pi to make the device configs.
use flash_core::{checksum, piserver, usblink};
use serde::{Deserialize, Serialize};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

fn err<E: std::fmt::Display>(e: E) -> String { e.to_string() }

#[derive(Deserialize)]
pub struct PiServerForm {
    pub hostname: String,
    pub username: String,
    pub timezone: Option<String>,
    pub wifi_ssid: Option<String>,
    pub wifi_password: Option<String>,
    pub wifi_country: Option<String>,
    pub usb_gadget: bool,
    pub wireguard: bool,
    pub wg_port: u16,
    pub wg_devices: Vec<String>,
    pub headscale: bool,
    pub hs_url: Option<String>,
    pub hs_port: u16,
}

#[derive(Serialize)]
pub struct Prepared { pub boot_files: String, pub folder: String, pub wg_devices: Vec<String> }

#[derive(Serialize)]
pub struct Finished { pub folder: String, pub configs: Vec<String> }

/// `~/.local/share/victorious-flash/pi-servers` (owner-only).
fn servers_dir() -> Result<PathBuf, String> {
    let d = dirs::data_dir().ok_or("no data folder")?.join("victorious-flash").join("pi-servers");
    std::fs::create_dir_all(&d).map_err(err)?;
    std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700)).map_err(err)?;
    Ok(d)
}

fn mkdir_private(p: &Path) -> Result<(), String> {
    std::fs::create_dir_all(p).map_err(err)?;
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o700)).map_err(err)
}

/// Write a file that only the owner can read (created 0600, never through a symlink).
fn write_private(p: &Path, data: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(p)
        .map_err(|e| format!("{}: {e}", p.display()))?;
    f.write_all(data).map_err(err)
}

fn opt(s: &Option<String>) -> Option<String> { s.as_ref().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) }

async fn headscale_package(dest: &Path) -> Result<String, String> {
    let client = reqwest::Client::builder().user_agent("victorious-flash/0.1").build().map_err(err)?;
    let base = piserver::headscale_release_base();
    let name = piserver::headscale_deb_name();
    let sums = client.get(format!("{base}/checksums.txt")).send().await.map_err(err)?.error_for_status().map_err(err)?.text().await.map_err(err)?;
    let want = checksum::find_sha256(&sums, &name).ok_or_else(|| format!("{name} is not listed in the Headscale release checksums"))?;
    let deb = client.get(format!("{base}/{name}")).send().await.map_err(err)?.error_for_status().map_err(err)?.bytes().await.map_err(err)?;
    let got = checksum::sha256_reader(&deb[..], |_| {}).map_err(err)?;
    if got != want { return Err(format!("Headscale package checksum FAILED: expected {want}, got {got}")) }
    std::fs::write(dest, &deb).map_err(err)?;
    Ok(got)
}

#[tauri::command]
pub async fn prepare_pi_server(form: PiServerForm) -> Result<Prepared, String> {
    let host = form.hostname.trim().to_string();
    if !piserver::valid_hostname(&host) { return Err("Pick a name for the Pi: lowercase letters, digits and dashes.".into()) }
    let folder = servers_dir()?.join(&host);
    if folder.exists() {
        return Err(format!("This PC already has keys for a Pi named {host} ({}). Pick another name, or delete that folder if you no longer need that Pi's keys.", folder.display()))
    }
    let keys = folder.join("keys");
    let card = folder.join("card");
    mkdir_private(&keys)?; mkdir_private(&card.join("victorious"))?;

    let result = async {
        // SSH: this PC's login key for the Pi, and the Pi's host key (pinned in known_hosts).
        let (login_priv, login_pub) = piserver::ssh_keypair(piserver::random32(), &format!("victorious-flash@{host}")).map_err(err)?;
        let (host_priv, host_pub) = piserver::ssh_keypair(piserver::random32(), &format!("root@{host}")).map_err(err)?;
        write_private(&keys.join("ssh_key"), login_priv.as_bytes())?;
        write_private(&keys.join("ssh_key.pub"), format!("{login_pub}\n").as_bytes())?;
        write_private(&keys.join("known_hosts"), piserver::known_hosts_line(&host, &host_pub).as_bytes())?;

        let wireguard = if form.wireguard {
            let mut clients = Vec::new();
            for d in &form.wg_devices {
                let name = d.trim().to_string();
                if name.is_empty() { continue }
                let (p, q) = piserver::wg_keypair(piserver::random32());
                // Validated by render(); write the private key only for names it will accept.
                clients.push((name, p, q));
            }
            Some(clients)
        } else { None };

        let headscale = if form.headscale {
            let url = opt(&form.hs_url).ok_or("Enter the address Tailscale apps will use for Headscale.")?;
            if !piserver::valid_server_url(&url) { return Err("The Headscale address must be https://your.domain, or http:// with a .local name or a home-network IP.".to_string()) }
            let sha = headscale_package(&card.join("victorious").join("headscale.deb")).await?;
            Some(piserver::Headscale { server_url: url, port: form.hs_port, deb_sha256: sha })
        } else { None };

        let wifi = match (opt(&form.wifi_ssid), &form.wifi_password, opt(&form.wifi_country)) {
            (Some(ssid), Some(pw), Some(country)) => Some(piserver::Wifi { ssid, password: pw.clone(), country: country.to_uppercase() }),
            (None, _, _) => None,
            _ => return Err("For Wi-Fi, enter the network name, password and country.".to_string()),
        };

        let req = piserver::PiServerRequest {
            hostname: host.clone(), username: form.username.trim().to_string(), ssh_authorized_key: login_pub,
            host_key_private: host_priv, host_key_public: host_pub, timezone: opt(&form.timezone), wifi, usb_gadget: form.usb_gadget,
            wireguard: wireguard.as_ref().map(|c| piserver::WireGuard { port: form.wg_port, clients: c.iter().map(|(n, _, q)| piserver::WgClient { name: n.clone(), public_key: q.clone() }).collect() }),
            headscale,
        };
        let instance = hex::encode(piserver::random32());
        let files = piserver::render(&req, &instance[..32]).map_err(err)?;

        // Only now, with everything valid, save the WireGuard device keys.
        let mut devices = Vec::new();
        for (n, p, _) in wireguard.iter().flatten() {
            write_private(&keys.join(format!("wg-{n}.key")), format!("{p}\n").as_bytes())?;
            devices.push(n.clone());
        }
        let info = serde_json::json!({
            "hostname": host, "username": req.username, "wg_port": form.wg_port, "wg_addresses": files.wg_addresses,
            "headscale_url": req.headscale.as_ref().map(|h| h.server_url.clone()),
        });
        write_private(&keys.join("server.json"), serde_json::to_vec_pretty(&info).map_err(err)?.as_slice())?;

        write_private(&card.join("user-data"), files.user_data.as_bytes())?;
        write_private(&card.join("meta-data"), files.meta_data.as_bytes())?;
        if let Some(nc) = &files.network_config { write_private(&card.join("network-config"), nc.as_bytes())?; }
        Ok::<_, String>(devices)
    }.await;

    match result {
        Ok(devices) => Ok(Prepared { boot_files: card.to_string_lossy().into(), folder: folder.to_string_lossy().into(), wg_devices: devices }),
        Err(e) => { let _ = std::fs::remove_dir_all(&folder); Err(e) }
    }
}

/// After a successful write, the card folder (Wi-Fi password, the Pi's host private key) is no
/// longer needed on this PC.
pub fn forget_card_files(boot_files: &str) {
    let p = Path::new(boot_files);
    let ok = p.file_name().map_or(false, |n| n == "card")
        && servers_dir().map_or(false, |d| p.parent().and_then(|h| h.parent()) == Some(d.as_path()));
    if ok { let _ = std::fs::remove_dir_all(p); }
}

#[tauri::command]
pub async fn finish_pi_server(hostname: String, endpoint: String) -> Result<Finished, String> {
    if !piserver::valid_hostname(&hostname) { return Err("unknown Pi".into()) }
    let folder = servers_dir()?.join(&hostname);
    let keys = folder.join("keys");
    let info: serde_json::Value = serde_json::from_slice(&std::fs::read(keys.join("server.json")).map_err(|_| format!("This PC has no keys for a Pi named {hostname}."))?).map_err(err)?;
    let user = info["username"].as_str().ok_or("bad server.json")?.to_string();
    let port = info["wg_port"].as_u64().unwrap_or(51820);
    let endpoint = if endpoint.trim().is_empty() { format!("{hostname}.local:{port}") }
        else if endpoint.contains(':') { endpoint.trim().to_string() } else { format!("{}:{port}", endpoint.trim()) };

    // The host key was made on this PC and pinned (as <name>.local), so a different machine answering is
    // refused, also when the Pi is reached by its address on a USB cable.
    let mut targets = vec![format!("{hostname}.local")];
    for l in usblink::find_pi_links(Path::new("/sys")) { targets.extend(link_addresses(&l.ifname, &hostname).await); }
    let mut last_err = String::new();
    let mut server_pub = None;
    for t in &targets {
        let out = tokio::process::Command::new("ssh")
            .args(["-o", "BatchMode=yes", "-o", "StrictHostKeyChecking=yes", "-o", "IdentitiesOnly=yes", "-o", "ConnectTimeout=10"])
            .arg("-o").arg(format!("UserKnownHostsFile={}", keys.join("known_hosts").display()))
            .arg("-o").arg(format!("HostKeyAlias={hostname}.local"))
            .arg("-i").arg(keys.join("ssh_key"))
            .arg(format!("{user}@{t}"))
            .arg("cat /etc/wireguard/server.pub")
            .output().await.map_err(|e| format!("Could not run ssh: {e}"))?;
        if out.status.success() { server_pub = Some(String::from_utf8_lossy(&out.stdout).trim().to_string()); break }
        last_err = String::from_utf8_lossy(&out.stderr).trim().to_string();
    }
    let Some(server_pub) = server_pub else {
        return Err(format!("Could not reach {hostname}.local yet. Give the Pi a few minutes after its first boot and try again. ({last_err})"))
    };
    if !piserver::valid_wg_key(&server_pub) { return Err("The Pi did not return a WireGuard key. Its setup may have failed: put the card in this PC and read victorious-setup-result.txt.".into()) }

    let mut configs = Vec::new();
    for pair in info["wg_addresses"].as_array().into_iter().flatten() {
        let (Some(name), Some(addr)) = (pair[0].as_str(), pair[1].as_str()) else { continue };
        let private = std::fs::read_to_string(keys.join(format!("wg-{name}.key"))).map_err(err)?;
        let conf = piserver::wg_client_config(private.trim(), addr, &server_pub, &endpoint).map_err(err)?;
        let path = keys.join(format!("wg-{name}.conf"));
        let _ = std::fs::remove_file(&path);
        write_private(&path, conf.as_bytes())?;
        configs.push(path.to_string_lossy().into_owned());
    }
    Ok(Finished { folder: keys.to_string_lossy().into(), configs })
}

// ---------------------------------------------------------------------------------------------
// Pi servers saved on this PC, and Pis plugged in by USB cable.

#[derive(Serialize)]
pub struct SavedPi { pub hostname: String, pub username: String, pub wireguard: bool, pub headscale_url: Option<String> }

/// The Pi servers this PC made cards for (so one can be finished later, also after a restart).
#[tauri::command]
pub fn list_pi_servers() -> Vec<SavedPi> {
    let Ok(dir) = servers_dir() else { return vec![] };
    let mut out: Vec<(std::time::SystemTime, SavedPi)> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| {
        let p = e.path().join("keys").join("server.json");
        let when = std::fs::metadata(&p).and_then(|m| m.modified()).ok()?;
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&p).ok()?).ok()?;
        let hostname = v["hostname"].as_str()?.to_string();
        if !piserver::valid_hostname(&hostname) { return None }
        Some((when, SavedPi { hostname, username: v["username"].as_str()?.to_string(),
            wireguard: v["wg_addresses"].as_array().map_or(false, |a| !a.is_empty()),
            headscale_url: v["headscale_url"].as_str().map(String::from) }))
    }).collect();
    out.sort_by(|a, b| b.0.cmp(&a.0));
    out.into_iter().map(|(_, s)| s).collect()
}

#[derive(Serialize)]
pub struct LinkStatus { pub ifname: String, pub serial: Option<String>, pub up: bool, pub shared: bool, pub addresses: Vec<String> }

async fn nmcli(args: &[String]) -> Result<String, String> {
    let out = tokio::process::Command::new("nmcli").args(args).output().await
        .map_err(|e| format!("Could not run nmcli ({e}). Sharing over USB needs NetworkManager."))?;
    if out.status.success() { Ok(String::from_utf8_lossy(&out.stdout).into_owned()) }
    else { Err(format!("nmcli failed: {}", String::from_utf8_lossy(&out.stderr).trim())) }
}

async fn connection_exists(ifname: &str) -> bool {
    let name = usblink::connection_name(ifname);
    nmcli(&["-t".into(), "-f".into(), "NAME".into(), "connection".into(), "show".into()]).await
        .map_or(false, |o| o.lines().any(|l| l == name))
}

/// The Pi's address on a shared USB link, from NetworkManager's DHCP leases, then the neighbour table.
async fn link_addresses(ifname: &str, hostname: &str) -> Vec<String> {
    let mut a = std::fs::read_to_string(format!("/var/lib/NetworkManager/dnsmasq-{ifname}.leases"))
        .map(|t| usblink::addresses_from_leases(&t, hostname)).unwrap_or_default();
    if let Ok(o) = tokio::process::Command::new("ip").args(["-4", "neigh", "show", "dev", ifname]).output().await {
        for ip in usblink::addresses_from_neigh(&String::from_utf8_lossy(&o.stdout)) { if !a.contains(&ip) { a.push(ip) } }
    }
    a.into_iter().map(|ip| ip.to_string()).collect()
}

/// Raspberry Pis plugged into this PC by USB cable (gadget mode), and whether this PC shares its internet with each.
#[tauri::command]
pub async fn pi_usb_links() -> Vec<LinkStatus> {
    let mut out = Vec::new();
    for l in usblink::find_pi_links(Path::new("/sys")) {
        let shared = connection_exists(&l.ifname).await;
        let addresses = if shared { link_addresses(&l.ifname, "").await } else { vec![] };
        out.push(LinkStatus { ifname: l.ifname, serial: l.serial, up: l.up, shared, addresses });
    }
    out
}

fn is_pi_link(ifname: &str) -> bool { usblink::find_pi_links(Path::new("/sys")).iter().any(|l| l.ifname == ifname) }

/// Shares this PC's internet with a Pi on a USB cable (a NetworkManager "shared" connection on that
/// interface only, kept for when the same Pi is plugged in again). Only a Pi's own interface is accepted.
#[tauri::command]
pub async fn share_with_pi(ifname: String) -> Result<(), String> {
    if !is_pi_link(&ifname) { return Err("That is not a Raspberry Pi plugged in by USB cable.".into()) }
    if !connection_exists(&ifname).await {
        nmcli(&usblink::nmcli_share_args(&ifname).ok_or("bad interface name")?).await?;
    }
    nmcli(&["connection".into(), "up".into(), usblink::connection_name(&ifname)]).await.map(|_| ())
}

/// Removes the sharing connection this app made for that interface (and nothing else).
#[tauri::command]
pub async fn stop_sharing_with_pi(ifname: String) -> Result<(), String> {
    if !usblink::valid_ifname(&ifname) { return Err("bad interface name".into()) }
    if !connection_exists(&ifname).await { return Ok(()) }
    nmcli(&["connection".into(), "delete".into(), usblink::connection_name(&ifname)]).await.map(|_| ())
}
