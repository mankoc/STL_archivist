// The status bar's Update button: the Libraries page's *Update all* from any page, beside
// the jobs it starts.
import { Anchor, Button, Loader } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { IconRefresh } from "@tabler/icons-react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";

import { api, unwrap } from "../api/client";
import { addJob, type Job } from "../jobs/jobs";
import { updateAllState } from "./updateAll";

export function UpdateAllButton() {
  const queryClient = useQueryClient();
  const jobs = useQuery({ queryKey: ["jobs"], queryFn: async () => unwrap(await api.GET("/api/jobs")) });
  const libs = useQuery({ queryKey: ["libraries"], queryFn: async () => unwrap(await api.GET("/api/libraries")) });
  const [starting, setStarting] = useState(false);
  const state = updateAllState(jobs.data, libs.data, starting);

  const start = async () => {
    setStarting(true);
    try {
      const job = unwrap(await api.POST("/api/jobs", { body: { kind: "update_folders" } }));
      queryClient.setQueryData<Job[]>(["jobs"], (old) => addJob(old, job));
      notifications.show({ message: <>Updating all libraries: follow it on the <Anchor href="#/jobs" inherit>Jobs page</Anchor></> });
    } catch (err) {
      notifications.show({ color: "red", title: "Could not start", message: (err as Error).message });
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
