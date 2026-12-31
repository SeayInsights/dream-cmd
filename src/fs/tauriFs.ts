import { invoke } from "@tauri-apps/api/core";
import { FsError, type FsClient, type FsErrorKind } from "./fsClient";

const KINDS: FsErrorKind[] = ["notADirectory", "notFound", "isADirectory", "pathRefused", "tooLarge", "notText", "conflict", "readOnly", "io"];

// Rust sends a failure as {"kind": ..., "message": ...}; give callers an FsError that carries both. Anything else
// (the call itself failing) becomes an "io" error with whatever text came back.
export function asFsError(error: unknown): Error {
  if (error instanceof Error) return error;
  if (typeof error === "object" && error !== null) {
    const { kind, message } = error as { kind?: unknown; message?: unknown };
    if (typeof kind === "string" && (KINDS as string[]).includes(kind) && typeof message === "string") {
      return new FsError(kind as FsErrorKind, message);
    }
  }
  return new FsError("io", String(error));
}

async function rethrow<T>(call: Promise<T>): Promise<T> {
  try {
    return await call;
  } catch (error) {
    throw asFsError(error);
  }
}

export const tauriFsClient: FsClient = {
  list: (root, dir, all) => rethrow(invoke("fs_list", { root, dir, all })),
  read: (root, path) => rethrow(invoke("fs_read", { root, path })),
  readImage: (root, path) => rethrow(invoke("fs_read_image", { root, path })),
  readPdf: (root, path) => rethrow(invoke("fs_read_pdf", { root, path })),
  readOffice: (root, path) => rethrow(invoke("fs_read_office", { root, path })),
  write: (root, path, text, bom, expectedVersion) => rethrow(invoke("fs_write", { root, path, text, bom, expectedVersion })),
  create: (root, path, kind) => rethrow(invoke("fs_create", { root, path, kind })),
  rename: (root, from, to) => rethrow(invoke("fs_rename", { root, from, to })),
  delete: (root, path) => rethrow(invoke("fs_delete", { root, path })),
  find: (root, query) => rethrow(invoke("fs_find", { root, query })),
  search: (root, text) => rethrow(invoke("fs_search", { root, text }))
};
