import { appWindow, bridge, NativeSurface, type ControlsOverlay } from "@lantharos/sabine";

const screen = document.getElementById("screen")!;
const lock = document.getElementById("lock")!;
const shortcuts = document.getElementById("shortcuts")!;

function showControls(overlay: ControlsOverlay) {
  document.documentElement.dataset.controls = overlay.left || overlay.right ? "system" : "page";
}

appWindow.onControlsOverlayChanged(showControls);
await appWindow.revealWhen(appWindow.controlsOverlay().then(showControls));

const surface = await NativeSurface.create(screen, { input: true });
await bridge.invoke("surface.show", { surface: surface.id });

let inhibiting = false;
surface.addEventListener("focus", () => screen.classList.add("focused"));
surface.addEventListener("blur", () => screen.classList.remove("focused"));
surface.addEventListener("pointerlockchange", () => {
  lock.textContent = surface.pointerLocked ? "Unlock pointer" : "Lock pointer";
});

lock.addEventListener("click", () =>
  surface.pointerLocked ? surface.unlockPointer() : surface.lockPointer(),
);
shortcuts.addEventListener("click", async () => {
  inhibiting = !inhibiting;
  await surface.inhibitShortcuts(inhibiting);
  shortcuts.textContent = inhibiting ? "Pass shortcuts" : "Keep shortcuts";
});
