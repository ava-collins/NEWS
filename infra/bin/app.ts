import { App } from "aws-cdk-lib";
import { existsSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { SkyStack } from "../lib/sky-stack.js";
import { stageLambdaBundle } from "../lib/stage.js";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..", "..");
const webDist = join(root, "web", "dist");
const assetsPath = join(webDist, "assets");
if (!existsSync(assetsPath)) {
  throw new Error(
    `No built assets at ${assetsPath}. Build the frontend first: ` +
      "npm run build --workspace web",
  );
}

const lambdaCodePath = stageLambdaBundle({
  bootstrapDir: join(root, "target", "lambda", "server"),
  webDist,
  outDir: join(root, "target", "lambda-stage"),
});

const app = new App();
new SkyStack(app, "SkyStack", {
  // CloudFront requires us-east-1 for ACM certificates; v1 has no custom
  // domain, but the region is settled.
  env: { region: "us-east-1", account: process.env.CDK_DEFAULT_ACCOUNT },
  lambdaCodePath,
  assetsPath,
  // The orb scheme is tunable without a rebuild: SKY_MOIETIES_TOML=... cdk deploy
  moietiesToml: process.env.SKY_MOIETIES_TOML || undefined,
  // The page's own URL, for link previews: SKY_BASE_URL=https://... cdk deploy
  siteUrl: process.env.SKY_BASE_URL || undefined,
});
