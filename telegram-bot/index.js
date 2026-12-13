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

const ITEM_NAMES = {
  en: ['Wood', 'Stone', 'Coal', 'Iron', 'Cooked Fish', 'Berry', 'Bread', 'Plank', 'Stick', 'Brick', 'Gold Ingot', 'Diamond', 'Fish', 'Big Fish', 'Fur', 'Meat', 'Raw Meat', 'Worm'],
  uk: ['Дерево', 'Камінь', 'Вугілля', 'Залізо', 'Смажена риба', 'Ягода', 'Хліб', 'Дошка', 'Палиця', 'Цегла', 'Золотий зливок', 'Діамант', 'Риба', 'Велика риба', 'Хутро', 'М’ясо', 'Сире м’ясо', 'Черв’як'],
  ru: ['Дерево', 'Камень', 'Уголь', 'Железо', 'Жареная рыба', 'Ягода', 'Хлеб', 'Доска', 'Палка', 'Кирпич', 'Золотой слиток', 'Алмаз', 'Рыба', 'Большая рыба', 'Мех', 'Мясо', 'Сырое мясо', 'Червь'],
};

const TIPS = {
  en: [
    '🪓 You need an axe to chop trees and a copper pickaxe to mine iron ore.',
    '🔥 Wolves and bears stay away from campfires at night — keep a fire lit near your camp!',
    '🐺 Feed meat to a wolf to tame a loyal pet that fights for you.',
    '🎣 Dig soil with a shovel to find worms — they help you catch better fish.',
    '🌉 Build bridges across rivers or craft a boat to explore new biomes.',
    '🪙 List extra resources on the in-game Market to earn gold even while offline.',
    '⛏️ Enter the mine near the portal for more stone, coal, and metal ores.',
    '☀️ Log in daily for rewards and quests — streaks give bonus gold!',
  ],
  uk: [
    '🪓 Для вирубки дерев потрібна сокира, а для залізної руди — мідне кайло.',
    '🔥 Вночі вовки й ведмеді не підходять до багаття — став вогонь біля табору!',
    '🐺 Щоб приручити вовка і мати вірного захисника, погодуй його м’ясом.',
    '🎣 Копай землю лопатою, щоб знайти черв’яків — з ними клює краща риба.',
    '🌉 Будуй мости через річку або використовуй човен, щоб дослідити нові біоми.',
    '🪙 Продукти та ресурси можна виставляти на Ринок у меню, щоб заробляти золото навіть офлайн.',
    '⛏️ У шахті біля порталу видобувається більше каменю, вугілля та руди.',
    '☀️ Щодня заходь у гру за щоденною нагородою та квестами — за стрік дають бонусне золото!',
  ],
  ru: [
    '🪓 Для рубки деревьев нужен топор, а для железной руды — медная кирка.',
    '🔥 Ночью волки и медведи боятся костра — держи огонь рядом с лагерем!',
    '🐺 Покорми волка мясом, чтобы приручить верного защитника.',
    '🎣 Копай землю лопатой, чтобы найти червей — с ними клюёт лучшая рыба.',
    '🌉 Строй мосты через реку или используй лодку для исследования новых биомов.',
    '🪙 Выставляй лишние ресурсы на Рынок, чтобы зарабатывать золото даже офлайн.',
    '⛏️ В шахте возле портала больше камня, угля и руды.',
    '☀️ Заходи каждый день за наградами и квестами — за серию дают бонусное золото!',
  ],
};

const FISH_POOL = [
  { name: { en: 'Crucian', uk: 'Карась', ru: 'Карась' }, emoji: '🐟', minW: 0.3, maxW: 1.4, pts: 10 },
  { name: { en: 'Perch', uk: 'Окунь', ru: 'Окунь' }, emoji: '🐠', minW: 0.5, maxW: 2.1, pts: 15 },
  { name: { en: 'Trout', uk: 'Форель', ru: 'Форель' }, emoji: '🐡', minW: 1.0, maxW: 3.8, pts: 25 },
  { name: { en: 'Pike', uk: 'Щука', ru: 'Щука' }, emoji: '🦈', minW: 2.2, maxW: 8.5, pts: 45 },
  { name: { en: 'Golden Carp', uk: 'Золотий короп', ru: 'Золотой карп' }, emoji: '✨🐟', minW: 3.0, maxW: 10.0, pts: 90 },
  { name: { en: 'Old Boot', uk: 'Старий чобіт', ru: 'Старый сапог' }, emoji: '🥾', minW: 0.4, maxW: 0.9, pts: 2 },
];

const TEXTS = {
  en: {
    btn_online: '🟢 Online',
    btn_top: '🏆 Leaderboard',
    btn_market: '🛒 Market',
    btn_store: '💎 Store',
    btn_fish: '🎣 Go Fishing',
    btn_tip: '💡 Daily Tip',
    btn_updates: '📰 Game Version',
    btn_site: '🌐 Website',
    btn_lang: '🌐 Language',
    btn_me: '👤 My Profile',
    btn_ticket: '📩 Support',
    link_usage: 'Link your in-game account: <code>/link Nickname</code>',
    link_ok: '🔗 Account linked: <b>{u}</b>! Now tap <b>👤 My Profile</b> or use /me anytime.',
    me_not_linked: 'ℹ️ You have not linked an account yet. Use: <code>/link YourNickname</code>',
    ticket_usage: '📩 Send a message to support/admins:\n<code>/ticket Describe your bug or question</code>',
    ticket_wait: '⏳ Please wait <b>{s}s</b> before sending another ticket.',
    ticket_ok: '✅ Ticket sent to the developers! They will see it in the admin panel.',
    ticket_err: '⚠️ Failed to send ticket',
    choose_lang: '🌐 <b>Choose bot language:</b>',
    lang_saved: '✅ Language set to <b>English</b>!',
    welcome: '🏡 <b>Welcome to the official Pixel Village bot!</b>\n\nTrack live server status, leaderboard, market, store, or play fishing right here in Telegram 🎣\n\n<b>Commands:</b>\n/online — online players & active event\n/top — leaderboard\n/player Name — player profile\n/market — market listings\n/store — gold store\n/fish — fishing minigame\n/fishtop — bot fishing leaderboard\n/tip — survival tip\n/updates — latest game version\n/lang — change language',
    online_hdr: '🟢 <b>Pixel Village Server Online</b>',
    players_in_game: '👥 Players online',
    active_event: '🎉 Active event',
    min_short: 'min',
    now_on_srv: '<b>Currently in game:</b>',
    and_more: 'and {n} more players',
    world_quiet: '<i>The world is quiet right now — jump in first!</i>',
    srv_err: '⚠️ Failed to fetch server status',
    top_hdr: '🏆 <b>Pixel Village Leaderboard</b>',
    by_score: '<b>By score:</b>',
    no_records: '<i>No records yet.</i>',
    pts_word: 'pts',
    fish_records: '🐟 <b>Fishing records:</b>',
    top_err: '⚠️ Failed to load leaderboard',
    mkt_hdr: '🛒 <b>Pixel Village Market</b>',
    mkt_empty: '<i>The market is empty right now.</i>',
    mkt_more: '<i>...and {n} more listings in game</i>',
    mkt_from: 'by',
    mkt_err: '⚠️ Failed to load market',
    store_hdr: '💎 <b>Pixel Village Store</b>',
    store_soon: 'Packages coming soon!',
    store_link: 'Buy on the website',
    store_err: '⚠️ Failed to load store',
    ver_hdr: '📰 <b>Latest game version: v{v}</b>',
    download: '⬇️ Download',
    ver_err: '⚠️ Failed to check version',
    player_usage: 'Specify a player name: <code>/player Nickname</code>',
    player_profile: '👤 <b>Profile: {u}</b>',
    role: '🎖️ Role',
    score: '⭐ Score',
    gold: '🪙 Gold',
    houses: '🏠 Houses',
    fish_caught: '🐟 Fish caught',
    record: 'record',
    streak: '🔥 Daily streak',
    days_short: 'd.',
    player_not_found: '❌ Player <b>{u}</b> not found.',
    tip_hdr: '💡 <b>Pixel Village Tip</b>',
    fish_wait: '⏳ Wait <b>{s}s</b> before casting your line again!',
    fish_caught_msg: '{e} <b>{n}</b> caught <b>{f}</b> (<b>{w} kg</b>, +{p} pts)!',
    fish_new_rec: '\n🎉 <b>New personal record!</b>',
    fish_stats: '📊 Catches: <b>{c}</b> | Points: <b>{p}</b> | Best: <b>{b} kg</b>',
    fishtop_hdr: '🎣 <b>Telegram Fishing Leaderboard</b>',
    fishtop_empty: '<i>Nobody has fished yet! Tap /fish</i>',
    event_started: '🎉 <b>World Event Started in Pixel Village!</b>',
    fisher_default: 'Fisher',
  },
  uk: {
    btn_online: '🟢 Онлайн',
    btn_top: '🏆 Топ гравців',
    btn_market: '🛒 Ринок',
    btn_store: '💎 Магазин',
    btn_fish: '🎣 Порибалити',
    btn_tip: '💡 Порада дня',
    btn_updates: '📰 Версія гри',
    btn_site: '🌐 Сайт гри',
    btn_lang: '🌐 Мова',
    btn_me: '👤 Мій профіль',
    btn_ticket: '📩 Підтримка',
    link_usage: 'Прив’яжіть ігровий акаунт: <code>/link Нікнейм</code>',
    link_ok: '🔗 Акаунт прив’язано: <b>{u}</b>! Тепер натисніть <b>👤 Мій профіль</b> або /me.',
    me_not_linked: 'ℹ️ Ви ще не прив’язали акаунт. Використайте: <code>/link ВашНік</code>',
    ticket_usage: '📩 Написати в підтримку/адмінам:\n<code>/ticket Опишіть проблему або питання</code>',
    ticket_wait: '⏳ Зачекайте <b>{s} сек</b> перед наступним зверненням.',
    ticket_ok: '✅ Тікет надіслано розробникам! Він уже в адмінці.',
    ticket_err: '⚠️ Не вдалося надіслати тікет',
    choose_lang: '🌐 <b>Оберіть мову бота:</b>',
    lang_saved: '✅ Мову змінено на <b>Українську</b>!',
    welcome: '🏡 <b>Вітаємо в офіційному боті Pixel Village!</b>\n\nТут можна стежити за онлайном, таблицею лідерів, ринком, магазином, а також порибалити прямо в Telegram 🎣\n\n<b>Команди:</b>\n/online — хто зараз у грі та активний івент\n/top — таблиця лідерів\n/player Нік — профіль гравця\n/market — актуальні лоти на ринку\n/store — магазин золота\n/fish — міні-гра «Риболовля»\n/fishtop — топ рибалок у боті\n/tip — корисна порада по грі\n/updates — остання версія клієнта\n/lang — змінити мову',
    online_hdr: '🟢 <b>Сервер Pixel Village онлайн</b>',
    players_in_game: '👥 Гравців у грі',
    active_event: '🎉 Активний івент',
    min_short: 'хв',
    now_on_srv: '<b>Зараз на сервері:</b>',
    and_more: 'і ще {n} гравців',
    world_quiet: '<i>Зараз у світі тихо — саме час зайти першим!</i>',
    srv_err: '⚠️ Не вдалося отримати статус сервера',
    top_hdr: '🏆 <b>Таблиця лідерів Pixel Village</b>',
    by_score: '<b>За очками:</b>',
    no_records: '<i>Поки немає записів.</i>',
    pts_word: 'очок',
    fish_records: '🐟 <b>Рекорди риболовлі:</b>',
    top_err: '⚠️ Помилка завантаження рейтингу',
    mkt_hdr: '🛒 <b>Ринок Pixel Village</b>',
    mkt_empty: '<i>На ринку зараз порожньо.</i>',
    mkt_more: '<i>...та ще {n} лотів у грі</i>',
    mkt_from: 'від',
    mkt_err: '⚠️ Помилка завантаження ринку',
    store_hdr: '💎 <b>Магазин Pixel Village</b>',
    store_soon: 'Пакети скоро з’являться!',
    store_link: 'Купити можна на сайті',
    store_err: '⚠️ Помилка завантаження магазину',
    ver_hdr: '📰 <b>Актуальна версія гри: v{v}</b>',
    download: '⬇️ Завантажити',
    ver_err: '⚠️ Помилка перевірки версії',
    player_usage: 'Вкажіть нікнейм гравця: <code>/player Нікнейм</code>',
    player_profile: '👤 <b>Профіль {u}</b>',
    role: '🎖️ Роль',
    score: '⭐ Очки',
    gold: '🪙 Золото',
    houses: '🏠 Будинків',
    fish_caught: '🐟 Впіймано риби',
    record: 'рекорд',
    streak: '🔥 Щоденний стрік',
    days_short: 'дн.',
    player_not_found: '❌ Гравця <b>{u}</b> не знайдено.',
    tip_hdr: '💡 <b>Порада Pixel Village</b>',
    fish_wait: '⏳ Зачекай ще <b>{s} сек</b> перед наступним закидом вудки!',
    fish_caught_msg: '{e} <b>{n}</b> витягнув(ла): <b>{f}</b> (<b>{w} кг</b>, +{p} очок)!',
    fish_new_rec: '\n🎉 <b>Новий особистий рекорд!</b>',
    fish_stats: '📊 Усього улову: <b>{c}</b> | Очки: <b>{p}</b> | Рекорд: <b>{b} кг</b>',
    fishtop_hdr: '🎣 <b>Топ рибалок Telegram-бота</b>',
    fishtop_empty: '<i>Ще ніхто не рибалив! Натисни /fish</i>',
    event_started: '🎉 <b>У Pixel Village розпочався івент!</b>',
    fisher_default: 'Рибалка',
  },
  ru: {
    btn_online: '🟢 Онлайн',
    btn_top: '🏆 Топ игроков',
    btn_market: '🛒 Рынок',
    btn_store: '💎 Магазин',
    btn_fish: '🎣 Рыбалка',
    btn_tip: '💡 Совет дня',
    btn_updates: '📰 Версия игры',
    btn_site: '🌐 Сайт игры',
    btn_lang: '🌐 Язык',
    btn_me: '👤 Мой профиль',
    btn_ticket: '📩 Поддержка',
    link_usage: 'Привяжите игровой аккаунт: <code>/link Никнейм</code>',
    link_ok: '🔗 Аккаунт привязан: <b>{u}</b>! Теперь нажмите <b>👤 Мой профиль</b> или /me.',
    me_not_linked: 'ℹ️ Вы ещё не привязали аккаунт. Используйте: <code>/link ВашНик</code>',
    ticket_usage: '📩 Написать в поддержку/админам:\n<code>/ticket Опишите проблему или вопрос</code>',
    ticket_wait: '⏳ Подождите <b>{s} сек</b> перед следующим обращением.',
    ticket_ok: '✅ Тикет отправлен разработчикам! Он уже в админке.',
    ticket_err: '⚠️ Не удалось отправить тикет',
    choose_lang: '🌐 <b>Выберите язык бота:</b>',
    lang_saved: '✅ Язык изменён на <b>Русский</b>!',
    welcome: '🏡 <b>Добро пожаловать в официальный бот Pixel Village!</b>\n\nЗдесь можно следить за онлайном, рейтингом, рынком, магазином и порыбачить прямо в Telegram 🎣\n\n<b>Команды:</b>\n/online — кто сейчас в игре и активный ивент\n/top — таблица лидеров\n/player Ник — профиль игрока\n/market — лоты на рынке\n/store — магазин золота\n/fish — мини-игра «Рыбалка»\n/fishtop — топ рыбаков в боте\n/tip — полезный совет по игре\n/updates — последняя версия клиента\n/lang — сменить язык',
    online_hdr: '🟢 <b>Сервер Pixel Village онлайн</b>',
    players_in_game: '👥 Игроков в игре',
    active_event: '🎉 Активный ивент',
    min_short: 'мин',
    now_on_srv: '<b>Сейчас на сервере:</b>',
    and_more: 'и ещё {n} игроков',
    world_quiet: '<i>Сейчас в мире тихо — самое время зайти первым!</i>',
    srv_err: '⚠️ Не удалось получить статус сервера',
    top_hdr: '🏆 <b>Таблица лидеров Pixel Village</b>',
    by_score: '<b>По очкам:</b>',
    no_records: '<i>Пока нет записей.</i>',
    pts_word: 'очков',
    fish_records: '🐟 <b>Рекорды рыбалки:</b>',
    top_err: '⚠️ Ошибка загрузки рейтинга',
    mkt_hdr: '🛒 <b>Рынок Pixel Village</b>',
    mkt_empty: '<i>На рынке сейчас пусто.</i>',
    mkt_more: '<i>...и ещё {n} лотов в игре</i>',
    mkt_from: 'от',
    mkt_err: '⚠️ Ошибка загрузки рынка',
    store_hdr: '💎 <b>Магазин Pixel Village</b>',
    store_soon: 'Пакеты скоро появятся!',
    store_link: 'Купить можно на сайте',
    store_err: '⚠️ Ошибка загрузки магазина',
    ver_hdr: '📰 <b>Актуальная версия игры: v{v}</b>',
    download: '⬇️ Скачать',
    ver_err: '⚠️ Ошибка проверки версии',
    player_usage: 'Укажите ник игрока: <code>/player Ник</code>',
    player_profile: '👤 <b>Профиль {u}</b>',
    role: '🎖️ Роль',
    score: '⭐ Очки',
    gold: '🪙 Золото',
    houses: '🏠 Домов',
    fish_caught: '🐟 Поймано рыбы',
    record: 'рекорд',
    streak: '🔥 Ежедневная серия',
    days_short: 'дн.',
    player_not_found: '❌ Игрок <b>{u}</b> не найден.',
    tip_hdr: '💡 <b>Совет Pixel Village</b>',
    fish_wait: '⏳ Подожди ещё <b>{s} сек</b> перед следующим забросом!',
    fish_caught_msg: '{e} <b>{n}</b> поймал(а): <b>{f}</b> (<b>{w} кг</b>, +{p} очков)!',
    fish_new_rec: '\n🎉 <b>Новый личный рекорд!</b>',
    fish_stats: '📊 Улов: <b>{c}</b> | Очки: <b>{p}</b> | Рекорд: <b>{b} кг</b>',
    fishtop_hdr: '🎣 <b>Топ рыбаков Telegram-бота</b>',
    fishtop_empty: '<i>Ещё никто не рыбачил! Нажми /fish</i>',
    event_started: '🎉 <b>В Pixel Village начался ивент!</b>',
    fisher_default: 'Рыбак',
  },
};

let state = {
  offset: 0,
  adminChatIds: [],
  notifyChatIds: [],
  chatLangs: {}, // chatId -> 'en' | 'uk' | 'ru'
  linkedPlayers: {}, // userId -> username
  fishStats: {},
  lastEventTitle: '',
};
const ticketCooldowns = new Map();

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
    console.error('⚠️ Failed to save config.json:', err.message);
  }
}

function getLang(chatId) {
  const l = state.chatLangs[String(chatId)];
  return TEXTS[l] ? l : 'en';
}

function t(chatId, key, vars = {}) {
  const lang = getLang(chatId);
  let str = TEXTS[lang][key] ?? TEXTS.en[key] ?? key;
  for (const [k, v] of Object.entries(vars)) {
    str = str.replaceAll(`{${k}}`, String(v));
  }
  return str;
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

function mainMenuKeyboard(chatId) {
  return {
    inline_keyboard: [
      [
        { text: t(chatId, 'btn_online'), callback_data: 'cmd:online' },
        { text: t(chatId, 'btn_top'), callback_data: 'cmd:top' },
      ],
      [
        { text: t(chatId, 'btn_market'), callback_data: 'cmd:market' },
        { text: t(chatId, 'btn_store'), callback_data: 'cmd:store' },
      ],
      [
        { text: t(chatId, 'btn_fish'), callback_data: 'cmd:fish' },
        { text: t(chatId, 'btn_tip'), callback_data: 'cmd:tip' },
      ],
      [
        { text: t(chatId, 'btn_me'), callback_data: 'cmd:me' },
        { text: t(chatId, 'btn_ticket'), callback_data: 'cmd:ticket' },
      ],
      [
        { text: t(chatId, 'btn_updates'), callback_data: 'cmd:updates' },
        { text: t(chatId, 'btn_lang'), callback_data: 'cmd:lang' },
      ],
      [
        { text: t(chatId, 'btn_site'), url: 'https://pixel-village.online' },
      ],
    ],
  };
}

function langKeyboard() {
  return {
    inline_keyboard: [
      [
        { text: '🇬🇧 English', callback_data: 'lang:en' },
        { text: '🇺🇦 Українська', callback_data: 'lang:uk' },
        { text: '🇷🇺 Русский', callback_data: 'lang:ru' },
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

async function handleLangMenu(chatId) {
  await sendHtml(chatId, t(chatId, 'choose_lang'), langKeyboard());
}

async function handleOnline(chatId) {
  try {
    const [playersData, eventData] = await Promise.all([
      apiGet('/api/players'),
      apiGet('/api/event').catch(() => null),
    ]);
    const list = Array.isArray(playersData.players) ? playersData.players : [];
    const count = playersData.count ?? list.length;
    let text = `${t(chatId, 'online_hdr')}\n${t(chatId, 'players_in_game')}: <b>${count}</b>\n`;

    if (eventData && eventData.active && eventData.title) {
      const mins = Math.ceil((eventData.secs_left || 0) / 60);
      text += `${t(chatId, 'active_event')}: <b>${esc(eventData.title)}</b> (~${mins} ${t(chatId, 'min_short')})\n`;
    }

    if (list.length > 0) {
      text += `\n${t(chatId, 'now_on_srv')}\n`;
      for (const p of list.slice(0, 20)) {
        text += `• <b>${esc(p.name)}</b> — ⭐ ${p.score || 0}\n`;
      }
      if (list.length > 20) {
        text += `<i>...${t(chatId, 'and_more', { n: list.length - 20 })}</i>\n`;
      }
    } else {
      text += `\n${t(chatId, 'world_quiet')}`;
    }
    await sendHtml(chatId, text, mainMenuKeyboard(chatId));
  } catch (e) {
    await sendHtml(chatId, `${t(chatId, 'srv_err')}: ${esc(e.message)}`);
  }
}

async function handleTop(chatId) {
  try {
    const data = await apiGet('/api/leaderboard');
    const byScore = Array.isArray(data.by_score) ? data.by_score.slice(0, 10) : [];
    const byFish = Array.isArray(data.by_fish) ? data.by_fish.slice(0, 5) : [];

    let text = `${t(chatId, 'top_hdr')}\n\n${t(chatId, 'by_score')}\n`;
    if (!byScore.length) {
      text += `${t(chatId, 'no_records')}\n`;
    } else {
      byScore.forEach((p, idx) => {
        const medal = idx === 0 ? '🥇' : idx === 1 ? '🥈' : idx === 2 ? '🥉' : `${idx + 1}.`;
        text += `${medal} <b>${esc(p.username)}</b> — ${p.score} ${t(chatId, 'pts_word')} (🏠 ${p.houses || 0})\n`;
      });
    }

    if (byFish.length) {
      text += `\n${t(chatId, 'fish_records')}\n`;
      byFish.forEach((p, idx) => {
        text += `${idx + 1}. <b>${esc(p.username)}</b> — ${Number(p.big_fish || 0).toFixed(2)} kg\n`;
      });
    }
    await sendHtml(chatId, text, mainMenuKeyboard(chatId));
  } catch (e) {
    await sendHtml(chatId, `${t(chatId, 'top_err')}: ${esc(e.message)}`);
  }
}

async function handleMarket(chatId) {
  try {
    const data = await apiGet('/api/market');
    const offers = Array.isArray(data.offers) ? data.offers : [];
    const names = ITEM_NAMES[getLang(chatId)] || ITEM_NAMES.en;
    let text = `${t(chatId, 'mkt_hdr')}\n\n`;
    if (!offers.length) {
      text += t(chatId, 'mkt_empty');
    } else {
      for (const o of offers.slice(0, 15)) {
        const itemName = names[o.item] || `Item #${o.item}`;
        text += `• <b>${esc(itemName)}</b> ×${o.qty} — 🪙 <b>${o.price}</b> (${t(chatId, 'mkt_from')} ${esc(o.seller_name)})\n`;
      }
      if (offers.length > 15) {
        text += `\n${t(chatId, 'mkt_more', { n: offers.length - 15 })}`;
      }
    }
    await sendHtml(chatId, text, mainMenuKeyboard(chatId));
  } catch (e) {
    await sendHtml(chatId, `${t(chatId, 'mkt_err')}: ${esc(e.message)}`);
  }
}

async function handleStore(chatId) {
  try {
    const data = await apiGet('/api/store/packages');
    const pkgs = Array.isArray(data.packages) ? data.packages : [];
    let text = `${t(chatId, 'store_hdr')}\n\n`;
    if (!pkgs.length) {
      text += t(chatId, 'store_soon');
    } else {
      for (const p of pkgs) {
        text += `• <b>${esc(p.name)}</b> (+${p.gold || 0} 🪙) — <b>${Number(p.price || 0).toFixed(2)} ${esc(p.currency || 'USD')}</b>\n`;
      }
    }
    text += `\n${t(chatId, 'store_link')}: <a href="https://pixel-village.online/#store">pixel-village.online/#store</a>`;
    await sendHtml(chatId, text, mainMenuKeyboard(chatId));
  } catch (e) {
    await sendHtml(chatId, `${t(chatId, 'store_err')}: ${esc(e.message)}`);
  }
}

async function handleUpdates(chatId) {
  try {
    const data = await apiGet('/api/version');
    let text = `${t(chatId, 'ver_hdr', { v: esc(data.version || '?') })}\n`;
    if (data.title) text += `\n<b>${esc(data.title)}</b>\n`;
    if (data.description) text += `${esc(data.description)}\n`;
    text += `\n${t(chatId, 'download')}: <a href="https://pixel-village.online/#download">pixel-village.online/#download</a>`;
    await sendHtml(chatId, text, mainMenuKeyboard(chatId));
  } catch (e) {
    await sendHtml(chatId, `${t(chatId, 'ver_err')}: ${esc(e.message)}`);
  }
}

async function handlePlayer(chatId, username) {
  const clean = (username || '').trim();
  if (!clean) {
    await sendHtml(chatId, t(chatId, 'player_usage'));
    return;
  }
  try {
    const p = await apiGet(`/api/player/${encodeURIComponent(clean)}`);
    let text = `${t(chatId, 'player_profile', { u: esc(p.username) })}\n`;
    text += `${t(chatId, 'role')}: <b>${esc(p.role || 'player')}</b>\n`;
    text += `${t(chatId, 'score')}: <b>${p.score || 0}</b>\n`;
    text += `${t(chatId, 'gold')}: <b>${p.gold || 0}</b>\n`;
    text += `${t(chatId, 'houses')}: <b>${p.houses || 0}</b>\n`;
    text += `${t(chatId, 'fish_caught')}: <b>${p.fish || 0}</b> (${t(chatId, 'record')}: <b>${Number(p.big_fish || 0).toFixed(2)} kg</b>)\n`;
    text += `${t(chatId, 'streak')}: <b>${p.daily_streak || 0} ${t(chatId, 'days_short')}</b>`;
    await sendHtml(chatId, text, mainMenuKeyboard(chatId));
  } catch {
    await sendHtml(chatId, t(chatId, 'player_not_found', { u: esc(clean) }));
  }
}

async function handleTip(chatId) {
  const pool = TIPS[getLang(chatId)] || TIPS.en;
  const tip = pool[Math.floor(Math.random() * pool.length)];
  await sendHtml(chatId, `${t(chatId, 'tip_hdr')}\n\n${esc(tip)}`, mainMenuKeyboard(chatId));
}

async function handleFishMiniGame(chatId, from) {
  const lang = getLang(chatId);
  const uid = String(from?.id || chatId);
  const displayName = from?.username ? `@${from.username}` : (from?.first_name || t(chatId, 'fisher_default'));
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
    await sendHtml(chatId, t(chatId, 'fish_wait', { s: waitSec }));
    return;
  }

  const pick = FISH_POOL[Math.floor(Math.random() * FISH_POOL.length)];
  const fishName = pick.name[lang] || pick.name.en;
  const weight = Number((pick.minW + Math.random() * (pick.maxW - pick.minW)).toFixed(2));
  prev.lastFishAt = now;
  prev.catches += 1;
  prev.points += pick.pts;

  let recordText = '';
  if (weight > prev.bestWeight) {
    prev.bestWeight = weight;
    prev.bestFish = fishName;
    recordText = t(chatId, 'fish_new_rec');
  }
  state.fishStats[uid] = prev;
  saveState();

  const msg = t(chatId, 'fish_caught_msg', {
    e: pick.emoji,
    n: esc(displayName),
    f: esc(fishName),
    w: weight,
    p: pick.pts,
  }) + recordText + '\n' + t(chatId, 'fish_stats', {
    c: prev.catches,
    p: prev.points,
    b: prev.bestWeight.toFixed(2),
  });
  await sendHtml(chatId, msg, mainMenuKeyboard(chatId));
}

async function handleFishTop(chatId) {
  const entries = Object.values(state.fishStats).sort((a, b) => b.points - a.points).slice(0, 10);
  let text = `${t(chatId, 'fishtop_hdr')}\n\n`;
  if (!entries.length) {
    text += t(chatId, 'fishtop_empty');
  } else {
    entries.forEach((e, i) => {
      text += `${i + 1}. <b>${esc(e.name)}</b> — ${e.points} ${t(chatId, 'pts_word')} (${t(chatId, 'record')} ${Number(e.bestWeight || 0).toFixed(2)} kg)\n`;
    });
  }
  await sendHtml(chatId, text, mainMenuKeyboard(chatId));
}

function isAdminUser(fromId) {
  return state.adminChatIds.includes(String(fromId));
}

async function handleAuth(chatId, fromId, keyArg) {
  if (!ADMIN_KEY) {
    await sendHtml(chatId, '⚠️ ADMIN_KEY is not configured on the server.');
    return;
  }
  if ((keyArg || '').trim() === ADMIN_KEY) {
    const uid = String(fromId);
    if (!state.adminChatIds.includes(uid)) {
      state.adminChatIds.push(uid);
      saveState();
    }
    await sendHtml(chatId, '🔓 Admin access enabled! Commands: <code>/say</code>, <code>/revenue</code>, <code>/setchat</code>.');
  } else {
    await sendHtml(chatId, '❌ Invalid admin key.');
  }
}

async function handleRevenue(chatId, fromId) {
  if (!isAdminUser(fromId)) {
    await sendHtml(chatId, '🔒 Admin only. Authorize via <code>/auth KEY</code>.');
    return;
  }
  try {
    const r = await apiGet('/api/admin/revenue?limit=10', true);
    const totalMoney = (r.revenue_by_currency || []).map((c) => `${Number(c.total).toFixed(2)} ${c.currency}`).join(' + ') || '0.00 USD';
    const todayMoney = (r.today_revenue_by_currency || []).map((c) => `${Number(c.total).toFixed(2)} ${c.currency}`).join(' + ') || '0.00 USD';
    let text = `💰 <b>Tebex Store Revenue</b>\n\n`;
    text += `• Total: <b>${esc(totalMoney)}</b> (${r.total_orders || 0} orders)\n`;
    text += `• Today: <b>${esc(todayMoney)}</b> (${r.today_orders || 0} orders)\n`;
    text += `• Gold granted: <b>${r.total_gold || 0} 🪙</b>\n`;
    if (Array.isArray(r.orders) && r.orders.length) {
      text += `\n<b>Recent orders:</b>\n`;
      for (const o of r.orders.slice(0, 5)) {
        text += `• <b>${esc(o.username)}</b> — ${esc(o.package_name || 'Gold')} (${esc(o.amount)} ${esc(o.currency)})\n`;
      }
    }
    await sendHtml(chatId, text);
  } catch (e) {
    await sendHtml(chatId, `⚠️ Error: ${esc(e.message)}`);
  }
}

async function handleSay(chatId, fromId, msg) {
  if (!isAdminUser(fromId)) {
    await sendHtml(chatId, '🔒 Admin only. Authorize via <code>/auth KEY</code>.');
    return;
  }
  const clean = (msg || '').trim();
  if (!clean) {
    await sendHtml(chatId, 'Usage: <code>/say Announcement text</code>');
    return;
  }
  try {
    await apiPost('/api/admin/broadcast', { message: clean }, true);
    await sendHtml(chatId, `📢 Broadcast sent: <i>${esc(clean)}</i>`);
  } catch (e) {
    await sendHtml(chatId, `⚠️ Error: ${esc(e.message)}`);
  }
}

async function handleSetChat(chatId, fromId) {
  if (!isAdminUser(fromId)) {
    await sendHtml(chatId, '🔒 Admin only.');
    return;
  }
  const cid = String(chatId);
  if (state.notifyChatIds.includes(cid)) {
    state.notifyChatIds = state.notifyChatIds.filter((x) => x !== cid);
    saveState();
    await sendHtml(chatId, '🔕 Event notifications disabled for this chat.');
  } else {
    state.notifyChatIds.push(cid);
    saveState();
    await sendHtml(chatId, '🔔 This chat will now receive Pixel Village world event alerts!');
  }
}

async function handleLink(chatId, fromId, username) {
  const clean = (username || '').trim();
  if (!clean) {
    await sendHtml(chatId, t(chatId, 'link_usage'));
    return;
  }
  try {
    const p = await apiGet(`/api/player/${encodeURIComponent(clean)}`);
    state.linkedPlayers[String(fromId)] = p.username;
    saveState();
    await sendHtml(chatId, t(chatId, 'link_ok', { u: esc(p.username) }), mainMenuKeyboard(chatId));
  } catch {
    await sendHtml(chatId, t(chatId, 'player_not_found', { u: esc(clean) }));
  }
}

async function handleMe(chatId, fromId) {
  const linked = state.linkedPlayers[String(fromId)];
  if (!linked) {
    await sendHtml(chatId, t(chatId, 'me_not_linked'), mainMenuKeyboard(chatId));
    return;
  }
  await handlePlayer(chatId, linked);
}

async function handleTicket(chatId, from, msg) {
  const clean = (msg || '').trim();
  if (!clean) {
    await sendHtml(chatId, t(chatId, 'ticket_usage'));
    return;
  }
  const uid = String(from?.id || chatId);
  const now = Date.now();
  const prev = ticketCooldowns.get(uid) || 0;
  const waitSec = Math.ceil((prev + 120_000 - now) / 1000);
  if (waitSec > 0) {
    await sendHtml(chatId, t(chatId, 'ticket_wait', { s: waitSec }));
    return;
  }
  const player = state.linkedPlayers[uid] || (from?.username ? `@${from.username}` : (from?.first_name || 'TelegramUser'));
  try {
    await apiPost('/api/ticket/create', {
      player: String(player).slice(0, 32),
      ticket_type: 'telegram',
      subject: 'Telegram Bot Ticket',
      message: clean.slice(0, 800),
    });
    ticketCooldowns.set(uid, now);
    await sendHtml(chatId, t(chatId, 'ticket_ok'), mainMenuKeyboard(chatId));
    for (const adminId of state.adminChatIds) {
      await sendHtml(adminId, `🎫 <b>Новий тікет з Telegram</b>\n👤 Від: <b>${esc(player)}</b>\n💬 ${esc(clean)}`);
    }
  } catch (e) {
    await sendHtml(chatId, `${t(chatId, 'ticket_err')}: ${esc(e.message)}`);
  }
}

async function handleStart(chatId) {
  await sendHtml(chatId, t(chatId, 'welcome'), mainMenuKeyboard(chatId));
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
    case '/lang':
    case '/language':
      await handleLangMenu(chatId);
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
    case '/link':
      await handleLink(chatId, fromId, arg);
      break;
    case '/me':
      await handleMe(chatId, fromId);
      break;
    case '/ticket':
      await handleTicket(chatId, msg.from, arg);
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

  if (cb.data.startsWith('lang:')) {
    const code = cb.data.slice(5);
    if (TEXTS[code]) {
      state.chatLangs[String(chatId)] = code;
      saveState();
      await sendHtml(chatId, `${t(chatId, 'lang_saved')}\n\n${t(chatId, 'welcome')}`, mainMenuKeyboard(chatId));
    }
    return;
  }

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
    case 'cmd:lang':
      await handleLangMenu(chatId);
      break;
    case 'cmd:me':
      await handleMe(chatId, cb.from?.id);
      break;
    case 'cmd:ticket':
      await sendHtml(chatId, t(chatId, 'ticket_usage'));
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
        await sendHtml(cid, `${t(cid, 'event_started')}\n🔥 <b>${esc(activeTitle)}</b> (~${mins} ${t(cid, 'min_short')})`);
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
      { command: 'start', description: 'Main menu' },
      { command: 'lang', description: 'Choose language (EN / UK / RU)' },
      { command: 'online', description: 'Online players & active event' },
      { command: 'top', description: 'Leaderboard' },
      { command: 'player', description: 'Player profile (/player Name)' },
      { command: 'link', description: 'Link game account (/link Name)' },
      { command: 'me', description: 'My linked profile' },
      { command: 'ticket', description: 'Send support ticket (/ticket text)' },
      { command: 'market', description: 'Market listings' },
      { command: 'store', description: 'Gold store' },
      { command: 'fish', description: 'Fishing minigame' },
      { command: 'fishtop', description: 'Bot fishing leaderboard' },
      { command: 'tip', description: 'Game tip' },
      { command: 'updates', description: 'Latest game version' },
    ],
  });

  console.log('🤖 Pixel Village Telegram Bot started!');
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
