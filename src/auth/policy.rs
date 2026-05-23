use crate::auth::AuthenticatedUser;
use crate::error::GatewayError;

use serde::{Deserialize, Serialize};

/// Per-tool authorization policy engine.
/// Evaluates deny rules first, then allow rules.
pub struct PolicyEngine {
    rules: Vec<PolicyRule>,
    default_allow: bool,
}

/// A single authorization rule.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PolicyRule {
    /// Tool name patterns to match (e.g., "github__*", "backend__delete_*", exact names).
    pub tools: Vec<String>,
    /// If true, this is a deny rule (evaluated before allow rules).
    #[serde(default)]
    pub deny: bool,
    /// Scopes that grant access (any match suffices). Ignored for deny rules.
    #[serde(default)]
    pub allow_scopes: Vec<String>,
    /// Roles that grant access (any match suffices). Ignored for deny rules.
    #[serde(default)]
    pub allow_roles: Vec<String>,
}

/// Authorization configuration in the gateway config.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AuthorizationConfig {
    /// "allow" (default) — tools without matching rules are allowed.
    /// "deny" — tools without matching rules are denied.
    #[serde(default = "default_policy")]
    pub default_policy: String,
    #[serde(default)]
    pub rules: Vec<PolicyRule>,
}

fn default_policy() -> String {
    "allow".to_string()
}

impl Default for AuthorizationConfig {
    fn default() -> Self {
        Self {
            default_policy: "allow".to_string(),
            rules: Vec::new(),
        }
    }
}

impl PolicyEngine {
    pub fn new(config: &AuthorizationConfig) -> Self {
        Self {
            rules: config.rules.clone(),
            default_allow: config.default_policy != "deny",
        }
    }

    /// Check whether the given user is authorized to call the given tool.
    pub fn check(&self, user: &AuthenticatedUser, tool_name: &str) -> Result<(), GatewayError> {
        // Phase 1: check deny rules
        for rule in &self.rules {
            if !rule.deny {
                continue;
            }
            if self.matches_tool(&rule.tools, tool_name) {
                return Err(GatewayError::Forbidden(format!(
                    "Tool '{}' is denied by policy",
                    tool_name
                )));
            }
        }

        // Phase 2: check allow rules
        for rule in &self.rules {
            if rule.deny {
                continue;
            }
            if !self.matches_tool(&rule.tools, tool_name) {
                continue;
            }
            // Check if user has any matching scope or role.
            // Empty list means "not specified" — doesn't contribute to a match.
            let scope_match = !rule.allow_scopes.is_empty()
                && rule
                    .allow_scopes
                    .iter()
                    .any(|s| user.scopes.contains(s));
            let role_match = !rule.allow_roles.is_empty()
                && rule
                    .allow_roles
                    .iter()
                    .any(|r| user.roles.contains(r));

            // If neither scopes nor roles are specified, the rule matches anyone
            let unrestricted = rule.allow_scopes.is_empty() && rule.allow_roles.is_empty();

            if unrestricted || scope_match || role_match {
                return Ok(());
            } else {
                return Err(GatewayError::Forbidden(format!(
                    "Insufficient scopes/roles for tool '{}'",
                    tool_name
                )));
            }
        }

        // No matching rule — fall back to default policy
        if self.default_allow {
            Ok(())
        } else {
            Err(GatewayError::Forbidden(format!(
                "No policy rule allows tool '{}'",
                tool_name
            )))
        }
    }

    fn matches_tool(&self, patterns: &[String], tool_name: &str) -> bool {
        patterns.iter().any(|p| Self::glob_match(p, tool_name))
    }

    /// Simple glob matching: supports `*` as a wildcard suffix/prefix.
    fn glob_match(pattern: &str, name: &str) -> bool {
        if pattern == "*" {
            return true;
        }
        if let Some(prefix) = pattern.strip_suffix('*') {
            return name.starts_with(prefix);
        }
        if let Some(suffix) = pattern.strip_prefix('*') {
            return name.ends_with(suffix);
        }
        pattern == name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(scopes: &[&str], roles: &[&str]) -> AuthenticatedUser {
        AuthenticatedUser {
            subject: "test".into(),
            email: None,
            scopes: scopes.iter().map(|s| s.to_string()).collect(),
            roles: roles.iter().map(|r| r.to_string()).collect(),
            claims: std::collections::HashMap::new(),
            token: None,
        }
    }

    #[test]
    fn test_deny_rule() {
        let config = AuthorizationConfig {
            default_policy: "allow".into(),
            rules: vec![PolicyRule {
                tools: vec!["github__delete_*".into()],
                deny: true,
                allow_scopes: vec![],
                allow_roles: vec![],
            }],
        };
        let engine = PolicyEngine::new(&config);
        assert!(engine.check(&user(&["mcp:write"], &[]), "github__delete_repo").is_err());
        assert!(engine.check(&user(&["mcp:write"], &[]), "github__create_issue").is_ok());
    }

    #[test]
    fn test_allow_scope() {
        let config = AuthorizationConfig {
            default_policy: "deny".into(),
            rules: vec![PolicyRule {
                tools: vec!["github__*".into()],
                deny: false,
                allow_scopes: vec!["mcp:write".into()],
                allow_roles: vec![],
            }],
        };
        let engine = PolicyEngine::new(&config);
        assert!(engine.check(&user(&["mcp:write"], &[]), "github__create_issue").is_ok());
        assert!(engine.check(&user(&["mcp:read"], &[]), "github__create_issue").is_err());
        assert!(engine.check(&user(&["mcp:write"], &[]), "jira__create").is_err()); // default deny
    }

    #[test]
    fn test_default_allow() {
        let config = AuthorizationConfig {
            default_policy: "allow".into(),
            rules: vec![],
        };
        let engine = PolicyEngine::new(&config);
        assert!(engine.check(&user(&[], &[]), "anything").is_ok());
    }
}
