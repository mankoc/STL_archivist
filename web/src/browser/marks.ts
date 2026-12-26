// The marks editors set on models: "To check" (a crawl puts it on the models it adds), the
// print queue, the prints made and the rating.
import { notifications } from "@mantine/notifications";
import type { QueryClient } from "@tanstack/react-query";

import { api, type Schemas, unwrap } from "../api/client";
import { count } from "../plural";

const refresh = async (queryClient: QueryClient) => {
  for (const key of ["rows", "tree", "model", "ids"]) await queryClient.invalidateQueries({ queryKey: [key] });
};

/** Mark `ids` checked (`needsCheck` false) or to be checked again, with a notification. */
export async function markChecked(queryClient: QueryClient, ids: number[], needsCheck = false): Promise<void> {
  try {
    const r = unwrap(await api.POST("/api/models/check", { body: { ids, needs_check: needsCheck } }));
    notifications.show({ message: needsCheck ? `Marked ${count(r.models, "model")} to check.` : `Marked ${count(r.models, "model")} checked.` });
    await refresh(queryClient);
  } catch (err) {
    notifications.show({ color: "red", message: (err as Error).message });
  }
}

export type PrintChange = Omit<Schemas["PrintRequest"], "ids">;

/** What a print change did, for its notification. */
export function printMessage(change: PrintChange, models: number, toPrint: boolean | null | undefined): string {
  const n = count(models, "model");
  if (change.printed_on) return `Recorded a print of ${n}.`;
  if (change.queue) return toPrint ? `Added ${n} to the print queue.` : `Took ${n} out of the print queue.`;
  if (change.rating === 0) return `Cleared the rating of ${n}.`;
  return `Rated ${n} ${change.rating} of 5.`;
}

/** Change the print queue, record a print or rate `ids`; `quiet` leaves out the notification (one model, shown at once). */
export async function setPrintMarks(queryClient: QueryClient, ids: number[], change: PrintChange, quiet = false): Promise<void> {
  try {
    const r = unwrap(await api.POST("/api/models/print", { body: { ids, ...change } }));
    if (!quiet) notifications.show({ message: printMessage(change, r.models, r.to_print) });
    await refresh(queryClient);
  } catch (err) {
    notifications.show({ color: "red", message: (err as Error).message });
  }
}
