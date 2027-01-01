// The header's way to every page: a button for each, or on a small screen one menu with all.
import { Badge, Button, Group, Indicator, Menu, Stack, Text } from "@mantine/core";
import {
  IconBooks,
  IconChartBar,
  IconChevronDown,
  IconCopy,
  IconHelp,
  IconLibrary,
  IconListCheck,
  IconPhotoSearch,
  IconSettings,
  IconTools,
} from "@tabler/icons-react";

import { useUser } from "../auth/user";
import { hasPage, type Page } from "./route";

type PageButton = { value: Page; label: string; icon: typeof IconBooks };

/** The header's page buttons, in order (the status bar also leads to Jobs). */
const PAGE_BUTTONS: PageButton[] = [
  { value: "library", label: "Library", icon: IconBooks },
  { value: "libraries", label: "Libraries", icon: IconLibrary },
  { value: "jobs", label: "Jobs", icon: IconListCheck },
];

/** The pages of the Tools menu (Alt+4 opens it). */
const TOOLS: PageButton[] = [
  { value: "find", label: "Find by Image", icon: IconPhotoSearch },
  { value: "duplicates", label: "Duplicates", icon: IconCopy },
  { value: "stats", label: "Statistics", icon: IconChartBar },
];

/** A header button: an icon over a short label; `count` (the Jobs button's jobs under way) on the icon. */
function PageLabel({ icon: Icon, label, menu, count }: { icon: typeof IconBooks; label: string; menu?: boolean; count?: number }) {
  return (
    <Stack gap={1} align="center">
      <Indicator label={count} size={14} disabled={!count} offset={2} data-testid={count ? "jobs-badge" : undefined}>
        <Icon size={17} stroke={1.8} />
      </Indicator>
      <Group gap={2} wrap="nowrap">
        <Text span fz={11} fw={500} lh={1}>{label}</Text>
        {menu && <IconChevronDown size={10} />}
      </Group>
    </Stack>
  );
}

/** `underWay`: jobs queued or running, on the Jobs button. The menu's state is the shell's: Alt+4 opens it too. */
export function PageButtons({ page, onPage, small, underWay, toolsOpen, onToolsOpen }: {
  page: Page;
  onPage: (p: Page) => void;
  small: boolean;
  underWay: number;
  toolsOpen: boolean;
  onToolsOpen: (open: boolean) => void;
}) {
  const { limited } = useUser();
  const pages = PAGE_BUTTONS.filter((p) => hasPage(p.value, limited));
  const tool = TOOLS.find((t) => t.value === page);
  const shown = [...PAGE_BUTTONS, ...TOOLS].find((p) => p.value === page) ?? (page === "settings" ? { value: page, label: "Settings", icon: IconSettings } : { value: page, label: "Help", icon: IconHelp });
  const toolItems = TOOLS.filter((t) => hasPage(t.value, limited)).map((t) => (
    <Menu.Item key={t.value} leftSection={<t.icon size={14} />} onClick={() => onPage(t.value)} fw={page === t.value ? 600 : undefined}>
      {t.label}
    </Menu.Item>
  ));
  return small ? (
    <Menu opened={toolsOpen} onChange={onToolsOpen} position="bottom-start">
      <Menu.Target>
        <Button h={40} px={8} variant="filled" data-testid="pages-menu">
          <PageLabel icon={shown.icon} label={shown.label} menu />
        </Button>
      </Menu.Target>
      <Menu.Dropdown>
        {pages.map((p) => (
          <Menu.Item
            key={p.value}
            leftSection={<p.icon size={14} />}
            rightSection={p.value === "jobs" && underWay > 0 ? <Badge size="xs" circle>{underWay}</Badge> : undefined}
            onClick={() => onPage(p.value)}
            fw={page === p.value ? 600 : undefined}
          >
            {p.label}
          </Menu.Item>
        ))}
        <Menu.Label>Tools</Menu.Label>
        {toolItems}
      </Menu.Dropdown>
    </Menu>
  ) : (
    <Group gap={4} wrap="nowrap" style={{ overflowX: "auto", minWidth: 0 }} data-testid="pages">
      {pages.map((p) => (
        <Button
          key={p.value}
          h={40}
          px={8}
          variant={page === p.value ? "filled" : "default"}
          aria-current={page === p.value ? "page" : undefined}
          onClick={() => onPage(p.value)}
          style={{ flexShrink: 0 }}
        >
          <PageLabel icon={p.icon} label={p.label} count={p.value === "jobs" ? underWay : undefined} />
        </Button>
      ))}
      <Menu opened={toolsOpen} onChange={onToolsOpen} position="bottom-start">
        <Menu.Target>
          <Button h={40} px={8} variant={tool ? "filled" : "default"} aria-current={tool ? "page" : undefined} style={{ flexShrink: 0 }} data-testid="tools-menu">
            <PageLabel icon={tool?.icon ?? IconTools} label={tool ? tool.label : "Tools"} menu />
          </Button>
        </Menu.Target>
        <Menu.Dropdown>
          {toolItems}
        </Menu.Dropdown>
      </Menu>
    </Group>
  );
}
