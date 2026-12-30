// Notifications that several pages show in the same way.
import { notifications } from "@mantine/notifications";

/** What went wrong, for people: an error's message, or what was thrown as text (the desktop shell throws strings). */
export function errorText(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

/** A red notice with what went wrong; `title` says what was being done. */
export function showError(err: unknown, title?: string): void {
  notifications.show({ color: "red", title, message: errorText(err) });
}
