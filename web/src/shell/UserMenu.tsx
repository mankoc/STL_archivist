// The signed-in user in the header, with their menu.
import { Avatar, Group, Menu, Text, UnstyledButton } from "@mantine/core";
import { IconHelp, IconInfoCircle, IconKey, IconLogout, IconSettings } from "@tabler/icons-react";
import { useQueryClient } from "@tanstack/react-query";

import { api, type Schemas } from "../api/client";
import { type Page } from "./route";

export function UserMenu({ user, small, onPage, onAbout, onPassword }: {
  user: Schemas["User"];
  /** A small screen: no name beside the avatar. */
  small: boolean;
  onPage: (p: Page) => void;
  onAbout: () => void;
  onPassword: () => void;
}) {
  const queryClient = useQueryClient();
  const logout = async () => {
    await api.POST("/api/auth/logout");
    await queryClient.invalidateQueries({ queryKey: ["auth"] });
  };
  return (
    <Menu position="bottom-end">
      <Menu.Target>
        <UnstyledButton>
          <Group gap="xs">
            <Avatar size="sm" radius="xl">
              {user.name.slice(0, 1).toUpperCase()}
            </Avatar>
            {!small && <Text size="sm">{user.name}</Text>}
            {!small && (
              <Text size="xs" c="dimmed">
                {user.role}
              </Text>
            )}
          </Group>
        </UnstyledButton>
      </Menu.Target>
      <Menu.Dropdown>
        <Menu.Item leftSection={<IconSettings size={14} />} onClick={() => onPage("settings")}>
          Settings
        </Menu.Item>
        <Menu.Item leftSection={<IconHelp size={14} />} onClick={() => onPage("help")}>
          Help
        </Menu.Item>
        <Menu.Item leftSection={<IconInfoCircle size={14} />} onClick={onAbout}>
          About
        </Menu.Item>
        <Menu.Item leftSection={<IconKey size={14} />} onClick={onPassword}>
          Change password
        </Menu.Item>
        <Menu.Item leftSection={<IconLogout size={14} />} onClick={logout}>
          Sign out
        </Menu.Item>
      </Menu.Dropdown>
    </Menu>
  );
}
