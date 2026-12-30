// The client's start: the theme with the user's accent, the notices, the server's data cache, and the application.
import "@mantine/core/styles.css";
import "@mantine/notifications/styles.css";
import "@mantine/dropzone/styles.css";
import "@mantine/spotlight/styles.css";

import { MantineProvider } from "@mantine/core";
import { Notifications } from "@mantine/notifications";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { StrictMode, useMemo, useState } from "react";
import { createRoot } from "react-dom/client";

import { type Accent, AccentContext, rememberAccent, savedAccent } from "./accent";
import { ApiError, whenSessionEnds } from "./api/client";
import { theme } from "./theme";
import { App } from "./App";
import { ErrorBoundary } from "./ErrorBoundary";
import notices from "./shell/Notifications.module.css";

const queryClient = new QueryClient({
  defaultOptions: { queries: { retry: (n, e) => !(e instanceof ApiError && e.status < 500) && n < 2, refetchOnWindowFocus: false } },
});

// A session that ended (signed out elsewhere, password changed, idle too long) shows the
// sign-in screen, whether a read or a write found out.
whenSessionEnds(() => void queryClient.invalidateQueries({ queryKey: ["auth"] }));

/** The theme in the user's accent colour (accent.ts), which the shell and Settings change. */
function Root() {
  const [accent, setAccent] = useState<Accent>(savedAccent);
  const themed = useMemo(() => ({ ...theme, primaryColor: accent }), [accent]);
  const change = useMemo(
    () => (a: Accent) => {
      rememberAccent(a);
      setAccent(a);
    },
    [],
  );
  return (
    <MantineProvider theme={themed} defaultColorScheme="auto">
      <Notifications classNames={{ root: notices.root }} />
      <AccentContext.Provider value={change}>
        <QueryClientProvider client={queryClient}>
          <ErrorBoundary>
            <App />
          </ErrorBoundary>
        </QueryClientProvider>
      </AccentContext.Provider>
    </MantineProvider>
  );
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <Root />
  </StrictMode>,
);
