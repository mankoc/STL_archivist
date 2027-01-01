// The accounts, for administrators: who there is, and what part of the library each one has.
import { api, type Schemas, unwrap } from "../api/client";
import { EMPTY } from "../browser/filters";
import { EMPTY_STATE, encodeLibrary } from "../browser/urlState";

/** Every account (administrators only). */
export const USERS_QUERY = { queryKey: ["users"], queryFn: async () => unwrap(await api.GET("/api/users")) };

/** What of the library an account has: all of it, the models a filter finds, or none, when what that
 * filter names was deleted or renamed. */
export function sees(user: Schemas["UserRow"]): "all" | "part" | "broken" {
  if (!user.limited) return "all";
  return user.access_broken ? "broken" : "part";
}

/** The Library's address with the filter and search an account is limited to. */
export function accessHash(access: Schemas["ModelQuery"]): string {
  return encodeLibrary({ ...EMPTY_STATE, filter: { ...EMPTY, ...access.filter }, search: access.search ?? "" });
}
