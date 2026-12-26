// The signed-in application frame: header with the user menu, the pages, and
// the status bar at the bottom.
import { ActionIcon, Anchor, AppShell, Avatar, Badge, Button, Group, Image, Indicator, Menu, Modal, PasswordInput, Stack, Text, Title, Tooltip, UnstyledButton, useMantineColorScheme } from "@mantine/core";
import { useDisclosure, useHotkeys, useMediaQuery } from "@mantine/hooks";
import { notifications } from "@mantine/notifications";
import {
  IconBooks,
  IconChartBar,
  IconChevronDown,
  IconCopy,
  IconHelp,
  IconInfoCircle,
  IconKey,
  IconLibrary,
  IconListCheck,
  IconLogout,
  IconPhotoSearch,
  IconSettings,
  IconTools,
} from "@tabler/icons-react";
import { useQueryClient } from "@tanstack/react-query";
import { useQuery } from "@tanstack/react-query";
import { type FormEvent, lazy, Suspense, useEffect, useState } from "react";

import { ACCENT_SETTING, DEFAULT_ACCENT, isAccent, useSetAccent } from "../accent";
import { api, type Schemas, unwrap } from "../api/client";
import { useServerEvents } from "../api/events";
import { activeCount } from "../jobs/notices";
import { onJobEvent, useJobNotices } from "./JobNotices";
import { UserContext } from "../auth/user";
import { BrowserPage } from "../browser/BrowserPage";
import { PAGE_KEYS } from "../browser/shortcuts";
import splash from "../help/splash.jpg";
import { type Page, usePage } from "./route";
import { SMALL_SCREEN } from "./screen";
import { STATUS_BAR_HEIGHT, StatusBar } from "./StatusBar";
import { UpdateBanner } from "./UpdateBanner";
import { CHECK_UPDATES } from "./updates";

// Loaded when opened: the browser is what nearly every visit needs.
const HelpPage = lazy(() => import("../help/HelpPage").then((m) => ({ default: m.HelpPage })));
const JobsPage = lazy(() => import("../jobs/JobsPage").then((m) => ({ default: m.JobsPage })));
const LibrariesPage = lazy(() => import("../jobs/LibrariesPage").then((m) => ({ default: m.LibrariesPage })));
const DuplicatesPage = lazy(() => import("../tools/DuplicatesPage").then((m) => ({ default: m.DuplicatesPage })));
const FindByImagePage = lazy(() => import("../tools/FindByImagePage").then((m) => ({ default: m.FindByImagePage })));
const StatsPage = lazy(() => import("../tools/StatsPage").then((m) => ({ default: m.StatsPage })));
const SettingsPage = lazy(() => import("../settings/SettingsPage").then((m) => ({ default: m.SettingsPage })));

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

export function Shell({ user }: { user: Schemas["User"] }) {
  useServerEvents(onJobEvent);
  useJobNotices();
  const queryClient = useQueryClient();
  // Jobs queued or running: a badge on the Jobs button (kept current by the job events).
  const jobs = useQuery({ queryKey: ["jobs"], queryFn: async () => unwrap(await api.GET("/api/jobs")) });
  const underWay = activeCount(jobs.data);
  const [passwordOpen, password] = useDisclosure(false);
  const [aboutOpen, about] = useDisclosure(false);
  const [page, setPage] = usePage();
  const [toolsOpen, setToolsOpen] = useState(false);
  const tool = TOOLS.find((t) => t.value === page);
  // A small screen: every page in one menu (Alt+4 opens it), and no name beside the avatar.
  const small = useMediaQuery(SMALL_SCREEN) ?? false;
  const shown = [...PAGE_BUTTONS, ...TOOLS].find((p) => p.value === page) ?? (page === "settings" ? { value: page, label: "Settings", icon: IconSettings } : { value: page, label: "Help", icon: IconHelp });
  // Alt and a number goes to a page, or opens the Tools menu (`shortcuts.ts`).
  useHotkeys(PAGE_KEYS.map((k) => [k.hotkey, () => (k.page === "tools" ? setToolsOpen((o) => !o) : setPage(k.page as Page))]));
  // The colour scheme and accent colour this user chose (Settings → Account).
  const { setColorScheme } = useMantineColorScheme();
  const setAccent = useSetAccent();
  const prefs = useQuery({ queryKey: ["me-settings"], queryFn: async () => unwrap(await api.GET("/api/me/settings")) as Record<string, unknown> });
  useEffect(() => {
    const scheme = prefs.data?.color_scheme;
    if (scheme === "light" || scheme === "dark" || scheme === "auto") setColorScheme(scheme);
    const accent = prefs.data?.[ACCENT_SETTING];
    if (prefs.data) setAccent(isAccent(accent) ? accent : DEFAULT_ACCENT);
  }, [prefs.data, setColorScheme, setAccent]);
  const logout = async () => {
    await api.POST("/api/auth/logout");
    await queryClient.invalidateQueries({ queryKey: ["auth"] });
  };
  return (
    <UserContext.Provider value={user}>
      <AppShell header={{ height: 48 }} footer={{ height: STATUS_BAR_HEIGHT }} padding={0}>
        <AppShell.Header>
          <Group h="100%" px="md" justify="space-between">
            <Group gap="lg" wrap="nowrap" style={{ minWidth: 0 }}>
              <Title order={4} style={{ flexShrink: 0 }}>StlArchivist</Title>
              {small ? (
                <Menu opened={toolsOpen} onChange={setToolsOpen} position="bottom-start">
                  <Menu.Target>
                    <Button h={40} px={8} variant="filled" data-testid="pages-menu">
                      <PageLabel icon={shown.icon} label={shown.label} menu />
                    </Button>
                  </Menu.Target>
                  <Menu.Dropdown>
                    {PAGE_BUTTONS.map((p) => (
                      <Menu.Item
                        key={p.value}
                        leftSection={<p.icon size={14} />}
                        rightSection={p.value === "jobs" && underWay > 0 ? <Badge size="xs" circle>{underWay}</Badge> : undefined}
                        onClick={() => setPage(p.value)}
                        fw={page === p.value ? 600 : undefined}
                      >
                        {p.label}
                      </Menu.Item>
                    ))}
                    <Menu.Label>Tools</Menu.Label>
                    {TOOLS.map((t) => (
                      <Menu.Item key={t.value} leftSection={<t.icon size={14} />} onClick={() => setPage(t.value)} fw={page === t.value ? 600 : undefined}>
                        {t.label}
                      </Menu.Item>
                    ))}
                  </Menu.Dropdown>
                </Menu>
              ) : (
                <Group gap={4} wrap="nowrap" style={{ overflowX: "auto", minWidth: 0 }} data-testid="pages">
                  {PAGE_BUTTONS.map((p) => (
                    <Button
                      key={p.value}
                      h={40}
                      px={8}
                      variant={page === p.value ? "filled" : "default"}
                      aria-current={page === p.value ? "page" : undefined}
                      onClick={() => setPage(p.value)}
                      style={{ flexShrink: 0 }}
                    >
                      <PageLabel icon={p.icon} label={p.label} count={p.value === "jobs" ? underWay : undefined} />
                    </Button>
                  ))}
                  <Menu opened={toolsOpen} onChange={setToolsOpen} position="bottom-start">
                    <Menu.Target>
                      <Button h={40} px={8} variant={tool ? "filled" : "default"} aria-current={tool ? "page" : undefined} style={{ flexShrink: 0 }} data-testid="tools-menu">
                        <PageLabel icon={tool?.icon ?? IconTools} label={tool ? tool.label : "Tools"} menu />
                      </Button>
                    </Menu.Target>
                    <Menu.Dropdown>
                      {TOOLS.map((t) => (
                        <Menu.Item key={t.value} leftSection={<t.icon size={14} />} onClick={() => setPage(t.value)} fw={page === t.value ? 600 : undefined}>
                          {t.label}
                        </Menu.Item>
                      ))}
                    </Menu.Dropdown>
                  </Menu>
                </Group>
              )}
            </Group>
            <Group gap="xs">
            <Tooltip label="Help">
              <ActionIcon variant={page === "help" ? "light" : "subtle"} size="lg" aria-label="Help" onClick={() => setPage("help")} data-testid="help-button">
                <IconHelp size={20} />
              </ActionIcon>
            </Tooltip>
            {!small && (
              <Tooltip label="About StlArchivist">
                <ActionIcon variant="subtle" size="lg" aria-label="About" onClick={about.open} data-testid="about-button">
                  <IconInfoCircle size={20} />
                </ActionIcon>
              </Tooltip>
            )}
            <Tooltip label="Settings (Alt+5)">
              <ActionIcon
                variant={page === "settings" ? "filled" : "subtle"}
                size="lg"
                aria-label="Settings"
                aria-current={page === "settings" ? "page" : undefined}
                onClick={() => setPage("settings")}
                data-testid="settings-button"
              >
                <IconSettings size={20} />
              </ActionIcon>
            </Tooltip>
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
                <Menu.Item leftSection={<IconSettings size={14} />} onClick={() => setPage("settings")}>
                  Settings
                </Menu.Item>
                <Menu.Item leftSection={<IconHelp size={14} />} onClick={() => setPage("help")}>
                  Help
                </Menu.Item>
                <Menu.Item leftSection={<IconInfoCircle size={14} />} onClick={about.open}>
                  About
                </Menu.Item>
                <Menu.Item leftSection={<IconKey size={14} />} onClick={password.open}>
                  Change password
                </Menu.Item>
                <Menu.Item leftSection={<IconLogout size={14} />} onClick={logout}>
                  Sign out
                </Menu.Item>
              </Menu.Dropdown>
            </Menu>
            </Group>
          </Group>
        </AppShell.Header>
        <AppShell.Main style={{ height: "100vh", paddingTop: 48, paddingBottom: STATUS_BAR_HEIGHT, display: "flex", flexDirection: "column" }}>
          <UpdateBanner enabled={prefs.data?.[CHECK_UPDATES] === true} />
          {/* The library stays mounted while another page shows: its filters, open folders,
              selection and scroll position are there when it comes back. */}
          <div style={{ display: page === "library" ? "contents" : "none" }} data-testid="library-page">
            <BrowserPage active={page === "library"} />
          </div>
          <Suspense fallback={null}>
          {page === "help" ? (
            <HelpPage />
          ) : page === "libraries" ? (
            <LibrariesPage />
          ) : page === "jobs" ? (
            <JobsPage />
          ) : page === "settings" ? (
            <SettingsPage />
          ) : page === "stats" ? (
            <StatsPage />
          ) : page === "duplicates" ? (
            <DuplicatesPage />
          ) : page === "find" ? (
            <FindByImagePage />
          ) : null}
          </Suspense>
        </AppShell.Main>
        <AppShell.Footer>
          <StatusBar />
        </AppShell.Footer>
        <PasswordModal opened={passwordOpen} onClose={password.close} />
        <AboutModal opened={aboutOpen} onClose={about.close} />
      </AppShell>
    </UserContext.Provider>
  );
}

function PasswordModal({ opened, onClose }: { opened: boolean; onClose: () => void }) {
  const queryClient = useQueryClient();
  const [current, setCurrent] = useState("");
  const [next, setNext] = useState("");
  const [error, setError] = useState<string | null>(null);
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    try {
      unwrap(await api.PUT("/api/auth/password", { body: { current, new: next } }));
      notifications.show({
        message: "Password changed. You stay signed in here; your other sign-ins and compute workers were signed out (start a worker again under Settings → Workers).",
        autoClose: 10000,
      });
      setCurrent("");
      setNext("");
      setError(null);
      onClose();
      await queryClient.invalidateQueries({ queryKey: ["worker-tokens"] });
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };
  return (
    <Modal opened={opened} onClose={onClose} title="Change password">
      <Stack component="form" onSubmit={submit}>
        <PasswordInput label="Current password" value={current} onChange={(e) => setCurrent(e.currentTarget.value)} required />
        <PasswordInput label="New password" description="At least 8 characters" value={next} onChange={(e) => setNext(e.currentTarget.value)} required />
        {error && (
          <Text c="red" size="sm">
            {error}
          </Text>
        )}
        <Button type="submit">Change</Button>
      </Stack>
    </Modal>
  );
}

function AboutModal({ opened, onClose }: { opened: boolean; onClose: () => void }) {
  const info = useQuery({ queryKey: ["system-info"], queryFn: async () => unwrap(await api.GET("/api/system/info")), enabled: opened });
  return (
    <Modal opened={opened} onClose={onClose} title="About StlArchivist" size="lg">
      <Stack gap="xs">
        <Image src={splash} alt="The archivist with a model in his hand" radius="md" />
        <Text size="sm">
          StlArchivist catalogues collections of 3D-printable model archives (.zip, .7z, .rar): metadata, thumbnails,
          tags, duplicates and AI tagging, in a server that this web client and the desktop app share.
        </Text>
        <Text size="sm">Version: {info.data?.version ?? "…"}{info.data?.build ? ` ${info.data.build}` : ""} (this server)</Text>
        <Text size="sm">
          Created by MrIxolite ·{" "}
          <Anchor href="https://github.com/mankoc/STL_archivist" target="_blank" rel="noreferrer">
            github.com/mankoc/STL_archivist
          </Anchor>
        </Text>
        <Text size="sm">Models in this library: {info.data?.models.toLocaleString() ?? "…"}</Text>
        <Text size="xs" c="dimmed">Copyright © 2026 MrIxolite. Licensed CC BY-NC-SA 4.0.</Text>
      </Stack>
    </Modal>
  );
}
