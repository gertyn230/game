---
name: pixel-village-release
description: >-
  Release, versioning, Android keystore signing, CI/CD, VPS deployment, and public announcement rules
  for Pixel Village. Use when bumping versions, cutting a tag, fixing CI builds, or publishing updates.
---

# Pixel Village Release & Deploy Runbook

## Version & CI Checklist
1. **Version Sync**: Keep `client/Cargo.toml` version matching the git tag `vX.Y.Z` (`check-version` CI job enforces this).
2. **Android Signing**:
   - CI restores `secrets.ANDROID_KEYSTORE_B64` to `~/.android/debug.keystore`.
   - [.github/workflows/build.yml](.github/workflows/build.yml) auto-detects `PV_KEY_ALIAS` via `keytool -list` and passes it to Gradle.
   - [android/app/build.gradle](android/app/build.gradle) signs `release` with that keystore (`CN=Pixel Village, OU=Game, O=Gertyn`). Never let Gradle fall back to an ephemeral `CN=Android Debug` key, or existing users cannot upgrade over previous APKs.
3. **Google Sign-In Config**: Ensure GitHub variable `GOOGLE_WEB_CLIENT_ID` and VPS `/home/deploy/game/deploy/.env` `GOOGLE_WEB_CLIENT_ID` match the Firebase Web Client ID (`429964932854-bt7jgmbqk6hp8omm9rljd06j3dvi23rc.apps.googleusercontent.com`).
4. **VPS Deploy**:
   ```bash
   su - deploy -c "git -C /home/deploy/game pull origin main && cd /home/deploy/game/deploy && docker compose up -d --build"
   ```
   Verify `pixel-village-server` reaches `Healthy` state.

## Public Announcement Rule (CRITICAL)
- Per [GEMINI.md](GEMINI.md), **NEVER** include GitHub links (`github.com`, `releases`, repo URLs) in update announcements, Telegram/Discord posts, or download instructions.
- Always direct users to `https://pixel-village.online/#download` (or `https://pixel-village.online`).
