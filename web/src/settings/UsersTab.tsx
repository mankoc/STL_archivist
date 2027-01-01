// Settings → Users (administrators): accounts, their roles and passwords.
import { ActionIcon, Anchor, Badge, Button, Card, Group, Modal, PasswordInput, Select, Stack, Switch, Table, Text, TextInput, Title, Tooltip } from "@mantine/core";
import { IconFilterOff, IconKey, IconTrash } from "@tabler/icons-react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { type FormEvent, useState } from "react";

import { api, type Schemas, unwrap } from "../api/client";
import { useUser } from "../auth/user";
import { ConfirmModal } from "../browser/ConfirmModal";
import { showError } from "../notify";
import { accessHash, sees, USERS_QUERY } from "./users";

type Role = Schemas["Role"];
const ROLES: { value: Role; label: string }[] = [
  { value: "viewer", label: "Viewer (read only)" },
  { value: "editor", label: "Editor" },
  { value: "admin", label: "Administrator" },
];

export function Users() {
  const queryClient = useQueryClient();
  const me = useUser();
  const users = useQuery(USERS_QUERY);
  const [name, setName] = useState("");
  const [password, setPassword] = useState("");
  const [role, setRole] = useState<Role>("viewer");
  const [resetFor, setResetFor] = useState<Schemas["User"] | null>(null);
  const [newPassword, setNewPassword] = useState("");
  // The user about to get the whole library.
  const [opening, setOpening] = useState<Schemas["User"] | null>(null);
  const refresh = () => queryClient.invalidateQueries({ queryKey: USERS_QUERY.queryKey });
  const update = async (id: number, body: Schemas["UserChange"]) => {
    try {
      unwrap(await api.PATCH("/api/users/{id}", { params: { path: { id } }, body }));
    } catch (err) {
      showError(err);
    }
    await refresh();
  };
  const openAll = async (id: number) => {
    setOpening(null);
    try {
      unwrap(await api.DELETE("/api/users/{id}/access", { params: { path: { id } } }));
    } catch (err) {
      showError(err);
    }
    await refresh();
  };
  const create = async (e: FormEvent) => {
    e.preventDefault();
    try {
      unwrap(await api.POST("/api/users", { body: { name, password, role } }));
      setName("");
      setPassword("");
      await refresh();
    } catch (err) {
      showError(err);
    }
  };
  return (
    <Stack maw={960}>
      <Card withBorder>
        <Table fz="sm" verticalSpacing={4}>
          <Table.Thead>
            <Table.Tr>
              <Table.Th>Name</Table.Th>
              <Table.Th w={200}>Role</Table.Th>
              <Table.Th w={190}>Sees</Table.Th>
              <Table.Th w={70}>Edit</Table.Th>
              <Table.Th w={90}>Download</Table.Th>
              <Table.Th w={80}>Enabled</Table.Th>
              <Table.Th w={80} />
            </Table.Tr>
          </Table.Thead>
          <Table.Tbody>
            {(users.data ?? []).map((u) => (
              <Table.Tr key={u.id} data-testid="user-row">
                <Table.Td>
                  {u.name} {u.id === me.id && <Badge size="xs" variant="light">you</Badge>}
                </Table.Td>
                <Table.Td>
                  <Select size="xs" data={ROLES} value={u.role} allowDeselect={false} onChange={(v) => v && update(u.id, { role: v as Role })} />
                </Table.Td>
                <Table.Td>
                  <Access user={u} onOpenAll={() => setOpening(u)} />
                </Table.Td>
                <Table.Td>
                  <Switch
                    aria-label={`${u.name} may edit`}
                    checked={u.role !== "viewer"}
                    disabled={u.role === "admin"}
                    onChange={(e) => update(u.id, { role: e.currentTarget.checked ? "editor" : "viewer" })}
                  />
                </Table.Td>
                <Table.Td>
                  <Switch
                    aria-label={`${u.name} may download`}
                    checked={u.can_download}
                    disabled={u.role === "admin"}
                    onChange={(e) => update(u.id, { can_download: e.currentTarget.checked })}
                  />
                </Table.Td>
                <Table.Td>
                  <Switch aria-label={`${u.name} is enabled`} checked={!u.disabled} onChange={(e) => update(u.id, { disabled: !e.currentTarget.checked })} />
                </Table.Td>
                <Table.Td>
                  <Group gap={4} wrap="nowrap">
                    <Tooltip label="Set a new password">
                      <ActionIcon variant="subtle" aria-label="Set password" onClick={() => setResetFor(u)}>
                        <IconKey size={16} />
                      </ActionIcon>
                    </Tooltip>
                    <Tooltip label="Delete">
                      <ActionIcon
                        variant="subtle"
                        color="red"
                        aria-label="Delete user"
                        onClick={async () => {
                          try {
                            unwrap(await api.DELETE("/api/users/{id}", { params: { path: { id: u.id } } }));
                          } catch (err) {
                            showError(err);
                          }
                          await refresh();
                        }}
                      >
                        <IconTrash size={16} />
                      </ActionIcon>
                    </Tooltip>
                  </Group>
                </Table.Td>
              </Table.Tr>
            ))}
          </Table.Tbody>
        </Table>
        <Text size="xs" c="dimmed" mt="sm">
          Edit is the role: an editor who may not edit is a viewer, who starts no jobs either. Without Download a user still sees the
          pictures and the 3D viewer, but cannot download or open the archives.
        </Text>
        <Text size="xs" c="dimmed" mt={4}>
          To show a viewer or editor only part of the library: filter the Library page, then choose Views → Limit a user to these models…
        </Text>
      </Card>
      <Card withBorder component="form" onSubmit={create}>
        <Title order={5} mb="sm">
          Add a user
        </Title>
        <Group align="flex-end">
          <TextInput label="Name" value={name} onChange={(e) => setName(e.currentTarget.value)} required data-testid="new-user-name" />
          <PasswordInput label="Password" description="At least 8 characters" value={password} onChange={(e) => setPassword(e.currentTarget.value)} required data-testid="new-user-password" />
          <Select label="Role" data={ROLES} value={role} allowDeselect={false} onChange={(v) => v && setRole(v as Role)} w={200} />
          <Button type="submit">Add</Button>
        </Group>
      </Card>
      <ConfirmModal
        opened={opening != null}
        title="Show the whole library"
        confirm="Show all of it"
        onCancel={() => setOpening(null)}
        onConfirm={() => opening && void openAll(opening.id)}
        testId="confirm-open-all"
      >
        {opening?.name} will see every model of every library.
      </ConfirmModal>
      <Modal opened={resetFor != null} onClose={() => setResetFor(null)} title={`New password for ${resetFor?.name ?? ""}`}>
        <Stack>
          <PasswordInput label="New password" value={newPassword} onChange={(e) => setNewPassword(e.currentTarget.value)} />
          <Text size="xs" c="dimmed">
            Signs the user out everywhere.
          </Text>
          <Button
            onClick={async () => {
              if (resetFor) await update(resetFor.id, { password: newPassword });
              setNewPassword("");
              setResetFor(null);
            }}
          >
            Set password
          </Button>
        </Stack>
      </Modal>
    </Stack>
  );
}

/** What of the library a user sees: a limit opens in the Library, and can be taken away. */
function Access({ user, onOpenAll }: { user: Schemas["UserRow"]; onOpenAll: () => void }) {
  const what = sees(user);
  if (what === "all") return <Text size="sm">Whole library</Text>;
  return (
    <Group gap={4} wrap="nowrap" data-testid="user-access">
      {user.access && (
        <Tooltip label="Open the Library with this user's filter">
          <Anchor size="sm" href={accessHash(user.access)}>Part of it</Anchor>
        </Tooltip>
      )}
      {what === "nothing" && (
        <Tooltip multiline w={280} label="The filter finds no model now: something it names may have been deleted or renamed. Set the limit again from the Library page.">
          <Badge size="sm" color="red" variant="light" tt="none">Sees nothing</Badge>
        </Tooltip>
      )}
      <Tooltip label="Show the whole library">
        <ActionIcon variant="subtle" color="gray" aria-label={`Show ${user.name} the whole library`} onClick={onOpenAll}>
          <IconFilterOff size={16} />
        </ActionIcon>
      </Tooltip>
    </Group>
  );
}
