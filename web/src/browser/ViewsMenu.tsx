// The Views menu: open a saved view (its address and columns), save the current one under
// a name, delete one (views.ts); for administrators, make it all a user sees (LimitUserModal).
import { ActionIcon, Button, Group, Menu, Modal, Stack, Text, TextInput } from "@mantine/core";
import { IconBookmark, IconBookmarkPlus, IconUserCog, IconX } from "@tabler/icons-react";
import { useState } from "react";

import type { Schemas } from "../api/client";
import { hasRole, useUser } from "../auth/user";
import { useUserSetting, useWriteSetting } from "../settings/useUserSetting";
import { type ColumnChoice, COLUMN_ORDER_KEY, HIDDEN_COLUMNS_KEY, SHOWN_COLUMNS_KEY } from "./columns";
import { isEmpty } from "./filters";
import { LimitUserModal } from "./LimitUserModal";
import type { LibraryState } from "./urlState";
import { MAX_NAME, MAX_VIEWS, SAVED_VIEWS_KEY, type SavedView, viewOf, viewsFrom, withoutView, withView } from "./views";

/** `query`: what lists the models now, `total` of them (undefined while they load). */
export function ViewsMenu({ state, columns, query, total }: { state: LibraryState; columns: ColumnChoice; query: Schemas["ModelQuery"]; total: number | undefined }) {
  const admin = hasRole(useUser(), "admin");
  const [limiting, setLimiting] = useState(false);
  const filtered = !isEmpty(query.filter ?? {}) || (query.search ?? "").trim() !== "";
  const [views, setViews] = useUserSetting(SAVED_VIEWS_KEY, viewsFrom);
  const write = useWriteSetting();
  const [naming, setNaming] = useState<string | null>(null);
  const open = async (v: SavedView) => {
    await Promise.all([
      write(HIDDEN_COLUMNS_KEY, v.columns.hidden),
      write(SHOWN_COLUMNS_KEY, v.columns.shown),
      write(COLUMN_ORDER_KEY, v.columns.order.length ? v.columns.order : undefined),
    ]);
    location.hash = v.hash;
  };
  const name = naming?.trim() ?? "";
  const replaces = views.some((v) => v.name.toLocaleLowerCase() === name.toLocaleLowerCase());
  const full = !replaces && views.length >= MAX_VIEWS;
  const save = async () => {
    if (!name || full) return;
    setNaming(null);
    await setViews(withView(views, viewOf(name, state, columns)));
  };
  return (
    <>
      <Menu position="bottom-start" closeOnItemClick>
        <Menu.Target>
          <Button size="compact-sm" variant="default" leftSection={<IconBookmark size={14} />} data-testid="views-menu">
            Views
          </Button>
        </Menu.Target>
        <Menu.Dropdown miw={220}>
          {views.length === 0 && (
            <Text size="xs" c="dimmed" px="sm" py={4}>
              No saved views yet.
            </Text>
          )}
          {views.map((v) => (
            <Menu.Item
              key={v.name}
              onClick={() => void open(v)}
              rightSection={
                <ActionIcon
                  size="xs"
                  variant="subtle"
                  color="gray"
                  aria-label={`Delete the view ${v.name}`}
                  onClick={(e) => {
                    e.stopPropagation();
                    void setViews(withoutView(views, v.name));
                  }}
                >
                  <IconX size={12} />
                </ActionIcon>
              }
            >
              {v.name}
            </Menu.Item>
          ))}
          <Menu.Divider />
          <Menu.Item leftSection={<IconBookmarkPlus size={14} />} onClick={() => setNaming("")} data-testid="save-view">
            Save the current view…
          </Menu.Item>
          {admin && (
            <Menu.Item
              leftSection={<IconUserCog size={14} />}
              disabled={!filtered || total === undefined}
              title={filtered ? undefined : "Filter the library first"}
              onClick={() => setLimiting(true)}
              data-testid="limit-user-item"
            >
              Limit a user to these models…
            </Menu.Item>
          )}
        </Menu.Dropdown>
      </Menu>
      {limiting && total !== undefined && <LimitUserModal query={query} total={total} onClose={() => setLimiting(false)} />}
      <Modal opened={naming != null} onClose={() => setNaming(null)} title="Save the current view" size="sm">
        <Stack>
          <Text size="xs" c="dimmed">
            The search, filters, sort and the table&apos;s columns, under a name in the Views menu (yours only).
          </Text>
          <TextInput
            label="Name"
            value={naming ?? ""}
            maxLength={MAX_NAME}
            onChange={(e) => setNaming(e.currentTarget.value)}
            onKeyDown={(e) => e.key === "Enter" && void save()}
            error={full ? `At most ${MAX_VIEWS} views: delete one first.` : undefined}
            description={replaces ? "Replaces the view of this name." : undefined}
            data-autofocus
          />
          <Group justify="flex-end">
            <Button variant="default" onClick={() => setNaming(null)}>
              Cancel
            </Button>
            <Button disabled={!name || full} onClick={() => void save()} data-testid="confirm-save-view">
              Save
            </Button>
          </Group>
        </Stack>
      </Modal>
    </>
  );
}
