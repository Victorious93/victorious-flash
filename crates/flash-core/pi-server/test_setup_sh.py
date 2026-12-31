#!/usr/bin/env python3
"""Runs setup.sh against a fake root with stub commands, so its file handling is tested on any PC.

Usage: python3 -I test_setup_sh.py <dir with user-data from `write_samples_for_ci`>
What it does NOT test: real apt, WireGuard, nftables, Headscale or systemd. Those need a Pi.
"""
import hashlib, os, stat, subprocess, sys, tempfile, unittest

import yaml

HERE = os.path.dirname(os.path.abspath(__file__))
SETUP = os.path.join(HERE, "..", "..", "..", "catalog", "pi-server", "setup.sh")
SAMPLES = sys.argv.pop(1) if len(sys.argv) > 1 else os.environ["VF_PI_SAMPLES"]

STUBS = {
    # apt fails like it does with no internet when $VF_ROOT/apt_ok holds 0; dpkg then fails too.
    "apt-get": 'echo "apt-get $*" >>"$VF_ROOT/calls"\n[ "$(cat "$VF_ROOT/apt_ok")" = 1 ]\n',
    "dpkg": 'echo "dpkg $*" >>"$VF_ROOT/calls"\n[ "$(cat "$VF_ROOT/apt_ok")" = 1 ]\n',
    "systemctl": 'echo "systemctl $*" >>"$VF_ROOT/calls"\n',
    "sysctl": 'echo "sysctl $*" >>"$VF_ROOT/calls"\n',
    "nft": 'echo "nft $*" >>"$VF_ROOT/calls"\n',
    "sleep": "true\n",
    # Deterministic fake keys; real wg is not needed to test file handling.
    "wg": 'case "$1" in genkey) echo "c2VydmVyLXByaXZhdGUta2V5LWZvci10ZXN0cy0wMDA=";; pubkey) cat >/dev/null; echo "c2VydmVyLXB1YmxpYy1rZXktZm9yLXRlc3RzLTAwMDA=";; esac\n',
}


class SetupSh(unittest.TestCase):
    def run_setup(self, deb_ok=True, apt_ok=True, root=None):
        if root is not None:  # a later boot on the same Pi
            e = dict(os.environ, VF_ROOT=root, VF_APT_TRIES="2", PATH=f"{root}/stubs:{os.environ['PATH']}")
            open(f"{root}/apt_ok", "w").write("1" if apt_ok else "0")
            return root, subprocess.run(["bash", SETUP], env=e, capture_output=True, text=True)
        root = tempfile.mkdtemp()
        os.makedirs(f"{root}/etc/victorious-pi"); os.makedirs(f"{root}/var/log"); os.makedirs(f"{root}/etc/sysctl.d")
        os.makedirs(f"{root}/etc/headscale"); os.makedirs(f"{root}/boot/firmware/victorious")
        ud = yaml.safe_load(open(f"{SAMPLES}/user-data"))
        env = next(f["content"] for f in ud["write_files"] if f["path"] == "/etc/victorious-pi/setup.env")
        deb = b"not really a deb"
        sha = hashlib.sha256(deb).hexdigest() if deb_ok else "0" * 64
        env = "\n".join(l if not l.startswith("VF_HS_DEB_SHA256=") else f"VF_HS_DEB_SHA256='{sha}'" for l in env.splitlines()) + "\n"
        open(f"{root}/etc/victorious-pi/setup.env", "w").write(env)
        open(f"{root}/boot/firmware/victorious/headscale.deb", "wb").write(deb)
        open(f"{root}/boot/firmware/user-data", "w").write(open(f"{SAMPLES}/user-data").read())
        open(f"{root}/boot/firmware/network-config", "w").write(open(f"{SAMPLES}/network-config").read())
        open(f"{root}/etc/headscale/config.yaml", "w").write("server_url: http://127.0.0.1:8080\nlisten_addr: 127.0.0.1:8080\nother: kept\n")
        bin_ = f"{root}/stubs"; os.makedirs(bin_)
        for name, body in STUBS.items():
            p = f"{bin_}/{name}"; open(p, "w").write("#!/bin/bash\n" + body); os.chmod(p, 0o755)
        open(f"{root}/apt_ok", "w").write("1" if apt_ok else "0")
        e = dict(os.environ, VF_ROOT=root, VF_APT_TRIES="2", PATH=f"{bin_}:{os.environ['PATH']}")
        r = subprocess.run(["bash", SETUP], env=e, capture_output=True, text=True)
        return root, r

    def test_wireguard_and_headscale(self):
        root, r = self.run_setup()
        self.assertEqual(r.returncode, 0, open(f"{root}/var/log/victorious-pi-setup.log").read())
        conf = open(f"{root}/etc/wireguard/wg0.conf").read()
        self.assertIn("ListenPort = 51820", conf)
        self.assertIn("AllowedIPs = 10.66.0.2/32", conf)
        self.assertIn("AllowedIPs = 10.66.0.3/32", conf)
        self.assertIn("PostUp = wg set %i private-key /etc/wireguard/server.key", conf)
        self.assertNotIn("PrivateKey", conf)
        self.assertEqual(stat.S_IMODE(os.stat(f"{root}/etc/wireguard/server.key").st_mode), 0o600)
        self.assertEqual(stat.S_IMODE(os.stat(f"{root}/etc/wireguard/wg0.conf").st_mode), 0o600)
        # The server's public key is left on the card for the PC; the private key never is.
        self.assertTrue(os.path.exists(f"{root}/boot/firmware/victorious-wireguard-server.pub"))
        hs = open(f"{root}/etc/headscale/config.yaml").read()
        self.assertIn("server_url: https://hs.example.com\n", hs)
        self.assertIn("listen_addr: 0.0.0.0:8080\n", hs)
        self.assertIn("other: kept", hs)
        self.assertFalse(os.path.exists(f"{root}/boot/firmware/victorious/headscale.deb"))
        result = open(f"{root}/boot/firmware/victorious-setup-result.txt").read()
        self.assertIn("OK: WireGuard VPN on UDP port 51820", result)
        self.assertIn("OK: Headscale on TCP port 8080", result)
        calls = open(f"{root}/calls").read()
        self.assertIn("systemctl enable --now wg-quick@wg0", calls)
        self.assertIn("systemctl enable --now headscale", calls)
        self.assertIn("systemctl enable --now ssh", calls)
        self.check_wiped(root)

    def rustdesk_root(self, tamper=False):
        """A fake card that asks for only the RustDesk server, with a stub key tool."""
        root = tempfile.mkdtemp()
        for d in ("etc/victorious-pi", "var/log", "boot/firmware/victorious", "stubs"):
            os.makedirs(f"{root}/{d}")
        files = {"hbbs": b"#!/bin/sh\n", "hbbr": b"#!/bin/sh\n",
                 "rustdesk-utils": b"#!/bin/sh\necho 'Public Key:  cHVibGljLWtleQ=='\necho 'Secret Key:  c2VjcmV0LWtleQ=='\n"}
        env = "VF_WIREGUARD='0'\nVF_HEADSCALE='0'\nVF_RUSTDESK='1'\n"
        for name, body in files.items():
            var = "VF_RD_%s_SHA256" % ("UTILS" if name == "rustdesk-utils" else name.upper())
            env += f"{var}='{hashlib.sha256(body).hexdigest()}'\n"
            open(f"{root}/boot/firmware/victorious/rustdesk-{name}.bin", "wb").write(body + (b"x" if tamper else b""))
        open(f"{root}/etc/victorious-pi/setup.env", "w").write(env)
        for name, body in STUBS.items():
            p = f"{root}/stubs/{name}"; open(p, "w").write("#!/bin/bash\n" + body); os.chmod(p, 0o755)
        open(f"{root}/apt_ok", "w").write("1")
        e = dict(os.environ, VF_ROOT=root, VF_APT_TRIES="2", PATH=f"{root}/stubs:{os.environ['PATH']}")
        return root, subprocess.run(["bash", SETUP], env=e, capture_output=True, text=True)

    def test_rustdesk_server(self):
        root, r = self.rustdesk_root()
        self.assertEqual(r.returncode, 0, open(f"{root}/var/log/victorious-pi-setup.log").read())
        data = f"{root}/var/lib/victorious-rustdesk"
        self.assertEqual(stat.S_IMODE(os.stat(f"{data}/id_ed25519").st_mode), 0o600)
        self.assertEqual(open(f"{root}/boot/firmware/victorious-rustdesk-key.pub").read(), "cHVibGljLWtleQ==")
        result = open(f"{root}/boot/firmware/victorious-setup-result.txt").read()
        self.assertIn("OK: RustDesk server, key cHVibGljLWtleQ==", result)
        self.assertNotIn("c2VjcmV0", result)
        for unit in ("hbbs", "hbbr"):
            text = open(f"{root}/etc/systemd/system/victorious-rustdesk-{unit}.service").read()
            self.assertIn(f"ExecStart=/usr/local/lib/victorious-rustdesk/{unit} -k _\n", text)
            self.assertIn("IPAddressDeny=any\n", text)
            self.assertIn("WorkingDirectory=%S/victorious-rustdesk-" + unit, text)
            self.assertIn("Requires=victorious-rustdesk-firewall.service", text)
        self.assertIn("drop", open(f"{root}/etc/victorious-rustdesk/firewall.nft").read())
        calls = open(f"{root}/calls").read()
        self.assertIn("systemctl enable --now victorious-rustdesk-hbbs.service victorious-rustdesk-hbbr.service", calls)
        self.assertEqual([f for f in os.listdir(f"{root}/boot/firmware/victorious") if f.startswith("rustdesk-")], [])

    def test_tampered_rustdesk_binary_is_refused(self):
        root, r = self.rustdesk_root(tamper=True)
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("FAILED: RustDesk server", open(f"{root}/boot/firmware/victorious-setup-result.txt").read())
        self.assertFalse(os.path.exists(f"{root}/etc/systemd/system/victorious-rustdesk-hbbs.service"))

    def test_bad_headscale_package_is_refused_and_reported(self):
        root, r = self.run_setup(deb_ok=False)
        self.assertNotEqual(r.returncode, 0)
        result = open(f"{root}/boot/firmware/victorious-setup-result.txt").read()
        self.assertIn("FAILED: Headscale", result)
        self.assertIn("OK: WireGuard", result)
        self.assertNotIn("systemctl enable --now headscale", open(f"{root}/calls").read())
        self.check_wiped(root)  # secrets are wiped even when a part failed

    def test_no_internet_waits_and_retries_at_next_boot(self):
        root, r = self.run_setup(apt_ok=False)
        self.assertNotEqual(r.returncode, 0)
        result = open(f"{root}/boot/firmware/victorious-setup-result.txt").read()
        self.assertIn("WAITING: WireGuard (no internet yet", result)
        self.assertNotIn("FAILED", result)
        self.assertTrue(os.path.exists(f"{root}/etc/victorious-pi/retry"))
        unit = open(f"{root}/etc/systemd/system/victorious-pi-setup.service").read()
        self.assertIn("ExecStart=/usr/local/sbin/victorious-pi-setup", unit)
        self.assertIn("ConditionPathExists=/etc/victorious-pi/retry", unit)
        self.assertIn("systemctl enable victorious-pi-setup.service", open(f"{root}/calls").read())
        self.check_wiped(root)  # secrets leave the card on the first boot even without internet
        # Next boot, with internet (the PC now shares its connection over the USB cable).
        root, r = self.run_setup(root=root)
        self.assertEqual(r.returncode, 0, open(f"{root}/var/log/victorious-pi-setup.log").read())
        result = open(f"{root}/boot/firmware/victorious-setup-result.txt").read()
        self.assertIn("OK: WireGuard VPN on UDP port 51820", result)
        self.assertIn("OK: Headscale", result)
        self.assertFalse(os.path.exists(f"{root}/etc/victorious-pi/retry"))
        self.assertFalse(os.path.exists(f"{root}/etc/systemd/system/victorious-pi-setup.service"))
        self.assertIn("systemctl disable victorious-pi-setup.service", open(f"{root}/calls").read())

    def check_wiped(self, root):
        for f in ("user-data", "network-config"):
            text = open(f"{root}/boot/firmware/{f}").read()
            self.assertNotIn("PRIVATE KEY", text)
            self.assertNotIn("password", text)
        self.assertTrue(os.path.exists(f"{root}/etc/cloud/cloud-init.disabled"))
        log = open(f"{root}/var/log/victorious-pi-setup.log").read()
        self.assertNotIn("c2VydmVyLXByaXZhdGU", log)  # the WireGuard private key is never logged


if __name__ == "__main__":
    unittest.main(verbosity=2)
