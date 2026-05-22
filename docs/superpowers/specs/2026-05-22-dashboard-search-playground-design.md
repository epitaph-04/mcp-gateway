# Dashboard Search Playground

**Date:** 2026-05-22
**Status:** Approved
**Scope:** `src/dashboard/mod.rs`, `dashboard-ui/src/`

## Problem

There's no way to test semantic tool search or execute tools interactively from the dashboard. Developers must use curl or an MCP client to verify search quality and tool behavior.

## Solution

Add a Search Playground tab to the dashboard that lets authenticated users search tools, view results with scores and schemas, and execute tools directly from the browser.

## Design

### 1. Backend API

Two new REST endpoints in `src/dashboard/mod.rs`:

**POST /api/playground/search**
- Headers: `Authorization: Bearer <token>`
- Body: `{ "query": "string", "limit": number (optional) }`
- Response: `{ "results": [{ "name", "description", "input_schema", "score" }], "elapsed_ms": number }`
- Validates token via `OAuthServer::validate_jwt()`, then calls `ToolIndex::search()` directly
- Uses the token's subject as the user ID for per-user index caching

**POST /api/playground/execute**
- Headers: `Authorization: Bearer <token>`
- Body: `{ "name": "backend__tool_name", "arguments": { ... } }`
- Response: `{ "result": { "content": [...] }, "elapsed_ms": number }` or `{ "error": "message", "elapsed_ms": number }`
- Validates token, then calls `BackendManager::call_tool()` directly
- Respects rate limiting and route access controls

Both endpoints return 401 with `{ "error": "unauthorized" }` if no token or invalid token.

### 2. Frontend — Tab Navigation

Add tab-based navigation to `App.tsx`:

- Signal `activeTab: "overview" | "search"` (extensible for future tabs)
- `TabBar` component renders tab buttons below `TopBar`
- Conditionally render current dashboard content (Overview) or `SearchPlayground`
- SSE stream stays connected regardless of active tab (overview data stays fresh)

### 3. Frontend — SearchPlayground Component

**Auth bar (top):**
- Text input with placeholder "Paste Bearer token..."
- "Login with OAuth" button — opens `/oauth/authorize` in a popup window with `redirect_uri` set to `/dashboard/oauth/callback` (a static HTML page that posts the token back to the opener via `window.opener.postMessage`), stores returned token in `localStorage` key `mcp_playground_token`
- Green checkmark indicator when token is set
- "Clear" button to remove stored token

**Search section:**
- Text input for query
- Limit dropdown: 3 (default), 5, 10
- "Search" button (also fires on Enter)
- Loading spinner during request

**Results list:**
- Each result is a card showing:
  - Tool name (bold) + score badge (green ≥0.6, yellow ≥0.3, red <0.3)
  - Description text
  - Expandable "Parameters" section showing input schema properties as a formatted list
  - "Execute" button
- Clicking "Execute" expands an inline form:
  - Generates input fields from `input_schema.properties`: text for strings, number for integers, textarea for objects/arrays
  - Required fields marked with asterisk
  - "Run" button to fire the execution
- Execution result panel below the form:
  - Shows JSON response (formatted) with elapsed time
  - Green border on success, red on error

**Error handling:**
- Auth errors: red banner "Token invalid or expired" with prompt to re-authenticate
- Search errors: inline error message replacing results
- Execute errors: error shown in the result panel for that specific tool

### 4. Token Storage

- `localStorage` key: `mcp_playground_token`
- On page load, check if token exists and pre-fill the auth bar
- No automatic refresh — if token expires, user sees 401 error and must re-authenticate
- "Clear" button removes from localStorage

## Files

| File | Change |
|------|--------|
| `src/dashboard/mod.rs` | Add `api_playground_search` and `api_playground_execute` handlers, register routes |
| `dashboard-ui/src/App.tsx` | Add `activeTab` signal, render `TabBar`, conditionally show content |
| `dashboard-ui/src/components/TabBar.tsx` | New — tab button row |
| `dashboard-ui/src/components/SearchPlayground.tsx` | New — full playground page |
| `dashboard-ui/src/styles.css` | Tab styles, playground layout, score badges, result cards, execute form |
| `dashboard-ui/src/types.ts` | Add `SearchResult` and `ExecuteResult` types |

## No New Dependencies

SolidJS signals + standard `fetch()` handle all interactivity. No router, no form library.

## Testing

- Verify search endpoint returns results with valid token, 401 without
- Verify execute endpoint calls the correct backend tool
- Verify UI renders results with correct score coloring
- Verify execute form generates appropriate inputs from schema
- Verify token persistence across page reloads
