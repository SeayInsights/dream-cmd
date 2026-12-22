import { css } from "@codemirror/lang-css";
import { javascript } from "@codemirror/lang-javascript";
import { markdown } from "@codemirror/lang-markdown";
import { rust } from "@codemirror/lang-rust";
import type { Extension } from "@codemirror/state";

// The languages the editor highlights are the ones ADR 0003 measured: TypeScript and JavaScript, Rust, CSS and
// Markdown. Any other file is plain text; the editor does not guess.

export interface Language {
  /** What the status bar says. */
  name: string;
  extension: Extension;
}

const PLAIN: Language = { name: "Plain text", extension: [] };

const BY_EXTENSION: Record<string, () => Language> = {
  ts: () => ({ name: "TypeScript", extension: javascript({ typescript: true }) }),
  mts: () => ({ name: "TypeScript", extension: javascript({ typescript: true }) }),
  cts: () => ({ name: "TypeScript", extension: javascript({ typescript: true }) }),
  tsx: () => ({ name: "TypeScript (JSX)", extension: javascript({ typescript: true, jsx: true }) }),
  js: () => ({ name: "JavaScript", extension: javascript() }),
  mjs: () => ({ name: "JavaScript", extension: javascript() }),
  cjs: () => ({ name: "JavaScript", extension: javascript() }),
  jsx: () => ({ name: "JavaScript (JSX)", extension: javascript({ jsx: true }) }),
  json: () => ({ name: "JSON", extension: javascript() }),
  jsonc: () => ({ name: "JSON", extension: javascript() }),
  rs: () => ({ name: "Rust", extension: rust() }),
  css: () => ({ name: "CSS", extension: css() }),
  md: () => ({ name: "Markdown", extension: markdown() }),
  markdown: () => ({ name: "Markdown", extension: markdown() }),
  mdx: () => ({ name: "Markdown", extension: markdown() })
};

export function languageFor(path: string): Language {
  const name = path.slice(path.lastIndexOf("/") + 1);
  const dot = name.lastIndexOf(".");
  // A name that is only an extension (".gitignore") has no extension.
  if (dot <= 0) return PLAIN;
  return BY_EXTENSION[name.slice(dot + 1).toLowerCase()]?.() ?? PLAIN;
}
