import { describe, expect, it } from "vitest";
import capabilitiesRaw from "../src-tauri/capabilities/default.json?raw";
import clientRaw from "./api/TauriDreamCommandClient.ts?raw";
import dbRaw from "../src-tauri/src/commands/db.rs?raw";
import libRaw from "../src-tauri/src/lib.rs?raw";
import tauriConfRaw from "../src-tauri/tauri.conf.json?raw";
import viteConfigRaw from "../vite.config.ts?raw";

const commandSources = import.meta.glob("../src-tauri/src/commands/*.rs", { query: "?raw", import: "default", eager: true }) as Record<string, string>;
const capabilityFiles = import.meta.glob("../src-tauri/capabilities/*.json", { query: "?raw", import: "default", eager: true }) as Record<string, string>;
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

const ALLOWED_PROD: Record<string, string[]> = {
  "default-src": ["'self'"],
  "script-src": ["'self'"],
  "style-src": ["'self'", "'unsafe-inline'"],
  "img-src": ["'self'", "data:"],
  "connect-src": ["'self'", "ipc:", "http://ipc.localhost"],
  "base-uri": ["'self'"],
  "form-action": ["'none'"]
};

describe("Tauri hardening", () => {
  it("allows exactly the production policy and nothing more", () => {
    const d = directives(tauriConf.app.security.csp ?? "");
    expect(Object.keys(d).sort()).toEqual(Object.keys(ALLOWED_PROD).sort());
    for (const [name, allowed] of Object.entries(ALLOWED_PROD)) {
      expect([...d[name]].sort(), name).toEqual([...allowed].sort());
    }
  });

  it("keeps the development policy to the same shape plus the local dev server", () => {
    const dev = directives((tauriConf.app.security as { devCsp?: string }).devCsp ?? "");
    expect(Object.keys(dev).length).toBeGreaterThan(0);
    for (const [name, values] of Object.entries(dev)) {
      const extra = values.filter((v) => !(ALLOWED_PROD[name] ?? []).includes(v));
      const permittedExtra = ["'unsafe-inline'", "http://localhost:5173", "ws://localhost:5173"];
      expect(extra.filter((v) => !permittedExtra.includes(v)), `${name} (dev) adds only the dev server`).toEqual([]);
      expect(values).not.toContain("'unsafe-eval'");
      expect(values).not.toContain("*");
    }
  });

  it("grants the webview no permissions at all, in every capability file", () => {
    expect(Object.keys(capabilityFiles).length).toBeGreaterThan(0);
    for (const [file, raw] of Object.entries(capabilityFiles)) {
      const parsed = JSON.parse(raw) as { permissions?: string[]; windows?: string[]; remote?: unknown };
      expect(parsed.permissions, file).toEqual([]);
      expect(parsed.windows ?? [], file).not.toContain("*");
      expect(parsed.remote, file).toBeUndefined();
    }
    expect(capabilities.permissions).toEqual([]);
    expect(libRaw).not.toContain("tauri_plugin_fs");
  });

  it("keeps debug logging on stdout only, clearing the default targets first", () => {
    const clear = libRaw.indexOf(".clear_targets()");
    const stdout = libRaw.indexOf("TargetKind::Stdout");
    expect(clear).toBeGreaterThan(-1);
    expect(stdout).toBeGreaterThan(clear);
    expect(libRaw).not.toContain("LogDir");
  });

  it("declares no inline capabilities in the Tauri config", () => {
    const app = tauriConf.app as { security: Record<string, unknown> } & Record<string, unknown>;
    expect(app.capabilities).toBeUndefined();
    expect(app.security.capabilities).toBeUndefined();
  });

  it("opens the database only through open_db, in every command, and nowhere else", () => {
    for (const [file, source] of Object.entries(commandSources)) {
      if (!file.endsWith("/db.rs")) expect(source, file).not.toMatch(/Connection::open/);
      for (const match of source.matchAll(/#\[tauri::command\]\s*pub fn ([a-z_]+)\([^)]*\)[^{]*\{([\s\S]*?)\n\}/g)) {
        expect(match[2], `${file}: ${match[1]} must open the database through open_db()`).toContain("open_db()");
      }
    }
  });

  it("leaves the asset protocol off", () => {
    const security = tauriConf.app.security as { assetProtocol?: { enable?: boolean } };
    expect(security.assetProtocol?.enable ?? false).toBe(false);
  });

  it("does not expose the Tauri global, disable CSP asset rewriting, or open a remote capability", () => {
    const app = tauriConf.app as { withGlobalTauri?: boolean; security: { dangerousDisableAssetCspModification?: unknown } };
    expect(app.withGlobalTauri ?? false).toBe(false);
    expect(app.security.dangerousDisableAssetCspModification ?? false).toBe(false);
    expect(Object.keys(capabilities)).not.toContain("remote");
  });

  it("registers exactly the commands the Rust sources declare and the frontend client calls", () => {
    const declared = Object.values(commandSources)
      .flatMap((source) => [...source.matchAll(/#\[tauri::command\]\s*pub fn ([a-z_]+)/g)].map((m) => m[1]))
      .sort();
    const registered = [...(libRaw.match(/generate_handler!\[([\s\S]*?)\]/)?.[1] ?? "").matchAll(/([a-z_]+),/g)].map((m) => m[1]).sort();
    const called = [...clientRaw.matchAll(/this\.call\("([a-z_]+)"\)/g)].map((m) => m[1]).sort();
    expect(declared.length).toBe(9);
    expect(registered).toEqual(declared);
    expect(called).toEqual(declared);
  });

  it("opens the Dream Studio database read-only and nowhere read-write", () => {
    expect(dbRaw).toContain("SQLITE_OPEN_READ_ONLY");
    expect(dbRaw).not.toMatch(/READ_WRITE|SQLITE_OPEN_CREATE/);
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

describe("Tauri config, exactly", () => {
  it("has exactly the reviewed app section: one local window, and the reviewed policies, nothing else", () => {
    expect(tauriConf.app).toEqual({
      windows: [{ title: "Dream Command", width: 1280, height: 800, resizable: true, fullscreen: false }],
      security: {
        csp: "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self' ipc: http://ipc.localhost; base-uri 'self'; form-action 'none'",
        devCsp:
          "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self' ipc: http://ipc.localhost http://localhost:5173 ws://localhost:5173; base-uri 'self'; form-action 'none'"
      }
    });
  });

  it("has exactly the reviewed capability file", () => {
    expect(JSON.parse(capabilitiesRaw)).toEqual({
      $schema: "../gen/schemas/desktop-schema.json",
      identifier: "default",
      description: "No webview permissions: the app's own commands need none and nothing uses a core API.",
      windows: ["main"],
      permissions: []
    });
  });

  it("serves the built frontend from disk and the dev server from localhost only", () => {
    const full = JSON.parse(tauriConfRaw) as Record<string, unknown>;
    expect(full.identifier).toBe("com.twinrootsllc.dreamcommand");
    expect(full.build).toEqual({
      frontendDist: "../dist",
      devUrl: "http://localhost:5173",
      beforeDevCommand: "npm run dev",
      beforeBuildCommand: "npm run build"
    });
    expect(Object.keys(full).sort()).toEqual(["$schema", "app", "build", "bundle", "identifier", "productName", "version"]);
    const bundle = full.bundle as { active: boolean; targets: string; icon: string[]; android?: unknown };
    expect(bundle.active).toBe(true);
    expect(bundle.icon.every((icon) => icon.startsWith("icons/"))).toBe(true);
  });

  it("keeps the dev server bound to localhost", () => {
    expect(viteConfigRaw).toMatch(/host:\s*false/);
    expect(viteConfigRaw).toMatch(/strictPort:\s*true/);
    expect(viteConfigRaw).toMatch(/port:\s*5173/);
  });
});
