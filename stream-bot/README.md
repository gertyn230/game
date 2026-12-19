# Pixel Village Stream Bot (24/7 Autoplay + TikTok Live Q&A)

Autonomous streamer that runs `PixelVillage --autoplay` on a virtual display (`Xvfb`), listens to **TikTok Live** viewer comments, answers questions on-screen in real time, and streams 24/7 via `FFmpeg` (or records test MP4 clips).

## Quick Start (Recommended on a dedicated VPS or PC)

```bash
cd stream-bot
cp .env.example .env
# Edit .env with your TIKTOK_USERNAME and RTMP_URL
docker build -t pixel-village-stream-bot .
docker run -d --name pv-stream-bot --env-file .env -v $(pwd)/output:/output --restart unless-stopped pixel-village-stream-bot
```

> **Note:** Leaving `RTMP_URL=` empty records 60-second test clips into `./output/` so you can preview the stream quality before going live.
