import { mkdtempSync, readFileSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { build } from "vite";
import { expect, test } from "vitest";

// The server's `Entry::load` finds the bundle through this manifest: the
// chunk flagged isEntry, whose `file` becomes the page's <script src>.
test("the build emits a manifest whose entry is a hashed script", async () => {
  const outDir = mkdtempSync(join(tmpdir(), "sky-web-"));
  await build({ logLevel: "silent", build: { outDir, emptyOutDir: true } });
  const path = join(outDir, ".vite", "manifest.json");
  expect(existsSync(path)).toBe(true);
  const entries = Object.values(
    JSON.parse(readFileSync(path, "utf8")) as Record<string, { isEntry?: boolean; file: string }>,
  ).filter((c) => c.isEntry);
  expect(entries).toHaveLength(1);
  expect(entries[0].file).toMatch(/^assets\/main-[\w-]{8,}\.js$/);
}, 30_000);
