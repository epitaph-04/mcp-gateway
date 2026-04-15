use crate::auth::AuthenticatedUser;
use crate::middleware::audit_buffer::{AuditBuffer, AuditEvent};

/// Log a tool call for audit purposes.
pub fn audit_tool_call(
    user: Option<&AuthenticatedUser>,
    tool_name: &str,
    backend_name: &str,
    buffer: Option<&AuditBuffer>,
) {
    let subject = user.map(|u| u.subject.as_str()).unwrap_or("anonymous");
    let email = user.and_then(|u| u.email.as_deref()).unwrap_or("unknown");

    tracing::info!(
        event = "tool_call",
        subject = subject,
        email = email,
        tool = tool_name,
        backend = backend_name,
        "Audit: tool call"
    );

    if let Some(buf) = buffer {
        buf.push(AuditEvent {
            timestamp: chrono::Utc::now(),
            event_type: "tool_call".to_string(),
            subject: subject.to_string(),
            target: tool_name.to_string(),
            backend: backend_name.to_string(),
            success: None,
        });
    }
}

/// Log a resource read for audit purposes.
pub fn audit_resource_read(
    user: Option<&AuthenticatedUser>,
    resource_uri: &str,
    backend_name: &str,
    buffer: Option<&AuditBuffer>,
) {
    let subject = user.map(|u| u.subject.as_str()).unwrap_or("anonymous");
    let email = user.and_then(|u| u.email.as_deref()).unwrap_or("unknown");

    tracing::info!(
        event = "resource_read",
        subject = subject,
        email = email,
        resource_uri = resource_uri,
        backend = backend_name,
        "Audit: resource read"
    );

    if let Some(buf) = buffer {
        buf.push(AuditEvent {
            timestamp: chrono::Utc::now(),
            event_type: "resource_read".to_string(),
            subject: subject.to_string(),
            target: resource_uri.to_string(),
            backend: backend_name.to_string(),
            success: None,
        });
    }
}

/// Log a prompt get for audit purposes.
pub fn audit_prompt_get(
    user: Option<&AuthenticatedUser>,
    prompt_name: &str,
    backend_name: &str,
    buffer: Option<&AuditBuffer>,
) {
    let subject = user.map(|u| u.subject.as_str()).unwrap_or("anonymous");
    let email = user.and_then(|u| u.email.as_deref()).unwrap_or("unknown");

    tracing::info!(
        event = "prompt_get",
        subject = subject,
        email = email,
        prompt = prompt_name,
        backend = backend_name,
        "Audit: prompt get"
    );

    if let Some(buf) = buffer {
        buf.push(AuditEvent {
            timestamp: chrono::Utc::now(),
            event_type: "prompt_get".to_string(),
            subject: subject.to_string(),
            target: prompt_name.to_string(),
            backend: backend_name.to_string(),
            success: None,
        });
    }
}
