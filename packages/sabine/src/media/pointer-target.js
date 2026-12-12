/** @type {Set<() => void>} */
const followers = new Set();
/** @type {EventTarget | null} */
let target = null;
let listening = false;

function changed() {
  for (const follower of followers) follower();
}

/** @param {PointerEvent} event */
function entered(event) {
  target = event.target;
  changed();
}

/** @param {PointerEvent} event */
function left(event) {
  if (event.relatedTarget) return;
  target = null;
  changed();
}

/** The element the page's own hit testing puts the pointer over. */
export function pointerTarget() {
  return target;
}

/**
 * Calls `onChange` whenever the pointer moves onto another element, which
 * includes one opening or closing beneath a resting pointer.
 * @param {() => void} onChange
 * @returns {() => void} Stops following.
 */
export function followPointerTarget(onChange) {
  if (!listening) {
    listening = true;
    target = [...document.querySelectorAll(":hover")].at(-1) ?? null;
    addEventListener("pointerover", entered, { capture: true, passive: true });
    addEventListener("pointerout", left, { capture: true, passive: true });
  }
  followers.add(onChange);
  return () => followers.delete(onChange);
}
