(function () {
  var LANGS = [
    { code: 'en', flag: '🇬🇧', short: 'EN', name: 'English' },
    { code: 'uk', flag: '🇺🇦', short: 'UA', name: 'Українська' },
    { code: 'pl', flag: '🇵🇱', short: 'PL', name: 'Polski' },
    { code: 'de', flag: '🇩🇪', short: 'DE', name: 'Deutsch' },
    { code: 'es', flag: '🇪🇸', short: 'ES', name: 'Español' },
    { code: 'fr', flag: '🇫🇷', short: 'FR', name: 'Français' },
    { code: 'pt', flag: '🇵🇹', short: 'PT', name: 'Português' },
    { code: 'it', flag: '🇮🇹', short: 'IT', name: 'Italiano' },
    { code: 'tr', flag: '🇹🇷', short: 'TR', name: 'Türkçe' },
    { code: 'nl', flag: '🇳🇱', short: 'NL', name: 'Nederlands' },
    { code: 'cs', flag: '🇨🇿', short: 'CS', name: 'Čeština' },
    { code: 'ru', flag: '🇷🇺', short: 'RU', name: 'Русский' }
  ];

  var style = document.createElement('style');
  style.textContent = [
    '.pv-lang-dd{position:relative;display:inline-block;font-family:inherit;z-index:200}',
    '.pv-lang-btn{display:inline-flex;align-items:center;gap:6px;padding:6px 11px;border-radius:10px;border:1px solid rgba(128,128,128,.28);background:rgba(128,128,128,.12);color:inherit;font-size:13px;font-weight:700;cursor:pointer;line-height:1.2;transition:background .15s,border-color .15s}',
    '.pv-lang-btn:hover{background:rgba(128,128,128,.22);border-color:rgba(128,128,128,.45)}',
    '.pv-lang-btn .pv-caret{font-size:10px;opacity:.75;transition:transform .15s}',
    '.pv-lang-dd.open .pv-lang-btn .pv-caret{transform:rotate(180deg)}',
    '.pv-lang-menu{position:absolute;right:0;top:calc(100% + 6px);min-width:175px;max-height:320px;overflow-y:auto;padding:6px;border-radius:12px;background:#13231b;color:#e9f2ec;border:1px solid rgba(255,255,255,.15);box-shadow:0 12px 30px rgba(0,0,0,.35);display:none;flex-direction:column;gap:2px;z-index:999}',
    '.pv-lang-dd.open .pv-lang-menu{display:flex}',
    '.pv-lang-opt{display:flex;align-items:center;gap:8px;width:100%;padding:7px 10px;border:0;border-radius:8px;background:transparent;color:#e9f2ec;font-size:13px;font-weight:600;text-align:left;cursor:pointer;transition:background .12s}',
    '.pv-lang-opt:hover{background:rgba(255,255,255,.1)}',
    '.pv-lang-opt.active{background:rgba(79,174,90,.28);color:#86efac}'
  ].join('');
  document.head.appendChild(style);

  function getLangMeta(code) {
    for (var i = 0; i < LANGS.length; i++) {
      if (LANGS[i].code === code) return LANGS[i];
    }
    return LANGS[0];
  }

  function updateUI(code) {
    var meta = getLangMeta(code);
    document.querySelectorAll('.pv-lang-dd').forEach(function (dd) {
      var lbl = dd.querySelector('.pv-lang-cur');
      if (lbl) lbl.textContent = meta.flag + ' ' + meta.short;
      dd.querySelectorAll('.pv-lang-opt').forEach(function (opt) {
        opt.classList.toggle('active', opt.getAttribute('data-lang') === meta.code);
      });
    });
  }

  function buildPickers() {
    var cur = localStorage.getItem('lang') || document.documentElement.lang || 'en';
    var meta = getLangMeta(cur);
    document.querySelectorAll('.lang').forEach(function (box) {
      if (box.dataset.pvEnhanced) return;
      box.dataset.pvEnhanced = '1';
      box.innerHTML = '';
      box.className = 'lang pv-lang-dd';

      var btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'pv-lang-btn';
      btn.setAttribute('aria-label', 'Language');
      btn.innerHTML = '<span class="pv-lang-cur">' + meta.flag + ' ' + meta.short + '</span><span class="pv-caret">▾</span>';

      var menu = document.createElement('div');
      menu.className = 'pv-lang-menu';

      LANGS.forEach(function (l) {
        var opt = document.createElement('button');
        opt.type = 'button';
        opt.className = 'pv-lang-opt' + (l.code === meta.code ? ' active' : '');
        opt.setAttribute('data-lang', l.code);
        opt.innerHTML = '<span>' + l.flag + '</span><span style="flex:1">' + l.name + '</span>';
        opt.addEventListener('click', function (e) {
          e.stopPropagation();
          box.classList.remove('open');
          if (typeof window.setLang === 'function') {
            window.setLang(l.code);
          } else {
            localStorage.setItem('lang', l.code);
            location.reload();
          }
          updateUI(l.code);
        });
        menu.appendChild(opt);
      });

      btn.addEventListener('click', function (e) {
        e.stopPropagation();
        var isOpen = box.classList.contains('open');
        document.querySelectorAll('.pv-lang-dd.open').forEach(function (el) { el.classList.remove('open'); });
        if (!isOpen) box.classList.add('open');
      });

      box.appendChild(btn);
      box.appendChild(menu);
    });
  }

  document.addEventListener('click', function () {
    document.querySelectorAll('.pv-lang-dd.open').forEach(function (el) { el.classList.remove('open'); });
  });

  if (typeof window.setLang === 'function') {
    var origSetLang = window.setLang;
    window.setLang = function (lang) {
      origSetLang(lang);
      updateUI(lang);
    };
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', buildPickers);
  } else {
    buildPickers();
  }
})();
