// @vitest-environment jsdom
import { runAdapterContract } from "./contract";
import { CodeMirrorAdapter } from "./codemirror-adapter";

// CodeMirror measures layout through Range and Element geometry that jsdom does not implement.
// These stand-ins return an empty box so mounting and editing run; no behaviour is faked.
const emptyRect = { x: 0, y: 0, width: 0, height: 0, top: 0, right: 0, bottom: 0, left: 0, toJSON: () => ({}) };
Range.prototype.getBoundingClientRect = () => emptyRect as DOMRect;
Range.prototype.getClientRects = () => ({ length: 0, item: () => null, [Symbol.iterator]: function* () {} }) as unknown as DOMRectList;

runAdapterContract("CodeMirror 6", () => new CodeMirrorAdapter());
