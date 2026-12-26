// Reading and writing the user's own settings (`/api/me/settings`), one way for
// every page: writes show at once, and a refused one is undone and reported.
import { notifications } from "@mantine/notifications";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useCallback } from "react";

import { api, unwrap } from "../api/client";
import { type Prefs, rolledBack, withSetting } from "./prefs";

export const PREFS_QUERY = {
  queryKey: ["me-settings"],
  queryFn: async (): Promise<Prefs> => unwrap(await api.GET("/api/me/settings")),
};

/** All of the user's settings; undefined while they load. */
export function usePrefs(): Prefs | undefined {
  return useQuery(PREFS_QUERY).data;
}

/**
 * Write one setting: at once in the cache, then on the server (`undefined`
 * removes it). A refused write is undone and shown; the result says whether it
 * was saved.
 */
export function useWriteSetting(): (key: string, value: unknown) => Promise<boolean> {
  const queryClient = useQueryClient();
  return useCallback(
    async (key: string, value: unknown) => {
      const previous = queryClient.getQueryData<Prefs>(PREFS_QUERY.queryKey)?.[key];
      queryClient.setQueryData<Prefs>(PREFS_QUERY.queryKey, (old) => withSetting(old, key, value));
      try {
        if (value === undefined) unwrap(await api.DELETE("/api/me/settings/{key}", { params: { path: { key } } }));
        else unwrap(await api.PUT("/api/me/settings/{key}", { params: { path: { key } }, body: value }));
        return true;
      } catch (err) {
        queryClient.setQueryData<Prefs>(PREFS_QUERY.queryKey, (old) => rolledBack(old, key, value, previous));
        notifications.show({ color: "red", title: "Setting not saved", message: (err as Error).message });
        return false;
      }
    },
    [queryClient],
  );
}

/** One setting, as `read` makes it of the stored value (`undefined` when there is none), and its writer. */
export function useUserSetting<T>(key: string, read: (stored: unknown) => T): [T, (value: T | undefined) => Promise<boolean>] {
  const prefs = usePrefs();
  const write = useWriteSetting();
  const set = useCallback((value: T | undefined) => write(key, value), [write, key]);
  return [read(prefs?.[key]), set];
}
