import { App } from "aws-cdk-lib";
import { Match, Template } from "aws-cdk-lib/assertions";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { beforeAll, describe, expect, test } from "vitest";
import {
  LOG_RETENTION_DAYS,
  SkyStack,
  VIEWER_LOCATION_HEADERS,
} from "../lib/sky-stack.js";
import { stageLambdaBundle } from "../lib/stage.js";

// CloudFormation JSON is untyped; the assertions below check every shape they use.
// eslint-disable-next-line @typescript-eslint/no-explicit-any
type Json = Record<string, any>;

const TOML = "[moieties]\nsun = 8.0\n";

let dir: string;
let template: Template;
let withToml: Template;

function build(moietiesToml?: string): Template {
  const stack = new SkyStack(new App(), "TestSky", {
    env: { region: "us-east-1", account: "123456789012" },
    lambdaCodePath: join(dir, "lambda"),
    assetsPath: join(dir, "assets"),
    moietiesToml,
  });
  return Template.fromStack(stack);
}

beforeAll(() => {
  dir = mkdtempSync(join(tmpdir(), "sky-stack-"));
  mkdirSync(join(dir, "lambda"));
  writeFileSync(join(dir, "lambda", "bootstrap"), "#!/bin/sh\n");
  mkdirSync(join(dir, "assets"));
  writeFileSync(join(dir, "assets", "main-abc.js"), "//");
  template = build();
  withToml = build(TOML);
});

/** The one resource of a type; fails if there are none or several. */
function only(t: Template, type: string): [string, Json] {
  const found = Object.entries(t.findResources(type));
  expect(found, `expected exactly one ${type}`).toHaveLength(1);
  return found[0] as [string, Json];
}

/** The logical id a `Ref` or `Fn::GetAtt` points at. */
function logicalId(value: Json): string {
  if (value.Ref) return value.Ref;
  if (value["Fn::GetAtt"]) return value["Fn::GetAtt"][0];
  throw new Error(`cannot resolve ${JSON.stringify(value)}`);
}

function distribution(t: Template): Json {
  return only(t, "AWS::CloudFront::Distribution")[1].Properties.DistributionConfig;
}

const FOUR = [
  "CloudFront-Viewer-Country",
  "CloudFront-Viewer-Latitude",
  "CloudFront-Viewer-Longitude",
  "CloudFront-Viewer-Time-Zone",
];

describe("viewer location headers", () => {
  test("the origin request policy forwards exactly the four location headers", () => {
    const [, policy] = only(template, "AWS::CloudFront::OriginRequestPolicy");
    const cfg = policy.Properties.OriginRequestPolicyConfig;
    expect(cfg.HeadersConfig.HeaderBehavior).toBe("whitelist");
    expect([...cfg.HeadersConfig.Headers].sort()).toEqual(FOUR);
    expect(cfg.CookiesConfig.CookieBehavior).toBe("none");
    expect(cfg.QueryStringsConfig.QueryStringBehavior).toBe("none");
  });

  test("the headers constant is the four the server reads", () => {
    expect([...VIEWER_LOCATION_HEADERS].sort()).toEqual(FOUR);
  });

  // A policy that exists but is not attached forwards nothing, and the page
  // quietly shows Greenwich to everyone.
  test("the document behaviour is actually attached to that policy", () => {
    const [policyId] = only(template, "AWS::CloudFront::OriginRequestPolicy");
    const behavior = distribution(template).DefaultCacheBehavior;
    expect(behavior.OriginRequestPolicyId).toEqual({ Ref: policyId });
  });

  test("the document cache is keyed on the same headers, for 60 seconds", () => {
    const id = distribution(template).DefaultCacheBehavior.CachePolicyId.Ref;
    const cfg = template.findResources("AWS::CloudFront::CachePolicy")[id].Properties
      .CachePolicyConfig;
    expect(cfg.DefaultTTL).toBe(60);
    expect(cfg.MaxTTL).toBe(60);
    expect(cfg.MinTTL).toBe(0);
    const params = cfg.ParametersInCacheKeyAndForwardedToOrigin;
    expect(params.HeadersConfig.HeaderBehavior).toBe("whitelist");
    expect([...params.HeadersConfig.Headers].sort()).toEqual(FOUR);
    expect(params.CookiesConfig.CookieBehavior).toBe("none");
    expect(params.QueryStringsConfig.QueryStringBehavior).toBe("none");
  });
});

describe("lambda", () => {
  /** The server function, not the helper functions CDK adds beside it. */
  function server(t: Template): Json {
    const fns = Object.values(
      t.findResources("AWS::Lambda::Function", { Properties: { Handler: "bootstrap" } }),
    );
    expect(fns).toHaveLength(1);
    return fns[0] as Json;
  }

  test("the server runs on arm64 with the custom runtime", () => {
    const props = server(template).Properties;
    expect(props.Architectures).toEqual(["arm64"]);
    expect(props.Runtime).toBe("provided.al2023");
  });

  test("it has a Function URL", () => {
    template.resourceCountIs("AWS::Lambda::Url", 1);
  });

  test("SKY_MOIETIES_TOML is passed through when set", () => {
    const env = server(withToml).Properties.Environment.Variables;
    expect(env.SKY_MOIETIES_TOML).toBe(TOML);
  });

  test("SKY_MOIETIES_TOML is absent when not set, leaving the embedded table", () => {
    const env = server(template).Properties.Environment.Variables;
    expect(env).not.toHaveProperty("SKY_MOIETIES_TOML");
  });

  test("WEB_DIST points at the manifest directory inside the bundle", () => {
    const env = server(template).Properties.Environment.Variables;
    expect(env.WEB_DIST).toBe("/var/task/web-dist");
  });
});

describe("buckets", () => {
  const blockAll = {
    BlockPublicAcls: true,
    BlockPublicPolicy: true,
    IgnorePublicAcls: true,
    RestrictPublicBuckets: true,
  };

  function bucketOf(t: Template, ref: Json): Json {
    return t.findResources("AWS::S3::Bucket")[logicalId(ref)] as Json;
  }
  function logBucket(t: Template): Json {
    return bucketOf(t, distribution(t).Logging.Bucket);
  }
  function s3Origin(t: Template): Json {
    return (distribution(t).Origins as Json[]).find((o) => o.S3OriginConfig)!;
  }

  test("every bucket blocks all public access", () => {
    const buckets = Object.values(template.findResources("AWS::S3::Bucket"));
    expect(buckets).toHaveLength(2);
    for (const b of buckets) {
      expect(b.Properties.PublicAccessBlockConfiguration).toEqual(blockAll);
    }
  });

  test("no bucket policy grants to everyone", () => {
    for (const p of Object.values(template.findResources("AWS::S3::BucketPolicy"))) {
      for (const s of (p as Json).Properties.PolicyDocument.Statement as Json[]) {
        if (s.Effect === "Allow") {
          expect(s.Principal).not.toEqual("*");
          expect(s.Principal).not.toEqual({ AWS: "*" });
        }
      }
    }
  });

  test("the asset bucket is reached through one origin access control, not an identity", () => {
    template.resourceCountIs("AWS::CloudFront::OriginAccessControl", 1);
    template.resourceCountIs("AWS::CloudFront::CloudFrontOriginAccessIdentity", 0);
    const [oacId, oac] = only(template, "AWS::CloudFront::OriginAccessControl");
    expect(oac.Properties.OriginAccessControlConfig.OriginAccessControlOriginType).toBe("s3");
    expect(s3Origin(template).OriginAccessControlId).toEqual({
      "Fn::GetAtt": [oacId, "Id"],
    });
  });

  test("the asset bucket policy admits the CloudFront service for GetObject only", () => {
    const assetId = logicalId(s3Origin(template).DomainName);
    const policy = Object.values(template.findResources("AWS::S3::BucketPolicy")).find(
      (p) => (p as Json).Properties.Bucket.Ref === assetId,
    ) as Json;
    const grants = (policy.Properties.PolicyDocument.Statement as Json[]).filter(
      (s) => s.Effect === "Allow" && s.Principal?.Service === "cloudfront.amazonaws.com",
    );
    expect(grants).toHaveLength(1);
    expect(grants[0].Action).toBe("s3:GetObject");
  });

  test("the log bucket expires objects after 30 days", () => {
    expect(LOG_RETENTION_DAYS).toBe(30);
    expect(logBucket(template).Properties.LifecycleConfiguration.Rules).toEqual([
      expect.objectContaining({ Status: "Enabled", ExpirationInDays: 30 }),
    ]);
  });

  test("the asset bucket has no expiry rule", () => {
    const asset = bucketOf(template, s3Origin(template).DomainName);
    expect(asset.Properties.LifecycleConfiguration).toBeUndefined();
  });

  test("the log bucket can receive CloudFront's ACL-based log delivery", () => {
    expect(logBucket(template).Properties.OwnershipControls.Rules).toEqual([
      { ObjectOwnership: "BucketOwnerPreferred" },
    ]);
  });

  test("standard access logging is on, to the log bucket", () => {
    const logging = distribution(template).Logging;
    expect(logging.Bucket).toBeDefined();
    expect(logging.Prefix).toBe("cloudfront/");
    expect(logging.IncludeCookies ?? false).toBe(false);
  });
});

describe("distribution", () => {
  test("the Function URL is the default origin and the bucket serves /assets/*", () => {
    const d = distribution(template);
    const origins = d.Origins as Json[];
    expect(origins).toHaveLength(2);
    const fnOrigin = origins.find((o) => o.CustomOriginConfig)!;
    const bucketOrigin = origins.find((o) => o.S3OriginConfig)!;
    expect(d.DefaultCacheBehavior.TargetOriginId).toBe(fnOrigin.Id);
    expect(d.CacheBehaviors).toHaveLength(1);
    expect(d.CacheBehaviors[0].PathPattern).toBe("/assets/*");
    expect(d.CacheBehaviors[0].TargetOriginId).toBe(bucketOrigin.Id);
    expect(JSON.stringify(fnOrigin.DomainName)).toContain("FunctionUrl");
  });

  test("assets are cached for a year and keyed on nothing", () => {
    const d = distribution(template);
    const id = d.CacheBehaviors[0].CachePolicyId.Ref;
    const cfg = template.findResources("AWS::CloudFront::CachePolicy")[id].Properties
      .CachePolicyConfig;
    const year = 365 * 24 * 60 * 60;
    expect(cfg.DefaultTTL).toBe(year);
    expect(cfg.MinTTL).toBe(year);
    expect(cfg.MaxTTL).toBe(year);
    const params = cfg.ParametersInCacheKeyAndForwardedToOrigin;
    expect(params.HeadersConfig.HeaderBehavior).toBe("none");
    expect(params.CookiesConfig.CookieBehavior).toBe("none");
    expect(params.QueryStringsConfig.QueryStringBehavior).toBe("none");
  });

  test("viewers are sent to https and only read methods are allowed", () => {
    const d = distribution(template);
    for (const b of [d.DefaultCacheBehavior, ...d.CacheBehaviors]) {
      expect(b.ViewerProtocolPolicy).toBe("redirect-to-https");
      expect(b.AllowedMethods).toEqual(["GET", "HEAD"]);
    }
  });

  test("errors are cached for a few seconds, not CloudFront's default", () => {
    const rules = distribution(template).CustomErrorResponses as Json[];
    for (const code of [500, 502, 503, 504]) {
      const rule = rules.find((r) => r.ErrorCode === code);
      expect(rule, `no rule for ${code}`).toBeDefined();
      expect(rule!.ErrorCachingMinTTL).toBe(5);
      // Pass the origin's response through; do not swap in another page.
      expect(rule!.ResponsePagePath).toBeUndefined();
      expect(rule!.ResponseCode).toBeUndefined();
    }
  });

  test("the distribution carries no flat-rate plan", () => {
    expect(JSON.stringify(template.toJSON())).not.toMatch(/PricingPlan|Subscription/i);
  });
});

describe("asset deployment", () => {
  test("assets are uploaded under assets/, immutable, without pruning old files", () => {
    template.hasResourceProperties("Custom::CDKBucketDeployment", {
      DestinationBucketKeyPrefix: "assets",
      Prune: false,
      SystemMetadata: Match.objectLike({
        "cache-control": "public, max-age=31536000, immutable",
      }),
    });
  });
});

describe("stageLambdaBundle", () => {
  function fixture(opts: { bootstrap: boolean; manifest: boolean }) {
    const base = mkdtempSync(join(tmpdir(), "sky-stage-"));
    mkdirSync(join(base, "b"));
    mkdirSync(join(base, "w", ".vite"), { recursive: true });
    mkdirSync(join(base, "w", "assets"));
    writeFileSync(join(base, "w", "assets", "main-abc.js"), "//");
    if (opts.bootstrap) writeFileSync(join(base, "b", "bootstrap"), "bin");
    if (opts.manifest) writeFileSync(join(base, "w", ".vite", "manifest.json"), "{}");
    return {
      bootstrapDir: join(base, "b"),
      webDist: join(base, "w"),
      outDir: join(base, "out"),
    };
  }

  test("ships the binary and the manifest, and none of the hashed assets", () => {
    const f = fixture({ bootstrap: true, manifest: true });
    stageLambdaBundle(f);
    expect(readFileSync(join(f.outDir, "bootstrap"), "utf8")).toBe("bin");
    expect(
      readFileSync(join(f.outDir, "web-dist", ".vite", "manifest.json"), "utf8"),
    ).toBe("{}");
    expect(existsSync(join(f.outDir, "web-dist", "assets"))).toBe(false);
  });

  test("refuses, naming the build step, when the binary is missing", () => {
    const f = fixture({ bootstrap: false, manifest: true });
    expect(() => stageLambdaBundle(f)).toThrow(/cargo lambda build/);
  });

  test("refuses, naming the build step, when the manifest is missing", () => {
    const f = fixture({ bootstrap: true, manifest: false });
    expect(() => stageLambdaBundle(f)).toThrow(/npm run build --workspace web/);
  });
});
