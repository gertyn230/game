const fs = require('fs');
const path = require('path');
const { spawn } = require('child_process');
const { WebcastPushConnection } = require('tiktok-live-connector');

const TIKTOK_USERNAME = (process.env.TIKTOK_USERNAME || '').replace(/^@/, '').trim();
const RTMP_URL = (process.env.RTMP_URL || '').trim();
const ORIENTATION = (process.env.STREAM_ORIENTATION || 'vertical').toLowerCase(); // vertical (720x1280) or landscape (1280x720)
const API_URL = (process.env.GAME_API_URL || 'https://api.pixel-village.online').replace(/\/+$/, '');
const AI_ENDPOINT = (process.env.AI_ENDPOINT || '').trim(); // Optional OpenAI-compatible or Ollama endpoint
const AI_MODEL = (process.env.AI_MODEL || 'qwen2.5-coder:3b').trim();
const GAME_BIN = process.env.GAME_BIN || '/usr/local/bin/PixelVillage';
const DISPLAY = process.env.DISPLAY || ':99';
const QA_FILE = '/tmp/qa_overlay.txt';
const OUTPUT_DIR = process.env.OUTPUT_DIR || '/output';

const WIDTH = ORIENTATION === 'landscape' ? 1280 : 720;
const HEIGHT = ORIENTATION === 'landscape' ? 720 : 1280;

let cachedOnline = 0;
let cachedVersion = '1.15.4';
let lastReplyAt = 0;

function writeOverlay(line1, line2) {
  const safe = s => String(s || '').replace(/[\r\n]+/g, ' ').slice(0, 72);
  const content = `${safe(line1)}\n${safe(line2)}\n`;
  const tmp = `${QA_FILE}.tmp`;
  fs.writeFileSync(tmp, content, 'utf8');
  fs.renameSync(tmp, QA_FILE);
}

writeOverlay(
  'Pixel Village - Free Cross-Platform Survival!',
  'Download: pixel-village.online | Online: ...'
);

async function refreshServerStats() {
  try {
    const [pRes, vRes] = await Promise.all([
      fetch(`${API_URL}/api/players`).then(r => r.json()).catch(() => null),
      fetch(`${API_URL}/api/version`).then(r => r.json()).catch(() => null),
    ]);
    if (pRes && typeof pRes.count === 'number') cachedOnline = pRes.count;
    if (vRes && vRes.version) cachedVersion = vRes.version;
  } catch {}
}

function matchFaqReply(question) {
  const q = question.toLowerCase();
  if (/скачат|завантаж|download|link|силка|ссылк|где|де|грати|play|name|назва|що за ігра|что за игра/.test(q)) {
    return `Play free at pixel-village.online (v${cachedVersion})!`;
  }
  if (/телефон|android|ios|iphone|пк|pc|mac|linux|mobile|андроїд/.test(q)) {
    return 'Available on Windows, Android, Linux & macOS at pixel-village.online!';
  }
  if (/онлайн|online|люд|гравц|players/.test(q)) {
    return `Currently ${cachedOnline} players online on Pixel Village!`;
  }
  if (/донат|магазин|store|gold|золот|купит/.test(q)) {
    return 'Gold Store & Promo codes: pixel-village.online/store';
  }
  if (/діскорд|discord|тг|telegram/.test(q)) {
    return 'Join Telegram @pixel_village & Discord on pixel-village.online!';
  }
  if (/як|how|крафт|craft|риб|fish|вовк|wolf|бос|boss|дом|будин/.test(q)) {
    return 'Full guide & recipes: pixel-village.online/wiki';
  }
  return null;
}

async function answerViewerQuestion(user, text) {
  const now = Date.now();
  if (now - lastReplyAt < 4000) return;

  let answer = matchFaqReply(text);
  if (!answer && AI_ENDPOINT && text.includes('?')) {
    try {
      const res = await fetch(AI_ENDPOINT, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          model: AI_MODEL,
          prompt: `Reply in 1 short sentence (max 70 chars) to a TikTok viewer asking about Pixel Village (a 2D pixel survival/building game at pixel-village.online, Windows/Android/Linux/macOS, currently ${cachedOnline} online): "${text}"`,
          stream: false,
        }),
      });
      const data = await res.json();
      if (data && data.response) answer = String(data.response).trim();
    } catch {}
  }

  if (!answer) return;
  lastReplyAt = now;
  console.log(`💬 [${user}]: ${text} -> ${answer}`);
  writeOverlay(`@${user}: ${text}`, `Bot: ${answer}`);
}

function startTikTokListener() {
  if (!TIKTOK_USERNAME) {
    console.log('ℹ️ TIKTOK_USERNAME not set — running with rotating promo overlay.');
    let idx = 0;
    const tips = [
      ['Pixel Village — Free Survival & Village Builder', 'Download on Windows, Android, Linux & macOS'],
      ['Build houses, recruit NPCs & fight mini-bosses!', 'Play now: pixel-village.online'],
      ['Trade on the Live Market & catch giant fish!', 'Telegram bot: @pixel_village_support_bot'],
    ];
    setInterval(() => {
      idx = (idx + 1) % tips.length;
      writeOverlay(tips[idx][0], `${tips[idx][1]} • Online: ${cachedOnline}`);
    }, 12_000);
    return;
  }

  const tiktok = new WebcastPushConnection(TIKTOK_USERNAME, {
    processInitialData: false,
    enableExtendedGiftInfo: false,
  });

  const connect = () => {
    tiktok
      .connect()
      .then(state => {
        console.log(`✅ Connected to TikTok Live @${TIKTOK_USERNAME} (room ${state.roomId})`);
      })
      .catch(err => {
        console.log(`⚠️ TikTok Live offline/unavailable (${err.message}). Retrying in 30s...`);
        setTimeout(connect, 30_000);
      });
  };

  tiktok.on('chat', data => {
    const user = data.uniqueId || data.nickname || 'viewer';
    const text = (data.comment || '').trim();
    if (text) answerViewerQuestion(user, text);
  });

  tiktok.on('gift', data => {
    if (data.repeatEnd) {
      const user = data.uniqueId || 'viewer';
      writeOverlay(`🎁 Thanks @${user} for ${data.giftName}!`, 'Download free: pixel-village.online');
    }
  });

  tiktok.on('disconnected', () => {
    console.log('⚠️ Disconnected from TikTok Live. Reconnecting in 15s...');
    setTimeout(connect, 15_000);
  });

  connect();
}

function startPipeline() {
  console.log(`🖥️ Starting Xvfb ${DISPLAY} (${WIDTH}x${HEIGHT})...`);
  const xvfb = spawn('Xvfb', [DISPLAY, '-screen', '0', `${WIDTH}x${HEIGHT}x24`, '-ac'], {
    stdio: 'inherit',
  });

  setTimeout(() => {
    console.log('🎮 Starting Pixel Village in --autoplay mode...');
    const gameEnv = {
      ...process.env,
      DISPLAY,
      LIBGL_ALWAYS_SOFTWARE: process.env.LIBGL_ALWAYS_SOFTWARE || '1',
      PV_AUTOPLAY: '1',
    };
    const game = spawn(GAME_BIN, ['--autoplay'], { env: gameEnv, stdio: 'inherit' });
    game.on('exit', code => {
      console.error(`⚠️ Game exited with code ${code}. Restarting container...`);
      process.exit(code || 1);
    });

    const fontFile = '/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf';
    const vf = [
      `drawbox=x=0:y=0:w=iw:h=86:color=black@0.65:t=fill`,
      `drawtext=fontfile=${fontFile}:text='PIXEL VILLAGE  •  pixel-village.online':fontcolor=white:fontsize=24:x=(w-text_w)/2:y=30`,
      `drawbox=x=20:y=h-120:w=iw-40:h=96:color=black@0.72:t=fill`,
      `drawtext=fontfile=${fontFile}:textfile=${QA_FILE}:reload=1:fontcolor=yellow:fontsize=20:x=36:y=h-104:line_spacing=10`,
    ].join(',');

    let ffArgs = [
      '-f', 'x11grab',
      '-framerate', '30',
      '-video_size', `${WIDTH}x${HEIGHT}`,
      '-i', DISPLAY,
      '-f', 'lavfi',
      '-i', 'anullsrc=channel_layout=stereo:sample_rate=44100',
      '-vf', vf,
      '-c:v', 'libx264',
      '-preset', 'veryfast',
      '-tune', 'zerolatency',
      '-b:v', '2500k',
      '-maxrate', '2500k',
      '-bufsize', '5000k',
      '-pix_fmt', 'yuv420p',
      '-g', '60',
      '-c:a', 'aac',
      '-b:a', '128k',
      '-shortest',
    ];

    if (RTMP_URL) {
      console.log('📡 Streaming live to RTMP...');
      ffArgs.push('-f', 'flv', RTMP_URL);
    } else {
      fs.mkdirSync(OUTPUT_DIR, { recursive: true });
      const outPath = path.join(OUTPUT_DIR, 'test-stream-%03d.mp4');
      console.log(`🎬 RTMP_URL not set — recording 60s test clips to ${OUTPUT_DIR}...`);
      ffArgs.push('-f', 'segment', '-segment_time', '60', '-reset_timestamps', '1', outPath);
    }

    const ff = spawn('ffmpeg', ffArgs, { stdio: 'inherit' });
    ff.on('exit', code => {
      console.error(`⚠️ FFmpeg exited with code ${code}`);
      process.exit(code || 1);
    });
  }, 1500);

  xvfb.on('exit', code => {
    console.error(`⚠️ Xvfb exited with code ${code}`);
    process.exit(code || 1);
  });
}

refreshServerStats();
setInterval(refreshServerStats, 60_000);
startTikTokListener();
startPipeline();
