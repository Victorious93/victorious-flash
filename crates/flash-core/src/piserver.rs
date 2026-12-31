//! Pi server cards: setup files that turn a fresh Raspberry Pi OS (Trixie) card into a WireGuard VPN
//! server, a Headscale server, a private RustDesk server, or several of these, on its first boot.
//!
//! Raspberry Pi OS Trixie reads cloud-init files (`user-data`, `network-config`, `meta-data`) from
//! its FAT boot partition on first boot. This module renders those files from a validated
//! [`PiServerRequest`]; the pkexec helper then writes them with [`crate::bootfiles`].
//!
//! Keys:
//! - The WireGuard **server** key is made on the Pi by `setup.sh` and never leaves it.
//! - WireGuard **client** keys and the SSH login key are made on this PC; only their public halves
//!   go on the card. Private halves are saved by the caller, readable only by the owner.
//! - The Pi's SSH **host** key is made here so the PC can pin it (no trust-on-first-use). Its private
//!   half travels on the card once and `setup.sh` wipes the card's copy after first boot.
//!
//! Every value that reaches a file is validated first, and every YAML string is written as a JSON
//! string (a valid YAML double-quoted scalar), so no input can add keys to the files.

use serde::{Deserialize, Serialize};
use serde_json::json;

pub const SETUP_SH: &str = include_str!("../../../catalog/pi-server/setup.sh");
pub const WG_SUBNET: &str = "10.66.0.0/24";
pub const WG_SERVER_ADDR: &str = "10.66.0.1";
pub const MAX_WG_CLIENTS: usize = 50;

/// The Headscale release this version of Victorious Flash installs (arm64 Debian package from the
/// project's GitHub release). The package is checked against the release's `checksums.txt` on the PC
/// and again on the Pi.
pub const HEADSCALE_VERSION: &str = "0.29.6";
pub fn headscale_deb_name() -> String { format!("headscale_{HEADSCALE_VERSION}_linux_arm64.deb") }
pub fn headscale_release_base() -> String { format!("https://github.com/juanfont/headscale/releases/download/v{HEADSCALE_VERSION}") }

/// The three programs of rustdesk-server (hbbs, hbbr, rustdesk-utils) as they are named on the card.
/// Each is checked against its SHA-256 on the Pi. See `.github/workflows/build.yml` for where they come from.
pub const RUSTDESK_PROGRAMS: [&str; 3] = ["hbbs", "hbbr", "rustdesk-utils"];
pub fn rustdesk_card_name(program: &str) -> String { format!("victorious/rustdesk-{program}.bin") }

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PiServerError {
    #[error("{0}")]
    Invalid(String),
}
fn bad(m: impl Into<String>) -> PiServerError { PiServerError::Invalid(m.into()) }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Wifi { pub ssid: String, pub password: String, pub country: String }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WgClient { pub name: String, pub public_key: String }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WireGuard {
    pub port: u16,
    pub clients: Vec<WgClient>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Headscale {
    /// What Tailscale clients use to reach this server, e.g. `https://hs.example.com` or `http://pi-vpn.local:8080`.
    pub server_url: String,
    pub port: u16,
    /// SHA-256 of the package that goes on the card (checked again on the Pi).
    pub deb_sha256: String,
}

/// A private RustDesk server: the SHA-256 of each program that goes on the card.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RustDesk {
    pub hbbs_sha256: String,
    pub hbbr_sha256: String,
    pub utils_sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PiServerRequest {
    pub hostname: String,
    pub username: String,
    /// The PC's SSH public key for this Pi (`ssh-ed25519 AAAA...`).
    pub ssh_authorized_key: String,
    /// The Pi's SSH host key pair, made on the PC so it can be pinned.
    pub host_key_private: String,
    pub host_key_public: String,
    #[serde(default)]
    pub timezone: Option<String>,
    #[serde(default)]
    pub wifi: Option<Wifi>,
    /// Turn on networking over the USB-C/OTG cable (Raspberry Pi's `rpi-usb-gadget`).
    #[serde(default)]
    pub usb_gadget: bool,
    #[serde(default)]
    pub wireguard: Option<WireGuard>,
    #[serde(default)]
    pub headscale: Option<Headscale>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rustdesk: Option<RustDesk>,
}

/// The files that go on the boot partition, plus the client addresses handed out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BootFiles {
    pub user_data: String,
    pub network_config: Option<String>,
    pub meta_data: String,
    /// (client name, tunnel address) in the order given.
    pub wg_addresses: Vec<(String, String)>,
}

pub fn valid_hostname(s: &str) -> bool {
    !s.is_empty() && s.len() <= 63 && !s.starts_with('-') && !s.ends_with('-')
        && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

pub fn valid_username(s: &str) -> bool {
    let mut c = s.chars();
    matches!(c.next(), Some(f) if f.is_ascii_lowercase() || f == '_') && s.len() <= 32
        && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
        && !["root", "daemon", "bin", "sys", "sync", "nobody", "systemd-network", "messagebus", "sshd", "headscale"].contains(&s)
}

fn valid_label(s: &str) -> bool {
    !s.is_empty() && s.len() <= 32 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// A WireGuard key: 32 bytes, base64 (44 characters ending in `=`).
pub fn valid_wg_key(s: &str) -> bool {
    use base64::Engine;
    s.len() == 44 && base64::engine::general_purpose::STANDARD.decode(s).map(|b| b.len() == 32).unwrap_or(false)
}

fn valid_ssh_ed25519_public(s: &str) -> bool {
    let mut p = s.split(' ');
    p.next() == Some("ssh-ed25519") && p.next().map_or(false, |b| !b.is_empty() && b.chars().all(|c| c.is_ascii_alphanumeric() || "+/=".contains(c)))
        && p.all(|c| c.chars().all(|c| c.is_ascii_graphic()))
        && !s.contains('\n')
}

fn valid_private_key_block(s: &str) -> bool {
    s.starts_with("-----BEGIN OPENSSH PRIVATE KEY-----\n") && s.trim_end().ends_with("-----END OPENSSH PRIVATE KEY-----")
        && s.chars().all(|c| c.is_ascii_alphanumeric() || "+/=-\n ".contains(c))
}

fn valid_timezone(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && !s.contains("..") && !s.starts_with('/')
        && s.chars().all(|c| c.is_ascii_alphanumeric() || "/_-+".contains(c))
}

/// `https://host[:port]` (any host) or `http://` only for a `.local`/`.lan` name or a private IPv4 address.
pub fn valid_server_url(s: &str) -> bool {
    let (scheme, rest) = match s.split_once("://") { Some(x) => x, None => return false };
    if rest.is_empty() || rest.len() > 253 || rest.contains('/') || rest.contains('@') || rest.contains('?') || rest.contains('#') { return false }
    let host = match rest.rsplit_once(':') {
        Some((h, p)) => { if p.parse::<u16>().map_or(true, |p| p == 0) { return false } h }
        None => rest,
    };
    if host.is_empty() || !host.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.') { return false }
    let private_v4 = host.parse::<std::net::Ipv4Addr>().map_or(false, |ip| ip.is_private() || ip.is_loopback());
    match scheme {
        "https" => true,
        "http" => private_v4 || host.ends_with(".local") || host.ends_with(".lan"),
        _ => false,
    }
}

fn country_ok(s: &str) -> bool { s.len() == 2 && s.chars().all(|c| c.is_ascii_uppercase()) }

pub fn validate(r: &PiServerRequest) -> Result<(), PiServerError> {
    if !valid_hostname(&r.hostname) { return Err(bad("Pick a name for the Pi: lowercase letters, digits and dashes, up to 63.")) }
    if !valid_username(&r.username) { return Err(bad("Pick a user name: lowercase letters, digits, _ or -, starting with a letter, not a system name.")) }
    if !valid_ssh_ed25519_public(&r.ssh_authorized_key) { return Err(bad("The PC's SSH key must be an ssh-ed25519 public key.")) }
    if !valid_ssh_ed25519_public(&r.host_key_public) || !valid_private_key_block(&r.host_key_private) { return Err(bad("The Pi's SSH host key is not valid.")) }
    if let Some(tz) = &r.timezone { if !valid_timezone(tz) { return Err(bad("Time zone must look like America/New_York.")) } }
    if let Some(w) = &r.wifi {
        if w.ssid.is_empty() || w.ssid.len() > 32 || w.ssid.chars().any(|c| c.is_control()) { return Err(bad("The Wi-Fi name must be 1 to 32 bytes.")) }
        if w.password.len() < 8 || w.password.len() > 63 || !w.password.chars().all(|c| (' '..='~').contains(&c)) { return Err(bad("The Wi-Fi password must be 8 to 63 plain characters.")) }
        if !country_ok(&w.country) { return Err(bad("The Wi-Fi country must be a two-letter code such as US.")) }
    }
    if r.wireguard.is_none() && r.headscale.is_none() && r.rustdesk.is_none() { return Err(bad("Pick at least one: WireGuard, Headscale or RustDesk server.")) }
    if let Some(rd) = &r.rustdesk {
        if [&rd.hbbs_sha256, &rd.hbbr_sha256, &rd.utils_sha256].iter().any(|h| h.len() != 64 || !h.chars().all(|c| c.is_ascii_hexdigit())) {
            return Err(bad("A RustDesk server checksum is missing."))
        }
        if r.headscale.as_ref().map_or(false, |h| (21115..=21119).contains(&h.port)) { return Err(bad("Ports 21115 to 21119 belong to the RustDesk server.")) }
    }
    if let Some(wg) = &r.wireguard {
        if wg.port == 0 { return Err(bad("WireGuard needs a port, usually 51820.")) }
        if wg.clients.is_empty() || wg.clients.len() > MAX_WG_CLIENTS { return Err(bad(format!("WireGuard needs 1 to {MAX_WG_CLIENTS} devices."))) }
        let mut seen = std::collections::HashSet::new();
        for c in &wg.clients {
            if !valid_label(&c.name) { return Err(bad("Device names: letters, digits, - or _, up to 32.")) }
            if !seen.insert(c.name.clone()) { return Err(bad(format!("Device name {} is used twice.", c.name))) }
            if !valid_wg_key(&c.public_key) { return Err(bad(format!("The key for {} is not a WireGuard public key.", c.name))) }
        }
    }
    if let Some(hs) = &r.headscale {
        if !valid_server_url(&hs.server_url) { return Err(bad("The Headscale address must be https://your.domain, or http:// with a .local name or a home-network IP.")) }
        if hs.port == 0 { return Err(bad("Headscale needs a port, usually 8080.")) }
        if !(hs.deb_sha256.len() == 64 && hs.deb_sha256.chars().all(|c| c.is_ascii_hexdigit())) { return Err(bad("The Headscale package checksum is missing.")) }
        if r.wireguard.as_ref().map_or(false, |w| w.port == hs.port) { return Err(bad("WireGuard and Headscale need different ports.")) }
    }
    Ok(())
}

/// Shell-safe because every value was validated to a plain character set first; quoted anyway.
fn env_line(k: &str, v: &str) -> String { format!("{k}='{}'\n", v.replace('\'', "")) }

fn setup_env(r: &PiServerRequest, addrs: &[(String, String)]) -> String {
    let mut e = String::from("# Written by Victorious Flash. Read by /usr/local/sbin/victorious-pi-setup.\n");
    e += &env_line("VF_WIREGUARD", if r.wireguard.is_some() { "1" } else { "0" });
    e += &env_line("VF_HEADSCALE", if r.headscale.is_some() { "1" } else { "0" });
    if let Some(wg) = &r.wireguard {
        e += &env_line("VF_WG_PORT", &wg.port.to_string());
        e += &env_line("VF_WG_SUBNET", WG_SUBNET);
        e += &env_line("VF_WG_SERVER_ADDR", WG_SERVER_ADDR);
        let peers: Vec<String> = wg.clients.iter().zip(addrs).map(|(c, (_, ip))| format!("{},{},{}", c.name, c.public_key, ip)).collect();
        e += &env_line("VF_WG_PEERS", &peers.join(" "));
    }
    if let Some(hs) = &r.headscale {
        e += &env_line("VF_HS_SERVER_URL", &hs.server_url);
        e += &env_line("VF_HS_PORT", &hs.port.to_string());
        e += &env_line("VF_HS_DEB_SHA256", &hs.deb_sha256.to_lowercase());
    }
    if let Some(rd) = &r.rustdesk {
        e += &env_line("VF_RUSTDESK", "1");
        e += &env_line("VF_RD_HBBS_SHA256", &rd.hbbs_sha256.to_lowercase());
        e += &env_line("VF_RD_HBBR_SHA256", &rd.hbbr_sha256.to_lowercase());
        e += &env_line("VF_RD_UTILS_SHA256", &rd.utils_sha256.to_lowercase());
    }
    e
}

/// Render the boot files. `instance_id` must be fresh per card (16+ hex characters).
pub fn render(r: &PiServerRequest, instance_id: &str) -> Result<BootFiles, PiServerError> {
    validate(r)?;
    if instance_id.len() < 16 || !instance_id.chars().all(|c| c.is_ascii_hexdigit()) { return Err(bad("bad instance id")) }
    let addrs: Vec<(String, String)> = r.wireguard.iter().flat_map(|w| w.clients.iter().enumerate()
        .map(|(i, c)| (c.name.clone(), format!("10.66.0.{}", i + 2)))).collect();

    // JSON strings are valid YAML double-quoted scalars, so this can't be broken by any value.
    let q = |s: &str| serde_json::to_string(s).expect("string");
    let mut u = String::from("#cloud-config\n# Written by Victorious Flash (Pi server card). Wiped by the Pi after first boot.\n");
    u += &format!("hostname: {}\nmanage_etc_hosts: true\n", q(&r.hostname));
    if let Some(tz) = &r.timezone { u += &format!("timezone: {}\n", q(tz)); }
    u += &format!("users:\n  - name: {}\n    groups: [users, adm, sudo, netdev]\n    shell: /bin/bash\n    lock_passwd: true\n    sudo: \"ALL=(ALL) NOPASSWD:ALL\"\n    ssh_authorized_keys:\n      - {}\n",
        q(&r.username), q(&r.ssh_authorized_key));
    u += "disable_root: true\nssh_pwauth: false\n# Raspberry Pi OS extension: turn on the SSH server (setup.sh also enables it).\nenable_ssh: true\nssh_deletekeys: true\n";
    u += &format!("ssh_keys:\n  ed25519_private: {}\n  ed25519_public: {}\n", q(&r.host_key_private), q(&r.host_key_public));
    if r.usb_gadget { u += "rpi:\n  enable_usb_gadget: true\n"; }
    u += &format!("write_files:\n  - path: /usr/local/sbin/victorious-pi-setup\n    permissions: \"0755\"\n    owner: root:root\n    content: {}\n", q(SETUP_SH));
    u += &format!("  - path: /etc/victorious-pi/setup.env\n    permissions: \"0600\"\n    owner: root:root\n    content: {}\n", q(&setup_env(r, &addrs)));
    u += "runcmd:\n  - [/usr/local/sbin/victorious-pi-setup]\n";

    let network_config = r.wifi.as_ref().map(|w| {
        format!("network:\n  version: 2\n  wifis:\n    renderer: NetworkManager\n    wlan0:\n      dhcp4: true\n      optional: true\n      regulatory-domain: {}\n      access-points:\n        {}:\n          password: {}\n",
            q(&w.country), q(&w.ssid), q(&w.password))
    });
    let meta_data = format!("instance-id: {}\nlocal-hostname: {}\n", q(&format!("victorious-{instance_id}")), q(&r.hostname));
    Ok(BootFiles { user_data: u, network_config, meta_data, wg_addresses: addrs })
}

// ---------------------------------------------------------------------------------------------
// Keys made on the PC.

/// A WireGuard key pair from 32 random bytes: (private, public), both base64.
pub fn wg_keypair(random: [u8; 32]) -> (String, String) {
    use base64::Engine;
    let secret = x25519_dalek::StaticSecret::from(random);
    let public = x25519_dalek::PublicKey::from(&secret);
    let b = base64::engine::general_purpose::STANDARD;
    (b.encode(secret.to_bytes()), b.encode(public.as_bytes()))
}

/// An Ed25519 SSH key pair from a 32-byte seed: (OpenSSH private key text, `ssh-ed25519 ...` public line).
pub fn ssh_keypair(seed: [u8; 32], comment: &str) -> Result<(String, String), PiServerError> {
    let kp = ssh_key::private::Ed25519Keypair::from_seed(&seed);
    let mut key = ssh_key::PrivateKey::from(kp);
    key.set_comment(comment);
    let private = key.to_openssh(ssh_key::LineEnding::LF).map_err(|e| bad(e.to_string()))?.to_string();
    let public = key.public_key().to_openssh().map_err(|e| bad(e.to_string()))?;
    Ok((private, public))
}

pub fn random32() -> [u8; 32] {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).expect("system random source");
    b
}

/// A WireGuard client config (full tunnel). `endpoint` is how the device reaches the Pi
/// (`vpn.example.com:51820`, or `pi-vpn.local:51820` at home only).
pub fn wg_client_config(client_private: &str, client_addr: &str, server_public: &str, endpoint: &str) -> Result<String, PiServerError> {
    if !valid_wg_key(client_private) || !valid_wg_key(server_public) { return Err(bad("bad WireGuard key")) }
    if client_addr.parse::<std::net::Ipv4Addr>().is_err() { return Err(bad("bad tunnel address")) }
    if endpoint.is_empty() || endpoint.len() > 260 || !endpoint.chars().all(|c| c.is_ascii_alphanumeric() || ".-:[]".contains(c)) { return Err(bad("bad endpoint")) }
    Ok(format!("[Interface]\nPrivateKey = {client_private}\nAddress = {client_addr}/32\n\n[Peer]\nPublicKey = {server_public}\nAllowedIPs = 0.0.0.0/0\nEndpoint = {endpoint}\nPersistentKeepalive = 25\n"))
}

/// The line for a `known_hosts` file that pins this Pi's host key.
pub fn known_hosts_line(hostname: &str, host_key_public: &str) -> String {
    let key: Vec<&str> = host_key_public.split(' ').take(2).collect();
    format!("{hostname}.local {}\n", key.join(" "))
}

/// Reads `cat id_ed25519.pub; echo; hostname -I` from a Pi running the RustDesk server: the public key and the
/// Pi's home-network addresses (public and loopback addresses are dropped).
pub fn parse_rustdesk_info(out: &str) -> Option<(String, Vec<String>)> {
    let mut lines = out.lines().map(str::trim).filter(|l| !l.is_empty());
    let key = lines.next()?.to_string();
    if !valid_wg_key(&key) { return None } // same shape: 32 bytes in base64
    let addresses = lines.next().unwrap_or_default().split_whitespace()
        .filter(|a| a.parse::<std::net::Ipv4Addr>().map_or(false, |ip| ip.is_private() || (ip.octets()[0] == 100 && (ip.octets()[1] & 0xc0) == 64)))
        .map(String::from).collect();
    Some((key, addresses))
}

/// Shape of the request the UI sends, before keys exist.
pub fn example_json() -> serde_json::Value {
    json!({"hostname": "pi-vpn", "username": "victor", "wifi": null, "usb_gadget": true,
           "wireguard": {"port": 51820, "clients": ["phone", "laptop"]}, "headscale": null, "rustdesk": null})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req() -> PiServerRequest {
        let (hpriv, hpub) = ssh_keypair([1u8; 32], "pi-vpn host").unwrap();
        let (_, upub) = ssh_keypair([2u8; 32], "victorious-flash").unwrap();
        let (_, c1) = wg_keypair([3u8; 32]);
        let (_, c2) = wg_keypair([4u8; 32]);
        PiServerRequest {
            hostname: "pi-vpn".into(), username: "victor".into(), ssh_authorized_key: upub,
            host_key_private: hpriv, host_key_public: hpub, timezone: Some("America/New_York".into()),
            wifi: Some(Wifi { ssid: "Home \"Net\": #1".into(), password: "pa'ss: \"word\" #x".into(), country: "US".into() }),
            usb_gadget: true,
            wireguard: Some(WireGuard { port: 51820, clients: vec![WgClient { name: "phone".into(), public_key: c1 }, WgClient { name: "laptop".into(), public_key: c2 }] }),
            headscale: Some(Headscale { server_url: "https://hs.example.com".into(), port: 8080, deb_sha256: "a".repeat(64) }),
            rustdesk: None,
        }
    }

    fn yaml_str<'a>(doc: &'a str, key: &str) -> Option<&'a str> { doc.lines().find_map(|l| l.trim_start().strip_prefix(&format!("{key}: "))) }

    #[test]
    fn renders_parseable_files_with_values_quoted() {
        let f = render(&req(), "0123456789abcdef").unwrap();
        assert!(f.user_data.starts_with("#cloud-config\n"));
        // Tricky Wi-Fi values stay inside one quoted scalar each.
        let nc = f.network_config.unwrap();
        assert!(nc.contains(r#""Home \"Net\": #1":"#));
        assert!(nc.contains(r#"password: "pa'ss: \"word\" #x""#));
        assert_eq!(yaml_str(&f.user_data, "hostname"), Some("\"pi-vpn\""));
        assert!(f.user_data.contains("enable_usb_gadget: true"));
        assert!(f.user_data.contains("lock_passwd: true") && f.user_data.contains("ssh_pwauth: false"));
        assert_eq!(f.wg_addresses, vec![("phone".into(), "10.66.0.2".into()), ("laptop".into(), "10.66.0.3".into())]);
        assert!(f.meta_data.contains("victorious-0123456789abcdef"));
        // The setup script and its settings are embedded; no WireGuard private key is anywhere.
        assert!(f.user_data.contains("victorious-pi-setup"));
        assert!(f.user_data.contains("VF_WG_PEERS='phone,"));
        assert!(!f.user_data.contains("PrivateKey ="));
    }

    #[test]
    fn wifi_is_optional_and_usb_gadget_can_be_off() {
        let mut r = req(); r.wifi = None; r.usb_gadget = false;
        let f = render(&r, "0123456789abcdef").unwrap();
        assert!(f.network_config.is_none());
        assert!(!f.user_data.contains("enable_usb_gadget"));
    }

    #[test]
    fn refuses_bad_input() {
        let cases: Vec<Box<dyn Fn(&mut PiServerRequest)>> = vec![
            Box::new(|r| r.hostname = "Pi_VPN".into()),
            Box::new(|r| r.hostname = "pi\nvpn".into()),
            Box::new(|r| r.username = "root".into()),
            Box::new(|r| r.username = "9lives".into()),
            Box::new(|r| r.ssh_authorized_key = "ssh-rsa AAAA x".into()),
            Box::new(|r| r.ssh_authorized_key.push_str("\nssh-ed25519 AAAA evil")),
            Box::new(|r| r.timezone = Some("../../etc/passwd".into())),
            Box::new(|r| r.wifi.as_mut().unwrap().password = "short".into()),
            Box::new(|r| r.wifi.as_mut().unwrap().password = "has\nnewline!".into()),
            Box::new(|r| r.wifi.as_mut().unwrap().country = "usa".into()),
            Box::new(|r| { r.wireguard = None; r.headscale = None; }),
            Box::new(|r| r.wireguard.as_mut().unwrap().clients[0].public_key = "nope".into()),
            Box::new(|r| r.wireguard.as_mut().unwrap().clients[1].name = "phone".into()),
            Box::new(|r| r.wireguard.as_mut().unwrap().clients[0].name = "a b".into()),
            Box::new(|r| r.headscale.as_mut().unwrap().server_url = "http://hs.example.com".into()),
            Box::new(|r| r.headscale.as_mut().unwrap().server_url = "https://hs.example.com/x?y".into()),
            Box::new(|r| r.headscale.as_mut().unwrap().port = 51820),
        ];
        for (i, mutate) in cases.iter().enumerate() {
            let mut r = req(); mutate(&mut r);
            assert!(render(&r, "0123456789abcdef").is_err(), "case {i} was accepted");
        }
        assert!(render(&req(), "short").is_err());
    }

    #[test]
    fn rustdesk_only_server_is_valid_and_checks_its_hashes() {
        let mut r = req(); r.wireguard = None; r.headscale = None;
        r.rustdesk = Some(RustDesk { hbbs_sha256: "B".repeat(64), hbbr_sha256: "c".repeat(64), utils_sha256: "d".repeat(64) });
        let f = render(&r, "0123456789abcdef").unwrap();
        assert!(f.user_data.contains("VF_RUSTDESK='1'"));
        assert!(f.user_data.contains(&format!("VF_RD_HBBS_SHA256='{}'", "b".repeat(64))));
        r.rustdesk.as_mut().unwrap().hbbr_sha256 = "nope".into();
        assert!(render(&r, "0123456789abcdef").is_err());
    }

    #[test]
    fn rustdesk_info_keeps_only_private_addresses() {
        let key = wg_keypair([7u8; 32]).1;
        let got = parse_rustdesk_info(&format!("{key}\n192.168.1.20 100.70.0.3 203.0.113.9 fd00::1 \n")).unwrap();
        assert_eq!(got, (key.clone(), vec!["192.168.1.20".to_string(), "100.70.0.3".to_string()]));
        assert!(parse_rustdesk_info("Permission denied\n").is_none() && parse_rustdesk_info("").is_none());
    }

    #[test]
    fn server_urls() {
        for ok in ["https://hs.example.com", "https://hs.example.com:8443", "http://pi-vpn.local:8080", "http://192.168.1.20:8080", "http://router.lan"] { assert!(valid_server_url(ok), "{ok}") }
        for no in ["http://hs.example.com", "ftp://x", "https://", "https://a@b", "https://x:0", "https://x/path", "http://8.8.8.8"] { assert!(!valid_server_url(no), "{no}") }
    }

    #[test]
    fn keys_have_the_right_shape() {
        let (p, q) = wg_keypair(random32());
        assert!(valid_wg_key(&p) && valid_wg_key(&q) && p != q);
        // Known X25519 relation: the same seed gives the same public key.
        assert_eq!(wg_keypair([9u8; 32]).1, wg_keypair([9u8; 32]).1);
        let (sp, su) = ssh_keypair([5u8; 32], "c").unwrap();
        assert!(sp.starts_with("-----BEGIN OPENSSH PRIVATE KEY-----") && su.starts_with("ssh-ed25519 "));
        let conf = wg_client_config(&p, "10.66.0.2", &q, "vpn.example.com:51820").unwrap();
        assert!(conf.contains("Endpoint = vpn.example.com:51820") && conf.contains("Address = 10.66.0.2/32"));
        assert!(wg_client_config(&p, "10.66.0.2", &q, "x\nPostUp = rm").is_err());
        assert_eq!(known_hosts_line("pi-vpn", &su), format!("pi-vpn.local {}\n", su.rsplit_once(' ').unwrap().0));
    }

    /// The Android app renders the same files (`piserver/PiServerFiles.kt`); both must match these goldens.
    /// Regenerate with `VF_UPDATE_GOLDEN=1 cargo test -p flash-core golden`.
    #[test]
    fn golden_files_match() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden-pi-server");
        let (wg_priv, wg_pub) = wg_keypair([3u8; 32]);
        let (_, ssh_pub) = ssh_keypair([2u8; 32], "victorious-flash@pi-vpn").unwrap();
        let mut r = req();
        // Inputs that the Kotlin side reads back from request.json.
        let request = serde_json::json!({
            "request": &r, "instance_id": "0123456789abcdef",
            "wg_seed_hex": hex::encode([3u8; 32]), "wg_private": wg_priv, "wg_public": wg_pub,
            "ssh_seed_hex": hex::encode([2u8; 32]), "ssh_comment": "victorious-flash@pi-vpn", "ssh_public": ssh_pub,
            "client_config": wg_client_config(&wg_priv, "10.66.0.2", &wg_keypair([9u8; 32]).1, "vpn.example.com:51820").unwrap(),
            "client_config_server_public": wg_keypair([9u8; 32]).1,
        });
        r.usb_gadget = true;
        let f = render(&r, "0123456789abcdef").unwrap();
        let files = [("request.json", serde_json::to_string_pretty(&request).unwrap() + "\n"), ("user-data", f.user_data),
                     ("network-config", f.network_config.unwrap()), ("meta-data", f.meta_data)];
        let update = std::env::var("VF_UPDATE_GOLDEN").is_ok();
        for (name, body) in files {
            let p = format!("{dir}/{name}");
            if update { std::fs::create_dir_all(dir).unwrap(); std::fs::write(&p, &body).unwrap(); continue }
            let want = std::fs::read_to_string(&p).unwrap_or_else(|_| panic!("missing golden {p}; run with VF_UPDATE_GOLDEN=1"));
            assert_eq!(body, want, "{name} differs from its golden file; regenerate with VF_UPDATE_GOLDEN=1 if intended");
        }
    }

    /// Writes the rendered files for the CI cloud-init schema check (run with --ignored).
    #[test]
    #[ignore]
    fn write_samples_for_ci() {
        let dir = std::env::var("VF_PI_SAMPLES").expect("VF_PI_SAMPLES");
        let f = render(&req(), "0123456789abcdef").unwrap();
        std::fs::write(format!("{dir}/user-data"), f.user_data).unwrap();
        std::fs::write(format!("{dir}/network-config"), f.network_config.unwrap()).unwrap();
        std::fs::write(format!("{dir}/meta-data"), f.meta_data).unwrap();
        std::fs::write(format!("{dir}/setup.sh"), SETUP_SH).unwrap();
    }
}
