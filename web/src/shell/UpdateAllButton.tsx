// The status bar's Update button: the Libraries page's *Update all* from any page, beside
// the jobs it starts.
import { Anchor, Button, Loader } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { IconRefresh } from "@tabler/icons-react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";

import { updateAllState } from "./updateAll";
import { showError } from "../notify";
import { JOBS_QUERY, LIBRARIES_QUERY, startJob } from "../jobs/queries";

export function UpdateAllButton() {
  const queryClient = useQueryClient();
  const jobs = useQuery(JOBS_QUERY);
  const libs = useQuery(LIBRARIES_QUERY);
  const [starting, setStarting] = useState(false);
  const state = updateAllState(jobs.data, libs.data, starting);

  const start = async () => {
    setStarting(true);
    try {
      await startJob(queryClient, { kind: "update_folders" });
      notifications.show({ message: <>Updating all libraries: follow it on the <Anchor href="#/jobs" inherit>Jobs page</Anchor></> });
    } catch (err) {
      showError(err, "Could not start");
    } finally {
      setStarting(false);
    }
  };

  return (
    <Button
      size="compact-xs"
      variant="light"
      disabled={!state.enabled}
      title={state.hint}
      aria-label="Update all libraries"
      leftSection={state.busy ? <Loader size={12} /> : <IconRefresh size={12} />}
      onClick={() => void start()}
      style={{ flexShrink: 0 }}
      data-testid="update-all"
    >
      Update all
    </Button>
  );
}
