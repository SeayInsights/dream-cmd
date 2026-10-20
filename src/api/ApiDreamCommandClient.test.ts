import { afterEach, describe, expect, it, vi } from "vitest";
import { ApiDreamCommandClient } from "./ApiDreamCommandClient";

afterEach(() => vi.unstubAllGlobals());

function stubFetch(body: unknown, ok = true, status = 200) {
  const fetchMock = vi.fn(async () => ({ ok, status, json: async () => body }));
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
});
