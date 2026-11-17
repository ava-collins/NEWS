import { App } from "aws-cdk-lib";
import { Match, Template } from "aws-cdk-lib/assertions";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { beforeAll, describe, expect, test } from "vitest";
import {
  CELL_HEADER,
  LOG_RETENTION_DAYS,
  SkyStack,
  VIEWER_LOCATION_HEADERS,
} from "../lib/sky-stack.js";
import { stageLambdaBundle } from "../lib/stage.js";

// CloudFormation JSON is untyped; the assertions below check every shape they use.
// eslint-disable-next-line @typescript-eslint/no-explicit-any
type Json = Record<string, any>;

const edgeFile = fileURLToPath(
  new URL("../lib/edge/round-viewer-location.js", import.meta.url),
);
const TOML = "[moieties]\nsun = 8.0\n";

let dir: string;
let template: Template;
let withToml: Template;

function build(moietiesToml?: string, siteUrl?: string): Template {
  const stack = new SkyStack(new App(), "TestSky", {
    env: { region: "us-east-1", account: "123456789012" },
    lambdaCodePath: join(dir, "lambda"),
    assetsPath: join(dir, "assets"),
    moietiesToml,
    siteUrl,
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

  // CloudFront builds the key from the raw headers before the handler runs, so
  // keying on raw coordinates (unique to five decimals) means it never hits.
  test("the document cache is keyed on the rounded cell, not the raw coordinates, for 60 seconds", () => {
    const id = distribution(template).DefaultCacheBehavior.CachePolicyId.Ref;
    const cfg = template.findResources("AWS::CloudFront::CachePolicy")[id].Properties
      .CachePolicyConfig;
    expect(cfg.DefaultTTL).toBe(60);
    expect(cfg.MaxTTL).toBe(60);
    expect(cfg.MinTTL).toBe(0);
    const params = cfg.ParametersInCacheKeyAndForwardedToOrigin;
    expect(params.HeadersConfig.HeaderBehavior).toBe("whitelist");
    expect([...params.HeadersConfig.Headers].sort()).toEqual(
      [CELL_HEADER, "CloudFront-Viewer-Country", "CloudFront-Viewer-Time-Zone"].sort(),
    );
    expect(params.CookiesConfig.CookieBehavior).toBe("none");
    expect(params.QueryStringsConfig.QueryStringBehavior).toBe("none");
  });
});

describe("location rounding at the edge", () => {
  test("a viewer-request function is attached to the document behaviour only", () => {
    const [fnId, fn] = only(template, "AWS::CloudFront::Function");
    expect(fn.Properties.FunctionConfig.Runtime).toBe("cloudfront-js-2.0");
    const d = distribution(template);
    expect(d.DefaultCacheBehavior.FunctionAssociations).toEqual([
      { EventType: "viewer-request", FunctionARN: { "Fn::GetAtt": [fnId, "FunctionARN"] } },
    ]);
    expect(d.CacheBehaviors[0].FunctionAssociations).toBeUndefined();
  });

  test("the deployed code is the file the tests below exercise", () => {
    const [, fn] = only(template, "AWS::CloudFront::Function");
    expect(fn.Properties.FunctionCode).toBe(readFileSync(edgeFile, "utf8"));
  });

  type Headers = Record<string, { value: string }>;
  const run = (headers: Headers): Headers => {
    const handler = runInNewContext(`${readFileSync(edgeFile, "utf8")}\n;handler`) as (
      e: Json,
    ) => Json;
    return handler({ request: { headers } }).headers;
  };
  const cellFor = (lat: string, lon: string): string | undefined =>
    run({
      "cloudfront-viewer-latitude": { value: lat },
      "cloudfront-viewer-longitude": { value: lon },
    })[CELL_HEADER]?.value;

  // Expected values were printed by the Rust `round_for_cache` itself
  // (crates/server/src/geo.rs), not derived by hand, so edge and handler agree.
  const fromRust: [string, string, string][] = [
    ["40.7128", "-74.0060", "40.7,-74.0"],
    ["51.5074", "-0.1278", "51.5,-0.1"],
    ["-33.8688", "151.2093", "-33.9,151.2"],
    ["35.6762", "139.6503", "35.7,139.7"],
    ["0.04", "0.04", "0.0,0.0"],
    ["-0.04", "-0.04", "0.0,0.0"],
    ["-0.05", "-0.05", "-0.1,-0.1"],
    ["0.05", "0.05", "0.1,0.1"],
    ["89.98", "0", "90.0,0.0"],
    ["-89.98", "0", "-90.0,0.0"],
    ["95", "0", "90.0,0.0"],
    ["-95", "0", "-90.0,0.0"],
    ["0", "179.97", "0.0,180.0"],
    ["0", "-179.97", "0.0,180.0"],
    ["0", "179.93", "0.0,179.9"],
    ["0", "180", "0.0,180.0"],
    ["0", "-180", "0.0,180.0"],
    ["0", "179.95", "0.0,180.0"],
    ["0", "-179.95", "0.0,180.0"],
    ["0", "190", "0.0,-170.0"],
    ["0", "-190", "0.0,170.0"],
    ["0", "540", "0.0,180.0"],
    ["12.25", "12.35", "12.3,12.4"],
    ["-12.25", "-12.35", "-12.3,-12.4"],
    ["64.1466", "-21.9426", "64.1,-21.9"],
  ];
  test.each(fromRust)("(%s, %s) is cell %s, as the Rust handler computes", (lat, lon, want) => {
    expect(cellFor(lat, lon)).toBe(want);
  });

  test("two nearby visitors share a cell and a distant one does not", () => {
    expect(cellFor("40.7128", "-74.0060")).toBe(cellFor("40.7391", "-73.9812"));
    expect(cellFor("40.7128", "-74.0060")).not.toBe(cellFor("51.5074", "-0.1278"));
  });

  test("the raw viewer headers are left for the handler", () => {
    const out = run({
      "cloudfront-viewer-latitude": { value: "40.7128" },
      "cloudfront-viewer-longitude": { value: "-74.0060" },
    });
    expect(out["cloudfront-viewer-latitude"].value).toBe("40.7128");
    expect(out["cloudfront-viewer-longitude"].value).toBe("-74.0060");
  });

  test("with no usable coordinates there is no cell", () => {
    expect(run({})[CELL_HEADER]).toBeUndefined();
    expect(cellFor("", "")).toBeUndefined();
    expect(cellFor("abc", "1")).toBeUndefined();
    expect(cellFor("40.7", "")).toBeUndefined();
  });

  test("a client-supplied cell cannot choose its own cache entry", () => {
    const spoofed = { [CELL_HEADER]: { value: "35.7,139.7" } };
    expect(run(spoofed)[CELL_HEADER]).toBeUndefined();
    expect(
      run({
        ...spoofed,
        "cloudfront-viewer-latitude": { value: "51.5074" },
        "cloudfront-viewer-longitude": { value: "-0.1278" },
      })[CELL_HEADER].value,
    ).toBe("51.5,-0.1");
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

  test("it has a Function URL that is not open to the internet", () => {
    const [, url] = only(template, "AWS::Lambda::Url");
    expect(url.Properties.AuthType).toBe("AWS_IAM");
  });

  test("only the CloudFront service may invoke it, from this distribution", () => {
    const [distId] = only(template, "AWS::CloudFront::Distribution");
    const perms = Object.values(template.findResources("AWS::Lambda::Permission")) as Json[];
    expect(perms.length).toBeGreaterThan(0);
    for (const p of perms) {
      expect(p.Properties.Principal).toBe("cloudfront.amazonaws.com");
      expect(JSON.stringify(p.Properties.SourceArn)).toContain(distId);
    }
  });

  test("SKY_MOIETIES_TOML is passed through when set", () => {
    const env = server(withToml).Properties.Environment.Variables;
    expect(env.SKY_MOIETIES_TOML).toBe(TOML);
  });

  test("SKY_MOIETIES_TOML is absent when not set, leaving the embedded table", () => {
    const env = server(template).Properties.Environment.Variables;
    expect(env).not.toHaveProperty("SKY_MOIETIES_TOML");
  });

  test("SKY_BASE_URL is passed through when set, and absent otherwise", () => {
    // Unset means the page emits no og:url and no canonical link, which is
    // the right answer until it has an address; a wrong canonical is worse.
    const url = "https://sky.example";
    expect(
      server(build(undefined, url)).Properties.Environment.Variables.SKY_BASE_URL,
    ).toBe(url);
    expect(server(template).Properties.Environment.Variables).not.toHaveProperty(
      "SKY_BASE_URL",
    );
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

  test("each origin has its own origin access control: s3 for assets, lambda for the function", () => {
    template.resourceCountIs("AWS::CloudFront::OriginAccessControl", 2);
    template.resourceCountIs("AWS::CloudFront::CloudFrontOriginAccessIdentity", 0);
    const oacs = template.findResources("AWS::CloudFront::OriginAccessControl");
    const typeOf = (id: string): string =>
      oacs[id].Properties.OriginAccessControlConfig.OriginAccessControlOriginType;
    const s3 = s3Origin(template).OriginAccessControlId["Fn::GetAtt"][0];
    expect(typeOf(s3)).toBe("s3");
    const fnOrigin = (distribution(template).Origins as Json[]).find(
      (o) => o.CustomOriginConfig,
    )!;
    const fnOac = fnOrigin.OriginAccessControlId["Fn::GetAtt"][0];
    expect(typeOf(fnOac)).toBe("lambda");
    expect(oacs[fnOac].Properties.OriginAccessControlConfig.SigningBehavior).toBe("always");
    expect(fnOac).not.toBe(s3);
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

// The privacy note says the logs are only kept, and queried by hand: nothing
// processes them. These assertions are what makes that sentence true. If
// aggregation is ever built, they fail, and the note at /privacy (and the
// README) must be updated in the same change.
describe("nothing processes the access logs", () => {
  const types = (t: Template): string[] =>
    Object.values(t.toJSON().Resources as Record<string, Json>).map((r) => r.Type as string);

  test("no scheduled or event rules", () => {
    template.resourceCountIs("AWS::Events::Rule", 0);
    template.resourceCountIs("AWS::Scheduler::Schedule", 0);
  });

  test("no Athena, Glue, Firehose or Lambda-backed analytics resources", () => {
    const offenders = types(template).filter((ty) =>
      /^AWS::(Athena|Glue|KinesisFirehose|QuickSight)::/.test(ty),
    );
    expect(offenders).toEqual([]);
  });

  test("no bucket has an event notification", () => {
    for (const [id, r] of Object.entries(template.toJSON().Resources as Record<string, Json>)) {
      if (r.Type === "AWS::S3::Bucket") {
        expect(r.Properties?.NotificationConfiguration, id).toBeUndefined();
      }
    }
    expect(types(template)).not.toContain("Custom::S3BucketNotifications");
  });

  test("the only Lambda function is the page server", () => {
    // BucketDeployment adds a custom-resource provider function, so count
    // functions by their runtime: only `provided.al2023` is ours.
    const ours = Object.values(template.toJSON().Resources as Record<string, Json>).filter(
      (r) => r.Type === "AWS::Lambda::Function" && r.Properties?.Runtime === "provided.al2023",
    );
    expect(ours).toHaveLength(1);
  });
});
