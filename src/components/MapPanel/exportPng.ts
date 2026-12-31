/** What an SVG element is drawn with, copied from the live page so the picture does not depend on the page's stylesheet. */
const DRAWN = ["fill", "stroke", "stroke-width", "stroke-dasharray", "opacity", "font-family", "font-size", "font-weight", "text-anchor"];

function inlineStyles(live: Element, copy: Element) {
  const computed = getComputedStyle(live);
  const style = DRAWN.map((name) => `${name}:${computed.getPropertyValue(name)}`).join(";");
  copy.setAttribute("style", style);
  const liveKids = [...live.children];
  [...copy.children].forEach((kid, at) => liveKids[at] && inlineStyles(liveKids[at], kid));
}

/**
 * The diagram as a PNG, base64 without the `data:` prefix. The SVG is copied with its styles written onto each element, drawn
 * on a canvas at twice its size on the page's own background colour, and read back. Nothing is fetched.
 */
export async function svgToPngBase64(svg: SVGSVGElement, background: string): Promise<string> {
  const width = Number(svg.getAttribute("width")) || svg.getBoundingClientRect().width;
  const height = Number(svg.getAttribute("height")) || svg.getBoundingClientRect().height;
  const copy = svg.cloneNode(true) as SVGSVGElement;
  inlineStyles(svg, copy);
  copy.setAttribute("xmlns", "http://www.w3.org/2000/svg");
  copy.removeAttribute("class");
  // arrows that are faded or hidden by the page's state are drawn plainly in the picture
  copy.querySelectorAll(".map-hit").forEach((hit) => hit.remove());
  const source = `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}" viewBox="0 0 ${width} ${height}"><rect width="100%" height="100%" fill="${background}"/>${copy.innerHTML}</svg>`;
  const image = new Image();
  const loaded = new Promise<void>((resolve, reject) => {
    image.onload = () => resolve();
    image.onerror = () => reject(new Error("The picture could not be drawn."));
  });
  image.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(source)}`;
  await loaded;
  const scale = 2;
  const canvas = document.createElement("canvas");
  canvas.width = Math.round(width * scale);
  canvas.height = Math.round(height * scale);
  const context = canvas.getContext("2d");
  if (!context) throw new Error("The picture could not be drawn.");
  context.scale(scale, scale);
  context.drawImage(image, 0, 0, width, height);
  return canvas.toDataURL("image/png").replace(/^data:image\/png;base64,/, "");
}
