//! A Raspberry Pi plugged into this PC by USB cable in gadget mode (Raspberry Pi's `rpi-usb-gadget`,
//! turned on by a Pi server card's `rpi: enable_usb_gadget`). The Pi shows up here as a USB network
//! interface (CDC-ECM). If this PC shares its internet on that interface (NetworkManager "shared",
//! gateway 10.42.N.1), the Pi's own watcher sees the gateway and takes an address from it, so its
//! first-boot setup can install WireGuard without Wi-Fi or a network cable.
use std::net::Ipv4Addr;
use std::path::Path;

/// USB vendor and product IDs set by rpi-usb-gadget (`idVendor 0x2E8A`, `idProduct 0x0013`).
pub const PI_GADGET_VENDOR: &str = "2e8a";
pub const PI_GADGET_PRODUCT: &str = "0013";

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PiLink {
    /// Interface name on this PC, such as `enx0211223344aa`.
    pub ifname: String,
    /// The Pi's serial number (from its USB descriptor), if it gave one.
    pub serial: Option<String>,
    /// The link is up (`operstate` is `up` or `unknown`).
    pub up: bool,
}

/// A Linux interface name we are willing to pass to nmcli: 1 to 15 plain characters.
pub fn valid_ifname(s: &str) -> bool {
    !s.is_empty() && s.len() <= 15 && s != "." && s != ".." && !s.starts_with('-')
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '-')
}

fn read_trim(p: &Path) -> Option<String> { std::fs::read_to_string(p).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) }

/// Network interfaces whose USB device is a Raspberry Pi in gadget mode. `sys` is `/sys` (a fake tree in tests).
pub fn find_pi_links(sys: &Path) -> Vec<PiLink> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(sys.join("class/net")) else { return out };
    for e in rd.flatten() {
        let ifname = e.file_name().to_string_lossy().into_owned();
        if !valid_ifname(&ifname) { continue }
        // device -> the USB interface (e.g. 1-1:1.1); its parent folder is the USB device.
        let Ok(iface) = std::fs::canonicalize(e.path().join("device")) else { continue };
        let Some(usb) = iface.parent() else { continue };
        let vid = read_trim(&usb.join("idVendor")).map(|s| s.to_ascii_lowercase());
        let pid = read_trim(&usb.join("idProduct")).map(|s| s.to_ascii_lowercase());
        if vid.as_deref() != Some(PI_GADGET_VENDOR) || pid.as_deref() != Some(PI_GADGET_PRODUCT) { continue }
        let serial = read_trim(&usb.join("serial")).filter(|s| s.len() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric()));
        let state = read_trim(&e.path().join("operstate")).unwrap_or_default();
        out.push(PiLink { ifname, serial, up: state == "up" || state == "unknown" });
    }
    out.sort_by(|a, b| a.ifname.cmp(&b.ifname));
    out
}

/// The NetworkManager connection this app makes for one Pi's USB link.
pub fn connection_name(ifname: &str) -> String { format!("victorious-pi-usb-{ifname}") }

/// `nmcli` arguments that share this PC's internet on the Pi's USB link (DHCP and NAT from NetworkManager).
pub fn nmcli_share_args(ifname: &str) -> Option<Vec<String>> {
    if !valid_ifname(ifname) { return None }
    Some(["connection", "add", "type", "ethernet", "ifname", ifname, "con-name", &connection_name(ifname),
          "ipv4.method", "shared", "ipv6.method", "disabled", "connection.autoconnect", "yes"]
        .iter().map(|s| s.to_string()).collect())
}

/// IPv4 addresses NetworkManager's DHCP server handed out on a shared link
/// (`/var/lib/NetworkManager/dnsmasq-<ifname>.leases`: `expiry mac ip hostname client-id`).
/// A lease whose hostname is `hostname` comes first.
pub fn addresses_from_leases(text: &str, hostname: &str) -> Vec<Ipv4Addr> {
    let mut named = Vec::new();
    let mut other = Vec::new();
    for l in text.lines() {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() < 4 { continue }
        let Ok(ip) = f[2].parse::<Ipv4Addr>() else { continue };
        if f[3] == hostname { named.push(ip) } else { other.push(ip) }
    }
    named.extend(other);
    named
}

/// IPv4 neighbours on an interface from `ip -4 neigh show dev <if>` (`10.42.0.23 lladdr .. REACHABLE`).
pub fn addresses_from_neigh(text: &str) -> Vec<Ipv4Addr> {
    text.lines().filter(|l| l.contains("lladdr") && !l.contains("FAILED") && !l.contains("INCOMPLETE"))
        .filter_map(|l| l.split_whitespace().next()?.parse().ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    struct Tmp(std::path::PathBuf);
    impl Tmp { fn path(&self) -> &Path { &self.0 } }
    impl Drop for Tmp { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

    fn fake_sys() -> Tmp {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let t = Tmp(std::env::temp_dir().join(format!("vf-usblink-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::SeqCst))));
        let s = t.path();
        let dev = |path: &str, vid: &str, pid: &str, serial: Option<&str>| {
            let d = s.join("devices").join(path);
            std::fs::create_dir_all(d.join("iface")).unwrap();
            std::fs::write(d.join("idVendor"), format!("{vid}\n")).unwrap();
            std::fs::write(d.join("idProduct"), format!("{pid}\n")).unwrap();
            if let Some(x) = serial { std::fs::write(d.join("serial"), format!("{x}\n")).unwrap(); }
            d.join("iface")
        };
        let net = |name: &str, target: Option<&Path>, state: &str| {
            let n = s.join("class/net").join(name);
            std::fs::create_dir_all(&n).unwrap();
            if let Some(t) = target { symlink(t, n.join("device")).unwrap(); }
            std::fs::write(n.join("operstate"), format!("{state}\n")).unwrap();
        };
        let pi = dev("usb1/1-1", "2e8a", "0013", Some("100000003a0b1c2d"));
        let pi2 = dev("usb1/1-2", "2E8A", "0013", Some("bad serial!"));
        let other = dev("usb2/2-1", "0bda", "8153", None);
        net("enx0211223344aa", Some(&pi), "unknown");
        net("enx02aabbccddee", Some(&pi2), "down");
        net("enx00e04c680001", Some(&other), "up");
        net("wlan0", None, "up");
        t
    }

    #[test]
    fn finds_only_pi_gadget_interfaces() {
        let t = fake_sys();
        let l = find_pi_links(t.path());
        assert_eq!(l, vec![
            PiLink { ifname: "enx0211223344aa".into(), serial: Some("100000003a0b1c2d".into()), up: true },
            PiLink { ifname: "enx02aabbccddee".into(), serial: None, up: false },
        ]);
        assert!(find_pi_links(&t.path().join("missing")).is_empty());
    }

    #[test]
    fn share_command_is_fixed_and_checked() {
        let a = nmcli_share_args("enx0211223344aa").unwrap();
        assert_eq!(a.join(" "), "connection add type ethernet ifname enx0211223344aa con-name victorious-pi-usb-enx0211223344aa ipv4.method shared ipv6.method disabled connection.autoconnect yes");
        for bad in ["", "-x", "a b", "enx0211223344aabb", "../x", "eth0;rm"] { assert!(nmcli_share_args(bad).is_none(), "{bad}") }
    }

    #[test]
    fn finds_the_pis_address() {
        let leases = "1767000000 02:11:22:33:44:55 10.42.0.77 other *\n1767000000 06:aa:bb:cc:dd:ee 10.42.0.23 pi-vpn 01:06:aa\njunk\n";
        assert_eq!(addresses_from_leases(leases, "pi-vpn"), vec!["10.42.0.23".parse::<Ipv4Addr>().unwrap(), "10.42.0.77".parse().unwrap()]);
        let neigh = "10.42.0.23 lladdr 06:aa:bb:cc:dd:ee REACHABLE\n10.42.0.9 INCOMPLETE\n10.42.0.10 lladdr 06:11:11:11:11:11 FAILED\n";
        assert_eq!(addresses_from_neigh(neigh), vec!["10.42.0.23".parse::<Ipv4Addr>().unwrap()]);
    }
}
