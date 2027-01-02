/**
 * Canvas section model. A page is split at its top-level headings so a
 * revision touches one block of markup and leaves every other block
 * byte-identical.
 */
export type CanvasSection = {
  id: string;
  label: string;
  html: string;
};

const HEADINGS = new Set(["H1", "H2", "H3"]);

function labelFor(nodes: Element[], index: number): string {
  for (const node of nodes) {
    if (HEADINGS.has(node.tagName)) {
      const text = (node.textContent ?? "").replace(/\s+/g, " ").trim();
      if (text) return text.slice(0, 80);
    }
  }
  const text = (nodes[0]?.textContent ?? "").replace(/\s+/g, " ").trim();
  return text ? text.slice(0, 60) : `Section ${index + 1}`;
}

export function splitSections(doc: Document): CanvasSection[] {
  const children = Array.from(doc.body?.children ?? []);
  const groups: Element[][] = [];
  let current: Element[] = [];
  for (const child of children) {
    if (HEADINGS.has(child.tagName) && current.length > 0) {
      groups.push(current);
      current = [];
    }
    current.push(child);
  }
  if (current.length > 0) groups.push(current);
  return groups.map((nodes, index) => ({
    id: `s${index}`,
    label: labelFor(nodes, index),
    html: nodes.map((node) => node.outerHTML).join("\n"),
  }));
}

export function parseCanvas(html: string): CanvasSection[] {
  const doc = new DOMParser().parseFromString(html, "text/html");
  return splitSections(doc);
}

export function replaceSection(html: string, id: string, next: string): string {
  const doc = new DOMParser().parseFromString(html, "text/html");
  const children = Array.from(doc.body?.children ?? []);
  const groups: Element[][] = [];
  let current: Element[] = [];
  for (const child of children) {
    if (HEADINGS.has(child.tagName) && current.length > 0) {
      groups.push(current);
      current = [];
    }
    current.push(child);
  }
  if (current.length > 0) groups.push(current);
  const index = Number(id.replace(/^s/, ""));
  const group = groups[index];
  if (!group || group.length === 0) return html;

  const template = doc.createElement("template");
  template.innerHTML = next.trim();
  const incoming = Array.from(template.content.children);
  if (incoming.length === 0) return html;
  group[0].replaceWith(...incoming);
  for (const node of group.slice(1)) node.remove();
  return `<!DOCTYPE html>\n${doc.documentElement.outerHTML}`;
}
