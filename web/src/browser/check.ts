// The "To check" mark: a crawl puts it on the models it adds; editors mark them checked.
import { notifications } from "@mantine/notifications";
import type { QueryClient } from "@tanstack/react-query";

import { api, unwrap } from "../api/client";
import { count } from "../plural";

/** Mark `ids` checked (`needsCheck` false) or to be checked again, with a notification. */
export async function markChecked(queryClient: QueryClient, ids: number[], needsCheck = false): Promise<void> {
  try {
    const r = unwrap(await api.POST("/api/models/check", { body: { ids, needs_check: needsCheck } }));
    notifications.show({ message: needsCheck ? `Marked ${count(r.models, "model")} to check.` : `Marked ${count(r.models, "model")} checked.` });
    for (const key of ["rows", "tree", "model", "ids"]) await queryClient.invalidateQueries({ queryKey: [key] });
  } catch (err) {
    notifications.show({ color: "red", message: (err as Error).message });
  }
}
