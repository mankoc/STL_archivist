// The signed-in application frame: header with the user menu, the pages, and
// the status bar at the bottom.
import { ActionIcon, AppShell, Group, Title, Tooltip, useMantineColorScheme } from "@mantine/core";
import { useDisclosure, useHotkeys, useMediaQuery } from "@mantine/hooks";
import { IconHelp, IconInfoCircle, IconSettings } from "@tabler/icons-react";
import { useQuery } from "@tanstack/react-query";
import { lazy, Suspense, useEffect, useState } from "react";

import { ACCENT_SETTING, DEFAULT_ACCENT, isAccent, useSetAccent } from "../accent";
import { type Schemas } from "../api/client";
import { usePrefs } from "../settings/useUserSetting";
import { useServerEvents } from "../api/events";
import { activeCount } from "../jobs/notices";
import { onJobEvent, useJobNotices } from "./JobNotices";
import { UserContext } from "../auth/user";
import { BrowserPage } from "../browser/BrowserPage";
import { PAGE_KEYS } from "../browser/shortcuts";
import { hasPage, type Page, usePage } from "./route";
import { SMALL_SCREEN } from "./screen";
import { STATUS_BAR_HEIGHT, StatusBar } from "./StatusBar";
import { CommandPalette } from "./CommandPalette";
import { UpdateBanner } from "./UpdateBanner";
import { CHECK_UPDATES } from "./updates";
import { JOBS_QUERY } from "../jobs/queries";
import { AboutModal, PasswordModal } from "./dialogs";
import { PageButtons } from "./PageButtons";
import { UserMenu } from "./UserMenu";

// Loaded when opened: the browser is what nearly every visit needs.
const HelpPage = lazy(() => import("../help/HelpPage").then((m) => ({ default: m.HelpPage })));
const JobsPage = lazy(() => import("../jobs/JobsPage").then((m) => ({ default: m.JobsPage })));
const LibrariesPage = lazy(() => import("../jobs/LibrariesPage").then((m) => ({ default: m.LibrariesPage })));
const DuplicatesPage = lazy(() => import("../tools/DuplicatesPage").then((m) => ({ default: m.DuplicatesPage })));
const FindByImagePage = lazy(() => import("../tools/FindByImagePage").then((m) => ({ default: m.FindByImagePage })));
const StatsPage = lazy(() => import("../tools/StatsPage").then((m) => ({ default: m.StatsPage })));
const SettingsPage = lazy(() => import("../settings/SettingsPage").then((m) => ({ default: m.SettingsPage })));

export function Shell({ user }: { user: Schemas["User"] }) {
  useServerEvents(onJobEvent);
  useJobNotices();
  // Jobs queued or running: a badge on the Jobs button (kept current by the job events).
  const jobs = useQuery(JOBS_QUERY);
  const underWay = activeCount(jobs.data);
  const [passwordOpen, password] = useDisclosure(false);
  const [aboutOpen, about] = useDisclosure(false);
  const [address, goTo] = usePage();
  const page = hasPage(address, user.limited) ? address : "library";
  const setPage = (p: Page) => hasPage(p, user.limited) && goTo(p);
  const [toolsOpen, setToolsOpen] = useState(false);
  // A small screen: every page in one menu (Alt+4 opens it), and no name beside the avatar.
  const small = useMediaQuery(SMALL_SCREEN) ?? false;
  // Alt and a number goes to a page, or opens the Tools menu (`shortcuts.ts`).
  useHotkeys(PAGE_KEYS.map((k) => [k.hotkey, () => (k.page === "tools" ? setToolsOpen((o) => !o) : setPage(k.page as Page))]));
  // The colour scheme and accent colour this user chose (Settings → Account).
  const { setColorScheme } = useMantineColorScheme();
  const setAccent = useSetAccent();
  const prefs = usePrefs();
  useEffect(() => {
    const scheme = prefs?.color_scheme;
    if (scheme === "light" || scheme === "dark" || scheme === "auto") setColorScheme(scheme);
    const accent = prefs?.[ACCENT_SETTING];
    if (prefs) setAccent(isAccent(accent) ? accent : DEFAULT_ACCENT);
  }, [prefs, setColorScheme, setAccent]);
  return (
    <UserContext.Provider value={user}>
      <AppShell header={{ height: 48 }} footer={{ height: STATUS_BAR_HEIGHT }} padding={0}>
        <AppShell.Header>
          <Group h="100%" px="md" justify="space-between">
            <Group gap="lg" wrap="nowrap" style={{ minWidth: 0 }}>
              <Title order={4} style={{ flexShrink: 0 }}>StlArchivist</Title>
              <PageButtons page={page} onPage={setPage} small={small} underWay={underWay} toolsOpen={toolsOpen} onToolsOpen={setToolsOpen} />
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
              <UserMenu user={user} small={small} onPage={setPage} onAbout={about.open} onPassword={password.open} />
            </Group>
          </Group>
        </AppShell.Header>
        <AppShell.Main style={{ height: "100vh", paddingTop: 48, paddingBottom: STATUS_BAR_HEIGHT, display: "flex", flexDirection: "column" }}>
          <UpdateBanner enabled={prefs?.[CHECK_UPDATES] === true} />
          <CommandPalette />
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
