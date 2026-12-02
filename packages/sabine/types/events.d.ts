import type { Display, PowerSource, SystemAppearance } from "./desktop/system.js";
import type { StoreChangedEvent } from "./storage/store.js";
import type { DownloadEvent } from "./page/downloads.js";
import type {
  GuestDownloadEvent,
  GuestFaviconEvent,
  GuestIdEvent,
  GuestInfo,
  GuestLoadingEvent,
  GuestNavigatedEvent,
  GuestNewWindowEvent,
  GuestShortcutEvent,
  GuestTitleEvent,
  GuestWheelEvent,
} from "./guest.js";

export interface TrayActivateEvent {
  trayId: string;
  /** The menu item chosen, or `null` when the icon itself was activated. */
  itemId: string | null;
  action: string | null;
  /** A checkbox item's new state. */
  checked: boolean | null;
}

export interface GlobalShortcutEvent {
  id: string;
  action: string;
  /** Pass to `appWindow.focus` so the desktop lets the window take focus. */
  activationToken: string | null;
}

/** A global shortcut the desktop did not register, such as one another app holds. */
export interface GlobalShortcutFailedEvent {
  id: string;
  action: string;
  message: string;
}

export interface SingleInstanceEvent {
  policy: "allowMultiple" | "reuseExisting" | "focusExisting";
  /** The arguments the second launch received. */
  arguments: string[];
  workingDirectory: string | null;
  /** Pass to `appWindow.focus` so the desktop lets the window take focus. */
  activationToken: string | null;
}

export interface RendererCrashedEvent {
  /** The guest whose renderer stopped, or an empty string for the app's own page. */
  guestId: string;
  code: number;
  /** Whether Sabine is reloading the page, which it stops doing after three crashes in a minute. */
  recovering: boolean;
}

/** The pen or its eraser end near the screen, sent whenever any of it changes. */
export interface PenEvent {
  tool: "pen" | "eraser";
  /** Whether the tool is close enough to the screen for the window to see it. */
  near: boolean;
  /** Whether the tip or eraser touches the screen. */
  contact: boolean;
  /** Held barrel buttons: 1 is the barrel button, 2 the second one. */
  buttons: number;
  /** Degrees from upright toward the right, from -90 to 90, or `null` when the pen doesn't tell. */
  tiltX: number | null;
  /** Degrees from upright toward the user, from -90 to 90, or `null` when the pen doesn't tell. */
  tiltY: number | null;
}

/** Two fingers turning on a touchpad, sent as they turn. */
export interface TouchpadRotateEvent {
  /** How far they turned since the last event, clockwise. */
  degrees: number;
  /** The pointer, in CSS pixels from the page's top left. */
  x: number;
  y: number;
}

/** A desktop notification the window showed, by its `id`. */
export interface NotificationEvent {
  id: string;
}

/** A click on a notification, or on one of its buttons. */
export interface NotificationClickEvent extends NotificationEvent {
  /** The `action` of the button, or `null` for a click on the notification itself. */
  action: string | null;
  /** What people typed into a reply button's field, or `null`. */
  reply: string | null;
}

export interface NotificationErrorEvent extends NotificationEvent {
  message: string;
}

type Listen<T> = (callback: (payload: T) => void) => () => void;

export declare const events: {
  openUrlsAvailable: Listen<null>;
  trayActivate: Listen<TrayActivateEvent>;
  globalShortcut: Listen<GlobalShortcutEvent>;
  globalShortcutFailed: Listen<GlobalShortcutFailedEvent>;
  singleInstance: Listen<SingleInstanceEvent>;
  rendererCrashed: Listen<RendererCrashedEvent>;
  appearanceChanged: Listen<SystemAppearance>;
  /**
   * The displays connected to the computer, whenever one is connected or
   * disconnected, or changes its bounds, work area, scale or refresh rate.
   */
  displaysChanged: Listen<Display[]>;
  storeChanged: Listen<StoreChangedEvent>;
  pen: Listen<PenEvent>;
  touchpadRotate: Listen<TouchpadRotateEvent>;
  notificationClick: Listen<NotificationClickEvent>;
  notificationClose: Listen<NotificationEvent>;
  notificationError: Listen<NotificationErrorEvent>;
  systemSuspend: Listen<null>;
  systemResume: Listen<null>;
  screenLocked: Listen<null>;
  screenUnlocked: Listen<null>;
  powerSourceChanged: Listen<PowerSource>;
  download: Listen<DownloadEvent>;
  guestCreated: Listen<GuestInfo>;
  guestDestroyed: Listen<GuestIdEvent>;
  guestLoading: Listen<GuestLoadingEvent>;
  guestTitle: Listen<GuestTitleEvent>;
  guestNavigated: Listen<GuestNavigatedEvent>;
  guestNewWindow: Listen<GuestNewWindowEvent>;
  guestDownload: Listen<GuestDownloadEvent>;
  guestShortcut: Listen<GuestShortcutEvent>;
  guestWheel: Listen<GuestWheelEvent>;
  guestFavicon: Listen<GuestFaviconEvent>;
};
