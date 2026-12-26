import { ApiError, postForm, sessionEnded, whenSessionEnds } from "./client";

describe("sessionEnded", () => {
  it("is a 401 from any route but the sign-in ones", () => {
    expect(sessionEnded("/api/models/7", 401)).toBe(true);
    expect(sessionEnded("http://localhost:5173/api/models/edit", 401)).toBe(true);
    expect(sessionEnded("https://nas.example/api/jobs?x=1", 401)).toBe(true);
    expect(sessionEnded("/api/auth/login", 401)).toBe(false);
    expect(sessionEnded("http://localhost/api/auth/password", 401)).toBe(false);
    expect(sessionEnded("/api/models/7", 403)).toBe(false);
    expect(sessionEnded("/api/models/7", 200)).toBe(false);
  });
});

describe("postForm", () => {
  const answer = (body: string, init: ResponseInit) => vi.spyOn(globalThis, "fetch").mockResolvedValue(new Response(body, init));
  afterEach(() => vi.restoreAllMocks());

  it("returns the JSON answer", async () => {
    answer('{"added":[1]}', { status: 200 });
    await expect(postForm("/x", new FormData())).resolves.toEqual({ added: [1] });
  });

  it("gives the server's message on an error", async () => {
    answer('{"error":"not an image"}', { status: 400 });
    await expect(postForm("/x", new FormData())).rejects.toEqual(new ApiError(400, "not an image"));
  });

  it("reports a session that ended", async () => {
    const ended = vi.fn();
    whenSessionEnds(ended);
    answer('{"error":"not signed in"}', { status: 401 });
    await expect(postForm("/api/images/upload", new FormData())).rejects.toEqual(new ApiError(401, "not signed in"));
    expect(ended).toHaveBeenCalledTimes(1);
    whenSessionEnds(() => {});
  });

  it("gives the status text when the error is not JSON", async () => {
    answer("<html>413 Request Entity Too Large</html>", { status: 413, statusText: "Payload Too Large" });
    await expect(postForm("/x", new FormData())).rejects.toEqual(new ApiError(413, "Payload Too Large"));
  });
});
