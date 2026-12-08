// `window.sabine.menu` and `window.sabine.dialog`: what the page's own context
// menu needs, menus at a point of the page and the app menu bar, which the
// window draws, and messages over the page.

const untilAnswered = { timeoutMs: 2147483647 };

if (commands.has("sabine.menu.popup")) {
  window.sabine.menu = {
    popup(items, { x = 0, y = 0 } = {}) {
      return window.sabine.bridge.invoke(
        "sabine.menu.popup",
        { items: Array.from(items), x: Number(x) || 0, y: Number(y) || 0 },
        untilAnswered,
      );
    },
    setAppMenu(items) {
      return window.sabine.bridge.invoke("sabine.menu.setAppMenu", { items: Array.from(items) });
    },
    appMenu() { return window.sabine.bridge.invoke("sabine.menu.appMenu"); },
    activate(id) { return window.sabine.bridge.invoke("sabine.menu.activate", { id: String(id) }); },
    run(role) { return window.sabine.bridge.invoke("sabine.menu.run", { role: String(role) }); },
    onContext(callback) { return window.sabine.bridge.listen("menu.context", callback); },
    onSelect(callback) { return window.sabine.bridge.listen("menu.select", callback); },
    onAppMenuChanged(callback) {
      return window.sabine.bridge.listen("menu.appMenu", ({ items }) => callback(items));
    },
  };
}

if (commands.has("sabine.dialog.show")) {
  const show = (dialog) => window.sabine.bridge.invoke("sabine.dialog.show", dialog, untilAnswered);
  const text = (value) => (value == null ? "" : String(value));
  window.sabine.dialog = {
    async message({ title, message, buttons = ["OK"], defaultButton, cancelButton, destructiveButton } = {}) {
      const labels = Array.from(buttons, String);
      const answer = await show({
        title: text(title),
        message: text(message),
        buttons: labels,
        defaultButton: defaultButton ?? Math.max(labels.length - 1, 0),
        cancelButton: cancelButton ?? 0,
        destructiveButton,
      });
      return answer.button;
    },
    async confirm({ title, message, okLabel = "OK", cancelLabel = "Cancel" } = {}) {
      const answer = await show({
        title: text(title),
        message: text(message),
        buttons: [String(cancelLabel), String(okLabel)],
        defaultButton: 1,
        cancelButton: 0,
      });
      return answer.button === 1;
    },
    async prompt({ title, message, value, placeholder, okLabel = "OK", cancelLabel = "Cancel" } = {}) {
      const answer = await show({
        title: text(title),
        message: text(message),
        buttons: [String(cancelLabel), String(okLabel)],
        defaultButton: 1,
        cancelButton: 0,
        input: { value: text(value), placeholder: text(placeholder) },
      });
      return answer.button === 1 ? answer.value : null;
    },
  };
  if (commands.has("sabine.dialog.alert")) {
    window.sabine.dialog.alert = ({ title, message, buttons, field, details, standalone = false } = {}) =>
      window.sabine.bridge.invoke(
        "sabine.dialog.alert",
        {
          title: text(title),
          message: text(message),
          buttons: Array.from(buttons ?? [{ label: "OK", role: "default" }], ({ label, role = "normal" }) => ({
            label: text(label),
            role: String(role),
          })),
          field: field == null ? null : { value: text(field.value), placeholder: text(field.placeholder) },
          details: details == null ? null : String(details),
          standalone: Boolean(standalone),
        },
        untilAnswered,
      );
  }
}
