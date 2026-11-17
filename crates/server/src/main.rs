//! One router, two hosts: `lambda_http` in production, a TCP listener locally.
//!
//! `AWS_LAMBDA_FUNCTION_NAME` is set by the Lambda runtime and by nothing else
//! a developer is likely to have in their shell, so it is the switch.

use server::app;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let on_lambda = std::env::var_os("AWS_LAMBDA_FUNCTION_NAME").is_some();
    // CloudWatch adds its own timestamps and does not render ANSI escapes.
    tracing_subscriber::fmt()
        .with_ansi(!on_lambda)
        .without_time()
        .init();

    let router = app();
    if on_lambda {
        lambda_http::run(router).await
    } else {
        let port = std::env::var("PORT").unwrap_or_else(|_| "3000".into());
        let listener = tokio::net::TcpListener::bind(format!("0.0.0.0:{port}")).await?;
        tracing::info!("listening on http://localhost:{port}");
        axum::serve(listener, router).await?;
        Ok(())
    }
}
