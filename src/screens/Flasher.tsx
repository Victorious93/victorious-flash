import { useEffect, useState } from "react";
import { api, DownloadResult, fmtBytes, UsbDevice } from "../api";
/** Shared USB / SD writer. `media` only filters which removable disks are offered; the pkexec helper re-validates either way. */
export default function Flasher({ iso, media, onDone, bootFiles = null, preselect = null }: { iso: DownloadResult | null; media: "usb" | "sd"; onDone: () => void; bootFiles?: string | null; preselect?: string | null }) {
  const label = media === "sd" ? "SD card" : "USB drive";
  const [devices, setDevices] = useState<UsbDevice[]>([]);
  const [dev, setDev] = useState<UsbDevice | null>(null);
  const [typed, setTyped] = useState("");
  const [status, setStatus] = useState("");
  const [busy, setBusy] = useState(false);
  // A preselected card (from VictorLinux) is only picked if it is in the eligible list; the typed name is still required.
  const refresh = () => api.listDevices().then((ds) => { const list = ds.filter((d) => d.media === media); setDevices(list);
    const p = preselect ? list.find((d) => d.path === preselect) : undefined; if (p) setDev((cur) => cur ?? p); }).catch((e) => setStatus(String(e)));
  useEffect(() => { refresh(); setDev(null); }, [media]);
  if (!iso) return <section><h2>Flash {label}</h2><p>Download and verify an image first.</p></section>;
  const confirmed = !!dev && (typed.trim() === dev.name || typed.trim() === dev.path);
  const flash = async () => {
    if (!dev) return; setBusy(true); setStatus("Writing… you'll be asked for your password.");
    try { await api.flash(iso.path, dev.path, typed, iso.sha256, bootFiles); setStatus(bootFiles ? "Done! Written, read-back verified, and the Pi server setup files are on the card." : "Done! Written and read-back verified."); onDone(); }
    catch (e) { setStatus(`Failed: ${e}`); } finally { setBusy(false); }
  };
  return (
    <section>
      <h2>Flash {label}</h2>
      {bootFiles && <p>After writing, the Pi server setup files are added to the card and read back.</p>}
      <p>Image: <code>{iso.path}</code> — SHA-256 ✔ {iso.verified ? "verified" : "NOT verified"} · Signature: {iso.gpg}</p>
      <div className="row"><h3>{media === "sd" ? "SD cards" : "Removable USB drives"}</h3><button onClick={refresh}>Refresh</button></div>
      {devices.length === 0 && <p>No {label}s found. Internal disks, eMMC and system disks are never shown.</p>}
      {devices.map((d) => (
        <label key={d.path} className={`device ${dev?.path === d.path ? "sel" : ""}`}>
          <input type="radio" name="dev" checked={dev?.path === d.path} onChange={() => { setDev(d); setTyped(""); }} />
          <strong>{d.path}</strong> {d.model || label} · {fmtBytes(d.size)} {d.mounted.length > 0 && <em>(mounted: {d.mounted.join(", ")})</em>}
        </label>
      ))}
      {dev && (
        <div className="danger">
          <p>⚠ ALL DATA on <strong>{dev.path}</strong> ({dev.model}, {fmtBytes(dev.size)}) will be destroyed. Type <code>{dev.name}</code> to confirm.</p>
          <input value={typed} onChange={(e) => setTyped(e.target.value)} placeholder={dev.name} />
          <button className="primary danger-btn" disabled={!confirmed || busy} onClick={flash}>Erase & flash</button>
        </div>
      )}
      {status && <p>{status}</p>}
    </section>
  );
}
