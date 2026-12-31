#!/bin/bash
# Victorious Flash: one-time Raspberry Pi server setup, run by cloud-init on first boot.
# Settings come from /etc/victorious-pi/setup.env (written from the card's user-data).
# Secrets are never printed. Results go to /boot/firmware/victorious-setup-result.txt
# so you can read them on a PC by putting the card back in.
set -euo pipefail
umask 077
# VF_ROOT is only set by the test harness (tests/setup-sh-test.sh); on the Pi it is empty.
R="${VF_ROOT:-}"
ENV=$R/etc/victorious-pi/setup.env
BOOT=$R/boot/firmware
RESULT=$BOOT/victorious-setup-result.txt
LOG=$R/var/log/victorious-pi-setup.log
exec >>"$LOG" 2>&1
# shellcheck source=/dev/null
. "$ENV"

ok=()
fail=()
note() { printf '%s %s\n' "$(date -u +%FT%TZ)" "$*"; }

# Set when a step failed for want of internet; the setup then runs again at every boot until it has finished.
NEED_NET=0
RETRY_FLAG=$R/etc/victorious-pi/retry
RETRY_UNIT=$R/etc/systemd/system/victorious-pi-setup.service

# Waits up to about 10 minutes for internet: over a USB cable the PC may start sharing its connection
# only after the Pi has booted.
apt_install() {
  local i
  for i in $(seq 1 "${VF_APT_TRIES:-30}"); do
    if apt-get update -q && DEBIAN_FRONTEND=noninteractive apt-get install -y -q "$@"; then return 0; fi
    note "apt attempt $i failed; waiting for the network"
    sleep 20
  done
  NEED_NET=1
  return 1
}

setup_wireguard() {
  apt_install wireguard-tools nftables || return 1
  install -d -m 0700 "$R/etc/wireguard"
  if [ ! -s "$R/etc/wireguard/server.key" ]; then
    wg genkey >"$R/etc/wireguard/server.key"
  fi
  chmod 0600 "$R/etc/wireguard/server.key"
  wg pubkey <"$R/etc/wireguard/server.key" >"$R/etc/wireguard/server.pub"
  chmod 0644 "$R/etc/wireguard/server.pub"
  {
    echo "[Interface]"
    echo "Address = ${VF_WG_SERVER_ADDR}/24"
    echo "ListenPort = ${VF_WG_PORT}"
    echo "PostUp = wg set %i private-key /etc/wireguard/server.key"
    echo "PostUp = nft add table ip victorious_wg; nft add chain ip victorious_wg postrouting '{ type nat hook postrouting priority 100 ; }'; nft add rule ip victorious_wg postrouting ip saddr ${VF_WG_SUBNET} oifname != \"%i\" masquerade"
    echo "PostDown = nft delete table ip victorious_wg"
    local entry name pub ip
    for entry in ${VF_WG_PEERS}; do
      IFS=, read -r name pub ip <<<"$entry"
      echo ""
      echo "# ${name}"
      echo "[Peer]"
      echo "PublicKey = ${pub}"
      echo "AllowedIPs = ${ip}/32"
    done
  } >"$R/etc/wireguard/wg0.conf"
  chmod 0600 "$R/etc/wireguard/wg0.conf"
  echo "net.ipv4.ip_forward = 1" >"$R/etc/sysctl.d/90-victorious-wireguard.conf"
  sysctl -q -p "$R/etc/sysctl.d/90-victorious-wireguard.conf"
  systemctl enable --now wg-quick@wg0
  # The public key is not secret: leave a copy where a PC can read it from the card.
  cp "$R/etc/wireguard/server.pub" "$BOOT/victorious-wireguard-server.pub"
}

setup_headscale() {
  local deb="$BOOT/victorious/headscale.deb"
  [ -s "$deb" ] || { note "Headscale package missing from the card"; return 1; }
  echo "${VF_HS_DEB_SHA256}  ${deb}" | sha256sum -c --quiet - || { note "Headscale package checksum mismatch"; return 1; }
  # The package may install without internet when nothing it needs is missing.
  local before=$NEED_NET
  if ! apt_install "$deb"; then dpkg -i "$deb" || return 1; NEED_NET=$before; fi
  local cfg="$R/etc/headscale/config.yaml"
  [ -f "$cfg" ] || { note "Headscale config not found at $cfg"; return 1; }
  sed -i -E "s|^server_url:.*|server_url: ${VF_HS_SERVER_URL}|; s|^listen_addr:.*|listen_addr: 0.0.0.0:${VF_HS_PORT}|" "$cfg"
  grep -q "^server_url: ${VF_HS_SERVER_URL}\$" "$cfg" || { note "could not set server_url"; return 1; }
  systemctl enable --now headscale
  rm -f "$deb"
}

# A private RustDesk server (ID server hbbs and relay hbbr) for your own devices. The binaries come on the card
# (checked against the SHA-256 the PC pinned), the server key is made here, and only private addresses get in.
setup_rustdesk() {
  local src="$BOOT/victorious" lib="$R/usr/local/lib/victorious-rustdesk" data="$R/var/lib/victorious-rustdesk" b want
  for b in hbbs hbbr rustdesk-utils; do
    case "$b" in hbbs) want=$VF_RD_HBBS_SHA256 ;; hbbr) want=$VF_RD_HBBR_SHA256 ;; *) want=$VF_RD_UTILS_SHA256 ;; esac
    # Already installed by an earlier boot that was still waiting for the network.
    if [ -s "$src/rustdesk-$b.bin" ]; then
      echo "${want}  $src/rustdesk-$b.bin" | sha256sum -c --quiet - || { note "RustDesk $b checksum mismatch"; return 1; }
      install -d -m 0755 "$lib" && install -m 0755 "$src/rustdesk-$b.bin" "$lib/$b" || return 1
    fi
    [ -x "$lib/$b" ] || { note "RustDesk $b missing from the card"; return 1; }
  done
  if ! command -v nft >/dev/null; then apt_install nftables || return 1; fi

  # The folder can be listed so the PC can read the public key; the secret key inside stays root-only.
  install -d -m 0755 "$data"
  if [ ! -s "$data/id_ed25519" ]; then
    local i out secret public
    for i in $(seq 1 50); do
      out=$("$lib/rustdesk-utils" genkeypair) || return 1
      public=$(sed -n 's/^Public Key: *//p' <<<"$out")
      secret=$(sed -n 's/^Secret Key: *//p' <<<"$out")
      case "$public" in */*|*:*) continue ;; esac   # like upstream: keys you can type and share
      break
    done
    if [ -z "$public" ] || [ -z "$secret" ]; then note "could not make the RustDesk server key"; return 1; fi
    case "$public" in */*|*:*) note "could not make the RustDesk server key"; return 1 ;; esac
    printf '%s' "$secret" >"$data/id_ed25519"
    printf '%s' "$public" >"$data/id_ed25519.pub"
  fi
  chmod 0600 "$data/id_ed25519"
  chmod 0644 "$data/id_ed25519.pub"

  # Its own table and service: nothing else on the Pi (SSH, WireGuard) is touched. Public addresses never reach
  # the server, even if a router forwards the ports to it.
  mkdir -p "$R/etc/victorious-rustdesk" "$R/etc/systemd/system"
  cat >"$R/etc/victorious-rustdesk/firewall.nft" <<'NFT'
table inet victorious_rustdesk
delete table inet victorious_rustdesk
table inet victorious_rustdesk {
  chain input {
    type filter hook input priority -5; policy accept;
    iif lo accept
    tcp dport { 21118, 21119 } drop
    ip saddr != { 10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16, 100.64.0.0/10 } tcp dport { 21115, 21116, 21117 } drop
    ip saddr != { 10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16, 100.64.0.0/10 } udp dport 21116 drop
    meta nfproto ipv6 tcp dport { 21115, 21116, 21117 } drop
    meta nfproto ipv6 udp dport 21116 drop
  }
}
NFT
  cat >"$R/etc/systemd/system/victorious-rustdesk-firewall.service" <<'UNIT'
[Unit]
Description=Victorious RustDesk server: private networks only
After=nftables.service
PartOf=nftables.service

[Service]
Type=oneshot
RemainAfterExit=yes
ExecStart=/usr/sbin/nft -f /etc/victorious-rustdesk/firewall.nft

[Install]
WantedBy=multi-user.target
UNIT
  local unit
  for unit in hbbs hbbr; do
    cat >"$R/etc/systemd/system/victorious-rustdesk-$unit.service" <<UNIT
[Unit]
Description=Victorious RustDesk server ($unit)
# Without the firewall there is no server.
Requires=victorious-rustdesk-firewall.service
After=network-online.target victorious-rustdesk-firewall.service
Wants=network-online.target

[Service]
DynamicUser=yes
StateDirectory=victorious-rustdesk-$unit
WorkingDirectory=%S/victorious-rustdesk-$unit
LoadCredential=id_ed25519:/var/lib/victorious-rustdesk/id_ed25519
LoadCredential=id_ed25519.pub:/var/lib/victorious-rustdesk/id_ed25519.pub
ExecStartPre=/bin/ln -sfn %d/id_ed25519 id_ed25519
ExecStartPre=/bin/ln -sfn %d/id_ed25519.pub id_ed25519.pub
# -k _ makes both servers require the key (the relay accepts anyone without it)
ExecStart=/usr/local/lib/victorious-rustdesk/$unit -k _
IPAddressDeny=any
IPAddressAllow=localhost link-local 10.0.0.0/8 172.16.0.0/12 192.168.0.0/16 100.64.0.0/10
CapabilityBoundingSet=
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
PrivateDevices=yes
RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX AF_NETLINK
MemoryDenyWriteExecute=yes
Restart=on-failure
RestartSec=10

[Install]
WantedBy=multi-user.target
UNIT
  done
  chmod 0644 "$R"/etc/systemd/system/victorious-rustdesk-*.service
  systemctl daemon-reload
  systemctl enable --now victorious-rustdesk-firewall.service || return 1
  systemctl enable --now victorious-rustdesk-hbbs.service victorious-rustdesk-hbbr.service || return 1
  # The public key is not secret: leave a copy where a PC can read it from the card.
  cp "$data/id_ed25519.pub" "$BOOT/victorious-rustdesk-key.pub"
  rm -f "$src"/rustdesk-*.bin
}

systemctl enable --now ssh || note "could not enable ssh"
note "setup start (wireguard=${VF_WIREGUARD} headscale=${VF_HEADSCALE} rustdesk=${VF_RUSTDESK:-0})"
if [ "${VF_WIREGUARD}" = 1 ]; then
  if setup_wireguard; then ok+=("WireGuard VPN on UDP port ${VF_WG_PORT}"); else fail+=("WireGuard"); fi
fi
if [ "${VF_HEADSCALE}" = 1 ]; then
  if setup_headscale; then ok+=("Headscale on TCP port ${VF_HS_PORT}"); else fail+=("Headscale"); fi
fi
if [ "${VF_RUSTDESK:-0}" = 1 ]; then
  if setup_rustdesk; then ok+=("RustDesk server, key $(cat "$R/var/lib/victorious-rustdesk/id_ed25519.pub")"); else fail+=("RustDesk server"); fi
fi

# Done with the card's setup files: cloud-init must not run again, and the Wi-Fi password and
# SSH host key are wiped from the boot partition (they now live only in the Pi's own system).
mkdir -p "$R/etc/cloud/cloud.cfg.d"
echo "network: {config: disabled}" >"$R/etc/cloud/cloud.cfg.d/99-victorious-network.cfg"
touch "$R/etc/cloud/cloud-init.disabled"
for f in user-data network-config; do
  if [ -f "$BOOT/$f" ]; then
    printf '#cloud-config\n# Used once by Victorious Flash setup and wiped.\n' >"$BOOT/$f"
  fi
done
sync

# No internet yet (for example a USB cable without sharing turned on on the PC): try again at every
# boot until every part has worked. A part that failed for another reason is not retried.
if [ "${#fail[@]}" -gt 0 ] && [ "$NEED_NET" = 1 ]; then
  touch "$RETRY_FLAG"
  mkdir -p "$(dirname "$RETRY_UNIT")"
  cat >"$RETRY_UNIT" <<'UNIT'
[Unit]
Description=Victorious Flash Pi server setup (runs again until it has finished)
Wants=network-online.target
After=network-online.target
ConditionPathExists=/etc/victorious-pi/retry

[Service]
Type=oneshot
ExecStart=/usr/local/sbin/victorious-pi-setup
TimeoutStartSec=20min

[Install]
WantedBy=multi-user.target
UNIT
  chmod 0644 "$RETRY_UNIT"
  systemctl enable victorious-pi-setup.service || note "could not enable the retry service"
elif [ -e "$RETRY_FLAG" ]; then
  rm -f "$RETRY_FLAG"
  systemctl disable victorious-pi-setup.service || true
  rm -f "$RETRY_UNIT"
fi

{
  echo "Victorious Flash Pi server setup, $(date -u +%FT%TZ)"
  echo "Host: $(hostname)"
  for s in "${ok[@]}"; do echo "OK: $s"; done
  if [ "$NEED_NET" = 1 ]; then
    for s in "${fail[@]}"; do echo "WAITING: $s (no internet yet; it tries again at every boot)"; done
  else
    for s in "${fail[@]}"; do echo "FAILED: $s (details in $LOG on the Pi)"; done
  fi
} >"$RESULT"
chmod 0644 "$RESULT"
note "setup end ok=${#ok[@]} failed=${#fail[@]}"
[ "${#fail[@]}" -eq 0 ]
