---
name: pixel-village-server
description: >-
  Architecture, authentication, anti-cheat validation, WebSocket/Axum endpoints, SQLite persistence,
  and Docker VPS deployment for the Pixel Village multiplayer server.
  Use when modifying server logic, auth verification, game economy/events, admin API, or security.
---

# Pixel Village Server Guide

## Stack & Key Files
- **Server**: [server/src/main.rs](server/src/main.rs) (`axum`, `tokio-tungstenite`, `sqlx` SQLite, `reqwest`, `rsa` / `sha2`).
- **Protocol**: [shared/src/lib.rs](shared/src/lib.rs) (`ClientMsg`, `ServerMsg`).
- **Deployment**: `deploy/docker-compose.yml` (`game-server`, `discord-bot`, `caddy`) on VPS (`2.31.192.78`).

## Auth & Security Rules
1. **Token Verification**:
   - Web/Desktop Firebase login uses `verify_firebase_id_token`.
   - Android native Google Sign-In uses `ClientMsg::GoogleIdTokenLogin` verified by `verify_google_oauth_id_token` against `https://www.googleapis.com/oauth2/v3/certs` (`RS256`, `iss`, `exp`, `email_verified`, and `aud` matching `GOOGLE_WEB_CLIENT_ID` or project `429964932854-*.apps.googleusercontent.com`).
2. **Server-Authoritative Checks**: Never trust client-supplied balances, inventory counts, coordinates without bounds/speed checks, or admin privileges without server-side session/role verification.
3. **Rate Limiting & Abuse**: Keep rate limits on login, registration, promo codes, and market/chat actions.
4. **Verification**: Run `cargo check --manifest-path Cargo.toml -p server` (and server tests if present) before deploying.
