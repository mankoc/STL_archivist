// The server's event stream (`/api/events`): library changes invalidate what
// the views show; job events update the job list. Reconnects with backoff.
import { type QueryClient, useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";

import type { Schemas } from "./client";

/** A message of the server's event stream. */
export type ServerEvent = Schemas["ServerEvent"];
type Job = Schemas["JobInfo"];

/** The query keys a library change makes stale. */
export const LIBRARY_KEYS = [
  "ids",
  "rows",
  "tree",
  "model",
  "model-files",
  "model-viewable",
  "model-warnings",
  "editor",
  "lookups",
  "libraries",
  "folder-patterns",
  "removed",
  "name-check",
  "grid",
  "stats",
] as const;

/** What a change of `what: "rows"` makes stale: a cell outside the filter pane. */
const ROW_KEYS = ["ids", "rows", "model", "editor", "grid", "folder-cells"] as const;

/** The query keys to reload after the changes `whats`. */
export function staleKeys(whats: Set<string>): readonly string[] {
  return whats.size > 0 && [...whats].every((w) => w === "rows") ? ROW_KEYS : LIBRARY_KEYS;
}

/** The stream is connected: the server's announcements of library changes arrive. */
let live = false;

/**
 * What a page reloads itself after a write the server announces (`announce_changes`):
 * only the keys outside `LIBRARY_KEYS` while the stream is connected, since its
 * announcement reloads the others; all of them while it is down.
 */
export function ownReloads(keys: readonly string[], streamUp: boolean): string[] {
  const library: readonly string[] = LIBRARY_KEYS;
  return streamUp ? keys.filter((k) => !library.includes(k)) : [...keys];
}

/** After a library write: reload `keys` that the event stream will not ([`ownReloads`]). */
export async function reloadAfterWrite(queryClient: QueryClient, keys: readonly string[]): Promise<void> {
  for (const key of ownReloads(keys, live)) await queryClient.invalidateQueries({ queryKey: [key] });
}

/** Library changes that follow one another reload the views this often at most. */
export const RELOAD_DELAY = 300;
/** A change after a quiet time waits only this long, for those that come together with it. */
export const FIRST_DELAY = 30;

/** `run`, once for any number of calls: `first` ms after a call, but not before `ms` have passed
 * since it last ran. */
export function coalesced(run: () => void, ms: number, first: number): { call: () => void; cancel: () => void } {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let last = -Infinity;
  return {
    call: () => {
      timer ??= setTimeout(() => {
        timer = undefined;
        last = performance.now();
        run();
      }, Math.max(first, last + ms - performance.now()));
    },
    cancel: () => clearTimeout(timer),
  };
}

/** Every event, for components that follow one (a job's log lines). */
const bus = new EventTarget();

/** Call `handler` with every server event while the component is mounted. Give it a stable function. */
export function useServerEvent(handler: (e: ServerEvent) => void): void {
  useEffect(() => {
    const listener = (e: Event) => handler((e as CustomEvent<ServerEvent>).detail);
    bus.addEventListener("event", listener);
    return () => bus.removeEventListener("event", listener);
  }, [handler]);
}

/** What following the event stream reports. */
export interface StreamHandlers {
  event: (e: ServerEvent) => void;
  /** The stream is back after a break (a server restart, sleep, the network): what
   * happened meanwhile was missed. */
  reconnected: () => void;
  /** The socket opened (`true`) or closed. */
  connected?: (up: boolean) => void;
}

/**
 * Follow the event stream at `url`, reconnecting with backoff. Returns what stops
 * following it. `open` makes the socket (tests give a fake one).
 */
export function followEvents(url: string, on: StreamHandlers, open: (url: string) => WebSocket = (u) => new WebSocket(u)): () => void {
  let socket: WebSocket | undefined;
  let retry = 1000;
  let stopped = false;
  let opened = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const connect = () => {
    socket = open(url);
    socket.onopen = () => {
      retry = 1000;
      on.connected?.(true);
      if (opened) on.reconnected();
      opened = true;
    };
    socket.onmessage = (msg) => {
      let event: ServerEvent;
      try {
        event = JSON.parse(msg.data as string) as ServerEvent;
      } catch {
        return;
      }
      on.event(event);
    };
    socket.onclose = () => {
      on.connected?.(false);
      if (!stopped) {
        timer = setTimeout(connect, retry);
        retry = Math.min(retry * 2, 30000);
      }
    };
  };
  connect();
  return () => {
    stopped = true;
    clearTimeout(timer);
    socket?.close();
  };
}

/** Connect to the event stream (once, in the signed-in shell). */
export function useServerEvents(onEvent?: (e: ServerEvent) => void): void {
  const queryClient = useQueryClient();
  useEffect(() => {
    // A burst of changes (a mass edit, another client typing) is one reload.
    const whats = new Set<string>();
    const reload = coalesced(() => {
      for (const key of staleKeys(whats)) void queryClient.invalidateQueries({ queryKey: [key] });
      whats.clear();
    }, RELOAD_DELAY, FIRST_DELAY);
    const proto = location.protocol === "https:" ? "wss" : "ws";
    const stop = followEvents(`${proto}://${location.host}/api/events`, {
      event: (event) => {
        if (event.type === "library_changed" || event.type === "resync") {
          whats.add(event.type === "resync" ? "resync" : event.what);
          reload.call();
        }
        if (event.type === "job") {
          // Progress arrives twice a second: patch the cached list instead of refetching.
          const job = event.job;
          queryClient.setQueryData<Job[]>(["jobs"], (old) =>
            old ? (old.some((j) => j.id === job.id) ? old.map((j) => (j.id === job.id ? job : j)) : [...old, job]) : old,
          );
        }
        if (event.type === "resync" || event.type === "jobs_cleared") void queryClient.invalidateQueries({ queryKey: ["jobs"] });
        onEvent?.(event);
        bus.dispatchEvent(new CustomEvent("event", { detail: event }));
      },
      // As for a resync: everything shown may be stale, and a restarted server
      // numbers its jobs from 1 again.
      reconnected: () => {
        whats.add("resync");
        reload.call();
        void queryClient.invalidateQueries({ queryKey: ["jobs"] });
      },
      connected: (up) => {
        live = up;
      },
    });
    return () => {
      live = false;
      stop();
      reload.cancel();
    };
  }, [queryClient, onEvent]);
}
