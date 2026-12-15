use katlendar_mcp::KatlendarMcp;
use rmcp::{transport::stdio, ServiceExt};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing::debug!("starting Katlendar MCP stdio server");
    let service = KatlendarMcp::new().serve(stdio()).await?;
    service.waiting().await?;
    Ok(())
}
