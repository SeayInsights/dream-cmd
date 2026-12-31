import { describe, expect, it } from "vitest";
import { parseDelimited } from "./csv";

describe("parseDelimited", () => {
  it("reads quoted fields with a comma, a doubled quote and a line break, and skips blank lines", () => {
    const { rows, total } = parseDelimited('name,note\r\n"Smith, J","said ""hi"""\r\n\r\n"two\nlines",x\n', ",");
    expect(rows).toEqual([["name", "note"], ["Smith, J", 'said "hi"'], ["two\nlines", "x"]]);
    expect(total).toBe(3);
  });
  it("keeps empty cells, reads tabs, and counts rows past the cut", () => {
    expect(parseDelimited("a\t\tc\n1\t2\t3", "\t").rows).toEqual([["a", "", "c"], ["1", "2", "3"]]);
    const cut = parseDelimited("1\n2\n3\n4", ",", 2);
    expect(cut.rows).toHaveLength(2);
    expect(cut.total).toBe(4);
  });
});
