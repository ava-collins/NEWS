import { cpSync, existsSync, mkdirSync, rmSync } from "node:fs";
import { join } from "node:path";

/** Where the manifest sits inside the Lambda bundle; `WEB_DIST` points here. */
export const WEB_DIST_IN_BUNDLE = "web-dist";

/**
 * Assemble the directory the Lambda is deployed from: the Rust `bootstrap`
 * binary, plus the Vite manifest and nothing else from the frontend build.
 *
 * CloudFront serves `/assets/*` from S3 and never reaches the function, so the
 * hashed scripts and styles have no business in the bundle. The server does
 * read `<WEB_DIST>/.vite/manifest.json` at startup to learn the hashed entry
 * name it writes into the HTML, so that one file travels with the binary.
 */
export function stageLambdaBundle(opts: {
  /** Directory holding `bootstrap` (cargo-lambda's output for `server`). */
  bootstrapDir: string;
  /** The built `web/dist`. */
  webDist: string;
  /** Directory to (re)create. */
  outDir: string;
}): string {
  const bootstrap = join(opts.bootstrapDir, "bootstrap");
  const manifest = join(opts.webDist, ".vite", "manifest.json");
  if (!existsSync(bootstrap)) {
    throw new Error(
      `No Lambda binary at ${bootstrap}. Build it first: ` +
        "cargo lambda build --release --arm64 -p server",
    );
  }
  if (!existsSync(manifest)) {
    throw new Error(
      `No Vite manifest at ${manifest}. Build the frontend first: ` +
        "npm run build --workspace web",
    );
  }
  rmSync(opts.outDir, { recursive: true, force: true });
  mkdirSync(join(opts.outDir, WEB_DIST_IN_BUNDLE, ".vite"), { recursive: true });
  cpSync(bootstrap, join(opts.outDir, "bootstrap"));
  cpSync(
    manifest,
    join(opts.outDir, WEB_DIST_IN_BUNDLE, ".vite", "manifest.json"),
  );
  return opts.outDir;
}
