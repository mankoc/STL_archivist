// What the actions on models do (ModelActions.tsx shows them): in the toolbar's Actions
// menu, the right-click menu and the summary of a selection.
import { notifications } from "@mantine/notifications";
import { useQueryClient } from "@tanstack/react-query";

import { api, unwrap } from "../api/client";
import type { JobRequest } from "../jobs/jobs";
import { postJob } from "../jobs/queries";
import { showError } from "../notify";
import { count } from "../plural";
import { markChecked, setPrintMarks } from "./marks";
import type { ModelActionHandlers } from "./ModelActions";
import type { Overlays } from "./useOverlays";

/** Queue a job and say so; `what` names it in the notice ("Rescan"). */
export async function queueJob(body: JobRequest, what: string): Promise<void> {
  try {
    await postJob(body);
    notifications.show({ message: `${what} queued: follow it on the Jobs page` });
  } catch (err) {
    showError(err);
  }
}

async function clearWarnings(ids: number[]) {
  try {
    const r = unwrap(await api.POST("/api/models/clear-warnings", { body: { ids } }));
    notifications.show({ message: `Cleared the warnings of ${count(r.models, "model")}.` });
  } catch (err) {
    showError(err);
  }
}

/** The handlers of the model actions; those with a dialog open it. */
export function useModelActions({ open, edit }: Pick<Overlays, "open" | "edit">): ModelActionHandlers {
  const queryClient = useQueryClient();
  return {
    edit,
    massEdit: () => open({ kind: "massEdit" }),
    aiTagger: () => open({ kind: "aiTagger" }),
    aiCheck: (ids) => open({ kind: "aiCheck", ids }),
    clearWarnings: (ids) => void clearWarnings(ids),
    setChecked: (ids, needsCheck) => void markChecked(queryClient, ids, needsCheck),
    print: (ids, change) => void setPrintMarks(queryClient, ids, change),
    queueJob: (body, what) => void queueJob(body, what),
    sortFiles: () => open({ kind: "sort" }),
    renameFiles: () => open({ kind: "rename" }),
    removePresupported: () => open({ kind: "removePresupported" }),
    deleteFiles: () => open({ kind: "confirmDelete" }),
    remove: () => open({ kind: "confirmRemove" }),
    export: (ids) => open({ kind: "export", ids }),
  };
}
