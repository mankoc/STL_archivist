// Settings: this user's preferences (and, in the desktop app, this computer's
// MeshPeek), the library's settings and what may be done to the archive files
// (administrators change them), the tags and
// names (the lookup editors), maintenance,
// sidecars (their settings and jobs), backups, compute workers, the
// downloadable components, and user administration. A tab is addressed as
// `#/settings/<tab>`.
import { Stack, Tabs } from "@mantine/core";
import { lazy, Suspense, useEffect, useState } from "react";

import { hasRole, useUser } from "../auth/user";
import { inDesktopShell } from "../desktop";
import { ComponentsPanel } from "../jobs/ComponentsPanel";
import { MaintenanceTab } from "../jobs/MaintenanceTab";
import { BackupsTab, SidecarsTab, WorkersTab } from "../jobs/SettingsTabs";
import { AccountSettings, MeshPeekSettings, PackerSettings, SignInSettings } from "./AccountTab";
import { LibrarySettingsForm } from "./LibraryTab";
import { currentHash } from "../shell/route";
import { settingsTab } from "./tabs";
import { Users } from "./UsersTab";

const LookupsPage = lazy(() => import("../lookups/LookupsPage").then((m) => ({ default: m.LookupsPage })));

export function SettingsPage() {
  const user = useUser();
  const admin = hasRole(user, "admin");
  const editor = hasRole(user, "editor");
  const components = admin || inDesktopShell();
  const tabs = [
    "account", "library", "archives", "tags", "maintenance", "sidecars", ...(admin ? ["backups"] : []), "workers",
    ...(components ? ["components"] : []), ...(admin ? ["users"] : []),
  ];
  const [tab, setTab] = useState(() => settingsTab(location.hash, tabs));
  // A link to another tab (`#/settings/tags`, or `#/lookups` that leads there) while the page shows.
  const names = tabs.join();
  useEffect(() => {
    const onHash = () => {
      const hash = currentHash(location.hash);
      if (/^#\/?settings(\/|$)/.test(hash)) setTab(settingsTab(hash, names.split(",")));
    };
    window.addEventListener("hashchange", onHash);
    return () => window.removeEventListener("hashchange", onHash);
  }, [names]);
  return (
    <Tabs
      value={tab}
      onChange={(t) => {
        if (!t) return;
        setTab(t);
        history.replaceState(null, "", `#/settings/${t}`);
      }}
      p="md"
      keepMounted={false}
    >
      <Tabs.List mb="md">
        <Tabs.Tab value="account">Account</Tabs.Tab>
        <Tabs.Tab value="library">Library</Tabs.Tab>
        <Tabs.Tab value="archives">Archive files</Tabs.Tab>
        <Tabs.Tab value="tags">Tags &amp; names</Tabs.Tab>
        <Tabs.Tab value="maintenance">Maintenance</Tabs.Tab>
        <Tabs.Tab value="sidecars">Sidecars</Tabs.Tab>
        {admin && <Tabs.Tab value="backups">Backups &amp; transfer</Tabs.Tab>}
        <Tabs.Tab value="workers">Workers</Tabs.Tab>
        {components && <Tabs.Tab value="components">Components</Tabs.Tab>}
        {admin && <Tabs.Tab value="users">Users</Tabs.Tab>}
      </Tabs.List>
      <Tabs.Panel value="account">
        <Stack maw={520}>
          <AccountSettings />
          <SignInSettings />
          {inDesktopShell() && <MeshPeekSettings />}
          {inDesktopShell() && <PackerSettings />}
        </Stack>
      </Tabs.Panel>
      <Tabs.Panel value="library">
        <LibrarySettingsForm editable={admin} part="library" />
      </Tabs.Panel>
      <Tabs.Panel value="archives">
        <LibrarySettingsForm editable={admin} part="archives" />
      </Tabs.Panel>
      <Tabs.Panel value="tags">
        <Suspense fallback={null}>
          <LookupsPage />
        </Suspense>
      </Tabs.Panel>
      <Tabs.Panel value="maintenance">
        <MaintenanceTab />
      </Tabs.Panel>
      <Tabs.Panel value="sidecars">
        <SidecarsTab editor={editor} admin={admin} />
      </Tabs.Panel>
      {admin && (
        <Tabs.Panel value="backups">
          <BackupsTab />
        </Tabs.Panel>
      )}
      <Tabs.Panel value="workers">
        <WorkersTab editor={editor} />
      </Tabs.Panel>
      {components && (
        <Tabs.Panel value="components">
          <ComponentsPanel admin={admin} />
        </Tabs.Panel>
      )}
      {admin && (
        <Tabs.Panel value="users">
          <Users />
        </Tabs.Panel>
      )}
    </Tabs>
  );
}
