import { describe, expect, it } from "vitest";
import capabilitiesRaw from "../src-tauri/capabilities/default.json?raw";
import libRaw from "../src-tauri/src/lib.rs?raw";
import tauriConfRaw from "../src-tauri/tauri.conf.json?raw";
import packageRaw from "../package.json?raw";

const tauriConf = JSON.parse(tauriConfRaw) as { app: { security: { csp: string | null } } };
const capabilities = JSON.parse(capabilitiesRaw) as { permissions: string[] };
const pkg = JSON.parse(packageRaw) as { dependencies: Record<string, string>; devDependencies: Record<string, string> };

function directives(policy: string): Record<string, string[]> {
  return Object.fromEntries(
    policy
      .split(";")
      .map((part) => part.trim())
      .filter(Boolean)
      .map((part) => {
        const [name, ...values] = part.split(/\s+/);
        return [name, values];
      })
  );
}

describe("Tauri hardening", () => {
  it("sets a strict production Content-Security-Policy", () => {
    const csp = tauriConf.app.security.csp;
    expect(csp).toBeTruthy();
    const d = directives(csp ?? "");
    expect(d["default-src"]).toEqual(["'self'"]);
    expect(d["script-src"]).toEqual(["'self'"]);
    expect(d["base-uri"]).toEqual(["'self'"]);
    expect(d["form-action"]).toEqual(["'none'"]);
    for (const [name, values] of Object.entries(d)) {
      expect(values, `${name} must not allow everything`).not.toContain("*");
      expect(values, `${name} must not allow eval`).not.toContain("'unsafe-eval'");
    }
    expect(d["connect-src"]).not.toContain("*");
  });

  it("keeps the development policy from allowing eval or wildcards", () => {
    const dev = (tauriConf.app.security as { devCsp?: string }).devCsp ?? "";
    const d = directives(dev);
    for (const [name, values] of Object.entries(d)) {
      expect(values, `${name} (dev) must not allow everything`).not.toContain("*");
      expect(values, `${name} (dev) must not allow eval`).not.toContain("'unsafe-eval'");
    }
  });

  it("grants the webview no template permission bundle and no filesystem access", () => {
    expect(capabilities.permissions).not.toContain("core:default");
    expect(capabilities.permissions.filter((p) => p.startsWith("fs:"))).toEqual([]);
    expect(libRaw).not.toContain("tauri_plugin_fs");
  });

  it("keeps debug logging off the disk", () => {
    expect(libRaw).toContain("TargetKind::Stdout");
    expect(libRaw).not.toContain("LogDir");
  });
});

describe("dependency hygiene", () => {
  it("keeps build tooling out of production dependencies", () => {
    for (const tool of ["vite", "typescript", "@vitejs/plugin-react"]) {
      expect(pkg.dependencies[tool], `${tool} belongs in devDependencies`).toBeUndefined();
      expect(pkg.devDependencies[tool], `${tool} should be a devDependency`).toBeDefined();
    }
  });
});
