import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
export interface Distro { id: string; name: string; version: string; description: string; iso_url: string; checksum_url: string; iso_filename: string; signature_url: string | null; homepage: string; sha256: string | null; kind?: "linux-iso" | "rootforge-os" | "raspberry-pi-os"; gadget?: ("gadget-disk" | "gadget-cdrom")[]; image_format?: "iso" | "img" | "img-xz"; notes?: string | null; }
export interface UsbDevice { name: string; path: string; size: number; model: string; transport: string; mounted: string[]; media: "usb" | "sd"; }
export interface DownloadResult { path: string; sha256: string; verified: boolean; gpg: string; }
export type Mode = "direct" | "usb" | "sd" | "piserver";
export interface PiServerForm { hostname: string; username: string; timezone: string | null; wifi_ssid: string | null; wifi_password: string | null; wifi_country: string | null; usb_gadget: boolean; wireguard: boolean; wg_port: number; wg_devices: string[]; headscale: boolean; hs_url: string | null; hs_port: number; rustdesk: boolean; pi_model: "modern" | "zero"; }
export interface Prepared { boot_files: string; folder: string; wg_devices: string[]; }
export interface Finished { folder: string; configs: string[]; rustdesk: { key: string; addresses: string[] } | null; }
export interface SavedPi { hostname: string; username: string; wireguard: boolean; headscale_url: string | null; rustdesk: boolean; }
export interface PiUsbLink { ifname: string; serial: string | null; up: boolean; shared: boolean; addresses: string[]; }
export const DIRECT_IDS = ["ubuntu", "mint"]; // mirrors flash_core::direct::loopback_recipe
export interface Progress { phase: string; done: number; total: number; }
export const api = {
  listDistros: () => invoke<Distro[]>("list_distros"),
  listDevices: () => invoke<UsbDevice[]>("list_devices"),
  download: (id: string) => invoke<DownloadResult>("download_iso", { id }),
  flash: (iso: string, device: string, typedConfirmation: string, sha256: string, bootFiles: string | null = null) =>
    invoke<string>("flash", { iso, device, typedConfirmation, sha256, bootFiles }),
  startupOptions: () => invoke<{ pi_server: boolean; device: string | null; finish: boolean; rustdesk: boolean; pi_zero: boolean }>("startup_options"),
  preparePiServer: (form: PiServerForm) => invoke<Prepared>("prepare_pi_server", { form }),
  finishPiServer: (hostname: string, endpoint: string) => invoke<Finished>("finish_pi_server", { hostname, endpoint }),
  listPiServers: () => invoke<SavedPi[]>("list_pi_servers"),
  piUsbLinks: () => invoke<PiUsbLink[]>("pi_usb_links"),
  shareWithPi: (ifname: string) => invoke<void>("share_with_pi", { ifname }),
  stopSharingWithPi: (ifname: string) => invoke<void>("stop_sharing_with_pi", { ifname }),
  directEntry: (id: string, isoPath: string) => invoke<string>("direct_entry", { id, isoPath }),
  onProgress: (cb: (p: Progress) => void) => listen<Progress>("progress", (e) => cb(e.payload)),
};
export const fmtBytes = (n: number) => { const u = ["B","KB","MB","GB","TB"]; let i = 0; while (n >= 1024 && i < u.length - 1) { n /= 1024; i++; } return `${n.toFixed(1)} ${u[i]}`; };
