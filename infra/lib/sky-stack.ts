import { CfnOutput, Duration, RemovalPolicy, Stack, StackProps } from "aws-cdk-lib";
import * as cloudfront from "aws-cdk-lib/aws-cloudfront";
import * as origins from "aws-cdk-lib/aws-cloudfront-origins";
import * as lambda from "aws-cdk-lib/aws-lambda";
import * as logs from "aws-cdk-lib/aws-logs";
import * as s3 from "aws-cdk-lib/aws-s3";
import * as s3deploy from "aws-cdk-lib/aws-s3-deployment";
import { Construct } from "constructs";
import { fileURLToPath } from "node:url";
import { WEB_DIST_IN_BUNDLE } from "./stage.js";

/**
 * How long access logs are kept. The privacy note (Task 12) quotes this figure
 * verbatim; change the two together or not at all.
 */
export const LOG_RETENTION_DAYS = 30;

/**
 * The headers CloudFront derives from the viewer's address. They are the whole
 * geolocation design: without them the server falls back to Greenwich for
 * every visitor, and nothing errors.
 */
export const VIEWER_LOCATION_HEADERS = [
  "CloudFront-Viewer-Latitude",
  "CloudFront-Viewer-Longitude",
  "CloudFront-Viewer-Time-Zone",
  "CloudFront-Viewer-Country",
] as const;

/**
 * The cell header the edge function derives (see edge/round-viewer-location.js)
 * and the document cache keys on in place of the raw coordinates. The handler
 * recomputes the cell and answers `no-store` when this header is absent or
 * disagrees, so a function that cannot see the coordinates costs cache hits,
 * not correctness (crates/server/src/geo.rs, `edge_cell_agrees`).
 */
export const CELL_HEADER = "x-sky-cell";

/** The document varies by the minute; see the spec's caching section. */
export const DOCUMENT_TTL = Duration.seconds(60);

/** Error responses are cached briefly, so a fixed fault is not served stale. */
export const ERROR_CACHING_TTL = Duration.seconds(5);

export interface SkyStackProps extends StackProps {
  /** Directory holding `bootstrap` and the manifest; see `stageLambdaBundle`. */
  lambdaCodePath: string;
  /** The `assets/` directory of the built frontend. */
  assetsPath: string;
  /** Orb scheme override, as TOML text; unset leaves the embedded table. */
  moietiesToml?: string;
  /**
   * The page's own absolute URL, for `og:url` and the canonical link.
   *
   * It cannot be derived here: the distribution depends on the function, so
   * its domain name is not available when the function's environment is
   * built, and origin access control signs the origin request and so cannot
   * forward the viewer's Host. Unset omits both tags, which is better than a
   * wrong canonical. Set it once the page has an address worth pasting.
   */
  siteUrl?: string;
}

export class SkyStack extends Stack {
  constructor(scope: Construct, id: string, props: SkyStackProps) {
    super(scope, id, props);

    const fn = new lambda.Function(this, "Server", {
      runtime: lambda.Runtime.PROVIDED_AL2023,
      architecture: lambda.Architecture.ARM_64,
      handler: "bootstrap",
      code: lambda.Code.fromAsset(props.lambdaCodePath),
      memorySize: 512,
      timeout: Duration.seconds(10),
      logGroup: new logs.LogGroup(this, "ServerLogs", {
        retention: logs.RetentionDays.ONE_MONTH,
        removalPolicy: RemovalPolicy.DESTROY,
      }),
      environment: {
        WEB_DIST: `/var/task/${WEB_DIST_IN_BUNDLE}`,
        ...(props.moietiesToml === undefined
          ? {}
          : { SKY_MOIETIES_TOML: props.moietiesToml }),
        ...(props.siteUrl === undefined ? {} : { SKY_BASE_URL: props.siteUrl }),
      },
    });
    // Function URLs carry no charge of their own; API Gateway's free tier
    // expires after twelve months.
    const fnUrl = fn.addFunctionUrl({
      // Not NONE: the URL must be reachable only through CloudFront, or the
      // viewer headers, the cache and the access logs can all be bypassed.
      authType: lambda.FunctionUrlAuthType.AWS_IAM,
    });

    const assetBucket = new s3.Bucket(this, "Assets", {
      blockPublicAccess: s3.BlockPublicAccess.BLOCK_ALL,
      encryption: s3.BucketEncryption.S3_MANAGED,
      enforceSSL: true,
    });

    const logBucket = new s3.Bucket(this, "AccessLogs", {
      blockPublicAccess: s3.BlockPublicAccess.BLOCK_ALL,
      encryption: s3.BucketEncryption.S3_MANAGED,
      enforceSSL: true,
      // CloudFront's standard logging delivers through the bucket ACL.
      objectOwnership: s3.ObjectOwnership.BUCKET_OWNER_PREFERRED,
      lifecycleRules: [
        {
          id: "expire-access-logs",
          enabled: true,
          expiration: Duration.days(LOG_RETENTION_DAYS),
        },
      ],
    });

    const locationHeaders = new cloudfront.OriginRequestPolicy(
      this,
      "ViewerLocation",
      {
        comment: "Forward CloudFront's viewer location headers to the origin",
        headerBehavior: cloudfront.OriginRequestHeaderBehavior.allowList(
          ...VIEWER_LOCATION_HEADERS,
        ),
        cookieBehavior: cloudfront.OriginRequestCookieBehavior.none(),
        queryStringBehavior: cloudfront.OriginRequestQueryStringBehavior.none(),
      },
    );

    // Rounds the viewer coordinates to a 0.1 degree cell before the cache key
    // is computed. Without it the key carries unique coordinates and the
    // document cache can never hit.
    const roundLocation = new cloudfront.Function(this, "RoundViewerLocation", {
      comment: "Derive the 0.1 degree location cell for the cache key",
      runtime: cloudfront.FunctionRuntime.JS_2_0,
      code: cloudfront.FunctionCode.fromFile({
        filePath: fileURLToPath(
          new URL("./edge/round-viewer-location.js", import.meta.url),
        ),
      }),
    });

    const documentCache = new cloudfront.CachePolicy(this, "DocumentCache", {
      comment: "The document: keyed on the location cell, 60 seconds",
      headerBehavior: cloudfront.CacheHeaderBehavior.allowList(
        CELL_HEADER,
        "CloudFront-Viewer-Time-Zone",
        "CloudFront-Viewer-Country",
      ),
      cookieBehavior: cloudfront.CacheCookieBehavior.none(),
      queryStringBehavior: cloudfront.CacheQueryStringBehavior.none(),
      minTtl: Duration.seconds(0),
      defaultTtl: DOCUMENT_TTL,
      maxTtl: DOCUMENT_TTL,
      enableAcceptEncodingGzip: true,
      enableAcceptEncodingBrotli: true,
    });

    // File names carry a content hash, so a year is safe.
    const assetCache = new cloudfront.CachePolicy(this, "AssetCache", {
      comment: "Content-hashed assets: cached for a year",
      headerBehavior: cloudfront.CacheHeaderBehavior.none(),
      cookieBehavior: cloudfront.CacheCookieBehavior.none(),
      queryStringBehavior: cloudfront.CacheQueryStringBehavior.none(),
      minTtl: Duration.days(365),
      defaultTtl: Duration.days(365),
      maxTtl: Duration.days(365),
      enableAcceptEncodingGzip: true,
      enableAcceptEncodingBrotli: true,
    });

    // No pricing plan is set: the distribution is pay-as-you-go, which keeps
    // standard access logging and the larger always-free allowance.
    const distribution = new cloudfront.Distribution(this, "Distribution", {
      comment: "sky page",
      defaultBehavior: {
        origin: origins.FunctionUrlOrigin.withOriginAccessControl(fnUrl),
        viewerProtocolPolicy: cloudfront.ViewerProtocolPolicy.REDIRECT_TO_HTTPS,
        allowedMethods: cloudfront.AllowedMethods.ALLOW_GET_HEAD,
        cachePolicy: documentCache,
        originRequestPolicy: locationHeaders,
        functionAssociations: [
          {
            function: roundLocation,
            eventType: cloudfront.FunctionEventType.VIEWER_REQUEST,
          },
        ],
        compress: true,
      },
      additionalBehaviors: {
        "/assets/*": {
          origin: origins.S3BucketOrigin.withOriginAccessControl(assetBucket),
          viewerProtocolPolicy: cloudfront.ViewerProtocolPolicy.REDIRECT_TO_HTTPS,
          allowedMethods: cloudfront.AllowedMethods.ALLOW_GET_HEAD,
          cachePolicy: assetCache,
          compress: true,
        },
      },
      // The server's render-failure 500 sets no Cache-Control, and CloudFront
      // would otherwise hold an error for its default TTL.
      errorResponses: [403, 404, 500, 502, 503, 504].map((httpStatus) => ({
        httpStatus,
        ttl: ERROR_CACHING_TTL,
      })),
      enableLogging: true,
      logBucket,
      logFilePrefix: "cloudfront/",
    });

    new s3deploy.BucketDeployment(this, "DeployAssets", {
      sources: [s3deploy.Source.asset(props.assetsPath)],
      destinationBucket: assetBucket,
      destinationKeyPrefix: "assets",
      // Old hashed files stay: a cached document may still point at them.
      prune: false,
      cacheControl: [
        s3deploy.CacheControl.fromString("public, max-age=31536000, immutable"),
      ],
    });

    new CfnOutput(this, "SiteUrl", {
      value: `https://${distribution.distributionDomainName}`,
    });
    new CfnOutput(this, "LogBucketName", { value: logBucket.bucketName });
  }
}
