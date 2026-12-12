---
name: pixel-village-client
description: >-
  Architecture, build targets, Android Gradle/JNI bridge, touch/IME input, native Google Sign-In,
  and UI/audio/i18n conventions for the Pixel Village Rust + Macroquad/Miniquad game client.
  Use when modifying client gameplay, rendering, UI modals, mobile input, or Android native code.
---

# Pixel Village Client Guide

## Stack & Key Files
- **Core client**: [client/src/main.rs](client/src/main.rs) (`macroquad` / `miniquad-0.4.11`), [client/Cargo.toml](client/Cargo.toml) (`crate-type = ["cdylib"]` + `[[bin]] name = "client"`).
- **Shared protocol**: [shared/src/lib.rs](shared/src/lib.rs) (`ClientMsg`, `ServerMsg`, `DeviceInfo`).
- **Android Gradle wrapper**:
  - [android/app/build.gradle](android/app/build.gradle) (`com.gertyn.pixelvillage`, `compileSdk 35`, `minSdk 23`, `play-services-auth:21.2.0`).
  - [android/app/src/main/java/com/gertyn/pixelvillage/MainActivity.java](android/app/src/main/java/com/gertyn/pixelvillage/MainActivity.java) (SurfaceView, `BaseInputConnection` IME, clipboard, `startGoogleSignIn()`).
  - [android/app/src/main/java/quad_native/QuadNative.java](android/app/src/main/java/quad_native/QuadNative.java) (JNI declarations matching `miniquad-0.4.11` + `onGoogleSignInResult`).

## Mobile & Android Rules
1. **JNI Signatures**: Keep `Java_quad_1native_QuadNative_*` method names and signatures strictly aligned with `miniquad-0.4.11` (`src/native/android.rs`).
2. **SurfaceHolder Callback**: `MainActivity` implements `SurfaceHolder.Callback`, so register `getHolder().addCallback(MainActivity.this)` inside `QuadSurfaceView`.
3. **Google Sign-In**: On Android, `Cmd::AccountGoogleLogin` triggers `start_native_google_sign_in()` (which calls `MainActivity.startGoogleSignIn()`). Result arrives via `onGoogleSignInResult(idToken, error)` and is sent to the server as `ClientMsg::GoogleIdTokenLogin`.
4. **Input & IME**: Text fields in account/auth/chat modals must call `ui.finish()` or trigger IME focus properly so Android's soft keyboard opens reliably.
5. **Verification**: Always run `cargo test --manifest-path Cargo.toml --bin client` after client edits.
