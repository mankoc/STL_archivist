// Views → Limit a user to these models… (administrators): the filters and the search of the Library
// become what a viewer or editor sees of it. Settings → Users shows and removes the limits.
import { Alert, Button, Group, Modal, Select, Stack, Text } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";

import { api, type Schemas, unwrap } from "../api/client";
import { showError } from "../notify";
import { count } from "../plural";
import { sees, USERS_QUERY } from "../settings/users";

/** `total`: how many models `query` finds now. */
export function LimitUserModal({ query, total, onClose }: { query: Schemas["ModelQuery"]; total: number; onClose: () => void }) {
  const queryClient = useQueryClient();
  const users = useQuery(USERS_QUERY);
  const [id, setId] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const choices = (users.data ?? []).filter((u) => u.role !== "admin");
  const user = choices.find((u) => String(u.id) === id);
  const save = async () => {
    if (!user) return;
    setBusy(true);
    try {
      unwrap(await api.PUT("/api/users/{id}/access", { params: { path: { id: user.id } }, body: query }));
      notifications.show({ message: `${user.name} now sees only ${count(total, "model")}. Settings → Users shows and removes limits.` });
      onClose();
    } catch (err) {
      showError(err);
      setBusy(false);
    }
    await queryClient.invalidateQueries({ queryKey: USERS_QUERY.queryKey });
  };
  return (
    <Modal opened onClose={onClose} title="Limit a user to these models" data-testid="limit-user">
      <Stack>
        <Text size="sm">
          The user will see only the models that the filters and the search above the table find: {count(total, "model")} now.
          The filter is kept, not the list, so it changes with the library.
        </Text>
        {users.data && choices.length === 0 ? (
          <Alert color="blue" variant="light">
            There is no viewer or editor yet: add one in Settings → Users. Administrators always have the whole library.
          </Alert>
        ) : (
          <Select
            label="User"
            placeholder="Choose a viewer or editor"
            data={choices.map((u) => ({ value: String(u.id), label: `${u.name} (${u.role})` }))}
            value={id}
            onChange={setId}
            description={user && sees(user) !== "all" ? "Replaces the limit this user has now." : undefined}
            data-autofocus
            data-testid="limit-user-select"
          />
        )}
        <Text size="xs" c="dimmed">
          Limited users start no jobs, remove nothing and do not manage tags, names or libraries. An editor can still edit the
          models they see, which can change what the filter finds.
        </Text>
        <Group justify="flex-end">
          <Button variant="default" onClick={onClose}>Cancel</Button>
          <Button disabled={!user} loading={busy} onClick={() => void save()} data-testid="confirm-limit-user">Limit</Button>
        </Group>
      </Stack>
    </Modal>
  );
}
