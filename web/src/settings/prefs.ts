// The user's own settings (`/api/me/settings`): key → any JSON value. The pure
// parts of the optimistic writes `useUserSetting` makes.

/** A user's settings by key, as the server has them. */
export type Prefs = Record<string, unknown>;

/** `prefs` with `key` set to `value`; `undefined` removes the key. */
export function withSetting(prefs: Prefs | undefined, key: string, value: unknown): Prefs {
  const next = { ...prefs };
  if (value === undefined) delete next[key];
  else next[key] = value;
  return next;
}

/** `prefs` after a failed write of `wrote` to `key`: back to `previous`, unless a
 * later write changed the key meanwhile. */
export function rolledBack(prefs: Prefs | undefined, key: string, wrote: unknown, previous: unknown): Prefs | undefined {
  if (JSON.stringify(prefs?.[key]) !== JSON.stringify(wrote)) return prefs;
  return withSetting(prefs, key, previous);
}

/** A switch setting: on only when stored as `true`. */
export const isTrue = (stored: unknown): boolean => stored === true;
