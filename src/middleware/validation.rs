use std::sync::Arc;

use dashmap::DashMap;
use rmcp::model::Tool;
use serde_json::Value;

use crate::error::GatewayError;

/// Validates tool call arguments against JSON schemas.
/// Compiles and caches schemas on first use per tool.
pub struct SchemaValidator {
    compiled: DashMap<String, Arc<jsonschema::Validator>>,
}

impl SchemaValidator {
    pub fn new() -> Self {
        Self {
            compiled: DashMap::new(),
        }
    }

    /// Validate tool arguments against the tool's input schema.
    pub fn validate(
        &self,
        tool_name: &str,
        tool: &Tool,
        arguments: &Option<serde_json::Map<String, Value>>,
    ) -> Result<(), GatewayError> {
        // Convert input_schema (Arc<JsonObject>) to a Value
        let schema_value = Value::Object(tool.input_schema.as_ref().clone());

        // Get or compile the validator
        let validator = if let Some(v) = self.compiled.get(tool_name) {
            Arc::clone(v.value())
        } else {
            let compiled = jsonschema::validator_for(&schema_value).map_err(|e| {
                GatewayError::Internal(format!(
                    "Failed to compile schema for tool '{}': {}",
                    tool_name, e
                ))
            })?;
            let arc = Arc::new(compiled);
            self.compiled.insert(tool_name.to_string(), Arc::clone(&arc));
            arc
        };

        // Convert arguments to a Value for validation
        let args_value = match arguments {
            Some(map) => Value::Object(map.clone()),
            None => Value::Object(Default::default()),
        };

        validator.validate(&args_value).map_err(|e| {
            GatewayError::SchemaValidation(format!(
                "Validation failed for tool '{}': {}",
                tool_name, e
            ))
        })
    }

    /// Clear compiled schemas (e.g., after cache invalidation).
    pub fn clear(&self) {
        self.compiled.clear();
    }
}
