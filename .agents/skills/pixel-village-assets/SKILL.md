---
name: pixel-village-assets
description: >-
  Pixel-art generation, sprite sizing, palette consistency, and asset pipeline conventions
  for Pixel Village (client sprites, icons, UI badges, and website visuals).
  Use when creating or editing game textures, icons, or pixel-art assets.
---

# Pixel Village Pixel-Art & Assets Pipeline

## Standards
1. **Crisp Pixel Grid**: All game sprites and icons must use nearest-neighbor / crisp pixel edges without blurry anti-aliasing or soft gradients.
2. **Transparent Background**: Item, mob, and UI icons must have clean alpha transparency (`RGBA`), no checkerboard artifacts or white halos.
3. **Standard Dimensions**:
   - World tiles / items: `16x16` or `32x32` px (power-of-two friendly).
   - UI / website icons: `32x32` or `64x64` px.
   - App icons: `512x512` (Android/Web) scaled cleanly to `mdpi`..`xxxhdpi`.
4. **Workflow**:
   - Use `image-generator` to draft concepts or base pixel art (specify "crisp 16-bit pixel art, transparent/solid background, centered sprite, no text").
   - Downscale / clean edges / strip background with a Python `Pillow` (`Image.NEAREST`) script before placing into `client/assets/` or `website/`.
   - Always test rendering in-game or preview in Chrome DevTools after adding assets.
