// The typed API client. Types come from the server's OpenAPI document
// (`npm run gen:api`); requests are same-origin, so the session cookie set at
// sign-in authenticates them.
import createClient from "openapi-fetch";

import type { components, paths } from "./schema";

/** The API's types by name, generated from the server (`npm run gen:api`). */
export type Schemas = components["schemas"];

/** Sent with every request: the server refuses changes made with the session cookie without it (no other site can send it). */
const CLIENT_HEADERS = { "X-Requested-With": "stl-web" };

/** The API client: every request goes through it, typed by path. */
export const api = createClient<paths>({ baseUrl: "", credentials: "same-origin", headers: CLIENT_HEADERS });

/**
 * Whether a response says the session has ended (30 days idle, the user disabled
 * or signed out by an administrator): a 401 from any route but the sign-in ones
 * under `/api/auth/`, where a 401 is a wrong password.
 */
export function sessionEnded(url: string, status: number): boolean {
  if (status !== 401) return false;
  try {
    return !new URL(url, "http://localhost").pathname.startsWith("/api/auth/");
  } catch {
    return false;
  }
}

let onSessionEnd = () => {};

/** What to do when a response says the session has ended (main.tsx: show the sign-in screen), for reads and writes alike. */
export function whenSessionEnds(f: () => void) {
  onSessionEnd = f;
}

function checkSession(url: string, status: number) {
  if (sessionEnded(url, status)) onSessionEnd();
}

api.use({
  onResponse({ request, response }) {
    checkSession(request.url, response.status);
  },
});

/** An API error: the HTTP status and the server's message. */
export class ApiError extends Error {
  constructor(
    readonly status: number,
    message: string,
  ) {
    super(message);
  }
}

/**
 * POST a multipart form (uploads openapi-fetch does not type) and return the
 * JSON answer. An error answer that is not JSON (a body-size limit's plain
 * text, a proxy's HTML page) gives its status text, not a parse error.
 */
export async function postForm<T>(url: string, form: FormData): Promise<T> {
  const resp = await fetch(url, { method: "POST", body: form, credentials: "same-origin", headers: CLIENT_HEADERS });
  checkSession(url, resp.status);
  let body: unknown = null;
  try {
    body = await resp.json();
  } catch {
    // Not JSON: the status text explains.
  }
  if (!resp.ok) throw new ApiError(resp.status, (body as { error?: string } | null)?.error ?? (resp.statusText || `HTTP ${resp.status}`));
  return body as T;
}

/**
 * Upload a library package (`POST /api/backups/upload`, the file as the body),
 * reporting its progress (0 to 1), which fetch cannot do.
 */
export function uploadPackage(file: Blob, onProgress: (fraction: number) => void): Promise<Schemas["BackupFile"]> {
  return new Promise((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    xhr.open("POST", "/api/backups/upload");
    xhr.setRequestHeader("Content-Type", "application/octet-stream");
    for (const [k, v] of Object.entries(CLIENT_HEADERS)) xhr.setRequestHeader(k, v);
    xhr.upload.onprogress = (e) => {
      if (e.lengthComputable) onProgress(e.loaded / e.total);
    };
    xhr.onload = () => {
      checkSession("/api/backups/upload", xhr.status);
      let body: unknown = null;
      try {
        body = JSON.parse(xhr.responseText);
      } catch {
        // Not JSON: the status text explains.
      }
      if (xhr.status >= 200 && xhr.status < 300) resolve(body as Schemas["BackupFile"]);
      else reject(new ApiError(xhr.status, (body as { error?: string } | null)?.error ?? xhr.statusText));
    };
    xhr.onerror = () => reject(new ApiError(0, "the upload broke off"));
    xhr.send(file);
  });
}

/** The data of an openapi-fetch result, or throw its error as an {@link ApiError}. */
export function unwrap<T>(result: { data?: T; error?: unknown; response: Response }): T {
  if (result.error !== undefined || !result.response.ok) {
    const e = result.error as { error?: string } | undefined;
    throw new ApiError(result.response.status, e?.error ?? result.response.statusText);
  }
  return result.data as T;
}
