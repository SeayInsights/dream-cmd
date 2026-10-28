import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { AdapterStatus } from "../../api/types";
import { AdapterList } from "./AdapterList";

const adapters: AdapterStatus[] = [
  { id: "claude", name: "Claude", state: "online", scope: "cli", note: "ready" },
  { id: "codex", name: "Codex", state: "offline", scope: "cli", note: "" },
];

describe("AdapterList", () => {
  it("renders one AdapterCard per adapter with its state badge", () => {
    const html = renderToStaticMarkup(<AdapterList adapters={adapters} />);

    expect(html).toContain("Claude");
    expect(html).toContain("Codex");
    expect(html).toContain("ready");
    expect(html).toContain("cli");
    expect(html).toContain("state-online");
    expect(html).toContain("state-offline");
    expect(html.match(/class="panel"/g)).toHaveLength(2);
  });

  it("renders an explicit empty state instead of nothing", () => {
    const html = renderToStaticMarkup(<AdapterList adapters={[]} />);

    expect(html).toContain("No adapters");
  });
});
