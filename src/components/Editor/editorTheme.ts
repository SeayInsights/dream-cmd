import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import { EditorView } from "@codemirror/view";
import { tags } from "@lezer/highlight";

// Colours from the approved workspace UI spec (docstore specs/workspace-ui/spec.md, section 10): bg-base #0b0c0f,
// bg-panel #141618, accent #95f5d0, text #eef3ee, muted #a8b4ad, quiet #8d9a93, and the status colours for code.
const colors = {
  base: "#0b0c0f",
  panel: "#141618",
  tile: "#191c1e",
  accent: "#95f5d0",
  text: "#eef3ee",
  muted: "#a8b4ad",
  quiet: "#8d9a93",
  watch: "#ffe2a2",
  action: "#ffc297",
  blocked: "#ffc0ca",
  nominal: "#bfffe7"
};

export const editorTheme = EditorView.theme(
  {
    "&": { color: colors.text, backgroundColor: colors.base, height: "100%", fontSize: "13px" },
    ".cm-scroller": { fontFamily: '"JetBrains Mono", ui-monospace, Consolas, monospace', lineHeight: "1.5" },
    ".cm-content": { caretColor: colors.accent },
    "&.cm-focused .cm-cursor, .cm-cursor": { borderLeftColor: colors.accent },
    "&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground, ::selection": {
      backgroundColor: "#1f5f49"
    },
    ".cm-gutters": { backgroundColor: colors.base, color: colors.quiet, border: "none" },
    ".cm-activeLine": { backgroundColor: "#14161899" },
    ".cm-activeLineGutter": { backgroundColor: colors.panel, color: colors.text },
    "&.cm-focused": { outline: `1px solid ${colors.accent}` },
    ".cm-panels": { backgroundColor: colors.panel, color: colors.text },
    ".cm-tooltip": { backgroundColor: colors.tile, border: "1px solid #2b3034", color: colors.text },
    ".cm-searchMatch": { backgroundColor: "#5b4b1e" }
  },
  { dark: true }
);

const highlight = HighlightStyle.define([
  { tag: [tags.keyword, tags.operatorKeyword, tags.modifier, tags.controlKeyword], color: colors.accent },
  { tag: [tags.string, tags.special(tags.string), tags.regexp], color: colors.watch },
  { tag: [tags.number, tags.bool, tags.null, tags.atom], color: colors.action },
  { tag: [tags.comment, tags.lineComment, tags.blockComment], color: colors.quiet, fontStyle: "italic" },
  { tag: [tags.function(tags.variableName), tags.function(tags.propertyName), tags.macroName], color: colors.nominal },
  { tag: [tags.typeName, tags.className, tags.namespace], color: colors.blocked },
  { tag: [tags.heading, tags.strong], color: colors.accent, fontWeight: "bold" },
  { tag: tags.emphasis, fontStyle: "italic" },
  { tag: [tags.link, tags.url], color: colors.nominal, textDecoration: "underline" },
  { tag: [tags.propertyName, tags.attributeName], color: colors.text },
  { tag: tags.invalid, color: colors.blocked }
]);

export const editorHighlight = syntaxHighlighting(highlight);
