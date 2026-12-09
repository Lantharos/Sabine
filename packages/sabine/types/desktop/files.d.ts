export interface ChooseFolderOptions {
  /** The dialog's title. */
  title?: string;
  /** The folder the dialog opens in. */
  from?: string;
}

/**
 * Choosing files and folders in the desktop's own file dialog: the file
 * chooser portal on Linux, which also works inside a sandbox, and the
 * system's dialog on macOS and Windows.
 */
export declare const files: {
  /** Resolves with the folder the person chose, or `null` when they cancelled. */
  chooseFolder(options?: ChooseFolderOptions): Promise<string | null>;
};
