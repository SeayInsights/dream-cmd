import { invoke } from "@tauri-apps/api/core";
import { SessionCallError } from "../SessionsPanel/sessions";

export interface AccountProfile {
  id: string;
  name: string;
  isolated: boolean;
}

export interface AccountProfileList {
  active: string;
  profiles: AccountProfile[];
}

export interface ToolStatus {
  signed_in: boolean;
  account: string | null;
}

/** What a sign-in button shows. `message` is the CLI's text, already without tokens. */
export interface SignInReport {
  installed: boolean;
  signed_in: boolean;
  account: string | null;
  message: string;
  pending: boolean;
}

export const signInState = (report: SignInReport | undefined): string => {
  if (!report) return "Checking sign-in…";
  if (!report.installed) return "Not installed";
  if (report.signed_in) return report.account ? `Signed in as ${report.account}` : "Signed in";
  return "Not signed in";
};

export const isSignInReport = (value: unknown): value is SignInReport => {
  if (typeof value !== "object" || value === null) return false;
  const report = value as Partial<SignInReport>;
  return typeof report.installed === "boolean" && typeof report.signed_in === "boolean" && typeof report.message === "string" && typeof report.pending === "boolean";
};

/** The account-profile door. A secret value is an argument of `saveToken` and is not returned. */
export interface ProfilesClient {
  list(): Promise<AccountProfileList>;
  create(name: string): Promise<AccountProfile>;
  select(id: string): Promise<void>;
  githubStatus(): Promise<ToolStatus>;
  /** Omitted by tests that only record the click. The desktop client always has it. */
  toolStatus?(tool: string): Promise<SignInReport>;
  signIn(tool: string): Promise<SignInReport | void>;
  signInRead?(tool: string): Promise<SignInReport>;
  /** Opens the link the running sign-in printed in the browser. The desktop app picks the address, not the window. */
  signInOpen?(tool: string): Promise<void>;
  /** Hands a sign-in that asks for it the code the browser showed. */
  signInSubmit?(tool: string, code: string): Promise<SignInReport>;
  saveToken(entry: string, value: string): Promise<void>;
}

async function rethrow<T>(call: Promise<T>): Promise<T> {
  try {
    return await call;
  } catch (error) {
    if (typeof error === "object" && error !== null && "code" in error && "message" in error) {
      const { code, message } = error as { code: unknown; message: unknown };
      throw new SessionCallError(String(code), String(message));
    }
    throw new SessionCallError("unexpected", error instanceof Error ? error.message : String(error));
  }
}

async function readSignIn(call: Promise<unknown>): Promise<SignInReport> {
  const value = await rethrow(call);
  if (!isSignInReport(value)) throw new SessionCallError("unexpected", "sign-in did not report a result");
  return { ...value, account: typeof value.account === "string" ? value.account : null };
}

export function createTauriProfilesClient(): ProfilesClient {
  return {
    list: () => rethrow(invoke("profile_list")),
    create: (name) => rethrow(invoke("profile_create", { name })),
    select: (id) => rethrow(invoke("profile_select", { id })),
    githubStatus: async () => {
      const value = await rethrow(invoke("profile_github_status")) as Record<string, unknown>;
      const signed = value.signed_in ?? value.signedIn;
      const account = value.account;
      return { signed_in: signed === true, account: typeof account === "string" ? account : null };
    },
    toolStatus: (tool) => readSignIn(invoke("profile_tool_status", { tool })),
    signIn: (tool) => readSignIn(invoke("profile_sign_in", { tool })),
    signInRead: (tool) => readSignIn(invoke("profile_sign_in_read", { tool })),
    signInOpen: (tool) => rethrow(invoke<void>("profile_sign_in_open", { tool })),
    signInSubmit: (tool, code) => readSignIn(invoke("profile_sign_in_submit", { tool, code })),
    saveToken: (entry, value) => rethrow(invoke("connection_secret_set", { entry, value }))
  };
}

export const tauriProfilesClient: ProfilesClient = createTauriProfilesClient();

/** Used when this page is not inside the desktop app, so a test render does not call Tauri. */
export function memoryProfilesClient(): ProfilesClient {
  const profiles: AccountProfile[] = [{ id: "machine", name: "This computer", isolated: false }];
  let active = "machine";
  return {
    list: async () => ({ active, profiles: profiles.map((profile) => ({ ...profile })) }),
    create: async (name) => {
      const trimmed = name.trim();
      if (trimmed === "" || profiles.some((profile) => profile.name.toLowerCase() === trimmed.toLowerCase())) {
        throw new SessionCallError("invalid", "a profile name is 1 to 40 characters, and it is not already used");
      }
      const created = { id: `p${profiles.length}`, name: trimmed, isolated: true };
      profiles.push(created);
      return created;
    },
    select: async (id) => {
      if (!profiles.some((profile) => profile.id === id)) throw new SessionCallError("invalid", "that account profile is not in the list");
      active = id;
    },
    githubStatus: async () => ({ signed_in: false, account: null }),
    toolStatus: async () => ({ installed: false, signed_in: false, account: null, message: "Sign-in runs in the desktop app.", pending: false }),
    signIn: async () => {
      throw new SessionCallError("unavailable", "Sign-in runs in the desktop app.");
    },
    signInRead: async () => ({ installed: false, signed_in: false, account: null, message: "Sign-in runs in the desktop app.", pending: false }),
    saveToken: async (entry, value) => {
      if (entry.trim() === "" || value === "") throw new SessionCallError("invalid", "the token was empty");
    }
  };
}

export function defaultProfilesClient(): ProfilesClient {
  const desktop = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
  return desktop ? tauriProfilesClient : memoryProfilesClient();
}
