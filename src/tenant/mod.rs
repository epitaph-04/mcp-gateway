pub mod quota;

use std::collections::HashMap;
use std::sync::Arc;

use crate::auth::AuthenticatedUser;
use crate::config::TenantConfig;

/// Resolved tenant with all its configuration.
#[derive(Debug, Clone)]
pub struct Tenant {
    pub id: String,
    pub name: String,
    pub allowed_backends: Vec<String>,
    pub config: TenantConfig,
}

/// Registry that resolves users to tenants based on JWT claims.
pub struct TenantRegistry {
    tenants: Vec<Tenant>,
    /// Maps (claim_field, claim_value) -> tenant index for fast lookup.
    lookup: HashMap<(String, String), usize>,
}

impl TenantRegistry {
    pub fn new(configs: &[TenantConfig]) -> Self {
        let mut tenants = Vec::new();
        let mut lookup = HashMap::new();

        for (i, config) in configs.iter().enumerate() {
            tenants.push(Tenant {
                id: config.id.clone(),
                name: config.name.clone(),
                allowed_backends: config.allowed_backends.clone(),
                config: config.clone(),
            });
            lookup.insert(
                (config.claim_field.clone(), config.claim_value.clone()),
                i,
            );
        }

        Self { tenants, lookup }
    }

    /// Resolve a tenant from the authenticated user's claims.
    /// Returns None if no tenant matches (single-tenant mode).
    pub fn resolve(&self, user: &AuthenticatedUser) -> Option<Arc<Tenant>> {
        // Look up tenant by matching the user's subject against configured claim values.
        for tenant in &self.tenants {
            let key = (tenant.config.claim_field.clone(), user.subject.clone());
            if self.lookup.contains_key(&key) {
                return Some(Arc::new(tenant.clone()));
            }
        }
        None
    }

    /// Check if any tenants are configured.
    pub fn is_empty(&self) -> bool {
        self.tenants.is_empty()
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
