import { useEffect, useState } from "react";
import { api, DownloadResult, PiServerForm, PiUsbLink, Prepared, SavedPi } from "../api";

const PI_IMAGES = { modern: "raspios-lite-arm64", zero: "raspios-lite-armhf" };
const guessTz = () => { try { return Intl.DateTimeFormat().resolvedOptions().timeZone || ""; } catch { return ""; } };

/** Step 1 of a Pi server card: what the Pi should be. Downloads and verifies Raspberry Pi OS Lite,
 *  makes the keys on this PC and prepares the setup files. Writing happens on the next screen. */
export default function PiServer({ preset, onReady }: { preset: { rustdesk: boolean; zero: boolean }; onReady: (iso: DownloadResult, prepared: Prepared, form: PiServerForm) => void }) {
  const [f, setF] = useState<PiServerForm>({
    hostname: preset.rustdesk ? "pi-desk" : "pi-vpn", username: "victor", timezone: guessTz(), wifi_ssid: "", wifi_password: "", wifi_country: "",
    usb_gadget: !preset.zero, wireguard: !preset.rustdesk, wg_port: 51820, wg_devices: ["phone", "laptop"], headscale: false, hs_url: "", hs_port: 8080,
    rustdesk: preset.rustdesk, pi_model: preset.zero ? "zero" : "modern",
  });
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const set = <K extends keyof PiServerForm>(k: K, v: PiServerForm[K]) => setF({ ...f, [k]: v });
  const go = async () => {
    setBusy(true); setError("");
    try {
      const iso = await api.download(PI_IMAGES[f.pi_model]);
      if (!iso.verified) throw new Error("Raspberry Pi OS did not verify");
      const prepared = await api.preparePiServer(f);
      onReady(iso, prepared, f);
    } catch (e) { setError(String(e)); } finally { setBusy(false); }
  };
  return (
    <section>
      <h2>Make a Pi server card</h2>
      <p>Victorious Flash writes Raspberry Pi OS Lite to an SD card and adds setup files. Put the card in the Pi and power it on: it sets itself up on first boot.</p>
      <p>
        <select value={f.pi_model} onChange={(e) => { const zero = e.target.value === "zero"; setF({ ...f, pi_model: zero ? "zero" : "modern", headscale: zero ? false : f.headscale, usb_gadget: !zero }); }}>
          <option value="modern">Pi 5, 4, 3 or Zero 2 W (64-bit)</option>
          <option value="zero">Pi Zero, Zero W or Pi 1 (32-bit)</option>
        </select>
      </p>
      {f.pi_model === "zero" && <p className="muted">A Pi Zero (without W) has no network of its own: plug a USB Ethernet or Wi-Fi adapter into the port marked USB with an OTG cable. For a Wi-Fi adapter, fill in the Wi-Fi fields below.</p>}
      <div className="grid">
        <label className={`card ${f.wireguard ? "sel" : ""}`}><strong><input type="checkbox" checked={f.wireguard} onChange={(e) => set("wireguard", e.target.checked)} /> WireGuard VPN</strong><p>Reach your home network from anywhere. Needs one port forwarded on your router (UDP {f.wg_port}).</p></label>
        <label className={`card ${f.headscale ? "sel" : ""}`}><strong><input type="checkbox" checked={f.headscale} disabled={f.pi_model === "zero"} onChange={(e) => set("headscale", e.target.checked)} /> Headscale</strong><p>Your own Tailscale control server. Outside your home it needs your own domain with HTTPS. 64-bit Pis only.</p></label>
        <label className={`card ${f.rustdesk ? "sel" : ""}`}><strong><input type="checkbox" checked={f.rustdesk} onChange={(e) => set("rustdesk", e.target.checked)} /> RustDesk server</strong><p>Your own remote-desktop server. Only your home network (or your VPN) can reach it; open no router port for it.</p></label>
      </div>
      <h3>The Pi</h3>
      <p><input value={f.hostname} onChange={(e) => set("hostname", e.target.value)} placeholder="pi-vpn" /> name on your network ({f.hostname || "name"}.local)</p>
      <p><input value={f.username} onChange={(e) => set("username", e.target.value)} placeholder="victor" /> user name (SSH key login only; no password)</p>
      <p><input value={f.timezone ?? ""} onChange={(e) => set("timezone", e.target.value)} placeholder="America/New_York" /> time zone</p>
      <p><label><input type="checkbox" checked={f.usb_gadget} onChange={(e) => set("usb_gadget", e.target.checked)} /> Also allow setup over a USB cable (USB gadget mode)</label></p>
      <h3>Wi-Fi (leave empty for a network cable)</h3>
      <p>
        <input value={f.wifi_ssid ?? ""} onChange={(e) => set("wifi_ssid", e.target.value)} placeholder="Wi-Fi name" />
        <input type="password" value={f.wifi_password ?? ""} onChange={(e) => set("wifi_password", e.target.value)} placeholder="Wi-Fi password" autoComplete="off" />
        <input value={f.wifi_country ?? ""} onChange={(e) => set("wifi_country", e.target.value.toUpperCase())} placeholder="US" maxLength={2} size={3} />
      </p>
      {f.wireguard && <>
        <h3>WireGuard</h3>
        <p><input type="number" value={f.wg_port} onChange={(e) => set("wg_port", Number(e.target.value))} /> port</p>
        <p><input value={f.wg_devices.join(", ")} onChange={(e) => set("wg_devices", e.target.value.split(",").map((s) => s.trim()))} size={40} /> devices that may connect (a key is made on this PC for each)</p>
      </>}
      {f.headscale && <>
        <h3>Headscale</h3>
        <p><input value={f.hs_url ?? ""} onChange={(e) => set("hs_url", e.target.value)} placeholder={`https://hs.example.com or http://${f.hostname || "pi-vpn"}.local:${f.hs_port}`} size={44} /> address Tailscale apps will use</p>
        <p><input type="number" value={f.hs_port} onChange={(e) => set("hs_port", Number(e.target.value))} /> port</p>
      </>}
      <p className="muted">Keys: the Pi makes its own WireGuard server key. Your device keys and the SSH key stay on this PC, readable only by you. The Wi-Fi password and the Pi's SSH host key travel on the card once and the Pi wipes them after first boot.</p>
      <button className="primary" disabled={busy || (!f.wireguard && !f.headscale && !f.rustdesk)} onClick={go}>{busy ? "Downloading, verifying and preparing…" : "Download Raspberry Pi OS and prepare the card"}</button>
      {error && <p className="error">{error}</p>}
    </section>
  );
}

/** A Pi plugged into this PC by USB cable (gadget mode): share this PC's internet with it so its
 *  first-boot setup can install everything without Wi-Fi or a network cable. */
function UsbLinks() {
  const [links, setLinks] = useState<PiUsbLink[]>([]);
  const [msg, setMsg] = useState("");
  const [busy, setBusy] = useState(false);
  const refresh = () => api.piUsbLinks().then(setLinks).catch((e) => setMsg(String(e)));
  useEffect(() => { refresh(); const t = setInterval(refresh, 4000); return () => clearInterval(t); }, []);
  const act = async (f: () => Promise<void>) => { setBusy(true); setMsg(""); try { await f(); await refresh(); } catch (e) { setMsg(String(e)); } finally { setBusy(false); } };
  return (
    <>
      <h3>Pi on a USB cable</h3>
      {links.length === 0 && <p className="muted">No Raspberry Pi is plugged in by USB cable. Use the Pi's USB-C port (Pi 4, Pi 5) or the micro-USB port next to HDMI (Pi Zero). Cards made here have USB gadget mode on unless you turned it off.</p>}
      {links.map((l) => (
        <div key={l.ifname} className="card">
          <strong>Raspberry Pi on {l.ifname}</strong>{l.serial && <span className="muted"> (serial {l.serial})</span>}
          <p>{l.shared ? `This PC shares its internet with this Pi${l.addresses.length ? `; the Pi is at ${l.addresses.join(", ")}` : "; waiting for the Pi to take an address"}.` : "Share this PC's internet with the Pi so its first boot can install WireGuard and Headscale without Wi-Fi or a network cable."}</p>
          {!l.shared && <button className="primary" disabled={busy || !l.up} onClick={() => act(() => api.shareWithPi(l.ifname))}>Share this PC's internet with the Pi</button>}
          {l.shared && <button disabled={busy} onClick={() => act(() => api.stopSharingWithPi(l.ifname))}>Stop sharing</button>}
          {!l.up && <p className="muted">The link is not up yet; the Pi may still be booting.</p>}
        </div>
      ))}
      <p className="muted">Sharing uses NetworkManager on this interface only (the Pi gets a 10.42.x.x address and reaches the internet through this PC). It comes back when the same Pi is plugged in again, until you press Stop sharing. If the Pi gets no address, a firewall on this PC may block DHCP; VictorLinux's Pi servers tab opens it for you. If setup had no internet on first boot, the Pi tries again at every boot: unplug and plug the Pi in once after you start sharing.</p>
      {msg && <p className="error">{msg}</p>}
    </>
  );
}

/** The Finish step: the Pi just made here, or any Pi this PC made a card for earlier. */
export function PiFinishScreen({ fresh }: { fresh: SavedPi | null }) {
  const [saved, setSaved] = useState<SavedPi[]>([]);
  const [pick, setPick] = useState<string | null>(fresh?.hostname ?? null);
  useEffect(() => { api.listPiServers().then((l) => { setSaved(l); if (!pick && l.length > 0) setPick(l[0].hostname); }).catch(() => {}); }, []);
  const all = fresh ? [fresh, ...saved.filter((s) => s.hostname !== fresh.hostname)] : saved;
  const pi = all.find((s) => s.hostname === pick) ?? null;
  return (
    <section>
      {all.length > 1 && <p>Pi: <select value={pick ?? ""} onChange={(e) => setPick(e.target.value)}>{all.map((s) => <option key={s.hostname} value={s.hostname}>{s.hostname}</option>)}</select></p>}
      {pi ? <PiServerFinish pi={pi} /> : <p>This PC has not made a Pi server card yet. Make one in step 2.</p>}
      <UsbLinks />
    </section>
  );
}

/** Shown after the card is written: how to finish, and the WireGuard device configs. */
export function PiServerFinish({ pi }: { pi: SavedPi }) {
  const [endpoint, setEndpoint] = useState("");
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState("");
  const [configs, setConfigs] = useState<string[]>([]);
  const [desk, setDesk] = useState<{ key: string; addresses: string[] } | null>(null);
  const fetchConfigs = async () => {
    setBusy(true); setMsg("");
    try { const r = await api.finishPiServer(pi.hostname, endpoint); setConfigs(r.configs); setDesk(r.rustdesk); if (r.configs.length > 0) setMsg(`Saved in ${r.folder}. Import each file in that device's WireGuard app.`); }
    catch (e) { setMsg(String(e)); } finally { setBusy(false); }
  };
  return (
    <>
      <h2>Finish the Pi server {pi.hostname}</h2>
      <ol>
        <li>Put the card in the Pi, connect it to your network, or plug it into this PC by USB cable and share this PC's internet with it below, then power it on.</li>
        <li>Wait a few minutes (longer on a Pi Zero). The first boot installs and sets up {[pi.wireguard && "WireGuard", pi.headscale_url && "Headscale", pi.rustdesk && "the RustDesk server"].filter(Boolean).join(" and ")}.</li>
        <li>Log in from this PC with <code>ssh -i ~/.local/share/victorious-flash/pi-servers/{pi.hostname}/keys/ssh_key {pi.username}@{pi.hostname}.local</code>.</li>
        <li>If something failed, put the card back in this PC and read <code>victorious-setup-result.txt</code> on it.</li>
      </ol>
      {pi.wireguard && <>
        <h3>WireGuard device configs</h3>
        <p><input value={endpoint} onChange={(e) => setEndpoint(e.target.value)} placeholder="your public address, e.g. home.example.com" size={40} /> how devices reach the Pi from outside (empty: at home only, {pi.hostname}.local)</p>
        <button className="primary" disabled={busy} onClick={fetchConfigs}>{busy ? "Asking the Pi…" : "Get the device configs from the Pi"}</button>
        {configs.length > 0 && <ul>{configs.map((c) => <li key={c}><code>{c}</code></li>)}</ul>}
      </>}
      {pi.rustdesk && <>
        <h3>RustDesk server</h3>
        {!desk && <p><button className="primary" disabled={busy} onClick={fetchConfigs}>{busy ? "Asking the Pi…" : "Get the RustDesk address and key from the Pi"}</button></p>}
        {desk && <>
          <p>On each device: RustDesk &gt; Settings &gt; Network &gt; ID/Relay server.</p>
          <ul>
            <li>ID server: <code>{desk.addresses[0] ?? `${pi.hostname}.local`}</code></li>
            <li>Relay server: <code>{desk.addresses[0] ?? `${pi.hostname}.local`}</code></li>
            <li>Key: <code>{desk.key}</code></li>
            <li>API server: leave empty</li>
          </ul>
          <p className="muted">Reserve this address for the Pi on your router, so it does not change.</p>
        </>}
      </>}
      {pi.headscale_url && <p>Headscale: log in to the Pi, make a user and a pre-auth key with the <code>headscale</code> command (Headscale's own docs show how for its version), then use that key in VictorLinux's Mesh tab or a Tailscale app with {pi.headscale_url}.</p>}
      {msg && <p>{msg}</p>}
    </>
  );
}
