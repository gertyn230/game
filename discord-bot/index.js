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
  console.error('❌ DISCORD_BOT_TOKEN is not set in environment variables!');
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
    console.error('⚠️ Failed to save config.json:', err.message);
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
  'Wood',
  'Stone',
  'Coal',
  'Iron',
  'Cooked Fish',
  'Berry',
  'Bread',
  'Plank',
  'Stick',
  'Brick',
  'Gold Ingot',
  'Diamond',
  'Fish',
  'Big Fish',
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
    .setDescription('Show Pixel Village server status, online count, and game version'),
  new SlashCommandBuilder()
    .setName('online')
    .setDescription('List players currently online in the game'),
  new SlashCommandBuilder()
    .setName('top')
    .setDescription('Pixel Village Leaderboards (Top 10)')
    .addStringOption(opt =>
      opt
        .setName('category')
        .setDescription('Leaderboard category')
        .setRequired(false)
        .addChoices(
          { name: '🏆 Score', value: 'score' },
          { name: '🪙 Gold', value: 'gold' },
          { name: '🐟 Fishing', value: 'big_fish' },
          { name: '🏠 Houses', value: 'houses' }
        )
    ),
  new SlashCommandBuilder()
    .setName('player')
    .setDescription('View a Pixel Village player public profile')
    .addStringOption(opt => opt.setName('name').setDescription('Player username').setRequired(true)),
  new SlashCommandBuilder()
    .setName('market')
    .setDescription('View active offers on the in-game market'),
  new SlashCommandBuilder()
    .setName('link')
    .setDescription('Link your Discord account to your game account using a code')
    .addStringOption(opt => opt.setName('code').setDescription('Code from your account dashboard').setRequired(true)),
  new SlashCommandBuilder()
    .setName('updates')
    .setDescription('Latest Pixel Village version and update notes'),
  new SlashCommandBuilder()
    .setName('download')
    .setDescription('Download links for Pixel Village on all platforms'),
  new SlashCommandBuilder()
    .setName('store')
    .setDescription('Pixel Village Gold Store (Tebex) and available packages'),
  new SlashCommandBuilder()
    .setName('setup-chat')
    .setDescription('Set this channel as the in-game chat bridge (Game ↔ Discord)')
    .setDefaultMemberPermissions(PermissionFlagsBits.ManageGuild),
  new SlashCommandBuilder()
    .setName('setup-reports')
    .setDescription('Set this channel for player reports, tickets, and fishing records')
    .setDefaultMemberPermissions(PermissionFlagsBits.ManageGuild),
  new SlashCommandBuilder()
    .setName('setup-news')
    .setDescription('Set this channel for automatic update & event announcements with role pings')
    .setDefaultMemberPermissions(PermissionFlagsBits.ManageGuild),
  new SlashCommandBuilder()
    .setName('setup-roles')
    .setDescription('Post a self-assignable role button panel (News, Events, Market)')
    .setDefaultMemberPermissions(PermissionFlagsBits.ManageGuild),
  new SlashCommandBuilder()
    .setName('say')
    .setDescription('Send an in-game announcement (for administrators)')
    .setDefaultMemberPermissions(PermissionFlagsBits.ManageMessages)
    .addStringOption(opt =>
      opt.setName('message').setDescription('Announcement text').setRequired(true).setMaxLength(200)
    ),
  new SlashCommandBuilder()
    .setName('mute')
    .setDescription('Mute a player in the in-game chat (for moderators)')
    .setDefaultMemberPermissions(PermissionFlagsBits.ManageMessages)
    .addStringOption(opt => opt.setName('player').setDescription('Player username').setRequired(true))
    .addIntegerOption(opt =>
      opt.setName('hours').setDescription('Duration in hours (empty = permanent)').setMinValue(1).setMaxValue(8760)
    )
    .addStringOption(opt => opt.setName('reason').setDescription('Mute reason').setMaxLength(150)),
  new SlashCommandBuilder()
    .setName('unmute')
    .setDescription('Unmute a player (for moderators)')
    .setDefaultMemberPermissions(PermissionFlagsBits.ManageMessages)
    .addStringOption(opt => opt.setName('player').setDescription('Player username').setRequired(true)),
  new SlashCommandBuilder()
    .setName('ban')
    .setDescription('Ban a player from the server (for moderators)')
    .setDefaultMemberPermissions(PermissionFlagsBits.BanMembers)
    .addStringOption(opt => opt.setName('player').setDescription('Player username').setRequired(true))
    .addIntegerOption(opt =>
      opt.setName('hours').setDescription('Duration in hours (empty = permanent)').setMinValue(1).setMaxValue(8760)
    )
    .addStringOption(opt => opt.setName('reason').setDescription('Ban reason').setMaxLength(150)),
  new SlashCommandBuilder()
    .setName('unban')
    .setDescription('Unban a player (for moderators)')
    .setDefaultMemberPermissions(PermissionFlagsBits.BanMembers)
    .addStringOption(opt => opt.setName('player').setDescription('Player username').setRequired(true)),
  new SlashCommandBuilder()
    .setName('kick')
    .setDescription('Kick a player from the server (for moderators)')
    .setDefaultMemberPermissions(PermissionFlagsBits.KickMembers)
    .addStringOption(opt => opt.setName('player').setDescription('Player username').setRequired(true))
    .addStringOption(opt => opt.setName('reason').setDescription('Kick reason').setMaxLength(150)),
  new SlashCommandBuilder()
    .setName('tickets')
    .setDescription('View recent open support tickets and reports (for moderators)')
    .setDefaultMemberPermissions(PermissionFlagsBits.ManageMessages),
  new SlashCommandBuilder()
    .setName('ticket-reply')
    .setDescription('Reply to a ticket and update its status (for moderators)')
    .setDefaultMemberPermissions(PermissionFlagsBits.ManageMessages)
    .addIntegerOption(opt => opt.setName('id').setDescription('Ticket ID').setRequired(true))
    .addStringOption(opt => opt.setName('reply').setDescription('Moderator reply').setRequired(true).setMaxLength(500))
    .addStringOption(opt =>
      opt
        .setName('status')
        .setDescription('New status')
        .addChoices(
          { name: 'Resolved', value: 'resolved' },
          { name: 'In Progress', value: 'in_progress' }
        )
    ),
  new SlashCommandBuilder()
    .setName('promo-create')
    .setDescription('Create a promo code (for administrators)')
    .setDefaultMemberPermissions(PermissionFlagsBits.Administrator)
    .addStringOption(opt => opt.setName('code').setDescription('Promo code (e.g. SUMMER2026)').setRequired(true))
    .addStringOption(opt => opt.setName('reward').setDescription('Reward (e.g. 100 gold or 50g)').setRequired(true))
    .addIntegerOption(opt => opt.setName('limit').setDescription('Max uses (default 50)').setMinValue(1).setMaxValue(10000)),
  new SlashCommandBuilder()
    .setName('event')
    .setDescription('Start or stop a server-wide in-game event (for administrators)')
    .setDefaultMemberPermissions(PermissionFlagsBits.Administrator)
    .addSubcommand(sub =>
      sub
        .setName('start')
        .setDescription('Start an event')
        .addStringOption(opt =>
          opt
            .setName('kind')
            .setDescription('Event type')
            .setRequired(true)
            .addChoices(
              { name: '🪙 Gold Rush (×2 resources/gold)', value: 'gold_rush' },
              { name: '🎣 Fishing Festival (×2 catch rate)', value: 'fishing_fest' },
              { name: '🌑 Blood Moon (×2 hunting)', value: 'blood_moon' },
              { name: '☄️ Meteor Shower (restore resources)', value: 'meteor_shower' }
            )
        )
        .addIntegerOption(opt => opt.setName('minutes').setDescription('Duration in minutes (1-120)').setMinValue(1).setMaxValue(120))
    )
    .addSubcommand(sub => sub.setName('stop').setDescription('Stop the active event')),
].map(c => c.toJSON());

async function updatePresence() {
  try {
    const data = await apiGet('/api/players');
    const count = Number(data.count || 0);
    client.user?.setPresence({
      status: 'online',
      activities: [{ name: `Pixel Village • Online: ${count}`, type: ActivityType.Playing }],
    });
  } catch {
    client.user?.setPresence({
      status: 'idle',
      activities: [{ name: 'Pixel Village • Checking server...', type: ActivityType.Watching }],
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
            .setTitle('⚠️ New In-Game Report')
            .addFields(
              { name: 'Reporter', value: ev.reporter || '?', inline: true },
              { name: 'Target', value: ev.target || '?', inline: true },
              { name: 'Reason', value: ev.reason || '-' }
            )
            .setTimestamp();
          await ch.send({ embeds: [embed] }).catch(() => {});
        }
      } else if (ev.type === 'Ticket' && botConfig.reportsChannelId) {
        const ch = await client.channels.fetch(botConfig.reportsChannelId).catch(() => null);
        if (ch && ch.isTextBased()) {
          const embed = new EmbedBuilder()
            .setColor(0xf59e0b)
            .setTitle('📩 New Support Ticket')
            .addFields(
              { name: 'Player', value: ev.player || '?', inline: true },
              { name: 'Type', value: ev.ticket_type || 'ticket', inline: true },
              { name: 'Subject', value: ev.subject || '-' }
            )
            .setTimestamp();
          await ch.send({ embeds: [embed] }).catch(() => {});
        }
      } else if (ev.type === 'RecordFish') {
        const targetId = botConfig.reportsChannelId || botConfig.chatChannelId;
        if (targetId) {
          const ch = await client.channels.fetch(targetId).catch(() => null);
          if (ch && ch.isTextBased()) {
            await ch
              .send(`🎣 **New Fishing Record!** **${ev.player}** caught a giant weighing **${Number(ev.weight).toFixed(2)} kg**!`)
              .catch(() => {});
          }
        }
      } else if (ev.type === 'SaleDm' && ev.discord_id) {
        const user = await client.users.fetch(ev.discord_id).catch(() => null);
        if (user) {
          const itemName = ITEM_NAMES[ev.item] || `Item #${ev.item}`;
          await user
            .send(`🪙 Your market listing (**${itemName} ×${ev.qty}**) was bought for **${ev.gold} gold**!`)
            .catch(() => {});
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
              ? `${ping}🎉 **EVENT STARTED (${ev.minutes} min):** ${ev.title}! Hop into the game!`
              : `⏹️ Event **${ev.title}** has ended.`;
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
              .send(`🎉 **EVENT STARTED (${ev.minutes} min):** ${ev.title}! Hop into the game!`)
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
      const roleFisher = guild.roles.cache.find(r => ['fisher', 'рибалка'].includes(r.name.toLowerCase()));
      const roleBuilder = guild.roles.cache.find(r => ['builder', 'будівельник'].includes(r.name.toLowerCase()));
      const roleTop = guild.roles.cache.find(r => ['top player', 'топ-гравець'].includes(r.name.toLowerCase()));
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
  news: { name: 'News', aliases: ['news', 'новини'], emoji: '📰', color: 0x38bdf8, style: ButtonStyle.Primary },
  events: { name: 'Events', aliases: ['events', 'івенти'], emoji: '🎉', color: 0x22c55e, style: ButtonStyle.Success },
  market: { name: 'Market', aliases: ['market', 'ринок'], emoji: '🛒', color: 0xf59e0b, style: ButtonStyle.Secondary },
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
  const byName = guild.roles.cache.find(r =>
    meta.aliases.some(alias => r.name.toLowerCase().includes(alias))
  );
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
    reason: 'Pixel Village self-assignable notification role',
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
        ? `**${latest.title || `Update v${ver.version}`}**\n${latest.description || latest.content}`.slice(0, 1800)
        : changes || 'A new update is now available on our website!';

    const embed = new EmbedBuilder()
      .setColor(0xa855f7)
      .setTitle(`🚀 Pixel Village v${ver.version} is out!`)
      .setDescription(body)
      .addFields(
        { name: '⬇️ Download Game', value: 'https://pixel-village.online/#download', inline: true },
        { name: '📰 All News', value: 'https://pixel-village.online/#updates', inline: true }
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
    console.error('⚠️ Update check error:', err.message);
  }
}

client.once('ready', async () => {
  console.log(`✅ Bot logged in as ${client.user.tag}`);
  try {
    await client.application.commands.set([]).catch(() => {});
    for (const guild of client.guilds.cache.values()) {
      await guild.commands.set(commands);
    }
    console.log(`✅ Slash commands registered instantly for all guilds (${commands.length})`);
  } catch (err) {
    console.error('⚠️ Command registration error:', err);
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
      content: '❌ `ADMIN_KEY` is not configured on the bot for staff commands.',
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
        await interaction.reply({ content: '❌ Could not find or create that role.', ephemeral: true });
        return;
      }
      const member = await interaction.guild.members.fetch(interaction.user.id);
      if (member.roles.cache.has(role.id)) {
        await member.roles.remove(role);
        await interaction.reply({ content: `➖ Removed the **${role.name}** role.`, ephemeral: true });
      } else {
        await member.roles.add(role);
        await interaction.reply({ content: `✅ You now have the **${role.name}** role!`, ephemeral: true });
      }
    } catch (err) {
      const msg =
        err?.code === 50013
          ? '❌ The bot lacks permission to assign this role. Enable **Manage Roles** and move the bot role above the target roles in Server Settings.'
          : `⚠️ Role assignment error: ${err.message}`;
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
        .setTitle('🏡 Pixel Village Server Status')
        .addFields(
          { name: '🟢 Status', value: 'Online', inline: true },
          { name: '👥 Players Online', value: `${players.count ?? 0}`, inline: true },
          { name: '📦 Version', value: `v${ver.version || '?'}`, inline: true },
          {
            name: '🎮 Currently Playing',
            value: names.length ? names.slice(0, 25).join(', ') : 'No players online right now',
          }
        )
        .setFooter({ text: 'pixel-village.online' })
        .setTimestamp();
      await interaction.editReply({ embeds: [embed] });
    } else if (commandName === 'online') {
      await interaction.deferReply();
      const data = await apiGet('/api/players');
      const list = (data.players || []).map((p, i) => `${i + 1}. **${p.name || 'Player'}**`);
      const embed = new EmbedBuilder()
        .setColor(0x38bdf8)
        .setTitle(`👥 Online in Pixel Village (${data.count ?? 0})`)
        .setDescription(list.length ? list.slice(0, 30).join('\n') : 'No players are currently online.')
        .setTimestamp();
      await interaction.editReply({ embeds: [embed] });
    } else if (commandName === 'top') {
      await interaction.deferReply();
      const cat = interaction.options.getString('category') || 'score';
      const data = await apiGet('/api/leaderboard');
      const rows = data[cat] || [];
      const titles = {
        score: '🏆 Top 10 by Score',
        gold: '🪙 Top 10 by Gold',
        big_fish: '🐟 Top 10 Fishers',
        houses: '🏠 Top 10 Builders',
      };
      const lines = rows.map((r, i) => {
        const medal = i === 0 ? '🥇' : i === 1 ? '🥈' : i === 2 ? '🥉' : `**${i + 1}.**`;
        const tag = ROLE_TAGS[r.role] ? `\`${ROLE_TAGS[r.role]}\` ` : '';
        const val =
          cat === 'big_fish'
            ? `${Number(r.big_fish || 0).toFixed(2)} kg`
            : cat === 'gold'
              ? `🪙 ${r.gold}`
              : cat === 'houses'
                ? `🏠 ${r.houses}`
                : `⭐ ${r.score}`;
        return `${medal} ${tag}**${r.username}** — ${val}`;
      });
      const embed = new EmbedBuilder()
        .setColor(0xfbbf24)
        .setTitle(titles[cat] || '🏆 Leaderboards')
        .setDescription(lines.length ? lines.join('\n') : 'No data available yet.')
        .setFooter({ text: 'Full leaderboards are also on pixel-village.online' })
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
        .setTitle(`${tag}${p.username} (${data.online ? '🟢 Online' : '⚪ Offline'})`)
        .addFields(
          { name: '⭐ Score', value: `${p.score}`, inline: true },
          { name: '🪙 Gold', value: `${p.gold}`, inline: true },
          { name: '🏠 Houses', value: `${p.houses}`, inline: true },
          { name: '🐟 Best Fish', value: `${Number(p.big_fish || 0).toFixed(2)} kg`, inline: true },
          { name: '🔥 Daily Streak', value: `${p.daily_streak || 0}`, inline: true },
          { name: '💬 Discord', value: p.discord_linked ? p.discord_username || 'Linked' : 'Not linked', inline: true }
        )
        .setTimestamp();
      await interaction.editReply({ embeds: [embed] });
    } else if (commandName === 'market') {
      await interaction.deferReply();
      const data = await apiGet('/api/market');
      const offers = (data.offers || []).slice(0, 15);
      const lines = offers.map(
        o => `**#${o.id}** — **${ITEM_NAMES[o.item] || `#${o.item}`}** ×${o.qty} • 🪙 **${o.price}** (seller: ${o.seller_name})`
      );
      const embed = new EmbedBuilder()
        .setColor(0xf59e0b)
        .setTitle(`🏪 In-Game Market (${data.count || 0} listings)`)
        .setDescription(lines.length ? lines.join('\n') : 'The market is currently empty.')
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
      await interaction.editReply(`✅ Account **${res.username}** has been linked to your Discord!`);
    } else if (commandName === 'setup-chat') {
      botConfig.chatChannelId = interaction.channelId;
      saveConfig();
      await interaction.reply({ content: `✅ Channel <#${interaction.channelId}> set as the in-game chat bridge!`, ephemeral: true });
    } else if (commandName === 'setup-reports') {
      botConfig.reportsChannelId = interaction.channelId;
      saveConfig();
      await interaction.reply({ content: `✅ Channel <#${interaction.channelId}> set for reports, tickets, and fishing records!`, ephemeral: true });
    } else if (commandName === 'setup-news') {
      botConfig.newsChannelId = interaction.channelId;
      const ver = await apiGet('/api/version').catch(() => null);
      if (ver?.version && !botConfig.lastAnnouncedVersion) {
        botConfig.lastAnnouncedVersion = ver.version;
      }
      saveConfig();
      await interaction.reply({
        content: `✅ Channel <#${interaction.channelId}> set for automatic update & event announcements (with **News** and **Events** role pings)!`,
        ephemeral: true,
      });
    } else if (commandName === 'setup-roles') {
      if (!interaction.guild) {
        await interaction.reply({ content: '❌ This command can only be used inside a server.', ephemeral: true });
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
        .setTitle('🎭 Pixel Village Notification Roles')
        .setDescription(
          'Click the buttons below to toggle notification roles:\n\n' +
            '📰 **News** — new game versions and important patch notes\n' +
            '🎉 **Events** — Gold Rush, Meteor Shower, and server event alerts\n' +
            '🛒 **Market** — trading updates, deals, and market activity'
        )
        .setFooter({ text: 'Click a button again anytime to remove the role' });
      await interaction.channel.send({ embeds: [panelEmbed], components: [row] });
      await interaction.editReply(
        `✅ Role panel posted! Linked roles: ${createdOrLinked.join(', ')}.\n` +
          `⚠️ Make sure the bot role is positioned **above** these roles and has **Manage Roles** permission.`
      );
    } else if (commandName === 'store') {
      await interaction.deferReply();
      const data = await apiGet('/api/store/packages');
      const packages = Array.isArray(data.packages) ? data.packages : [];
      const lines = packages.map(
        pkg =>
          `🪙 **${pkg.name}** (${pkg.gold} gold) — **${Number(pkg.price || 0).toFixed(2)} ${pkg.currency || 'USD'}**\n` +
          `${pkg.description ? `_${pkg.description.slice(0, 110)}_` : ''}`
      );
      const embed = new EmbedBuilder()
        .setColor(0xfbbf24)
        .setTitle('🏪 Pixel Village Store (Tebex)')
        .setDescription(
          lines.length
            ? lines.join('\n\n').slice(0, 3800)
            : 'Packages are temporarily unavailable. Please visit the store on our website!'
        )
        .setFooter({ text: 'Secure checkout & instant gold delivery at pixel-village.online' })
        .setTimestamp();
      const row = new ActionRowBuilder().addComponents(
        new ButtonBuilder()
          .setLabel('🛒 Open Store on Website')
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
        .setTitle(`📰 Pixel Village Updates (v${ver.version || '?'})`)
        .setDescription(
          latest
            ? `**${latest.title || ''}** (${latest.version || ''})\n${latest.description || latest.content || ''}`.slice(0, 1800)
            : changes || 'Check out all news on our website!'
        )
        .addFields({ name: '🌐 Read More', value: 'https://pixel-village.online/updates' })
        .setTimestamp();
      await interaction.editReply({ embeds: [embed] });
    } else if (commandName === 'download') {
      const embed = new EmbedBuilder()
        .setColor(0x22c55e)
        .setTitle('⬇️ Download Pixel Village')
        .setDescription('Choose your platform on our official website and join the world!')
        .addFields(
          { name: '🪟 Windows / 🍎 macOS / 🐧 Linux / 🤖 Android / 📱 iOS', value: 'https://pixel-village.online/#download' },
          { name: '🌐 Official Website', value: 'https://pixel-village.online' }
        );
      const row = new ActionRowBuilder().addComponents(
        new ButtonBuilder()
          .setLabel('⬇️ Download on Website')
          .setStyle(ButtonStyle.Link)
          .setURL('https://pixel-village.online/#download')
      );
      await interaction.reply({ embeds: [embed], components: [row] });
    } else if (commandName === 'say') {
      if (requireStaffKey(interaction)) return;
      await interaction.deferReply({ ephemeral: true });
      const msg = interaction.options.getString('message', true);
      await apiPost('/api/admin/broadcast', { message: msg, admin: `Discord:${interaction.user.username}` });
      await interaction.editReply(`📢 Announcement sent to the game:\n> ${msg}`);
    } else if (commandName === 'mute') {
      if (requireStaffKey(interaction)) return;
      await interaction.deferReply({ ephemeral: true });
      const player = interaction.options.getString('player', true);
      const hours = interaction.options.getInteger('hours');
      const reason = interaction.options.getString('reason') || 'Chat rule violation';
      const res = await apiPost('/api/admin/mute', { player, hours, reason, admin: `Discord:${interaction.user.username}` });
      await interaction.editReply(`🔇 ${res.message || `Player ${player} has been muted`} (reason: ${reason})`);
    } else if (commandName === 'unmute') {
      if (requireStaffKey(interaction)) return;
      await interaction.deferReply({ ephemeral: true });
      const player = interaction.options.getString('player', true);
      const res = await apiPost('/api/admin/unmute', { player });
      await interaction.editReply(`🔊 ${res.message || `Player ${player} has been unmuted`}`);
    } else if (commandName === 'ban') {
      if (requireStaffKey(interaction)) return;
      await interaction.deferReply({ ephemeral: true });
      const player = interaction.options.getString('player', true);
      const hours = interaction.options.getInteger('hours');
      const reason = interaction.options.getString('reason') || 'Server rule violation';
      const res = await apiPost('/api/admin/ban', { player, hours, reason, admin: `Discord:${interaction.user.username}` });
      await interaction.editReply(`🔨 ${res.message || `Player ${player} has been banned`} (reason: ${reason})`);
    } else if (commandName === 'unban') {
      if (requireStaffKey(interaction)) return;
      await interaction.deferReply({ ephemeral: true });
      const player = interaction.options.getString('player', true);
      const res = await apiPost('/api/admin/unban', { player });
      await interaction.editReply(`✅ ${res.message || `Player ${player} has been unbanned`}`);
    } else if (commandName === 'kick') {
      if (requireStaffKey(interaction)) return;
      await interaction.deferReply({ ephemeral: true });
      const player = interaction.options.getString('player', true);
      const reason = interaction.options.getString('reason') || 'Kicked by moderator from Discord';
      const res = await apiPost('/api/admin/kick', { player, reason, admin: `Discord:${interaction.user.username}` });
      await interaction.editReply(`👢 ${res.message || `Player ${player} has been kicked`}`);
    } else if (commandName === 'tickets') {
      if (requireStaffKey(interaction)) return;
      await interaction.deferReply({ ephemeral: true });
      const data = await apiGet('/api/admin/tickets', true);
      const list = Array.isArray(data) ? data : data.tickets || [];
      const open = list.filter(t => t.status === 'open' || t.status === 'in_progress').slice(0, 10);
      if (!open.length) {
        await interaction.editReply('✅ There are no open tickets or reports right now.');
        return;
      }
      const lines = open.map(t => `**#${t.id}** [${t.ticket_type || 'ticket'}] **${t.player_name}** — ${t.subject || '(no subject)'}`);
      const embed = new EmbedBuilder()
        .setColor(0xef4444)
        .setTitle(`📋 Open Tickets (${open.length})`)
        .setDescription(lines.join('\n').slice(0, 3800));
      await interaction.editReply({ embeds: [embed] });
    } else if (commandName === 'ticket-reply') {
      if (requireStaffKey(interaction)) return;
      await interaction.deferReply({ ephemeral: true });
      const id = interaction.options.getInteger('id', true);
      const reply = interaction.options.getString('reply', true);
      const status = interaction.options.getString('status') || 'resolved';
      await apiPost('/api/admin/ticket/update', { id, status, reply, key: ADMIN_KEY });
      await interaction.editReply(`✅ Reply sent for ticket **#${id}** (status: \`${status}\`).`);
    } else if (commandName === 'promo-create') {
      if (requireStaffKey(interaction)) return;
      await interaction.deferReply({ ephemeral: true });
      const code = interaction.options.getString('code', true).trim().toUpperCase();
      const reward = interaction.options.getString('reward', true).trim();
      const limit_uses = interaction.options.getInteger('limit') || 50;
      await apiPost('/api/admin/promo/create', { code, reward, limit_uses, expires: '' });
      await interaction.editReply(`🎁 Promo code **${code}** created! Reward: **${reward}** (limit: ${limit_uses}).`);
    } else if (commandName === 'event') {
      if (requireStaffKey(interaction)) return;
      await interaction.deferReply({ ephemeral: true });
      const sub = interaction.options.getSubcommand();
      if (sub === 'start') {
        const kind = interaction.options.getString('kind', true);
        const minutes = interaction.options.getInteger('minutes') || 10;
        const res = await apiPost('/api/admin/event/start', { kind, minutes });
        await interaction.editReply(`🎉 ${res.message || 'Event started!'}`);
      } else {
        await apiPost('/api/admin/event/stop', {});
        await interaction.editReply('⏹️ Active event stopped.');
      }
    }
  } catch (err) {
    console.error('❌ Command error:', err);
    const msg = `⚠️ Error: ${err.message || 'failed to reach the game server'}`;
    if (interaction.deferred || interaction.replied) {
      await interaction.editReply(msg).catch(() => {});
    } else {
      await interaction.reply({ content: msg, ephemeral: true }).catch(() => {});
    }
  }
});

client.login(TOKEN);
