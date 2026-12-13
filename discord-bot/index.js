const fs = require('fs');
const path = require('path');
const {
  Client,
  GatewayIntentBits,
  SlashCommandBuilder,
  EmbedBuilder,
  ActivityType,
  PermissionFlagsBits,
  ActionRowBuilder,
  ButtonBuilder,
  ButtonStyle,
} = require('discord.js');

const TOKEN = process.env.DISCORD_BOT_TOKEN;
const API_URL = (process.env.GAME_API_URL || 'https://api.pixel-village.online').replace(/\/+$/, '');
const ADMIN_KEY = process.env.ADMIN_KEY || '';
const DATA_DIR = '/app/data';
const CONFIG_PATH = path.join(DATA_DIR, 'config.json');

if (!TOKEN) {
  console.error('❌ DISCORD_BOT_TOKEN не задано в змінних середовища!');
  process.exit(1);
}

let botConfig = {
  chatChannelId: '',
  reportsChannelId: '',
  newsChannelId: '',
  lastAnnouncedVersion: '',
  roles: {
    news: '',
    events: '',
    market: '',
  },
};
try {
  if (fs.existsSync(CONFIG_PATH)) {
    const loaded = JSON.parse(fs.readFileSync(CONFIG_PATH, 'utf8'));
    botConfig = {
      ...botConfig,
      ...loaded,
      roles: { ...botConfig.roles, ...(loaded.roles || {}) },
    };
  }
} catch {}

function saveConfig() {
  try {
    fs.mkdirSync(DATA_DIR, { recursive: true });
    fs.writeFileSync(CONFIG_PATH, JSON.stringify(botConfig, null, 2));
  } catch (err) {
    console.error('⚠️ Не вдалося зберегти config.json:', err.message);
  }
}

const client = new Client({
  intents: [
    GatewayIntentBits.Guilds,
    GatewayIntentBits.GuildMessages,
    GatewayIntentBits.MessageContent,
  ],
});

const ROLE_TAGS = {
  owner: '[OWNER]',
  developer: '[DEV]',
  dev: '[DEV]',
  admin: '[ADMIN]',
  moderator: '[MOD]',
  discord: '[DC]',
};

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
];

async function apiGet(reqPath, auth = false) {
  const headers = {};
  if (auth && ADMIN_KEY) {
    headers['Authorization'] = `Bearer ${ADMIN_KEY}`;
  }
  const res = await fetch(`${API_URL}${reqPath}`, { headers });
  if (!res.ok) {
    const text = await res.text().catch(() => '');
    throw new Error(`HTTP ${res.status}: ${text || res.statusText}`);
  }
  return res.json();
}

async function apiPost(reqPath, body, auth = true) {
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
    throw new Error(data.error || data.message || `HTTP ${res.status}`);
  }
  return data;
}

const commands = [
  new SlashCommandBuilder()
    .setName('status')
    .setDescription('Показати статус сервера Pixel Village, онлайн та версію гри'),
  new SlashCommandBuilder()
    .setName('online')
    .setDescription('Список гравців, які зараз знаходяться у грі'),
  new SlashCommandBuilder()
    .setName('top')
    .setDescription('Таблиця лідерів Pixel Village (Топ-10)')
    .addStringOption(opt =>
      opt
        .setName('category')
        .setDescription('Категорія рейтингу')
        .setRequired(false)
        .addChoices(
          { name: '🏆 Очки', value: 'score' },
          { name: '🪙 Золото', value: 'gold' },
          { name: '🐟 Рибалка', value: 'big_fish' },
          { name: '🏠 Будинки', value: 'houses' }
        )
    ),
  new SlashCommandBuilder()
    .setName('player')
    .setDescription('Публічний профіль гравця Pixel Village')
    .addStringOption(opt => opt.setName('name').setDescription('Нікнейм гравця').setRequired(true)),
  new SlashCommandBuilder()
    .setName('market')
    .setDescription('Актуальні пропозиції на ігровому ринку'),
  new SlashCommandBuilder()
    .setName('link')
    .setDescription('Привʼязати Discord до ігрового акаунта за кодом з кабінету')
    .addStringOption(opt => opt.setName('code').setDescription('Код із кабінету').setRequired(true)),
  new SlashCommandBuilder()
    .setName('updates')
    .setDescription('Остання версія та новини оновлень Pixel Village'),
  new SlashCommandBuilder()
    .setName('download')
    .setDescription('Посилання на завантаження Pixel Village для всіх платформ'),
  new SlashCommandBuilder()
    .setName('store')
    .setDescription('Магазин золота Pixel Village (Tebex) та актуальні пакети'),
  new SlashCommandBuilder()
    .setName('setup-chat')
    .setDescription('Призначити цей канал мостом для ігрового чату (Гра ↔ Discord)')
    .setDefaultMemberPermissions(PermissionFlagsBits.ManageGuild),
  new SlashCommandBuilder()
    .setName('setup-reports')
    .setDescription('Призначити цей канал для сповіщень про скарги, тікети та рекорди')
    .setDefaultMemberPermissions(PermissionFlagsBits.ManageGuild),
  new SlashCommandBuilder()
    .setName('setup-news')
    .setDescription('Призначити цей канал для авто-анонсів оновлень та івентів (з пінгом ролей)')
    .setDefaultMemberPermissions(PermissionFlagsBits.ManageGuild),
  new SlashCommandBuilder()
    .setName('setup-roles')
    .setDescription('Опублікувати панель вибору ролей кнопками (Новини, Івенти, Ринок)')
    .setDefaultMemberPermissions(PermissionFlagsBits.ManageGuild),
  new SlashCommandBuilder()
    .setName('say')
    .setDescription('Надіслати оголошення у гру (для адміністраторів)')
    .setDefaultMemberPermissions(PermissionFlagsBits.ManageMessages)
    .addStringOption(opt =>
      opt.setName('message').setDescription('Текст оголошення').setRequired(true).setMaxLength(200)
    ),
  new SlashCommandBuilder()
    .setName('mute')
    .setDescription('Видати мут гравцю в ігровому чаті (для модераторів)')
    .setDefaultMemberPermissions(PermissionFlagsBits.ManageMessages)
    .addStringOption(opt => opt.setName('player').setDescription('Нікнейм гравця').setRequired(true))
    .addIntegerOption(opt =>
      opt.setName('hours').setDescription('Тривалість у годинах (порожньо = назавжди)').setMinValue(1).setMaxValue(8760)
    )
    .addStringOption(opt => opt.setName('reason').setDescription('Причина муту').setMaxLength(150)),
  new SlashCommandBuilder()
    .setName('unmute')
    .setDescription('Зняти мут з гравця (для модераторів)')
    .setDefaultMemberPermissions(PermissionFlagsBits.ManageMessages)
    .addStringOption(opt => opt.setName('player').setDescription('Нікнейм гравця').setRequired(true)),
  new SlashCommandBuilder()
    .setName('ban')
    .setDescription('Забанити гравця на сервері (для модераторів)')
    .setDefaultMemberPermissions(PermissionFlagsBits.BanMembers)
    .addStringOption(opt => opt.setName('player').setDescription('Нікнейм гравця').setRequired(true))
    .addIntegerOption(opt =>
      opt.setName('hours').setDescription('Тривалість у годинах (порожньо = назавжди)').setMinValue(1).setMaxValue(8760)
    )
    .addStringOption(opt => opt.setName('reason').setDescription('Причина бану').setMaxLength(150)),
  new SlashCommandBuilder()
    .setName('unban')
    .setDescription('Розбанити гравця (для модераторів)')
    .setDefaultMemberPermissions(PermissionFlagsBits.BanMembers)
    .addStringOption(opt => opt.setName('player').setDescription('Нікнейм гравця').setRequired(true)),
  new SlashCommandBuilder()
    .setName('kick')
    .setDescription('Кікнути гравця з сервера (для модераторів)')
    .setDefaultMemberPermissions(PermissionFlagsBits.KickMembers)
    .addStringOption(opt => opt.setName('player').setDescription('Нікнейм гравця').setRequired(true))
    .addStringOption(opt => opt.setName('reason').setDescription('Причина кіку').setMaxLength(150)),
  new SlashCommandBuilder()
    .setName('tickets')
    .setDescription('Переглянути останні відкриті звернення та скарги (для модераторів)')
    .setDefaultMemberPermissions(PermissionFlagsBits.ManageMessages),
  new SlashCommandBuilder()
    .setName('ticket-reply')
    .setDescription('Відповісти на тікет і оновити його статус (для модераторів)')
    .setDefaultMemberPermissions(PermissionFlagsBits.ManageMessages)
    .addIntegerOption(opt => opt.setName('id').setDescription('ID тікета').setRequired(true))
    .addStringOption(opt => opt.setName('reply').setDescription('Відповідь модератора').setRequired(true).setMaxLength(500))
    .addStringOption(opt =>
      opt
        .setName('status')
        .setDescription('Новий статус')
        .addChoices(
          { name: 'Закрито (resolved)', value: 'resolved' },
          { name: 'В роботі (in_progress)', value: 'in_progress' }
        )
    ),
  new SlashCommandBuilder()
    .setName('promo-create')
    .setDescription('Створити промокод (для адміністраторів)')
    .setDefaultMemberPermissions(PermissionFlagsBits.Administrator)
    .addStringOption(opt => opt.setName('code').setDescription('Код промокоду (напр. SUMMER2026)').setRequired(true))
    .addStringOption(opt => opt.setName('reward').setDescription('Нагорода (напр. 100 золота або 50g)').setRequired(true))
    .addIntegerOption(opt => opt.setName('limit').setDescription('Макс. використань (за замовчуванням 50)').setMinValue(1).setMaxValue(10000)),
  new SlashCommandBuilder()
    .setName('event')
    .setDescription('Запустити або зупинити серверний івент у грі (для адміністраторів)')
    .setDefaultMemberPermissions(PermissionFlagsBits.Administrator)
    .addSubcommand(sub =>
      sub
        .setName('start')
        .setDescription('Запустити івент')
        .addStringOption(opt =>
          opt
            .setName('kind')
            .setDescription('Тип івенту')
            .setRequired(true)
            .addChoices(
              { name: '🪙 Золота лихоманка (×2 ресурси/золото)', value: 'gold_rush' },
              { name: '🎣 Фестиваль рибалки (×2 кльов)', value: 'fishing_fest' },
              { name: '🌑 Кривавий місяць (×2 полювання)', value: 'blood_moon' },
              { name: '☄️ Зоряний дощ (відновити ресурси)', value: 'meteor_shower' }
            )
        )
        .addIntegerOption(opt => opt.setName('minutes').setDescription('Тривалість у хвилинах (1-120)').setMinValue(1).setMaxValue(120))
    )
    .addSubcommand(sub => sub.setName('stop').setDescription('Зупинити активний івент')),
].map(c => c.toJSON());

async function updatePresence() {
  try {
    const data = await apiGet('/api/players');
    const count = Number(data.count || 0);
    client.user?.setPresence({
      status: 'online',
      activities: [{ name: `Pixel Village • Онлайн: ${count}`, type: ActivityType.Playing }],
    });
  } catch {
    client.user?.setPresence({
      status: 'idle',
      activities: [{ name: 'Pixel Village • Перевірка сервера...', type: ActivityType.Watching }],
    });
  }
}

async function pollServerEvents() {
  if (!ADMIN_KEY) return;
  try {
    const data = await apiGet('/api/bot/events', true);
    const events = data.events || [];
    for (const ev of events) {
      if (ev.type === 'Chat' && botConfig.chatChannelId) {
        const ch = await client.channels.fetch(botConfig.chatChannelId).catch(() => null);
        if (ch && ch.isTextBased()) {
          const tag = ROLE_TAGS[ev.role] ? `\`${ROLE_TAGS[ev.role]}\` ` : '';
          await ch.send(`${tag}**${ev.sender}:** ${ev.text}`).catch(() => {});
        }
      } else if (ev.type === 'Report' && botConfig.reportsChannelId) {
        const ch = await client.channels.fetch(botConfig.reportsChannelId).catch(() => null);
        if (ch && ch.isTextBased()) {
          const embed = new EmbedBuilder()
            .setColor(0xef4444)
            .setTitle('⚠️ Нова скарга з гри')
            .addFields(
              { name: 'Від кого', value: ev.reporter || '?', inline: true },
              { name: 'На кого', value: ev.target || '?', inline: true },
              { name: 'Причина', value: ev.reason || '-' }
            )
            .setTimestamp();
          await ch.send({ embeds: [embed] }).catch(() => {});
        }
      } else if (ev.type === 'Ticket' && botConfig.reportsChannelId) {
        const ch = await client.channels.fetch(botConfig.reportsChannelId).catch(() => null);
        if (ch && ch.isTextBased()) {
          const embed = new EmbedBuilder()
            .setColor(0xf59e0b)
            .setTitle('📩 Нове звернення (Тікет)')
            .addFields(
              { name: 'Гравець', value: ev.player || '?', inline: true },
              { name: 'Тип', value: ev.ticket_type || 'тікет', inline: true },
              { name: 'Тема', value: ev.subject || '-' }
            )
            .setTimestamp();
          await ch.send({ embeds: [embed] }).catch(() => {});
        }
      } else if (ev.type === 'RecordFish') {
        const targetId = botConfig.reportsChannelId || botConfig.chatChannelId;
        if (targetId) {
          const ch = await client.channels.fetch(targetId).catch(() => null);
          if (ch && ch.isTextBased()) {
            await ch.send(`🎣 **Новий рекорд рибалки!** Гравець **${ev.player}** спіймав гіганта вагою **${Number(ev.weight).toFixed(2)} кг**!`).catch(() => {});
          }
        }
      } else if (ev.type === 'SaleDm' && ev.discord_id) {
        const user = await client.users.fetch(ev.discord_id).catch(() => null);
        if (user) {
          const itemName = ITEM_NAMES[ev.item] || `Предмет #${ev.item}`;
          await user.send(`🪙 Твій лот на ринку (**${itemName} ×${ev.qty}**) купили за **${ev.gold} золота**!`).catch(() => {});
        }
      } else if (ev.type === 'Event') {
        const newsId = botConfig.newsChannelId;
        const chatId = botConfig.chatChannelId || botConfig.reportsChannelId;
        const primaryId = newsId || chatId;
        if (primaryId) {
          const ch = await client.channels.fetch(primaryId).catch(() => null);
          if (ch && ch.isTextBased()) {
            const eventRole = ev.active && ch.guild ? await findSelfRole(ch.guild, 'events') : null;
            const ping = eventRole ? `<@&${eventRole.id}> ` : '';
            const msg = ev.active
              ? `${ping}🎉 **ІВЕНТ РОЗПОЧАВСЯ (${ev.minutes} хв):** ${ev.title}! Заходьте у гру!`
              : `⏹️ Івент **${ev.title}** завершено.`;
            await ch
              .send({
                content: msg,
                allowedMentions: eventRole ? { roles: [eventRole.id] } : { parse: [] },
              })
              .catch(() => {});
          }
        }
        if (newsId && chatId && newsId !== chatId && ev.active) {
          const chatCh = await client.channels.fetch(chatId).catch(() => null);
          if (chatCh && chatCh.isTextBased()) {
            await chatCh
              .send(`🎉 **ІВЕНТ РОЗПОЧАВСЯ (${ev.minutes} хв):** ${ev.title}! Заходьте у гру!`)
              .catch(() => {});
          }
        }
      }
    }
  } catch {}
}

async function syncDiscordRoles() {
  if (!ADMIN_KEY) return;
  try {
    const data = await apiGet('/api/bot/player-roles', true);
    const players = data.players || [];
    for (const guild of client.guilds.cache.values()) {
      const roleFisher = guild.roles.cache.find(r => r.name.toLowerCase() === 'рибалка');
      const roleBuilder = guild.roles.cache.find(r => r.name.toLowerCase() === 'будівельник');
      const roleTop = guild.roles.cache.find(r => r.name.toLowerCase() === 'топ-гравець');
      if (!roleFisher && !roleBuilder && !roleTop) continue;
      for (const p of players) {
        const member = await guild.members.fetch(p.discord_id).catch(() => null);
        if (!member) continue;
        if (roleFisher && p.big_fish >= 10 && !member.roles.cache.has(roleFisher.id)) {
          await member.roles.add(roleFisher).catch(() => {});
        }
        if (roleBuilder && p.houses >= 3 && !member.roles.cache.has(roleBuilder.id)) {
          await member.roles.add(roleBuilder).catch(() => {});
        }
        if (roleTop && p.score >= 1000 && !member.roles.cache.has(roleTop.id)) {
          await member.roles.add(roleTop).catch(() => {});
        }
      }
    }
  } catch {}
}

const SELF_ROLES = {
  news: { name: 'Новини', emoji: '📰', color: 0x38bdf8, style: ButtonStyle.Primary },
  events: { name: 'Івенти', emoji: '🎉', color: 0x22c55e, style: ButtonStyle.Success },
  market: { name: 'Ринок', emoji: '🛒', color: 0xf59e0b, style: ButtonStyle.Secondary },
};

async function findSelfRole(guild, key) {
  if (!guild) return null;
  const meta = SELF_ROLES[key];
  if (!meta) return null;
  const savedId = botConfig.roles?.[key];
  if (savedId) {
    const byId = guild.roles.cache.get(savedId) || (await guild.roles.fetch(savedId).catch(() => null));
    if (byId) return byId;
  }
  const byName = guild.roles.cache.find(r => r.name.toLowerCase().includes(meta.name.toLowerCase()));
  if (byName) {
    botConfig.roles[key] = byName.id;
    saveConfig();
    return byName;
  }
  return null;
}

async function ensureSelfRole(guild, key) {
  const existing = await findSelfRole(guild, key);
  if (existing) return existing;
  const meta = SELF_ROLES[key];
  if (!meta) return null;
  const created = await guild.roles.create({
    name: meta.name,
    color: meta.color,
    mentionable: false,
    reason: 'Автоматичне створення ролі панелі Pixel Village',
  });
  botConfig.roles[key] = created.id;
  saveConfig();
  return created;
}

async function checkVersionUpdates() {
  if (!botConfig.newsChannelId) return;
  try {
    const ver = await apiGet('/api/version').catch(() => null);
    if (!ver || !ver.version) return;
    if (!botConfig.lastAnnouncedVersion) {
      botConfig.lastAnnouncedVersion = ver.version;
      saveConfig();
      return;
    }
    if (ver.version === botConfig.lastAnnouncedVersion) return;

    const ch = await client.channels.fetch(botConfig.newsChannelId).catch(() => null);
    if (!ch || !ch.isTextBased()) return;

    const updates = await apiGet('/api/updates').catch(() => []);
    const latest = Array.isArray(updates) && updates.length ? updates[0] : null;
    const changes = Array.isArray(ver.changes) ? ver.changes.map(c => `• ${c}`).join('\n') : '';
    const body =
      latest && (latest.description || latest.content)
        ? `**${latest.title || `Оновлення v${ver.version}`}**\n${latest.description || latest.content}`.slice(0, 1800)
        : changes || 'Нове оновлення вже доступне на сайті!';

    const embed = new EmbedBuilder()
      .setColor(0xa855f7)
      .setTitle(`🚀 Вийшло оновлення Pixel Village v${ver.version}!`)
      .setDescription(body)
      .addFields(
        { name: '⬇️ Завантажити гру', value: 'https://pixel-village.online/#download', inline: true },
        { name: '📰 Усі новини', value: 'https://pixel-village.online/#updates', inline: true }
      )
      .setFooter({ text: 'pixel-village.online' })
      .setTimestamp();

    const newsRole = ch.guild ? await findSelfRole(ch.guild, 'news') : null;
    await ch.send({
      content: newsRole ? `<@&${newsRole.id}>` : undefined,
      embeds: [embed],
      allowedMentions: newsRole ? { roles: [newsRole.id] } : { parse: [] },
    });

    botConfig.lastAnnouncedVersion = ver.version;
    saveConfig();
  } catch (err) {
    console.error('⚠️ Помилка перевірки оновлень:', err.message);
  }
}

client.once('ready', async () => {
  console.log(`✅ Бот запущений як ${client.user.tag}`);
  try {
    await client.application.commands.set([]).catch(() => {});
    for (const guild of client.guilds.cache.values()) {
      await guild.commands.set(commands);
    }
    console.log(`✅ Slash-команди зареєстровано миттєво для всіх серверів (${commands.length} шт.)`);
  } catch (err) {
    console.error('⚠️ Помилка реєстрації команд:', err);
  }
  await updatePresence();
  setInterval(updatePresence, 45_000);
  setInterval(pollServerEvents, 2_500);
  setInterval(syncDiscordRoles, 300_000);
  setTimeout(checkVersionUpdates, 10_000);
  setInterval(checkVersionUpdates, 300_000);
});

client.on('guildCreate', async guild => {
  await guild.commands.set(commands).catch(() => {});
});

client.on('messageCreate', async message => {
  if (message.author.bot || !message.guild) return;
  if (!botConfig.chatChannelId || message.channel.id !== botConfig.chatChannelId) return;
  if (!ADMIN_KEY) return;
  const text = (message.cleanContent || '').trim();
  if (!text) return;
  const sender = message.member?.displayName || message.author.username;
  await apiPost('/api/bot/chat', { sender, text }, true).catch(() => {});
});

function requireStaffKey(interaction) {
  if (!ADMIN_KEY) {
    interaction.reply({
      content: '❌ На боті не налаштовано `ADMIN_KEY` для модераторських команд.',
      ephemeral: true,
    });
    return true;
  }
  return false;
}

client.on('interactionCreate', async interaction => {
  if (interaction.isButton() && interaction.customId.startsWith('role_toggle:')) {
    const key = interaction.customId.split(':')[1];
    if (!SELF_ROLES[key] || !interaction.guild) return;
    try {
      const role = await ensureSelfRole(interaction.guild, key);
      if (!role) {
        await interaction.reply({ content: '❌ Не вдалося знайти або створити роль.', ephemeral: true });
        return;
      }
      const member = await interaction.guild.members.fetch(interaction.user.id);
      if (member.roles.cache.has(role.id)) {
        await member.roles.remove(role);
        await interaction.reply({ content: `➖ Роль **${role.name}** знято.`, ephemeral: true });
      } else {
        await member.roles.add(role);
        await interaction.reply({ content: `✅ Тобі видано роль **${role.name}**!`, ephemeral: true });
      }
    } catch (err) {
      const msg =
        err?.code === 50013
          ? '❌ Бот не має прав видавати цю роль. Перевірте право **Manage Roles** і підніміть роль бота вище за цільові ролі в налаштуваннях сервера.'
          : `⚠️ Помилка видачі ролі: ${err.message}`;
      await interaction.reply({ content: msg, ephemeral: true }).catch(() => {});
    }
    return;
  }

  if (!interaction.isChatInputCommand()) return;

  try {
    const { commandName } = interaction;

    if (commandName === 'status') {
      await interaction.deferReply();
      const [players, ver] = await Promise.all([
        apiGet('/api/players'),
        apiGet('/api/version').catch(() => ({ version: '?' })),
      ]);
      const names = (players.players || []).map(p => p.name).filter(Boolean);
      const embed = new EmbedBuilder()
        .setColor(0x58b85f)
        .setTitle('🏡 Статус сервера Pixel Village')
        .addFields(
          { name: '🟢 Стан', value: 'Онлайн', inline: true },
          { name: '👥 Гравців у грі', value: `${players.count ?? 0}`, inline: true },
          { name: '📦 Версія', value: `v${ver.version || '?'}`, inline: true },
          {
            name: '🎮 Зараз у грі',
            value: names.length ? names.slice(0, 25).join(', ') : 'Поки що нікого немає',
          }
        )
        .setFooter({ text: 'pixel-village.online' })
        .setTimestamp();
      await interaction.editReply({ embeds: [embed] });
    } else if (commandName === 'online') {
      await interaction.deferReply();
      const data = await apiGet('/api/players');
      const list = (data.players || []).map((p, i) => `${i + 1}. **${p.name || 'Гравець'}**`);
      const embed = new EmbedBuilder()
        .setColor(0x38bdf8)
        .setTitle(`👥 Онлайн у Pixel Village (${data.count ?? 0})`)
        .setDescription(list.length ? list.slice(0, 30).join('\n') : 'Зараз на сервері немає гравців.')
        .setTimestamp();
      await interaction.editReply({ embeds: [embed] });
    } else if (commandName === 'top') {
      await interaction.deferReply();
      const cat = interaction.options.getString('category') || 'score';
      const data = await apiGet('/api/leaderboard');
      const rows = data[cat] || [];
      const titles = {
        score: '🏆 Топ-10 за очками',
        gold: '🪙 Топ-10 за золотом',
        big_fish: '🐟 Топ-10 рибалок',
        houses: '🏠 Топ-10 будівельників',
      };
      const lines = rows.map((r, i) => {
        const medal = i === 0 ? '🥇' : i === 1 ? '🥈' : i === 2 ? '🥉' : `**${i + 1}.**`;
        const tag = ROLE_TAGS[r.role] ? `\`${ROLE_TAGS[r.role]}\` ` : '';
        const val =
          cat === 'big_fish'
            ? `${Number(r.big_fish || 0).toFixed(2)} кг`
            : cat === 'gold'
              ? `🪙 ${r.gold}`
              : cat === 'houses'
                ? `🏠 ${r.houses}`
                : `⭐ ${r.score}`;
        return `${medal} ${tag}**${r.username}** — ${val}`;
      });
      const embed = new EmbedBuilder()
        .setColor(0xfbbf24)
        .setTitle(titles[cat] || '🏆 Таблиця лідерів')
        .setDescription(lines.length ? lines.join('\n') : 'Поки що немає даних.')
        .setFooter({ text: 'Повна таблиця також на сайті pixel-village.online' })
        .setTimestamp();
      await interaction.editReply({ embeds: [embed] });
    } else if (commandName === 'player') {
      await interaction.deferReply();
      const target = interaction.options.getString('name', true);
      const data = await apiGet(`/api/player/${encodeURIComponent(target)}`);
      const p = data.player;
      const tag = ROLE_TAGS[p.role] ? `${ROLE_TAGS[p.role]} ` : '';
      const embed = new EmbedBuilder()
        .setColor(data.online ? 0x22c55e : 0x64748b)
        .setTitle(`${tag}${p.username} (${data.online ? '🟢 Онлайн' : '⚪ Офлайн'})`)
        .addFields(
          { name: '⭐ Очки', value: `${p.score}`, inline: true },
          { name: '🪙 Золото', value: `${p.gold}`, inline: true },
          { name: '🏠 Будинки', value: `${p.houses}`, inline: true },
          { name: '🐟 Рекорд риби', value: `${Number(p.big_fish || 0).toFixed(2)} кг`, inline: true },
          { name: '🔥 Серія днів', value: `${p.daily_streak || 0}`, inline: true },
          { name: '💬 Discord', value: p.discord_linked ? p.discord_username || 'Привʼязано' : 'Не привʼязано', inline: true }
        )
        .setTimestamp();
      await interaction.editReply({ embeds: [embed] });
    } else if (commandName === 'market') {
      await interaction.deferReply();
      const data = await apiGet('/api/market');
      const offers = (data.offers || []).slice(0, 15);
      const lines = offers.map(
        o => `**#${o.id}** — **${ITEM_NAMES[o.item] || `#${o.item}`}** ×${o.qty} • 🪙 **${o.price}** (продавець: ${o.seller_name})`
      );
      const embed = new EmbedBuilder()
        .setColor(0xf59e0b)
        .setTitle(`🏪 Ігровий ринок (${data.count || 0} лотів)`)
        .setDescription(lines.length ? lines.join('\n') : 'На ринку зараз порожньо.')
        .setTimestamp();
      await interaction.editReply({ embeds: [embed] });
    } else if (commandName === 'link') {
      if (requireStaffKey(interaction)) return;
      await interaction.deferReply({ ephemeral: true });
      const code = interaction.options.getString('code', true);
      const res = await apiPost('/api/bot/link', {
        code,
        discord_id: interaction.user.id,
        discord_username: interaction.user.username,
      });
      await interaction.editReply(`✅ Акаунт **${res.username}** успішно привʼязано до твого Discord!`);
    } else if (commandName === 'setup-chat') {
      botConfig.chatChannelId = interaction.channelId;
      saveConfig();
      await interaction.reply({ content: `✅ Канал <#${interaction.channelId}> призначено як міст ігрового чату!`, ephemeral: true });
    } else if (commandName === 'setup-reports') {
      botConfig.reportsChannelId = interaction.channelId;
      saveConfig();
      await interaction.reply({ content: `✅ Канал <#${interaction.channelId}> призначено для сповіщень про скарги, тікети та рекорди!`, ephemeral: true });
    } else if (commandName === 'setup-news') {
      botConfig.newsChannelId = interaction.channelId;
      const ver = await apiGet('/api/version').catch(() => null);
      if (ver?.version && !botConfig.lastAnnouncedVersion) {
        botConfig.lastAnnouncedVersion = ver.version;
      }
      saveConfig();
      await interaction.reply({
        content: `✅ Канал <#${interaction.channelId}> призначено для авто-анонсів оновлень та івентів (з пінгом ролей **Новини** та **Івенти**)!`,
        ephemeral: true,
      });
    } else if (commandName === 'setup-roles') {
      if (!interaction.guild) {
        await interaction.reply({ content: '❌ Ця команда працює лише на сервері.', ephemeral: true });
        return;
      }
      await interaction.deferReply({ ephemeral: true });
      const createdOrLinked = [];
      for (const key of Object.keys(SELF_ROLES)) {
        const role = await ensureSelfRole(interaction.guild, key);
        if (role) createdOrLinked.push(`<@&${role.id}>`);
      }
      const row = new ActionRowBuilder().addComponents(
        Object.entries(SELF_ROLES).map(([key, meta]) =>
          new ButtonBuilder()
            .setCustomId(`role_toggle:${key}`)
            .setLabel(`${meta.emoji} ${meta.name}`)
            .setStyle(meta.style)
        )
      );
      const panelEmbed = new EmbedBuilder()
        .setColor(0x58b85f)
        .setTitle('🎭 Вибір ролей сповіщень Pixel Village')
        .setDescription(
          'Натискай кнопки нижче, щоб отримувати або прибирати ролі сповіщень:\n\n' +
            '📰 **Новини** — вихід нових версій та важливі патчі\n' +
            '🎉 **Івенти** — старт Золотої лихоманки, Зоряного дощу та інших подій\n' +
            '🛒 **Ринок** — новини торгівлі, акції та пропозиції гравців'
        )
        .setFooter({ text: 'Натисни ще раз на кнопку, щоб зняти роль' });
      await interaction.channel.send({ embeds: [panelEmbed], components: [row] });
      await interaction.editReply(
        `✅ Панель ролей опубліковано! Привʼязані ролі: ${createdOrLinked.join(', ')}.\n` +
          `⚠️ Переконайся, що в налаштуваннях Discord роль бота стоїть **вище** за ці ролі та має право **Manage Roles**.`
      );
    } else if (commandName === 'store') {
      await interaction.deferReply();
      const data = await apiGet('/api/store/packages');
      const packages = Array.isArray(data.packages) ? data.packages : [];
      const lines = packages.map(
        pkg =>
          `🪙 **${pkg.name}** (${pkg.gold} золота) — **${Number(pkg.price || 0).toFixed(2)} ${pkg.currency || 'USD'}**\n` +
          `${pkg.description ? `_${pkg.description.slice(0, 110)}_` : ''}`
      );
      const embed = new EmbedBuilder()
        .setColor(0xfbbf24)
        .setTitle('🏪 Магазин Pixel Village (Tebex)')
        .setDescription(
          lines.length
            ? lines.join('\n\n').slice(0, 3800)
            : 'Пакети тимчасово недоступні. Перегляньте магазин на сайті!'
        )
        .setFooter({ text: 'Оплата та миттєве зарахування золота на pixel-village.online' })
        .setTimestamp();
      const row = new ActionRowBuilder().addComponents(
        new ButtonBuilder()
          .setLabel('🛒 Відкрити магазин на сайті')
          .setStyle(ButtonStyle.Link)
          .setURL('https://pixel-village.online/#store')
      );
      await interaction.editReply({ embeds: [embed], components: [row] });
    } else if (commandName === 'updates') {
      await interaction.deferReply();
      const ver = await apiGet('/api/version');
      const updates = await apiGet('/api/updates').catch(() => []);
      const latest = Array.isArray(updates) && updates.length ? updates[0] : null;
      const changes = Array.isArray(ver.changes) ? ver.changes.map(c => `• ${c}`).join('\n') : '';
      const embed = new EmbedBuilder()
        .setColor(0xa855f7)
        .setTitle(`📰 Оновлення Pixel Village (v${ver.version || '?'})`)
        .setDescription(
          latest
            ? `**${latest.title || ''}** (${latest.version || ''})\n${latest.description || latest.content || ''}`.slice(0, 1800)
            : changes || 'Дивіться всі новини на сайті!'
        )
        .addFields({ name: '🌐 Детальніше', value: 'https://pixel-village.online/updates' })
        .setTimestamp();
      await interaction.editReply({ embeds: [embed] });
    } else if (commandName === 'download') {
      const embed = new EmbedBuilder()
        .setColor(0x22c55e)
        .setTitle('⬇️ Завантажити Pixel Village')
        .setDescription('Обери свою платформу на офіційному сайті та приєднуйся до нашого світу!')
        .addFields(
          { name: '🪟 Windows / 🍎 macOS / 🐧 Linux / 🤖 Android / 📱 iOS', value: 'https://pixel-village.online/#download' },
          { name: '🌐 Офіційний сайт', value: 'https://pixel-village.online' }
        );
      const row = new ActionRowBuilder().addComponents(
        new ButtonBuilder()
          .setLabel('⬇️ Завантажити на сайті')
          .setStyle(ButtonStyle.Link)
          .setURL('https://pixel-village.online/#download')
      );
      await interaction.reply({ embeds: [embed], components: [row] });
    } else if (commandName === 'say') {
      if (requireStaffKey(interaction)) return;
      await interaction.deferReply({ ephemeral: true });
      const msg = interaction.options.getString('message', true);
      await apiPost('/api/admin/broadcast', { message: msg, admin: `Discord:${interaction.user.username}` });
      await interaction.editReply(`📢 Оголошення надіслано у гру:\n> ${msg}`);
    } else if (commandName === 'mute') {
      if (requireStaffKey(interaction)) return;
      await interaction.deferReply({ ephemeral: true });
      const player = interaction.options.getString('player', true);
      const hours = interaction.options.getInteger('hours');
      const reason = interaction.options.getString('reason') || 'Порушення правил чату';
      const res = await apiPost('/api/admin/mute', { player, hours, reason, admin: `Discord:${interaction.user.username}` });
      await interaction.editReply(`🔇 ${res.message || `Гравцю ${player} видано мут`} (причина: ${reason})`);
    } else if (commandName === 'unmute') {
      if (requireStaffKey(interaction)) return;
      await interaction.deferReply({ ephemeral: true });
      const player = interaction.options.getString('player', true);
      const res = await apiPost('/api/admin/unmute', { player });
      await interaction.editReply(`🔊 ${res.message || `Мут з гравця ${player} знято`}`);
    } else if (commandName === 'ban') {
      if (requireStaffKey(interaction)) return;
      await interaction.deferReply({ ephemeral: true });
      const player = interaction.options.getString('player', true);
      const hours = interaction.options.getInteger('hours');
      const reason = interaction.options.getString('reason') || 'Порушення правил сервера';
      const res = await apiPost('/api/admin/ban', { player, hours, reason, admin: `Discord:${interaction.user.username}` });
      await interaction.editReply(`🔨 ${res.message || `Гравця ${player} забанено`} (причина: ${reason})`);
    } else if (commandName === 'unban') {
      if (requireStaffKey(interaction)) return;
      await interaction.deferReply({ ephemeral: true });
      const player = interaction.options.getString('player', true);
      const res = await apiPost('/api/admin/unban', { player });
      await interaction.editReply(`✅ ${res.message || `Гравця ${player} розбанено`}`);
    } else if (commandName === 'kick') {
      if (requireStaffKey(interaction)) return;
      await interaction.deferReply({ ephemeral: true });
      const player = interaction.options.getString('player', true);
      const reason = interaction.options.getString('reason') || 'Кікнуто модератором з Discord';
      const res = await apiPost('/api/admin/kick', { player, reason, admin: `Discord:${interaction.user.username}` });
      await interaction.editReply(`👢 ${res.message || `Гравця ${player} кікнуто`}`);
    } else if (commandName === 'tickets') {
      if (requireStaffKey(interaction)) return;
      await interaction.deferReply({ ephemeral: true });
      const data = await apiGet('/api/admin/tickets', true);
      const list = Array.isArray(data) ? data : data.tickets || [];
      const open = list.filter(t => t.status === 'open' || t.status === 'in_progress').slice(0, 10);
      if (!open.length) {
        await interaction.editReply('✅ Відкритих тікетів чи скарг зараз немає.');
        return;
      }
      const lines = open.map(t => `**#${t.id}** [${t.ticket_type || 'тікет'}] **${t.player_name}** — ${t.subject || '(без теми)'}`);
      const embed = new EmbedBuilder()
        .setColor(0xef4444)
        .setTitle(`📋 Відкриті звернення (${open.length})`)
        .setDescription(lines.join('\n').slice(0, 3800));
      await interaction.editReply({ embeds: [embed] });
    } else if (commandName === 'ticket-reply') {
      if (requireStaffKey(interaction)) return;
      await interaction.deferReply({ ephemeral: true });
      const id = interaction.options.getInteger('id', true);
      const reply = interaction.options.getString('reply', true);
      const status = interaction.options.getString('status') || 'resolved';
      await apiPost('/api/admin/ticket/update', { id, status, reply, key: ADMIN_KEY });
      await interaction.editReply(`✅ Відповідь на тікет **#${id}** надіслано (статус: \`${status}\`).`);
    } else if (commandName === 'promo-create') {
      if (requireStaffKey(interaction)) return;
      await interaction.deferReply({ ephemeral: true });
      const code = interaction.options.getString('code', true).trim().toUpperCase();
      const reward = interaction.options.getString('reward', true).trim();
      const limit_uses = interaction.options.getInteger('limit') || 50;
      await apiPost('/api/admin/promo/create', { code, reward, limit_uses, expires: '' });
      await interaction.editReply(`🎁 Промокод **${code}** створено! Нагорода: **${reward}** (ліміт: ${limit_uses}).`);
    } else if (commandName === 'event') {
      if (requireStaffKey(interaction)) return;
      await interaction.deferReply({ ephemeral: true });
      const sub = interaction.options.getSubcommand();
      if (sub === 'start') {
        const kind = interaction.options.getString('kind', true);
        const minutes = interaction.options.getInteger('minutes') || 10;
        const res = await apiPost('/api/admin/event/start', { kind, minutes });
        await interaction.editReply(`🎉 ${res.message || 'Івент запущено!'}`);
      } else {
        await apiPost('/api/admin/event/stop', {});
        await interaction.editReply('⏹️ Активний івент зупинено.');
      }
    }
  } catch (err) {
    console.error('❌ Помилка команди:', err);
    const msg = `⚠️ Помилка: ${err.message || 'не вдалося виконати запит до сервера'}`;
    if (interaction.deferred || interaction.replied) {
      await interaction.editReply(msg).catch(() => {});
    } else {
      await interaction.reply({ content: msg, ephemeral: true }).catch(() => {});
    }
  }
});

client.login(TOKEN);
