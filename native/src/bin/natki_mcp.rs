//! Console stdio MCP bridge binary for Natki (`natki-mcp`).

fn main() {
    if let Err(err) = natki_native::run_mcp_bridge() {
        eprintln!("{err}");
        std::process::exit(1);
    }
}
