const {
  Client,
  GatewayIntentBits,
  SlashCommandBuilder,
  EmbedBuilder,
  ActivityType,
  PermissionFlagsBits,
} = require('discord.js');

const TOKEN = process.env.DISCORD_BOT_TOKEN;
const API_URL = (process.env.GAME_API_URL || 'https://api.pixel-village.online').replace(/\/+$/, '');
const ADMIN_KEY = process.env.ADMIN_KEY || '';

if (!TOKEN) {
  console.error('❌ DISCORD_BOT_TOKEN не задано в змінних середовища!');
  process.exit(1);
}

const client = new Client({
  intents: [GatewayIntentBits.Guilds],
});

const ROLE_TAGS = {
  owner: '[OWNER]',
  dev: '[DEV]',
  admin: '[ADMIN]',
  moderator: '[MOD]',
};

async function apiGet(path, auth = false) {
  const headers = {};
  if (auth && ADMIN_KEY) {
    headers['Authorization'] = `Bearer ${ADMIN_KEY}`;
  }
  const res = await fetch(`${API_URL}${path}`, { headers });
  if (!res.ok) {
    const text = await res.text().catch(() => '');
    throw new Error(`HTTP ${res.status}: ${text || res.statusText}`);
  }
  return res.json();
}

async function apiPost(path, body, auth = true) {
  const headers = { 'Content-Type': 'application/json' };
  if (auth && ADMIN_KEY) {
    headers['Authorization'] = `Bearer ${ADMIN_KEY}`;
  }
  const res = await fetch(`${API_URL}${path}`, {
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
    .setName('updates')
    .setDescription('Остання версія та новини оновлень Pixel Village'),
  new SlashCommandBuilder()
    .setName('download')
    .setDescription('Посилання на завантаження Pixel Village для всіх платформ'),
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
].map(c => c.toJSON());

async function updatePresence() {
  try {
    const data = await apiGet('/api/players');
    const count = Number(data.count || 0);
    client.user?.setPresence({
      status: 'online',
      activities: [
        {
          name: `Pixel Village • Онлайн: ${count}`,
          type: ActivityType.Playing,
        },
      ],
    });
  } catch {
    client.user?.setPresence({
      status: 'idle',
      activities: [
        {
          name: 'Pixel Village • Перевірка сервера...',
          type: ActivityType.Watching,
        },
      ],
    });
  }
}

client.once('ready', async () => {
  console.log(`✅ Бот запущений як ${client.user.tag}`);
  try {
    await client.application.commands.set(commands);
    for (const guild of client.guilds.cache.values()) {
      await guild.commands.set(commands).catch(() => {});
    }
    console.log(`✅ Slash-команди зареєстровано (${commands.length} шт.)`);
  } catch (err) {
    console.error('⚠️ Помилка реєстрації команд:', err);
  }
  await updatePresence();
  setInterval(updatePresence, 45_000);
});

client.on('guildCreate', async guild => {
  await guild.commands.set(commands).catch(() => {});
});

function requireStaffKey(interaction) {
  if (!ADMIN_KEY) {
    return interaction.reply({
      content: '❌ На боті не налаштовано `ADMIN_KEY` для модераторських команд.',
      ephemeral: true,
    });
  }
  return null;
}

client.on('interactionCreate', async interaction => {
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
        .setDescription('Обери свою платформу та приєднуйся до нашого світу!')
        .addFields(
          { name: '🪟 Windows', value: '[PixelVillage.exe](https://github.com/gertyn230/game-releases/releases/latest/download/PixelVillage.exe)', inline: true },
          { name: '🍎 macOS', value: '[PixelVillage-macOS.dmg](https://github.com/gertyn230/game-releases/releases/latest/download/PixelVillage-macOS.dmg)', inline: true },
          { name: '🐧 Linux', value: '[PixelVillage](https://github.com/gertyn230/game-releases/releases/latest/download/PixelVillage)', inline: true },
          { name: '🤖 Android', value: '[PixelVillage-android.apk](https://github.com/gertyn230/game-releases/releases/latest/download/PixelVillage-android.apk)', inline: true },
          { name: '📱 iOS', value: '[PixelVillage-iOS.ipa](https://github.com/gertyn230/game-releases/releases/latest/download/PixelVillage-iOS.ipa)', inline: true },
          { name: '🌐 Сайт', value: '[pixel-village.online](https://pixel-village.online)', inline: true }
        );
      await interaction.reply({ embeds: [embed] });
    } else if (commandName === 'say') {
      if (requireStaffKey(interaction)) return;
      await interaction.deferReply({ ephemeral: true });
      const msg = interaction.options.getString('message', true);
      await apiPost('/api/admin/broadcast', {
        message: msg,
        admin: `Discord:${interaction.user.username}`,
      });
      await interaction.editReply(`📢 Оголошення надіслано у гру:\n> ${msg}`);
    } else if (commandName === 'mute') {
      if (requireStaffKey(interaction)) return;
      await interaction.deferReply({ ephemeral: true });
      const player = interaction.options.getString('player', true);
      const hours = interaction.options.getInteger('hours');
      const reason = interaction.options.getString('reason') || 'Порушення правил чату';
      const res = await apiPost('/api/admin/mute', {
        player,
        hours,
        reason,
        admin: `Discord:${interaction.user.username}`,
      });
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
      const res = await apiPost('/api/admin/ban', {
        player,
        hours,
        reason,
        admin: `Discord:${interaction.user.username}`,
      });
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
      const res = await apiPost('/api/admin/kick', {
        player,
        reason,
        admin: `Discord:${interaction.user.username}`,
      });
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
      const lines = open.map(
        t => `**#${t.id}** [${t.ticket_type || 'тікет'}] **${t.player_name}** — ${t.subject || '(без теми)'}`
      );
      const embed = new EmbedBuilder()
        .setColor(0xef4444)
        .setTitle(`📋 Відкриті звернення (${open.length})`)
        .setDescription(lines.join('\n').slice(0, 3800));
      await interaction.editReply({ embeds: [embed] });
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
