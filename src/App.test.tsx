// @vitest-environment jsdom
import { cleanup, fireEvent, render, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { FixtureDreamCommandClient } from "./api/FixtureDreamCommandClient";
import { pickDefaultProjectId } from "./api/defaultProject";
import type { DreamCommandClient } from "./api/types";

// App builds its client once at import; route every call to whatever the test installs.
const current = vi.hoisted(() => ({ client: null as DreamCommandClient | null }));
vi.mock("./api/client", async (importOriginal) => {
  const real = await importOriginal<typeof import("./api/client")>();
  const proxy = new Proxy(
    {},
    { get: (_target, method: string) => (...args: unknown[]) => (current.client as unknown as Record<string, (...a: unknown[]) => unknown>)[method](...args) }
  );
  return {
    ...real,
    // App must let the factory pick the mode; forcing one would show fixture data in the desktop app.
    createDreamCommandClient: (...args: unknown[]) => {
      if (args.length > 0) throw new Error("App must call createDreamCommandClient() with no mode");
      return proxy;
    }
  };
});

import { App } from "./App";

afterEach(() => cleanup());

describe("App load wiring", () => {
  it("shows the loaded dashboard with the default project selected", async () => {
    const fixture = new FixtureDreamCommandClient();
    current.client = fixture;
    const projects = (await fixture.getProjects()).projects;
    const expected = projects.find((p) => p.id === pickDefaultProjectId(projects))?.name;

    const { container } = render(<App />);

    await waitFor(() => expect(container.querySelector("main h2")?.textContent).toBe(expected));
  });

  it("shows the load error instead of staying on the splash screen", async () => {
    const base = new FixtureDreamCommandClient();
    current.client = Object.assign(Object.create(base), {
      getStatus: () => Promise.reject(new Error("Dream Studio database not found at X"))
    }) as DreamCommandClient;

    const { container } = render(<App />);

    await waitFor(() => expect(container.textContent).toContain("Dream Command could not load."));
    expect(container.textContent).toContain("Dream Studio database not found at X");
  });

  it("shows the splash while loading", () => {
    current.client = {
      ...new FixtureDreamCommandClient(),
      getStatus: () => new Promise(() => {})
    } as unknown as DreamCommandClient;
    const { container } = render(<App />);
    expect(container.textContent).toContain("Dream Command");
    expect(container.querySelector("main")).toBeNull();
  });

  it("opens on the active project, not the first one", async () => {
    const base = new FixtureDreamCommandClient();
    const projects = (await base.getProjects()).projects;
    const reshaped = [
      { ...projects[0], phase: "paused" },
      { ...projects[1], phase: "active" },
      ...projects.slice(2).map((p) => ({ ...p, phase: "paused" }))
    ];
    current.client = Object.assign(Object.create(base), {
      getProjects: async () => ({ route: "/api/dream-command/projects", projects: reshaped })
    }) as DreamCommandClient;

    const { container } = render(<App />);

    await waitFor(() => expect(container.querySelector("main h2")?.textContent).toBe(reshaped[1].name));
  });

  it("switches rooms when one is clicked", async () => {
    const fixture = new FixtureDreamCommandClient();
    current.client = fixture;
    const projects = (await fixture.getProjects()).projects;
    const target = projects[projects.length - 1];

    const { container, findByText } = render(<App />);
    await waitFor(() => expect(container.querySelector("main h2")).not.toBeNull());
    const roomButton = (await findByText(target.name, { selector: ".room-copy strong" })).closest("button");
    expect(roomButton).not.toBeNull();
    fireEvent.click(roomButton as HTMLButtonElement);

    await waitFor(() => expect(container.querySelector("main h2")?.textContent).toBe(target.name));
  });
});
