use std::sync::Arc;

use rmcp::model::Tool;
use serde_json::json;

pub const SEARCH_TOOLS_NAME: &str = "search_tools";
pub const EXECUTE_TOOL_NAME: &str = "execute_tool";

/// Returns the `search_tools` meta-tool definition.
pub fn search_tools_definition() -> Tool {
    let schema = serde_json::from_value::<serde_json::Map<String, serde_json::Value>>(json!({
        "type": "object",
        "properties": {
            "query": {
                "type": "string",
                "description": "Natural language description of what you want to do (e.g., 'create a github issue', 'list cloudflare zones')"
            },
            "limit": {
                "type": "integer",
                "description": "Maximum number of results to return (1-50)",
                "minimum": 1,
                "maximum": 50
            }
        },
        "required": ["query"]
    }))
    .expect("search_tools schema is valid JSON object");

    Tool::new(
        SEARCH_TOOLS_NAME,
        "Search for available tools by describing what you want to do. \
         Returns ranked results with full input schemas. \
         Use this to discover tools before calling execute_tool.",
        Arc::new(schema),
    )
}

/// Returns the `execute_tool` meta-tool definition.
pub fn execute_tool_definition() -> Tool {
    let schema = serde_json::from_value::<serde_json::Map<String, serde_json::Value>>(json!({
        "type": "object",
        "properties": {
            "name": {
                "type": "string",
                "description": "The fully-qualified tool name (e.g., 'github__create_issue') as returned by search_tools"
            },
            "arguments": {
                "type": "object",
                "description": "Arguments to pass to the tool, matching its input schema"
            }
        },
        "required": ["name"]
    }))
    .expect("execute_tool schema is valid JSON object");

    Tool::new(
        EXECUTE_TOOL_NAME,
        "Execute a tool by its fully-qualified name (as returned by search_tools). \
         Pass the tool name and its arguments. The gateway will route the call to the correct backend.",
        Arc::new(schema),
    )
}
