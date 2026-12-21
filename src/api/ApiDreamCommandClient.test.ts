import { afterEach, describe, expect, it, vi } from "vitest";
import { ApiDreamCommandClient } from "./ApiDreamCommandClient";

afterEach(() => vi.unstubAllGlobals());

function stubFetch(body: unknown, ok = true, status = 200) {
  const fetchMock = vi.fn(async (_input: string, _init?: RequestInit) => ({ ok, status, json: async () => body }));
  vi.stubGlobal("fetch", fetchMock);
  return fetchMock;
}

const routes: Array<[string, string]> = [
  ["getStatus", "/api/dream-command/status"],
  ["getProjects", "/api/dream-command/projects"],
  ["getCapabilities", "/api/dream-command/capabilities"],
  ["getIntelligenceFreshness", "/api/dream-command/intelligence-freshness"],
  ["getWorkOrders", "/api/dream-command/work-orders"],
  ["getApprovals", "/api/dream-command/approvals"],
  ["getEvidence", "/api/dream-command/evidence"],
  ["getContractAtlas", "/api/dream-command/contract-atlas"]
];

describe("ApiDreamCommandClient", () => {
  it.each(routes)("%s requests %s under the base URL and returns the JSON", async (method, route) => {
    const fetchMock = stubFetch({ marker: method });
    const client = new ApiDreamCommandClient("https://example.test");

    const result = await (client as unknown as Record<string, () => Promise<unknown>>)[method]();

    expect(fetchMock).toHaveBeenCalledWith(`https://example.test${route}`, expect.objectContaining({ method: "GET" }));
    expect(result).toEqual({ marker: method });
  });

  it.each(routes)("%s rejects with the route and status when the response is not ok", async (method, route) => {
    stubFetch({}, false, 503);
    const client = new ApiDreamCommandClient("");

    await expect((client as unknown as Record<string, () => Promise<unknown>>)[method]()).rejects.toThrow(`${route} 503`);
  });

  it("returns the adapters from the status response", async () => {
    stubFetch({ adapters: [{ id: "a", name: "Adapter" }] });
    expect(await new ApiDreamCommandClient("").getAdapterStatuses()).toEqual([{ id: "a", name: "Adapter" }]);
  });

  it("encodes a versioned Timeline query without changing the response", async () => {
    const payload = { route: "/api/dream-command/timeline/v1", version: 1, records: [] };
    const fetchMock = stubFetch(payload);
    const result = await new ApiDreamCommandClient("https://example.test").getTimeline({
      projectId: "a/b", from: "2026-12-20T00:00:00Z", to: "2026-12-21T00:00:00Z",
      cursor: { at: "2026-12-20T12:00:00+00:00", id: "event:1" }, limit: 50
    });
    const url = new URL(fetchMock.mock.calls[0][0]);
    expect(url.pathname).toBe("/api/dream-command/timeline/v1");
    expect(Object.fromEntries(url.searchParams)).toEqual({
      projectId: "a/b", from: "2026-12-20T00:00:00Z", to: "2026-12-21T00:00:00Z",
      cursorAt: "2026-12-20T12:00:00+00:00", cursorId: "event:1", limit: "50"
    });
    expect(result).toEqual(payload);
  });
});
