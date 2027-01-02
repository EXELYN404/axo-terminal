// @vitest-environment jsdom
import { describe, expect, it } from "vitest";
import { parseCanvas, replaceSection } from "../src/lib/canvas";

const PAGE = `<!DOCTYPE html>
<html>
<head><title>Launch</title></head>
<body>
<h1>Launch plan</h1>
<p>Ship on Friday.</p>
<h2>Risks</h2>
<ul><li>Cold start</li></ul>
<h2>Budget</h2>
<table><tr><td>Rp 40.000</td></tr></table>
</body>
</html>`;

describe("canvas sections", () => {
  it("splits a page at its headings", () => {
    const sections = parseCanvas(PAGE);
    expect(sections.map((section) => section.label)).toEqual([
      "Launch plan",
      "Risks",
      "Budget",
    ]);
    expect(sections[1]?.html).toContain("Cold start");
  });

  it("replaces only the section it was given", () => {
    const next = replaceSection(PAGE, "s1", "<h2>Risks</h2><p>Cold start is handled.</p>");
    expect(next).toContain("Cold start is handled.");
    expect(next).toContain("Ship on Friday.");
    expect(next).toContain("Rp 40.000");
    expect(next).not.toContain("<li>Cold start</li>");
  });

  it("leaves the page alone for an unknown section", () => {
    expect(replaceSection(PAGE, "s99", "<p>x</p>")).toBe(PAGE);
  });
});
