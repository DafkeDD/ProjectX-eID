import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

// De documentatie staat in twee talen: README.md (Engels) en README.nl.md (Nederlands).
const read = (name: string) => readFileSync(new URL(`../${name}`, import.meta.url), "utf8");
const headings = (text: string) => text.split("\n").filter((line) => /^#{1,3} /.test(line));
const codeBlocks = (text: string) => text.match(/```[\s\S]*?```/g) ?? [];

describe("README in twee talen", () => {
  const en = read("README.md");
  const nl = read("README.nl.md");

  it("heeft bovenaan een taalwissel naar de andere taal", () => {
    expect(en.split("\n")[2]).toBe("**English** · [Nederlands](README.nl.md)");
    expect(nl.split("\n")[2]).toBe("[English](README.md) · **Nederlands**");
  });

  it("heeft dezelfde hoofdstukken in dezelfde volgorde", () => {
    expect(headings(en).length).toBeGreaterThan(5);
    expect(headings(en).map((h) => h.split(" ")[0])).toEqual(headings(nl).map((h) => h.split(" ")[0]));
  });

  it("toont dezelfde commando's", () => {
    const strip = (block: string) => block.replace(/#.*$/gm, "").replace(/path\\to|pad\\naar/g, "PAD").trim();
    expect(codeBlocks(en).map(strip)).toEqual(codeBlocks(nl).map(strip));
  });
});
