/** @typedef {import("../../types/media/native-surface.js").NativeSurfaceOptions} NativeSurfaceOptions */
/** @typedef {import("../../types/media/native-surface.js").NativeSurfaceAttachOptions} NativeSurfaceAttachOptions */
/** @typedef {import("./layout.js").Placement} Placement */
/** @typedef {{ id: number, type: string, [field: string]: any }} SurfaceEvent */

import { HIDDEN, LayoutTracker, samePlacement } from "./layout.js";

const EVENT = "sabine.surface";
const CREATE = "sabine.surface.create";

/** @type {Map<number, NativeSurface>} */
const surfaces = new Map();
/** @type {(() => void) | null} */
let listening = null;

function bridge() {
  const bridge = globalThis.window?.sabine?.bridge;
  if (!bridge?.__native) {
    throw new Error("Native surfaces only work inside a Sabine window.");
  }
  return bridge;
}

/**
 * A hole in the page that the app's native code fills with its own frames,
 * beneath the page and without copies. The app claims it by `id`.
 */
export class NativeSurface extends EventTarget {
  /** Whether this window can place native surfaces. */
  static isSupported() {
    return Boolean(globalThis.window?.sabine?.bridge?.commands?.includes(CREATE));
  }

  /**
   * @param {Element} element
   * @param {NativeSurfaceOptions} [options]
   * @returns {Promise<NativeSurface>}
   */
  static async create(element, options = {}) {
    const native = bridge();
    listening ??= native.listen(EVENT, (event) => {
      const payload = /** @type {SurfaceEvent} */ (event);
      surfaces.get(payload.id)?._receive(payload);
    });
    const { id } = /** @type {{ id: number }} */ (
      await native.invoke(CREATE, {
        input: Boolean(options.input),
        inhibitShortcuts: Boolean(options.inhibitShortcuts),
      })
    );
    const surface = new NativeSurface(id);
    surfaces.set(id, surface);
    surface.attach(element, options);
    return surface;
  }

  #id;
  #connected = false;
  #focused = false;
  #pointerLocked = false;
  /** @type {LayoutTracker | null} */
  #layout = null;
  /** @type {Placement | null} */
  #placement = null;
  #destroyed = false;

  /** @param {number} id */
  constructor(id) {
    super();
    this.#id = id;
  }

  /** What the app claims the surface by, with the window's id. */
  get id() {
    return this.#id;
  }

  /** Whether the app claimed the surface and shows frames on it. */
  get connected() {
    return this.#connected;
  }

  /** Whether keys go to the app instead of the page. */
  get focused() {
    return this.#focused;
  }

  get pointerLocked() {
    return this.#pointerLocked;
  }

  /**
   * Shows the surface under `element`, following its layout and scrolling.
   * The element and everything drawn beneath it must be transparent.
   * @param {Element} element
   * @param {NativeSurfaceAttachOptions} [options]
   */
  attach(element, options = {}) {
    this.detach();
    this.#layout = new LayoutTracker(element, options.cutout ?? null, (placement) =>
      this.#place(placement),
    );
  }

  detach() {
    if (!this.#layout) return;
    this.#layout.stop();
    this.#layout = null;
    this.#place(HIDDEN);
  }

  /** Re-reads the attached element's position, e.g. during a transform animation. */
  updateRect() {
    this.#layout?.update();
  }

  /** Sends keys to the app, as a click on the surface does. */
  focus() {
    return this.#request("focus", { focused: true });
  }

  blur() {
    return this.#request("focus", { focused: false });
  }

  /** Hides the pointer and sends the app its unaccelerated motion. */
  lockPointer() {
    return this.#request("lockPointer", { locked: true });
  }

  unlockPointer() {
    return this.#request("lockPointer", { locked: false });
  }

  /**
   * Whether the desktop's own shortcuts, such as switching windows, reach
   * the app while the surface has the keys.
   * @param {boolean} enabled
   */
  inhibitShortcuts(enabled) {
    return this.#request("inhibitShortcuts", { enabled: Boolean(enabled) });
  }

  destroy() {
    if (this.#destroyed) return;
    this.detach();
    this.#destroyed = true;
    surfaces.delete(this.#id);
    bridge().send("sabine.surface.destroy", { id: this.#id });
  }

  /** @param {SurfaceEvent} event */
  _receive(event) {
    switch (event.type) {
      case "connect":
        this.#connected = true;
        this.dispatchEvent(new Event("connect"));
        break;
      case "disconnect":
        this.#connected = false;
        this.dispatchEvent(new Event("disconnect"));
        break;
      case "focus":
        this.#focused = event.focused;
        this.dispatchEvent(new Event(event.focused ? "focus" : "blur"));
        break;
      case "pointerlock":
        this.#pointerLocked = event.locked;
        this.dispatchEvent(new Event("pointerlockchange"));
        break;
    }
  }

  /** @param {Placement} placement */
  #place(placement) {
    if (this.#destroyed || (this.#placement && samePlacement(placement, this.#placement))) return;
    this.#placement = placement;
    bridge().send("sabine.surface.setRect", { id: this.#id, ...placement });
  }

  /**
   * @param {string} name
   * @param {object} params
   */
  async #request(name, params) {
    if (this.#destroyed) return;
    await bridge().invoke(`sabine.surface.${name}`, { id: this.#id, ...params });
  }
}
