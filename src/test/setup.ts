process.env.TZ = "Asia/Tokyo";

// jsdom does no layout, and CodeMirror measures text with these two Range methods when it draws. Without them it
// throws while drawing. They report an empty box, so nothing that depends on real positions can be tested here.
if (typeof Range !== "undefined") {
  const emptyRect = () => ({ x: 0, y: 0, top: 0, left: 0, right: 0, bottom: 0, width: 0, height: 0, toJSON: () => ({}) }) as DOMRect;
  Range.prototype.getBoundingClientRect ??= emptyRect;
  Range.prototype.getClientRects ??= () => ({ length: 0, item: () => null, [Symbol.iterator]: function* () {} }) as unknown as DOMRectList;
}
