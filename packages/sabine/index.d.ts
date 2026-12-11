import type { SabineApi } from "./types/bridge.js";

export * from "./types/activity.js";
export * from "./types/bridge.js";
export * from "./types/desktop/clipboard.js";
export * from "./types/desktop/dialog.js";
export * from "./types/desktop/menu.js";
export * from "./types/events.js";
export * from "./types/desktop/files.js";
export * from "./types/guest.js";
export * from "./types/media/native-surface.js";
export * from "./types/media/native-video.js";
export * from "./types/desktop/print.js";
export * from "./types/page/downloads.js";
export * from "./types/page/spellcheck.js";
export * from "./types/desktop/shell.js";
export * from "./types/desktop/system.js";
export * from "./types/storage/secrets.js";
export * from "./types/storage/store.js";
export * from "./types/desktop/tray.js";
export * from "./types/app/updates.js";
export * from "./types/window/app-window.js";

declare global {
  interface Window {
    sabine?: SabineApi;
  }
}
