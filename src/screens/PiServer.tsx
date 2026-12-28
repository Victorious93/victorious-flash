import { useState } from "react";
import { api, DownloadResult, PiServerForm, Prepared } from "../api";

const PI_IMAGE = "raspios-lite-arm64";
const guessTz = () => { try { return Intl.DateTimeFormat().resolvedOptions().timeZone || ""; } catch { return ""; } };

/** Step 1 of a Pi server card: what the Pi should be. Downloads and verifies Raspberry Pi OS Lite,
 *  makes the keys on this PC and prepares the setup files. Writing happens on the next screen. */
export default function PiServer({ onReady }: { onReady: (iso: DownloadResult, prepared: Prepared, form: PiServerForm) => void }) {
  const [f, setF] = useState<PiServerForm>({
    hostname: "pi-vpn", username: "victor", timezone: guessTz(), wifi_ssid: "", wifi_password: "", wifi_country: "",
    usb_gadget: true, wireguard: true, wg_port: 51820, wg_devices: ["phone", "laptop"], headscale: false, hs_url: "", hs_port: 8080,
  });
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const set = <K extends keyof PiServerForm>(k: K, v: PiServerForm[K]) => setF({ ...f, [k]: v });
  const go = async () => {
    setBusy(true); setError("");
    try {
      const iso = await api.download(PI_IMAGE);
      if (!iso.verified) throw new Error("Raspberry Pi OS did not verify");
      const prepared = await api.preparePiServer(f);
      onReady(iso, prepared, f);
    } catch (e) { setError(String(e)); } finally { setBusy(false); }
  };
  return (
    <section>
      <h2>Make a Pi server card</h2>
      <p>Victorious Flash writes Raspberry Pi OS Lite (64-bit) to an SD card and adds setup files. Put the card in the Pi and power it on: it sets itself up on first boot. Works on a Pi 5, 4, 3 or Zero 2 W.</p>
      <div className="grid">
        <label className={`card ${f.wireguard ? "sel" : ""}`}><strong><input type="checkbox" checked={f.wireguard} onChange={(e) => set("wireguard", e.target.checked)} /> WireGuard VPN</strong><p>Reach your home network from anywhere. Needs one port forwarded on your router (UDP {f.wg_port}).</p></label>
        <label className={`card ${f.headscale ? "sel" : ""}`}><strong><input type="checkbox" checked={f.headscale} onChange={(e) => set("headscale", e.target.checked)} /> Headscale</strong><p>Your own Tailscale control server. Outside your home it needs your own domain with HTTPS.</p></label>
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
      <button className="primary" disabled={busy || (!f.wireguard && !f.headscale)} onClick={go}>{busy ? "Downloading, verifying and preparing…" : "Download Raspberry Pi OS and prepare the card"}</button>
      {error && <p className="error">{error}</p>}
    </section>
  );
}

/** Shown after the card is written: how to finish, and the WireGuard device configs. */
export function PiServerFinish({ form }: { form: PiServerForm }) {
  const [endpoint, setEndpoint] = useState("");
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState("");
  const [configs, setConfigs] = useState<string[]>([]);
  const fetchConfigs = async () => {
    setBusy(true); setMsg("");
    try { const r = await api.finishPiServer(form.hostname, endpoint); setConfigs(r.configs); setMsg(`Saved in ${r.folder}. Import each file in that device's WireGuard app.`); }
    catch (e) { setMsg(String(e)); } finally { setBusy(false); }
  };
  return (
    <section>
      <h2>Finish the Pi server</h2>
      <ol>
        <li>Put the card in the Pi, connect it to your network (or by USB cable to this PC) and power it on.</li>
        <li>Wait a few minutes. The first boot installs and sets up {[form.wireguard && "WireGuard", form.headscale && "Headscale"].filter(Boolean).join(" and ")}.</li>
        <li>Log in from this PC with <code>ssh -i ~/.local/share/victorious-flash/pi-servers/{form.hostname}/keys/ssh_key {form.username}@{form.hostname}.local</code>.</li>
        <li>If something failed, put the card back in this PC and read <code>victorious-setup-result.txt</code> on it.</li>
      </ol>
      {form.wireguard && <>
        <h3>WireGuard device configs</h3>
        <p><input value={endpoint} onChange={(e) => setEndpoint(e.target.value)} placeholder="your public address, e.g. home.example.com" size={40} /> how devices reach the Pi from outside (empty: at home only, {form.hostname}.local)</p>
        <button className="primary" disabled={busy} onClick={fetchConfigs}>{busy ? "Asking the Pi…" : "Get the device configs from the Pi"}</button>
        {configs.length > 0 && <ul>{configs.map((c) => <li key={c}><code>{c}</code></li>)}</ul>}
      </>}
      {form.headscale && <p>Headscale: log in to the Pi, make a user and a pre-auth key with the <code>headscale</code> command (Headscale's own docs show how for its version), then use that key in VictorLinux's Mesh tab or a Tailscale app with {form.hs_url}.</p>}
      {msg && <p>{msg}</p>}
    </section>
  );
}
