---
name: pixel-village-security
description: >-
  Security, anti-cheat, authentication, XSS prevention, and server-authoritative validation
  standards for Pixel Village (Rust Axum/WS server, SQLite, client, and website).
  Use whenever adding/modifying endpoints, WebSocket messages, economy, admin tools, or HTML/JS.
---

# Pixel Village Security & Anti-Cheat Rules

## Server & WebSocket Anti-Cheat
1. **Never Trust Client Economy**: Clamp or validate all client-reported deltas (`gold`, `score`, `fish`, `houses`) against server-side per-tick/per-session limits and cooldowns.
2. **Auth & Session Hygiene**:
   - All account-mutating HTTP endpoints (`/api/promo/redeem`, `/api/password`, `/api/tickets`, `/api/discord/link`, etc.) MUST resolve the user exclusively from `extract_auth_credential(&headers)` -> `db::get_session_user`, never from `req.player` or `req.email`.
   - Staff/admin routes MUST call `authorize_staff` with the minimum required role (`moderator` / `admin` / `owner`) and rate-limit failures.
3. **Abuse & DoS Protection**:
   - Enforce WebSocket max frame/message size and per-connection message rate limits.
   - Rate-limit login, registration, promo redemption, ticket creation, and chat.

## Website Security
1. **No Raw `innerHTML` with Untrusted Data**: Always escape player names, chat/ticket messages, market item names, and promo codes (`escapeHtml(...)` or `textContent`) before rendering in DOM.
2. **No Secrets in Client/Repo**: Never expose `ADMIN_KEY`, `FIREBASE_TOKEN`, or SSH passwords in frontend JS or public endpoints.
