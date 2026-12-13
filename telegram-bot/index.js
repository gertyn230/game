const fs = require('fs');
const path = require('path');

const TOKEN = (process.env.TELEGRAM_BOT_TOKEN || '').trim();
const API_URL = (process.env.GAME_API_URL || 'http://game-server:8080').replace(/\/+$/, '');
const ADMIN_KEY = (process.env.ADMIN_KEY || '').trim();
const DATA_DIR = '/app/data';
const CONFIG_PATH = path.join(DATA_DIR, 'config.json');

if (!TOKEN) {
  console.error('❌ TELEGRAM_BOT_TOKEN не задано в змінних середовища!');
  process.exit(1);
}

const TG_API = `https://api.telegram.org/bot${TOKEN}`;

const ITEM_NAMES = [
  'Дерево',
  'Камінь',
  'Вугілля',
  'Залізо',
  'Смажена риба',
  'Ягода',
  'Хліб',
  'Дошка',
  'Палиця',
  'Цегла',
  'Золотий зливок',
  'Діамант',
  'Риба',
  'Велика риба',
  'Хутро',
  'М’ясо',
  'Сире м’ясо',
  'Черв’як',
];

const TIPS = [
  '🪓 Для вирубки дерев потрібна сокира, а для залізної руди — мідне кайло.',
  '🔥 Вночі вовки й ведмеді не підходять до багаття — став вогонь біля табору!',
  '🐺 Щоб приручити вовка і мати вірного захисника, погодуй його м’ясом.',
  '🎣 Копай землю лопатою, щоб знайти черв’яків — з ними клює краща риба.',
  '🌉 Будуй мости через річку або використовуй човен, щоб дослідити нові біоми.',
  '🪙 Продукти та ресурси можна виставляти на Ринок у меню, щоб заробляти золото навіть офлайн.',
  '⛏️ У шахті біля порталу видобувається більше каменю, вугілля та руди.',
  '☀️ Щодня заходь у гру за щоденною нагородою та квестами — за стрік дають бонусне золото!',
];

const FISH_POOL = [
  { name: 'Карась', emoji: '🐟', minW: 0.3, maxW: 1.4, pts: 10 },
  { name: 'Окунь', emoji: '🐠', minW: 0.5, maxW: 2.1, pts: 15 },
  { name: 'Форель', emoji: '🐡', minW: 1.0, maxW: 3.8, pts: 25 },
  { name: 'Щука', emoji: '🦈', minW: 2.2, maxW: 8.5, pts: 45 },
  { name: 'Золотий короп', emoji: '✨🐟', minW: 3.0, maxW: 10.0, pts: 90 },
  { name: 'Старий чобіт', emoji: '🥾', minW: 0.4, maxW: 0.9, pts: 2 },
];

let state = {
  offset: 0,
  adminChatIds: [],
  notifyChatIds: [],
  fishStats: {}, // userId -> { name, catches, bestWeight, bestFish, points, lastFishAt }
  lastEventTitle: '',
};

try {
  if (fs.existsSync(CONFIG_PATH)) {
    state = { ...state, ...JSON.parse(fs.readFileSync(CONFIG_PATH, 'utf8')) };
  }
} catch {}

function saveState() {
  try {
    fs.mkdirSync(DATA_DIR, { recursive: true });
    fs.writeFileSync(CONFIG_PATH, JSON.stringify(state, null, 2));
  } catch (err) {
    console.error('⚠️ Помилка збереження config.json:', err.message);
  }
}

function esc(s) {
  return String(s ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;');
}

async function tg(method, body = {}) {
  const res = await fetch(`${TG_API}/${method}`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  });
  const data = await res.json().catch(() => ({ ok: false }));
  if (!data.ok) {
    console.error(`TG ${method} error:`, data.description || res.status);
  }
  return data;
}

async function apiGet(reqPath, auth = false) {
  const headers = {};
  if (auth && ADMIN_KEY) {
    headers['Authorization'] = `Bearer ${ADMIN_KEY}`;
  }
  const res = await fetch(`${API_URL}${reqPath}`, { headers });
  if (!res.ok) {
    throw new Error(`HTTP ${res.status}`);
  }
  return res.json();
}

async function apiPost(reqPath, body, auth = false) {
  const headers = { 'Content-Type': 'application/json' };
  if (auth && ADMIN_KEY) {
    headers['Authorization'] = `Bearer ${ADMIN_KEY}`;
  }
  const res = await fetch(`${API_URL}${reqPath}`, {
    method: 'POST',
    headers,
    body: JSON.stringify(body),
  });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) {
    throw new Error(data.message || `HTTP ${res.status}`);
  }
  return data;
}

function mainMenuKeyboard() {
  return {
    inline_keyboard: [
      [
        { text: '🟢 Онлайн', callback_data: 'cmd:online' },
        { text: '🏆 Топ гравців', callback_data: 'cmd:top' },
      ],
      [
        { text: '🛒 Ринок', callback_data: 'cmd:market' },
        { text: '💎 Магазин', callback_data: 'cmd:store' },
      ],
      [
        { text: '🎣 Порибалити', callback_data: 'cmd:fish' },
        { text: '💡 Порада дня', callback_data: 'cmd:tip' },
      ],
      [
        { text: '📰 Версія гри', callback_data: 'cmd:updates' },
        { text: '🌐 Сайт гри', url: 'https://pixel-village.online' },
      ],
    ],
  };
}

async function sendHtml(chatId, text, replyMarkup = undefined) {
  const payload = {
    chat_id: chatId,
    text,
    parse_mode: 'HTML',
    disable_web_page_preview: true,
  };
  if (replyMarkup) payload.reply_markup = replyMarkup;
  return tg('sendMessage', payload);
}

async function handleOnline(chatId) {
  try {
    const [playersData, eventData] = await Promise.all([
      apiGet('/api/players'),
      apiGet('/api/event').catch(() => null),
    ]);
    const list = Array.isArray(playersData.players) ? playersData.players : [];
    const count = playersData.count ?? list.length;
    let text = `🟢 <b>Сервер Pixel Village онлайн</b>\n`;
    text += `👥 Гравців у грі: <b>${count}</b>\n`;

    if (eventData && eventData.active && eventData.title) {
      const mins = Math.ceil((eventData.secs_left || 0) / 60);
      text += `🎉 Активний івент: <b>${esc(eventData.title)}</b> (~${mins} хв)\n`;
    }

    if (list.length > 0) {
      text += `\n<b>Зараз на сервері:</b>\n`;
      for (const p of list.slice(0, 20)) {
        text += `• <b>${esc(p.name)}</b> — ⭐ ${p.score || 0}\n`;
      }
      if (list.length > 20) {
        text += `<i>...і ще ${list.length - 20} гравців</i>\n`;
      }
    } else {
      text += `\n<i>Зараз у світі тихо — саме час зайти першим!</i>`;
    }
    await sendHtml(chatId, text, mainMenuKeyboard());
  } catch (e) {
    await sendHtml(chatId, `⚠️ Не вдалося отримати статус сервера: ${esc(e.message)}`);
  }
}

async function handleTop(chatId) {
  try {
    const data = await apiGet('/api/leaderboard');
    const byScore = Array.isArray(data.by_score) ? data.by_score.slice(0, 10) : [];
    const byFish = Array.isArray(data.by_fish) ? data.by_fish.slice(0, 5) : [];

    let text = `🏆 <b>Таблиця лідерів Pixel Village</b>\n\n<b>За очками:</b>\n`;
    if (!byScore.length) {
      text += `<i>Поки немає записів.</i>\n`;
    } else {
      byScore.forEach((p, idx) => {
        const medal = idx === 0 ? '🥇' : idx === 1 ? '🥈' : idx === 2 ? '🥉' : `${idx + 1}.`;
        text += `${medal} <b>${esc(p.username)}</b> — ${p.score} очок (🏠 ${p.houses || 0})\n`;
      });
    }

    if (byFish.length) {
      text += `\n🐟 <b>Рекорди риболовлі:</b>\n`;
      byFish.forEach((p, idx) => {
        text += `${idx + 1}. <b>${esc(p.username)}</b> — ${Number(p.big_fish || 0).toFixed(2)} кг\n`;
      });
    }
    await sendHtml(chatId, text, mainMenuKeyboard());
  } catch (e) {
    await sendHtml(chatId, `⚠️ Помилка завантаження рейтингу: ${esc(e.message)}`);
  }
}

async function handleMarket(chatId) {
  try {
    const data = await apiGet('/api/market');
    const offers = Array.isArray(data.offers) ? data.offers : [];
    let text = `🛒 <b>Ринок Pixel Village</b>\n\n`;
    if (!offers.length) {
      text += `<i>На ринку зараз порожньо.</i>`;
    } else {
      for (const o of offers.slice(0, 15)) {
        const itemName = ITEM_NAMES[o.item] || `Предмет #${o.item}`;
        text += `• <b>${esc(itemName)}</b> ×${o.qty} — 🪙 <b>${o.price}</b> (від ${esc(o.seller_name)})\n`;
      }
      if (offers.length > 15) {
        text += `\n<i>...та ще ${offers.length - 15} лотів у грі</i>`;
      }
    }
    await sendHtml(chatId, text, mainMenuKeyboard());
  } catch (e) {
    await sendHtml(chatId, `⚠️ Помилка завантаження ринку: ${esc(e.message)}`);
  }
}

async function handleStore(chatId) {
  try {
    const data = await apiGet('/api/store/packages');
    const pkgs = Array.isArray(data.packages) ? data.packages : [];
    let text = `💎 <b>Магазин Pixel Village</b>\n\n`;
    if (!pkgs.length) {
      text += `Пакети скоро з’являться!`;
    } else {
      for (const p of pkgs) {
        text += `• <b>${esc(p.name)}</b> (+${p.gold || 0} 🪙) — <b>${Number(p.price || 0).toFixed(2)} ${esc(p.currency || 'USD')}</b>\n`;
      }
    }
    text += `\nКупити можна на сайті: <a href="https://pixel-village.online/#store">pixel-village.online/#store</a>`;
    await sendHtml(chatId, text, mainMenuKeyboard());
  } catch (e) {
    await sendHtml(chatId, `⚠️ Помилка завантаження магазину: ${esc(e.message)}`);
  }
}

async function handleUpdates(chatId) {
  try {
    const data = await apiGet('/api/version');
    let text = `📰 <b>Актуальна версія гри: v${esc(data.version || '?')}</b>\n`;
    if (data.title) text += `\n<b>${esc(data.title)}</b>\n`;
    if (data.description) text += `${esc(data.description)}\n`;
    text += `\n⬇️ Завантажити: <a href="https://pixel-village.online/#download">pixel-village.online/#download</a>`;
    await sendHtml(chatId, text, mainMenuKeyboard());
  } catch (e) {
    await sendHtml(chatId, `⚠️ Помилка перевірки версії: ${esc(e.message)}`);
  }
}

async function handlePlayer(chatId, username) {
  const clean = (username || '').trim();
  if (!clean) {
    await sendHtml(chatId, 'Вкажіть нікнейм гравця: <code>/player Нікнейм</code>');
    return;
  }
  try {
    const p = await apiGet(`/api/player/${encodeURIComponent(clean)}`);
    let text = `👤 <b>Профіль ${esc(p.username)}</b>\n`;
    text += `🎖️ Роль: <b>${esc(p.role || 'player')}</b>\n`;
    text += `⭐ Очки: <b>${p.score || 0}</b>\n`;
    text += `🪙 Золото: <b>${p.gold || 0}</b>\n`;
    text += `🏠 Будинків: <b>${p.houses || 0}</b>\n`;
    text += `🐟 Впіймано риби: <b>${p.fish || 0}</b> (рекорд: <b>${Number(p.big_fish || 0).toFixed(2)} кг</b>)\n`;
    text += `🔥 Щоденний стрік: <b>${p.daily_streak || 0} дн.</b>`;
    await sendHtml(chatId, text, mainMenuKeyboard());
  } catch {
    await sendHtml(chatId, `❌ Гравця <b>${esc(clean)}</b> не знайдено.`);
  }
}

async function handleTip(chatId) {
  const tip = TIPS[Math.floor(Math.random() * TIPS.length)];
  await sendHtml(chatId, `💡 <b>Порада Pixel Village</b>\n\n${esc(tip)}`, mainMenuKeyboard());
}

async function handleFishMiniGame(chatId, from) {
  const uid = String(from?.id || chatId);
  const displayName = from?.username ? `@${from.username}` : (from?.first_name || 'Рибалка');
  const now = Date.now();
  const prev = state.fishStats[uid] || {
    name: displayName,
    catches: 0,
    bestWeight: 0,
    bestFish: '',
    points: 0,
    lastFishAt: 0,
  };
  prev.name = displayName;

  const waitSec = Math.ceil((prev.lastFishAt + 15_000 - now) / 1000);
  if (waitSec > 0) {
    await sendHtml(chatId, `⏳ Зачекай ще <b>${waitSec} сек</b> перед наступним закидом вудки!`);
    return;
  }

  const pick = FISH_POOL[Math.floor(Math.random() * FISH_POOL.length)];
  const weight = Number((pick.minW + Math.random() * (pick.maxW - pick.minW)).toFixed(2));
  prev.lastFishAt = now;
  prev.catches += 1;
  prev.points += pick.pts;

  let recordText = '';
  if (weight > prev.bestWeight) {
    prev.bestWeight = weight;
    prev.bestFish = pick.name;
    recordText = `\n🎉 <b>Новий особистий рекорд!</b>`;
  }
  state.fishStats[uid] = prev;
  saveState();

  const text = `${pick.emoji} <b>${esc(displayName)}</b> витягнув(ла): <b>${esc(pick.name)}</b> (<b>${weight} кг</b>, +${pick.pts} очок)!${recordText}\n`
    + `📊 Усього улову: <b>${prev.catches}</b> | Очки: <b>${prev.points}</b> | Рекорд: <b>${prev.bestWeight.toFixed(2)} кг</b>`;
  await sendHtml(chatId, text, mainMenuKeyboard());
}

async function handleFishTop(chatId) {
  const entries = Object.values(state.fishStats).sort((a, b) => b.points - a.points).slice(0, 10);
  let text = `🎣 <b>Топ рибалок Telegram-бота</b>\n\n`;
  if (!entries.length) {
    text += `<i>Ще ніхто не рибалив! Натисни /fish</i>`;
  } else {
    entries.forEach((e, i) => {
      text += `${i + 1}. <b>${esc(e.name)}</b> — ${e.points} очок (рекорд ${Number(e.bestWeight || 0).toFixed(2)} кг)\n`;
    });
  }
  await sendHtml(chatId, text, mainMenuKeyboard());
}

function isAdminUser(fromId) {
  return state.adminChatIds.includes(String(fromId));
}

async function handleAuth(chatId, fromId, keyArg) {
  if (!ADMIN_KEY) {
    await sendHtml(chatId, '⚠️ ADMIN_KEY не налаштований на сервері.');
    return;
  }
  if ((keyArg || '').trim() === ADMIN_KEY) {
    const uid = String(fromId);
    if (!state.adminChatIds.includes(uid)) {
      state.adminChatIds.push(uid);
      saveState();
    }
    await sendHtml(chatId, '🔓 Адмін-доступ у Telegram активовано!\nДоступні команди: <code>/say</code>, <code>/revenue</code>, <code>/setchat</code>, <code>/event</code>.');
  } else {
    await sendHtml(chatId, '❌ Невірний ключ адміністратора.');
  }
}

async function handleRevenue(chatId, fromId) {
  if (!isAdminUser(fromId)) {
    await sendHtml(chatId, '🔒 Команда лише для адміна. Авторизуйся через <code>/auth КЛЮЧ</code>.');
    return;
  }
  try {
    const r = await apiGet('/api/admin/revenue?limit=10', true);
    const totalMoney = (r.revenue_by_currency || []).map((c) => `${Number(c.total).toFixed(2)} ${c.currency}`).join(' + ') || '0.00 USD';
    const todayMoney = (r.today_revenue_by_currency || []).map((c) => `${Number(c.total).toFixed(2)} ${c.currency}`).join(' + ') || '0.00 USD';
    let text = `💰 <b>Дохід магазину Tebex</b>\n\n`;
    text += `• Усього: <b>${esc(totalMoney)}</b> (${r.total_orders || 0} покупок)\n`;
    text += `• Сьогодні: <b>${esc(todayMoney)}</b> (${r.today_orders || 0} покупок)\n`;
    text += `• Видано золота: <b>${r.total_gold || 0} 🪙</b>\n`;
    if (Array.isArray(r.orders) && r.orders.length) {
      text += `\n<b>Останні покупки:</b>\n`;
      for (const o of r.orders.slice(0, 5)) {
        text += `• <b>${esc(o.username)}</b> — ${esc(o.package_name || 'Gold')} (${esc(o.amount)} ${esc(o.currency)})\n`;
      }
    }
    await sendHtml(chatId, text);
  } catch (e) {
    await sendHtml(chatId, `⚠️ Помилка отримання доходу: ${esc(e.message)}`);
  }
}

async function handleSay(chatId, fromId, msg) {
  if (!isAdminUser(fromId)) {
    await sendHtml(chatId, '🔒 Команда лише для адміна. Авторизуйся через <code>/auth КЛЮЧ</code>.');
    return;
  }
  const clean = (msg || '').trim();
  if (!clean) {
    await sendHtml(chatId, 'Використання: <code>/say Текст оголошення</code>');
    return;
  }
  try {
    await apiPost('/api/admin/broadcast', { message: clean }, true);
    await sendHtml(chatId, `📢 Оголошення надіслано в гру: <i>${esc(clean)}</i>`);
  } catch (e) {
    await sendHtml(chatId, `⚠️ Помилка відправки: ${esc(e.message)}`);
  }
}

async function handleSetChat(chatId, fromId) {
  if (!isAdminUser(fromId)) {
    await sendHtml(chatId, '🔒 Команда лише для адміна.');
    return;
  }
  const cid = String(chatId);
  if (state.notifyChatIds.includes(cid)) {
    state.notifyChatIds = state.notifyChatIds.filter((x) => x !== cid);
    saveState();
    await sendHtml(chatId, '🔕 Сповіщення про івенти в цьому чаті вимкнено.');
  } else {
    state.notifyChatIds.push(cid);
    saveState();
    await sendHtml(chatId, '🔔 Цей чат підписано на сповіщення про світові івенти Pixel Village!');
  }
}

async function handleStart(chatId) {
  const text = `🏡 <b>Вітаємо в офіційному боті Pixel Village!</b>\n\n`
    + `Тут можна стежити за онлайном, таблицею лідерів, ринком, магазином, а також порибалити прямо в Telegram 🎣\n\n`
    + `<b>Команди:</b>\n`
    + `/online — хто зараз у грі та активний івент\n`
    + `/top — таблиця лідерів\n`
    + `/player Нік — профіль гравця\n`
    + `/market — актуальні лоти на ринку\n`
    + `/store — магазин золота\n`
    + `/fish — міні-гра «Риболовля»\n`
    + `/fishtop — топ рибалок у боті\n`
    + `/tip — корисна порада по грі\n`
    + `/updates — остання версія клієнта`;
  await sendHtml(chatId, text, mainMenuKeyboard());
}

async function processMessage(msg) {
  if (!msg || !msg.text || !msg.chat) return;
  const chatId = msg.chat.id;
  const fromId = msg.from?.id;
  const raw = msg.text.trim();
  if (!raw.startsWith('/')) return;

  const [cmdPart, ...rest] = raw.split(/\s+/);
  const cmd = cmdPart.split('@')[0].toLowerCase();
  const arg = rest.join(' ');

  switch (cmd) {
    case '/start':
    case '/menu':
    case '/help':
      await handleStart(chatId);
      break;
    case '/online':
      await handleOnline(chatId);
      break;
    case '/top':
      await handleTop(chatId);
      break;
    case '/player':
      await handlePlayer(chatId, arg);
      break;
    case '/market':
      await handleMarket(chatId);
      break;
    case '/store':
      await handleStore(chatId);
      break;
    case '/updates':
      await handleUpdates(chatId);
      break;
    case '/tip':
      await handleTip(chatId);
      break;
    case '/fish':
      await handleFishMiniGame(chatId, msg.from);
      break;
    case '/fishtop':
      await handleFishTop(chatId);
      break;
    case '/auth':
      await handleAuth(chatId, fromId, arg);
      break;
    case '/revenue':
      await handleRevenue(chatId, fromId);
      break;
    case '/say':
      await handleSay(chatId, fromId, arg);
      break;
    case '/setchat':
      await handleSetChat(chatId, fromId);
      break;
    default:
      break;
  }
}

async function processCallback(cb) {
  if (!cb || !cb.data) return;
  await tg('answerCallbackQuery', { callback_query_id: cb.id }).catch(() => {});
  const chatId = cb.message?.chat?.id;
  if (!chatId) return;
  switch (cb.data) {
    case 'cmd:online':
      await handleOnline(chatId);
      break;
    case 'cmd:top':
      await handleTop(chatId);
      break;
    case 'cmd:market':
      await handleMarket(chatId);
      break;
    case 'cmd:store':
      await handleStore(chatId);
      break;
    case 'cmd:updates':
      await handleUpdates(chatId);
      break;
    case 'cmd:tip':
      await handleTip(chatId);
      break;
    case 'cmd:fish':
      await handleFishMiniGame(chatId, cb.from);
      break;
    default:
      break;
  }
}

async function pollWorldEvents() {
  if (!state.notifyChatIds.length) return;
  try {
    const ev = await apiGet('/api/event');
    const activeTitle = ev && ev.active && ev.title ? String(ev.title) : '';
    if (activeTitle && activeTitle !== state.lastEventTitle) {
      state.lastEventTitle = activeTitle;
      saveState();
      const mins = Math.ceil((ev.secs_left || 0) / 60);
      for (const cid of state.notifyChatIds) {
        await sendHtml(cid, `🎉 <b>У Pixel Village розпочався івент!</b>\n🔥 <b>${esc(activeTitle)}</b> (~${mins} хв)`);
      }
    } else if (!activeTitle && state.lastEventTitle) {
      state.lastEventTitle = '';
      saveState();
    }
  } catch {}
}

async function main() {
  await tg('setMyCommands', {
    commands: [
      { command: 'start', description: 'Головне меню бота' },
      { command: 'online', description: 'Хто онлайн та активний івент' },
      { command: 'top', description: 'Таблиця лідерів' },
      { command: 'player', description: 'Профіль гравця (/player Нік)' },
      { command: 'market', description: 'Лоти на ринку' },
      { command: 'store', description: 'Магазин золота' },
      { command: 'fish', description: 'Міні-гра «Риболовля»' },
      { command: 'fishtop', description: 'Топ рибалок у боті' },
      { command: 'tip', description: 'Порада по грі' },
      { command: 'updates', description: 'Остання версія гри' },
    ],
  });

  console.log('🤖 Pixel Village Telegram Bot запущено!');
  setInterval(pollWorldEvents, 30_000);

  while (true) {
    try {
      const res = await fetch(`${TG_API}/getUpdates`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          offset: state.offset,
          timeout: 25,
          allowed_updates: ['message', 'callback_query'],
        }),
      });
      const data = await res.json();
      if (data.ok && Array.isArray(data.result) && data.result.length > 0) {
        for (const upd of data.result) {
          state.offset = Math.max(state.offset, upd.update_id + 1);
          if (upd.message) await processMessage(upd.message);
          if (upd.callback_query) await processCallback(upd.callback_query);
        }
        saveState();
      }
    } catch (err) {
      console.error('⚠️ Poll error:', err.message);
      await new Promise((r) => setTimeout(r, 3000));
    }
  }
}

main();
