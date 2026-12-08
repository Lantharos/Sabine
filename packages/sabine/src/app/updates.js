import { invoke, listen } from "../bridge.js";

/** @type {typeof import("../../types/app/updates.js").updates} */
export const updates = {
  state() {
    return invoke("sabine.updates.state");
  },
  check() {
    return invoke("sabine.updates.check");
  },
  download() {
    return invoke("sabine.updates.download");
  },
  install() {
    return invoke("sabine.updates.install");
  },
  onChange(callback) {
    return listen("sabine.updates.state", callback);
  },
};
