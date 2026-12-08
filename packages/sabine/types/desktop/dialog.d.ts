export interface MessageOptions {
  title?: string;
  message?: string;
  /** The buttons' labels, in the order they're drawn. Defaults to a single OK. */
  buttons?: string[];
  /** The button Enter picks. Defaults to the last one. */
  defaultButton?: number;
  /** The button Escape picks. Defaults to the first one. */
  cancelButton?: number;
  /** The button that deletes or discards something, drawn as a warning. */
  destructiveButton?: number;
}

export interface ConfirmOptions {
  title?: string;
  message?: string;
  okLabel?: string;
  cancelLabel?: string;
}

export interface PromptOptions extends ConfirmOptions {
  value?: string;
  placeholder?: string;
}

export type AlertRole = "normal" | "default" | "cancel" | "destructive";

export interface AlertButton {
  label: string;
  /**
   * `default` is picked with Enter and drawn in the accent color, `cancel` is
   * picked with Escape, and `destructive` is drawn as a warning. An alert has
   * at most one `default` and one `cancel` button. Defaults to `normal`.
   */
  role?: AlertRole;
}

export interface AlertOptions {
  title?: string;
  message?: string;
  /** One to six buttons, in the order they're shown. Defaults to a single OK. */
  buttons?: AlertButton[];
  /** Asks for a line of text, starting with `value` selected. */
  field?: { value?: string; placeholder?: string };
  /** Text people can open under the message, such as an error or logs. */
  details?: string;
  /** Shows the alert on its own instead of on the page's window. */
  standalone?: boolean;
}

export interface AlertAnswer {
  /** The button picked, by its index in `buttons`. */
  index: number;
  /** The field's text, or `null` when the alert has no field. */
  field: string | null;
}

export interface SabineDialogApi {
  /**
   * Shows an alert, drawn by the desktop where it draws alerts for apps, and
   * resolves with the button picked, or `null` when it went away unanswered.
   */
  alert(options: AlertOptions): Promise<AlertAnswer | null>;
  /** Shows a message over the page and resolves with the button picked. */
  message(options: MessageOptions): Promise<number>;
  /** Resolves with whether OK was picked. */
  confirm(options: ConfirmOptions): Promise<boolean>;
  /** Asks for a line of text, resolving with it, or `null` when cancelled. */
  prompt(options: PromptOptions): Promise<string | null>;
}

/** Messages the window draws over the page, in the app's own pages. */
export declare const dialog: SabineDialogApi;
