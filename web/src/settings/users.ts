// The accounts, for administrators: who there is, and what part of the library each one has.
import { api, type Schemas, unwrap } from "../api/client";
import { EMPTY } from "../browser/filters";
import { DEFAULT_FIELDS } from "../browser/search";
import { EMPTY_STATE, encodeLibrary } from "../browser/urlState";

/** Every account (administrators only). */
export const USERS_QUERY = { queryKey: ["users"], queryFn: async () => unwrap(await api.GET("/api/users")) };

/** What of the library an account has: all of it, the models a filter finds, or none, when that
 * filter finds no model now. */
export function sees(user: Schemas["UserRow"]): "all" | "part" | "nothing" {
  if (!user.limited) return "all";
  return user.sees_nothing ? "nothing" : "part";
}

/** The Library's address that lists what an account is limited to: its filter, its search and how that
 * looks, and its folder in the Folders tab (`inFolder`), where the page can show and change it. */
export function accessHash(access: Schemas["ModelQuery"]): string {
  const { subtree, folder, ...include } = access.filter?.include ?? {};
  const place = subtree?.[0] ?? folder?.[0];
  return encodeLibrary({
    ...EMPTY_STATE,
    filter: { ...EMPTY, ...access.filter, include },
    search: access.search ?? "",
    options: { fields: access.search_fields?.length ? access.search_fields : DEFAULT_FIELDS, fuzzy: access.fuzzy ?? false },
    ...(typeof place === "string" && { tab: "folders", folder: place, subfolders: subtree != null }),
  });
}
