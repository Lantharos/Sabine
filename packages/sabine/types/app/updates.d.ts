/** A release of the app newer than the one running. */
export interface AppUpdate {
  version: string;
  /** What changed, as the release's publisher wrote it. */
  notes: string | null;
  /** When the release was published, in seconds since 1970. */
  publishedAt: number | null;
}

export type UpdateStatus =
  /** The app has no updates: it runs in development, has no update source, or a store updates it. */
  | "disabled"
  | "idle"
  | "checking"
  | "available"
  | "downloading"
  /** Downloaded and checked, ready to install. */
  | "downloaded"
  | "error";

export interface UpdateProgress {
  downloaded: number;
  /** The size of the download, when the server tells it. */
  total: number | null;
}

export interface UpdateState {
  status: UpdateStatus;
  update: AppUpdate | null;
  progress: UpdateProgress | null;
  error: string | null;
}

export declare const updates: {
  state(): Promise<UpdateState>;
  /** Looks for a newer release, and resolves with it, or with `null` when the app is up to date. */
  check(): Promise<AppUpdate | null>;
  /** Downloads the release the last check found. Progress arrives through `onChange`. */
  download(): Promise<AppUpdate>;
  /** Quits the app, installs the downloaded release and starts the app again. */
  install(): Promise<void>;
  /** Calls `callback` with every change to the update state. Returns a function that stops it. */
  onChange(callback: (state: UpdateState) => void): () => void;
};
