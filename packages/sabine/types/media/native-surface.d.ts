export interface NativeSurfaceAttachOptions {
  /**
   * Ancestor to clip the surface's shape out of, for opaque content beneath
   * the element. Nothing inside it can then draw over the surface.
   */
  cutout?: HTMLElement;
}

export interface NativeSurfaceOptions extends NativeSurfaceAttachOptions {
  /**
   * Sends the pointer over the surface, wherever nothing the page draws
   * covers it, and keys once it is clicked or focused, to the app instead of
   * the page.
   */
  input?: boolean;
  /** Lets the desktop's own shortcuts reach the app while the surface has the keys. */
  inhibitShortcuts?: boolean;
}

export type NativeSurfaceEvent = "connect" | "disconnect" | "focus" | "blur" | "pointerlockchange";

/**
 * A hole in the page that the app's native code fills with its own frames,
 * beneath the page and without copies. The app claims it by `id`.
 */
export declare class NativeSurface extends EventTarget {
  static isSupported(): boolean;
  static create(element: Element, options?: NativeSurfaceOptions): Promise<NativeSurface>;
  readonly id: number;
  readonly connected: boolean;
  readonly focused: boolean;
  readonly pointerLocked: boolean;
  attach(element: Element, options?: NativeSurfaceAttachOptions): void;
  detach(): void;
  updateRect(): void;
  focus(): Promise<void>;
  blur(): Promise<void>;
  lockPointer(): Promise<void>;
  unlockPointer(): Promise<void>;
  inhibitShortcuts(enabled: boolean): Promise<void>;
  destroy(): void;
  addEventListener(
    type: NativeSurfaceEvent,
    listener: (event: Event) => void,
    options?: boolean | AddEventListenerOptions,
  ): void;
  removeEventListener(
    type: NativeSurfaceEvent,
    listener: (event: Event) => void,
    options?: boolean | EventListenerOptions,
  ): void;
}
