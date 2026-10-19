import { describe, expect, it } from "vitest";
import capabilitiesRaw from "../src-tauri/capabilities/default.json?raw";
import libRaw from "../src-tauri/src/lib.rs?raw";
import tauriConfRaw from "../src-tauri/tauri.conf.json?raw";
import packageRaw from "../package.json?raw";

const tauriConf = JSON.parse(tauriConfRaw) as { app: { security: { csp: string | null } } };
const capabilities = JSON.parse(capabilitiesRaw) as { permissions: string[] };
const pkg = JSON.parse(packageRaw) as { dependencies: Record<string, string>; devDependencies: Record<string, string> };

describe("Tauri hardening", () => {
  it("sets a Content-Security-Policy instead of disabling it", () => {
    const csp = tauriConf.app.security.csp;
    expect(csp).toBeTruthy();
    expect(csp).toContain("default-src 'self'");
    expect(csp).not.toContain("'unsafe-eval'");
  });

  it("grants the webview no filesystem permissions it does not use", () => {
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
