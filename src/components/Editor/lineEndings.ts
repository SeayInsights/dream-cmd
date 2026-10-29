// A file's line endings, kept as they are on disk while the editor works with LF only. CodeMirror reads every
// line break (LF, CRLF or a lone CR) as one and writes LF back, so without this a save would change every line
// of a Windows file, and the diff of what was saved would show the whole file as changed.

/** "mixed" means more than one kind in the file, or a lone CR: a save could not put each back where it was. */
export type LineEnding = "lf" | "crlf" | "mixed";

export function detectLineEnding(text: string): LineEnding {
  let crlf = 0;
  let lf = 0;
  let cr = 0;
  for (let i = 0; i < text.length; i++) {
    const code = text.charCodeAt(i);
    if (code === 13) {
      if (text.charCodeAt(i + 1) === 10) {
        crlf++;
        i++;
      } else {
        cr++;
      }
    } else if (code === 10) {
      lf++;
    }
  }
  if (cr > 0 || (crlf > 0 && lf > 0)) return "mixed";
  return crlf > 0 ? "crlf" : "lf";
}

/** The text as the editor holds it: LF only. Only meaningful for "lf" and "crlf" files. */
export function toEditorText(text: string, ending: LineEnding): string {
  return ending === "crlf" ? text.replace(/\r\n/g, "\n") : text;
}

/** The text as it is written to disk: the file's own line ending on every line break. */
export function fromEditorText(text: string, ending: LineEnding): string {
  return ending === "crlf" ? text.replace(/\n/g, "\r\n") : text;
}
