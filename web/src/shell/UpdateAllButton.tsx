// The header's Update button: the Libraries page's *Update all* from any page. It stands
// apart from the page buttons, as it starts a job instead of opening a page.
import { Anchor, Button, Divider, Loader, Stack, Text } from "@mantine/core";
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
    <>
      <Divider orientation="vertical" mx={4} my={6} />
      <Button
        h={40}
        px={8}
        variant="light"
        disabled={!state.enabled}
        title={state.hint}
        aria-label="Update all libraries"
        onClick={() => void start()}
        style={{ flexShrink: 0 }}
        data-testid="update-all"
      >
        <Stack gap={1} align="center">
          {state.busy ? <Loader size={17} /> : <IconRefresh size={17} stroke={1.8} />}
          <Text span fz={11} fw={500} lh={1}>Update</Text>
        </Stack>
      </Button>
    </>
  );
}
