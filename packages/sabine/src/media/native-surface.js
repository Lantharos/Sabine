/** @typedef {import("../../types/media/native-surface.js").NativeSurfaceOptions} NativeSurfaceOptions */
/** @typedef {import("../../types/media/native-surface.js").NativeSurfaceAttachOptions} NativeSurfaceAttachOptions */
/** @typedef {import("./layout.js").Placement} Placement */
/** @typedef {{ id: number, type: string, [field: string]: any }} SurfaceEvent */

import { HIDDEN, LayoutTracker, samePlacement } from "./layout.js";
import { followPointerTarget, pointerTarget } from "./pointer-target.js";

const EVENT = "sabine.surface";
const CREATE = "sabine.surface.create";

const AFTER_PRESS = ["pointerup", "mousedown", "mouseup", "click", "auxclick", "dblclick", "contextmenu"];

/** @type {Map<number, NativeSurface>} */
const surfaces = new Map();
/** @type {(() => void) | null} */
let listening = null;
let claimingPresses = false;
let swallowing = false;

/** @param {Event} event */
function swallow(event) {
  event.stopImmediatePropagation();
  event.preventDefault();
}

/**
 * Hands a press the window passed to the page to the surface it lands on,
 * so the page never sees it.
 * @param {PointerEvent} event
 */
function pressed(event) {
  swallowing = false;
  if (!event.isPrimary || event.pointerType !== "mouse") return;
  for (const surface of surfaces.values()) {
    if (surface._claim(event)) {
      swallowing = true;
      swallow(event);
      return;
    }
  }
}

/** @param {Event} event */
function followPress(event) {
  if (!swallowing) return;
  swallow(event);
  if (event.type === "pointerup") setTimeout(() => (swallowing = false));
}

function claimPresses() {
  if (claimingPresses) return;
  claimingPresses = true;
  addEventListener("pointerdown", pressed, { capture: true });
  for (const type of AFTER_PRESS) addEventListener(type, followPress, { capture: true });
}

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
    const surface = new NativeSurface(id, Boolean(options.input));
    surfaces.set(id, surface);
    surface.attach(element, options);
    return surface;
  }

  #id;
  #input;
  #connected = false;
  #focused = false;
  #pointerLocked = false;
  /** @type {LayoutTracker | null} */
  #layout = null;
  /** @type {Placement | null} */
  #placement = null;
  /** @type {(() => void) | null} */
  #stopHits = null;
  /** @type {((event: PointerEvent) => boolean) | null} */
  #presses = null;
  #hit = false;
  #destroyed = false;

  /**
   * @param {number} id
   * @param {boolean} input
   */
  constructor(id, input) {
    super();
    this.#id = id;
    this.#input = input;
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
    const cutout = options.cutout ?? null;
    this.#layout = new LayoutTracker(element, cutout, (placement) => this.#place(placement));
    if (!this.#input) return;
    const hitsSurface = (/** @type {EventTarget | null} */ target) =>
      target === element || (cutout !== null && target instanceof Node && target.contains(cutout));
    const check = () => this.#setHit(hitsSurface(pointerTarget()));
    this.#presses = (event) => {
      const box = element.getBoundingClientRect();
      const inside =
        event.clientX >= box.left && event.clientX < box.right && event.clientY >= box.top && event.clientY < box.bottom;
      return inside && hitsSurface(event.target);
    };
    this.#stopHits = followPointerTarget(check);
    claimPresses();
    check();
  }

  detach() {
    if (!this.#layout) return;
    this.#layout.stop();
    this.#layout = null;
    this.#stopHits?.();
    this.#stopHits = null;
    this.#presses = null;
    this.#setHit(false);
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

  /**
   * Takes a press the page's hit testing lands on the surface.
   * @param {PointerEvent} event
   */
  _claim(event) {
    if (!this.#presses?.(event)) return false;
    bridge().send("sabine.surface.press", { id: this.#id, button: event.button });
    return true;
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

  /**
   * Tells the window whether the pointer is over the surface itself rather
   * than something the page shows on top of it.
   * @param {boolean} hit
   */
  #setHit(hit) {
    if (this.#destroyed || hit === this.#hit) return;
    this.#hit = hit;
    bridge().send("sabine.surface.hover", { id: this.#id, hovered: hit });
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
