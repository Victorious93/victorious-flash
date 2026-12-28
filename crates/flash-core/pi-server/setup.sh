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

apt_install() {
  local i
  for i in 1 2 3 4 5 6; do
    if apt-get update -q && DEBIAN_FRONTEND=noninteractive apt-get install -y -q "$@"; then return 0; fi
    note "apt attempt $i failed; waiting for the network"
    sleep 20
  done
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
  DEBIAN_FRONTEND=noninteractive apt-get install -y -q "$deb" || dpkg -i "$deb" || return 1
  local cfg="$R/etc/headscale/config.yaml"
  [ -f "$cfg" ] || { note "Headscale config not found at $cfg"; return 1; }
  sed -i -E "s|^server_url:.*|server_url: ${VF_HS_SERVER_URL}|; s|^listen_addr:.*|listen_addr: 0.0.0.0:${VF_HS_PORT}|" "$cfg"
  grep -q "^server_url: ${VF_HS_SERVER_URL}\$" "$cfg" || { note "could not set server_url"; return 1; }
  systemctl enable --now headscale
  rm -f "$deb"
}

systemctl enable --now ssh || note "could not enable ssh"
note "setup start (wireguard=${VF_WIREGUARD} headscale=${VF_HEADSCALE})"
if [ "${VF_WIREGUARD}" = 1 ]; then
  if setup_wireguard; then ok+=("WireGuard VPN on UDP port ${VF_WG_PORT}"); else fail+=("WireGuard"); fi
fi
if [ "${VF_HEADSCALE}" = 1 ]; then
  if setup_headscale; then ok+=("Headscale on TCP port ${VF_HS_PORT}"); else fail+=("Headscale"); fi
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

{
  echo "Victorious Flash Pi server setup, $(date -u +%FT%TZ)"
  echo "Host: $(hostname)"
  for s in "${ok[@]}"; do echo "OK: $s"; done
  for s in "${fail[@]}"; do echo "FAILED: $s (details in $LOG on the Pi)"; done
} >"$RESULT"
chmod 0644 "$RESULT"
note "setup end ok=${#ok[@]} failed=${#fail[@]}"
[ "${#fail[@]}" -eq 0 ]
