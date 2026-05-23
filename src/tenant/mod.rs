pub mod quota;

use std::sync::Arc;

use crate::auth::AuthenticatedUser;
use crate::config::TenantConfig;

/// Resolved tenant with all its configuration.
#[derive(Debug, Clone)]
pub struct Tenant {
    pub id: String,
    pub allowed_backends: Vec<String>,
    pub config: TenantConfig,
}

/// Registry that resolves users to tenants based on JWT claims.
pub struct TenantRegistry {
    tenants: Vec<Tenant>,
}

impl TenantRegistry {
    pub fn new(configs: &[TenantConfig]) -> Self {
        let tenants = configs
            .iter()
            .map(|config| Tenant {
                id: config.id.clone(),
                allowed_backends: config.allowed_backends.clone(),
                config: config.clone(),
            })
            .collect();

        Self { tenants }
    }

    /// Resolve a tenant from the authenticated user's claims.
    /// Returns None if no tenant matches (single-tenant mode).
    pub fn resolve(&self, user: &AuthenticatedUser) -> Option<Arc<Tenant>> {
        // Look up tenant by matching the configured claim field against the user's claims.
        for tenant in &self.tenants {
            let claim_value = user.claims.get(&tenant.config.claim_field)?;
            if *claim_value == tenant.config.claim_value {
                return Some(Arc::new(tenant.clone()));
            }
        }
        None
    }

    /// Get allowed backends for a tenant. Returns None if tenant has no restrictions.
    pub fn allowed_backends<'a>(&self, tenant: &'a Tenant) -> Option<&'a [String]> {
        if tenant.allowed_backends.is_empty() {
            None
        } else {
            Some(&tenant.allowed_backends)
        }
    }
}
