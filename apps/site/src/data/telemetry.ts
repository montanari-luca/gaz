export const PRODUCTION_HOSTS = ["ardia.dev", "www.ardia.dev", "netnyahoo.com", "www.netnyahoo.com"];

export const SITE_SOURCES = ["ardia-site", "netnyahoo-site"];
export const SITE_LIBS = ["ardia-web", "web", "netnyahoo-web"];
export const APP_SOURCES = ["ardia-app", "netnyahoo-app"];
export const APP_LIBS = ["ardia-telemetry", "netnyahoo-telemetry"];
export const DAILY_LIB = "ardia-daily";
export const HISTORY_SOURCE = "posthog-cloud";

export const SITE_EVENTS = [
  "download_clicked",
  "github_clicked",
  "discord_clicked",
  "donate_clicked",
  "sponsor_clicked",
  "notify_clicked",
  "screenshot_opened",
  "section_viewed",
  "press_kit_opened",
  "press_kit_downloaded",
  "release_notes_viewed",
  "send_to_mac_clicked",
  "testflight_clicked",
  "android_apk_clicked",
  "mac_link_visit",
  "non_mac_visit",
] as const;
export type SiteEvent = (typeof SITE_EVENTS)[number];

export const AUTO_EVENTS = [
  "$pageview",
  "$pageleave",
  "$autocapture",
  "$rageclick",
  "$dead_click",
  "$dead_swipe",
  "$exception",
  "$web_vitals",
  "$feature_flag_called",
  "$experiment_exposure",
  "$replay_chunk",
] as const;

export type ChosenDevice = "mac" | "phone";
const DEVICE_BEFORE_ARDIA_DEVICE: Record<ChosenDevice, (prop: (key: string) => string) => string> = {
  mac: (prop) => `${prop("$os")} = 'Mac OS X' AND ${prop("$device_type")} = 'Desktop'`,
  phone: (prop) => `${prop("$device_type")} IN ('Mobile', 'Tablet')`,
};
export const visitorOnSql = (device: ChosenDevice, prop: (key: string) => string) =>
  `if(${prop("ardia_device")} = '', ${DEVICE_BEFORE_ARDIA_DEVICE[device](prop)}, ${prop("ardia_device")} = '${device}')`;

export const EXTENSION_FRAME = /^(chrome|moz|safari(-web)?)-extension:/;

export function classifyNoise({ message, frames, userAgent }: { message: string; frames: { filename?: string; function?: string }[]; userAgent: string }) {
  if (/^Script error\.?$/.test(message)) return "cross-origin Script error.";
  if (frames.some((f) => EXTENSION_FRAME.test(f.filename ?? ""))) return "browser extension";
  const origin = frames[frames.length - 1];
  if (origin?.filename === "<anonymous>" && origin.function === "addEL_hook" && message === "Cannot read properties of null (reading 'tagName')") {
    return "injected event listener";
  }
  if (/webkit\.messageHandlers|Twitter for|Instagram|FBAN|FBAV/.test(message + userAgent)) return "in-app browser";
  if (/Non-Error promise rejection captured with value: \{\}/.test(message)) return "Safari empty promise rejection (known)";
  if (/ResizeObserver loop/.test(message)) return "ResizeObserver";
  if (/Load failed|Failed to fetch|NetworkError|network error/i.test(message)) return "network drop";
  if (/wallet|ethereum|solana|metamask|LavaMoat/i.test(message)) return "wallet extension";
  return null;
}

export const REPLAY_SESSION = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
export const REPLAY_OBJECT = /^(\d+)\.json(\.gz)?$/;
