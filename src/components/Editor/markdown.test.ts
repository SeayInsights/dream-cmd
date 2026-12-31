import { describe, expect, it } from "vitest";
import { renderMarkdown } from "./markdown";

describe("renderMarkdown", () => {
  it("makes headings, lists, code, tables and emphasis", () => {
    const html = renderMarkdown("# Title\n\nSome **bold** and `code` and [a link](http://x.test).\n\n- one\n- two\n\n```\nlet a = 1 < 2;\n```\n\n| a | b |\n| - | - |\n| 1 | 2 |\n");
    expect(html).toContain("<h1>Title</h1>");
    expect(html).toContain("<strong>bold</strong>");
    expect(html).toContain("<code>code</code>");
    expect(html).toContain("<li>one</li><li>two</li>");
    expect(html).toContain("<pre><code>let a = 1 &lt; 2;</code></pre>");
    expect(html).toContain("<th>a</th>");
    expect(html).toContain("<td>2</td>");
  });

  it("turns nothing the text wrote into a tag, an attribute or a link that is followed", () => {
    const html = renderMarkdown('<script>alert(1)</script>\n\n[x](javascript:alert(1)) ![p](http://evil.test/a.png) <img src=x onerror=alert(1)>');
    expect(html).not.toContain("<script");
    expect(html).not.toContain("<img");
    expect(html).not.toContain("href=");
    expect(html).toContain("&lt;script&gt;");
  });
});
