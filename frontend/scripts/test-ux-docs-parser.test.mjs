import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import {
  extractLocalLinkTargets,
  linkLocator,
  parseLinkDestination,
  stripFencedCodeBlocks,
} from "./lib/markdownLocalLinks.mjs";

test("strips fenced code so sample links are ignored", () => {
  const md = ["See [ok](./a.md).", "```", "[bad](./missing.md)", "```", "And ![img](./b.png)."].join("\n");
  assert.deepEqual(extractLocalLinkTargets(md), ["./a.md", "./b.png"]);
});

test("inline links with titles and fragments", () => {
  const md = '[x](../docs/a.md#section "Title")';
  assert.deepEqual(extractLocalLinkTargets(md), ["../docs/a.md#section"]);
  assert.equal(linkLocator("../docs/a.md#section"), "../docs/a.md");
});

test("URL-encoded paths decode", () => {
  assert.deepEqual(extractLocalLinkTargets("[x](./foo%20bar.md)"), ["./foo bar.md"]);
});

test("paths containing parentheses", () => {
  assert.equal(parseLinkDestination("./file(1).md"), "./file(1).md");
  assert.deepEqual(extractLocalLinkTargets("[x](./file(1).md)"), ["./file(1).md"]);
});

test("reference-style definitions", () => {
  const md = ["See [here][ref].", "", '[ref]: ./target.md "t"'].join("\n");
  assert.ok(extractLocalLinkTargets(md).includes("./target.md"));
});

test("HTML src and href", () => {
  const md = '<img src="./pic.png"><a href="./page.md">';
  assert.deepEqual(extractLocalLinkTargets(md).sort(), ["./page.md", "./pic.png"]);
});

test("ignores external schemes", () => {
  const md = "[a](https://example.com) [b](mailto:a@b.c) [c](./local.md)";
  assert.deepEqual(extractLocalLinkTargets(md), ["./local.md"]);
});

test("fixture: missing relative target fails existence check", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "dwh-docs-"));
  try {
    fs.writeFileSync(path.join(dir, "index.md"), "[gone](./nope.md)\n");
    const targets = extractLocalLinkTargets(fs.readFileSync(path.join(dir, "index.md"), "utf8"));
    const locator = linkLocator(targets[0]);
    assert.equal(fs.existsSync(path.resolve(dir, locator)), false);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("fixture: nested relative link resolves", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "dwh-docs-"));
  try {
    fs.mkdirSync(path.join(dir, "openspec", "changes", "x"), { recursive: true });
    fs.writeFileSync(path.join(dir, "openspec", "changes", "x", "a.md"), "[t](../../../docs/ok.md)\n");
    fs.mkdirSync(path.join(dir, "docs"), { recursive: true });
    fs.writeFileSync(path.join(dir, "docs", "ok.md"), "# ok\n");
    const file = path.join(dir, "openspec", "changes", "x", "a.md");
    const href = extractLocalLinkTargets(fs.readFileSync(file, "utf8"))[0];
    const resolved = path.resolve(path.dirname(file), linkLocator(href));
    assert.equal(fs.existsSync(resolved), true);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("stripFencedCodeBlocks leaves non-fence content", () => {
  assert.match(stripFencedCodeBlocks("hello\n```\ncode\n```\nworld"), /hello/);
  assert.match(stripFencedCodeBlocks("hello\n```\ncode\n```\nworld"), /world/);
  assert.doesNotMatch(stripFencedCodeBlocks("hello\n```\ncode\n```\nworld"), /code/);
});
