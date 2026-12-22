import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import { EditorView } from "@codemirror/view";
import { tags } from "@lezer/highlight";

// CodeMirror consumes the same semantic roles as the shell; theme changes do not recreate the editor.
const colors = {
  base: "var(--ui-canvas)",
  panel: "var(--ui-surface)",
  tile: "var(--ui-raised)",
  accent: "var(--ui-accent)",
  text: "var(--ui-foreground)",
  quiet: "var(--ui-foreground-quiet)",
  watch: "var(--ui-warning)",
  action: "var(--ui-action)",
  blocked: "var(--ui-danger)",
  info: "var(--ui-info)",
  nominal: "var(--ui-success)"
};

export const editorTheme = EditorView.theme(
  {
    "&": { color: colors.text, backgroundColor: colors.base, height: "100%", fontSize: "var(--ui-type-body)" },
    ".cm-scroller": { fontFamily: "var(--ui-font-code)", lineHeight: "1.5" },
    ".cm-content": { caretColor: colors.accent },
    "&.cm-focused .cm-cursor, .cm-cursor": { borderLeftColor: colors.accent },
    "&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground, ::selection": {
      backgroundColor: "var(--ui-selection)"
    },
    ".cm-gutters": { backgroundColor: colors.base, color: colors.quiet, border: "none" },
    ".cm-activeLine": { backgroundColor: "var(--ui-tint)" },
    ".cm-activeLineGutter": { backgroundColor: colors.panel, color: colors.text },
    "&.cm-focused": { outline: `1px solid ${colors.accent}` },
    ".cm-panels": { backgroundColor: colors.panel, color: colors.text },
    ".cm-tooltip": { backgroundColor: colors.tile, border: "1px solid var(--ui-border)", color: colors.text },
    ".cm-searchMatch": { backgroundColor: "var(--ui-warning-surface)" }
  }
);

const highlight = HighlightStyle.define([
  { tag: [tags.keyword, tags.operatorKeyword, tags.modifier, tags.controlKeyword], color: colors.accent },
  { tag: [tags.string, tags.special(tags.string), tags.regexp], color: colors.watch },
  { tag: [tags.number, tags.bool, tags.null, tags.atom], color: colors.action },
  { tag: [tags.comment, tags.lineComment, tags.blockComment], color: colors.quiet, fontStyle: "italic" },
  { tag: [tags.function(tags.variableName), tags.function(tags.propertyName), tags.macroName], color: colors.nominal },
  { tag: [tags.typeName, tags.className, tags.namespace], color: colors.info },
  { tag: [tags.heading, tags.strong], color: colors.accent, fontWeight: "bold" },
  { tag: tags.emphasis, fontStyle: "italic" },
  { tag: [tags.link, tags.url], color: colors.nominal, textDecoration: "underline" },
  { tag: [tags.propertyName, tags.attributeName], color: colors.text },
  { tag: tags.invalid, color: colors.blocked }
]);

export const editorHighlight = syntaxHighlighting(highlight);
