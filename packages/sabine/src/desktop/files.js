import { invoke } from "../bridge.js";

/** @type {typeof import("../../types/desktop/files.js").files} */
export const files = {
  async chooseFolder(options = {}) {
    return await invoke("sabine.files.chooseFolder", {
      title: options.title ?? null,
      from: options.from ?? null,
    });
  },
};
