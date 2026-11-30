import {
  OS_LIST,
  OS_META,
  TOOLS,
  FORMATS,
  VERIFY_PROMPTS,
  CLAUDE_CONNECTORS_URL,
  CHATGPT_CONNECTORS_URL,
  buildBridgeCommand,
  buildHttpBridgeCommand,
  buildLaunchpadCards,
  isValidHttpEndpoint,
  isValidPublicHttpsUrl,
  resolveBinCmd,
  shellQuotePosix
} from './data.js';

const STORAGE_KEYS = {
  theme: 'kq-theme',
  os: 'kq-os',
  fullPath: 'kq-full-path',
  binPathPrefix: 'kq-bin-path-',
  bridgeUrl: 'kq-bridge-url'
};

const DEFAULT_BRIDGE_PORT = 8765;

function detectOs() {
  const ua = (navigator.userAgent || '').toLowerCase();
  const plat = (navigator.platform || '').toLowerCase();
  if (ua.includes('win') || plat.includes('win')) return 'windows';
  if (ua.includes('mac') || plat.includes('mac')) return 'macos';
  return 'linux';
}

function safeGet(key) {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function safeSet(key, val) {
  try {
    localStorage.setItem(key, val);
  } catch {
    // ignore storage errors
  }
}

function escapeHtml(str) {
  return String(str)
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

async function copyText(text, btn, liveRegion, customCopiedLabel) {
  let ok = false;
  try {
    if (navigator.clipboard && window.isSecureContext) {
      await navigator.clipboard.writeText(text);
      ok = true;
    }
  } catch {
    ok = false;
  }

  if (!ok) {
    const ta = document.createElement('textarea');
    ta.value = text;
    ta.setAttribute('readonly', '');
    ta.style.position = 'fixed';
    ta.style.left = '-9999px';
    document.body.appendChild(ta);
    ta.select();
    try {
      ok = document.execCommand('copy');
    } catch {
      ok = false;
    }
    document.body.removeChild(ta);
  }

  if (btn) {
    const original = btn.dataset.originalLabel || btn.textContent;
    btn.dataset.originalLabel = original;
    btn.textContent = ok ? customCopiedLabel || 'Copied' : 'Select & copy';
    btn.classList.toggle('is-copied', ok);
    window.clearTimeout(btn._copyTimer);
    btn._copyTimer = window.setTimeout(() => {
      btn.textContent = original;
      btn.classList.remove('is-copied');
    }, 1800);
  }

  if (liveRegion && ok) {
    liveRegion.textContent = 'Copied to clipboard.';
  }
  return ok;
}

function downloadJson(filename, content) {
  const blob = new Blob([content], { type: 'application/json;charset=utf-8' });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  document.body.removeChild(a);
  window.setTimeout(() => URL.revokeObjectURL(url), 1000);
}

const FILTER_DEFS = [
  { id: 'all', label: 'All' },
  { id: 'oneclick', label: '1-Click Dialog' },
  { id: 'claude', label: 'Claude' },
  { id: 'chatgpt', label: 'ChatGPT' },
  { id: 'gemini', label: 'Gemini' },
  { id: 'editors', label: 'Editors & Local' }
];

document.addEventListener('DOMContentLoaded', () => {
  const params = new URLSearchParams(window.location.search);
  const qOs = params.get('os');
  const qFilter = params.get('filter');
  const qBridgePort = Number(params.get('bridgePort'));
  const bridgePort =
    Number.isInteger(qBridgePort) && qBridgePort > 0 && qBridgePort <= 65535
      ? qBridgePort
      : DEFAULT_BRIDGE_PORT;
  const localStatusUrl = `http://127.0.0.1:${bridgePort}/status`;

  const initialOs = OS_META[qOs]
    ? qOs
    : OS_META[safeGet(STORAGE_KEYS.os)]
      ? safeGet(STORAGE_KEYS.os)
      : detectOs();
  const initialFilter = FILTER_DEFS.some((f) => f.id === qFilter) ? qFilter : 'all';

  const savedBridge = safeGet(STORAGE_KEYS.bridgeUrl) || '';
  const initialBridge = isValidPublicHttpsUrl(savedBridge) ? savedBridge : '';

  const state = {
    os: initialOs,
    gamePath: OS_META[initialOs].presets[0].path,
    useFullPath: safeGet(STORAGE_KEYS.fullPath) === 'true',
    binPath: safeGet(`${STORAGE_KEYS.binPathPrefix}${initialOs}`) || OS_META[initialOs].defaultFullBinPath,
    filter: initialFilter,
    prereqDismissed: false,
    bridgeUrl: initialBridge,
    localBridgeUrl: null,
    activeGuide: null,
    waitingForBridge: false
  };

  const els = {
    live: document.getElementById('live-status'),
    themeToggle: document.getElementById('theme-toggle'),
    navToggle: document.getElementById('nav-toggle'),
    mobileDrawer: document.getElementById('mobile-drawer'),
    osPills: document.getElementById('os-pills'),
    pathInput: document.getElementById('game-path-input'),
    presetRow: document.getElementById('path-presets'),
    fullPathToggle: document.getElementById('full-path-toggle'),
    binPathRow: document.getElementById('bin-path-row'),
    binPathInput: document.getElementById('bin-path-input'),
    binWhichBtn: document.getElementById('bin-which-btn'),
    prereqCmd: document.getElementById('prereq-cmd'),
    prereqCopy: document.getElementById('prereq-copy'),
    prereqCargo: document.getElementById('prereq-cargo'),
    prereqToggle: document.getElementById('prereq-toggle'),
    prereqContent: document.getElementById('prereq-content'),
    prereqDone: document.getElementById('prereq-done'),
    filterRow: document.getElementById('filter-row'),
    cardsGrid: document.getElementById('cards-grid'),
    bridgeSection: document.getElementById('web-bridge'),
    bridgeCmdPre: document.getElementById('bridge-cmd-pre'),
    bridgeCmdCopy: document.getElementById('bridge-cmd-copy'),
    bridgeHttpCopy: document.getElementById('bridge-http-copy'),
    bridgeCfInstall: document.getElementById('bridge-cf-install'),
    bridgeHttpInline: document.getElementById('bridge-http-inline'),
    bridgeUrlInput: document.getElementById('bridge-url-input'),
    bridgeDetectBtn: document.getElementById('bridge-detect-btn'),
    bridgeTestBtn: document.getElementById('bridge-test-btn'),
    bridgeStatus: document.getElementById('bridge-status'),
    bridgeClaudeBtn: document.getElementById('bridge-claude-btn'),
    bridgeChatgptBtn: document.getElementById('bridge-chatgpt-btn'),
    guideClaude: document.getElementById('guide-claude'),
    guideChatgpt: document.getElementById('guide-chatgpt'),
    verifyPills: document.getElementById('verify-pills'),
    verifyClaudeLink: document.getElementById('verify-claude-link'),
    verifyChatgptLink: document.getElementById('verify-chatgpt-link'),
    smokePre: document.getElementById('smoke-pre'),
    smokeCopy: document.getElementById('smoke-copy'),
    refToolsGrid: document.getElementById('ref-tools-grid'),
    formatsBody: document.getElementById('formats-body')
  };

  function setBridgeStatus(html, kind = '') {
    els.bridgeStatus.className = `bridge-status${kind ? ` is-${kind}` : ''}`;
    els.bridgeStatus.innerHTML = html;
  }

  /* Theme & mobile menu */
  function syncThemeAria() {
    const cur = document.documentElement.dataset.theme || 'dark';
    els.themeToggle.setAttribute('aria-pressed', cur === 'light' ? 'true' : 'false');
    els.themeToggle.setAttribute(
      'aria-label',
      cur === 'dark' ? 'Switch to light theme' : 'Switch to dark theme'
    );
  }
  syncThemeAria();

  els.themeToggle.addEventListener('click', () => {
    const next = document.documentElement.dataset.theme === 'light' ? 'dark' : 'light';
    document.documentElement.dataset.theme = next;
    safeSet(STORAGE_KEYS.theme, next);
    syncThemeAria();
  });

  if (els.navToggle && els.mobileDrawer) {
    els.navToggle.addEventListener('click', () => {
      const open = !els.mobileDrawer.classList.contains('is-open');
      els.mobileDrawer.classList.toggle('is-open', open);
      els.navToggle.setAttribute('aria-expanded', String(open));
    });
    els.mobileDrawer.querySelectorAll('a').forEach((a) => {
      a.addEventListener('click', () => {
        els.mobileDrawer.classList.remove('is-open');
        els.navToggle.setAttribute('aria-expanded', 'false');
      });
    });
  }

  function currentCards() {
    return buildLaunchpadCards({
      osId: state.os,
      gamePath: state.gamePath,
      useFullPath: state.useFullPath,
      binPath: state.binPath,
      bridgeUrl: state.bridgeUrl
    });
  }

  function renderOsAndPresets() {
    els.osPills.innerHTML = '';
    OS_LIST.forEach((os) => {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'seg-btn';
      btn.setAttribute('aria-pressed', String(os.id === state.os));
      btn.textContent = os.label;
      btn.addEventListener('click', () => {
        const prevPresets = OS_META[state.os].presets.map((p) => p.path);
        const wasPreset = prevPresets.includes(state.gamePath);
        state.os = os.id;
        safeSet(STORAGE_KEYS.os, state.os);
        if (wasPreset || !state.gamePath.trim()) {
          state.gamePath = OS_META[state.os].presets[0].path;
          els.pathInput.value = state.gamePath;
        }
        state.binPath =
          safeGet(`${STORAGE_KEYS.binPathPrefix}${state.os}`) || OS_META[state.os].defaultFullBinPath;
        els.binPathInput.value = state.binPath;
        renderAllDynamic();
      });
      els.osPills.appendChild(btn);
    });

    els.presetRow.innerHTML = '';
    OS_META[state.os].presets.forEach((p) => {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = `preset-btn${state.gamePath === p.path ? ' is-active' : ''}`;
      btn.textContent = p.label;
      btn.addEventListener('click', () => {
        state.gamePath = p.path;
        els.pathInput.value = p.path;
        renderAllDynamic();
      });
      els.presetRow.appendChild(btn);
    });

    const osMeta = OS_META[state.os];
    els.binPathRow.hidden = !state.useFullPath;
    els.binWhichBtn.textContent = `Copy ${osMeta.whichBinCmd}`;
    els.prereqCmd.textContent = osMeta.defaultInstallCmd;
    els.prereqContent.hidden = state.prereqDismissed;
    els.prereqDone.hidden = !state.prereqDismissed;
    els.prereqToggle.textContent = state.prereqDismissed ? 'Show installer' : 'Already installed';
  }

  function renderFilters(cards) {
    els.filterRow.innerHTML = '';
    FILTER_DEFS.forEach((f) => {
      const count =
        f.id === 'all' ? cards.length : cards.filter((c) => c.categories.includes(f.id)).length;
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'filter-btn';
      btn.setAttribute('aria-pressed', String(f.id === state.filter));
      btn.textContent = f.id === 'all' || f.id === 'oneclick' ? `${f.label} (${count})` : f.label;
      btn.addEventListener('click', () => {
        state.filter = f.id;
        renderFilters(currentCards());
        renderCards();
      });
      els.filterRow.appendChild(btn);
    });
  }

  function focusBridgePanel(provider, copyBtn, cmdText) {
    state.activeGuide = provider;
    state.waitingForBridge = true;
    renderBridgeAndSmoke();
    if (copyBtn && cmdText) {
      copyText(cmdText, copyBtn, els.live, 'Bridge Copied ↓');
    }
    els.bridgeSection.scrollIntoView({ behavior: 'smooth', block: 'start' });
    setBridgeStatus(
      '1-command bridge copied. Paste and run it in your terminal, then click <strong>Detect local kq</strong>.',
      ''
    );
    window.setTimeout(() => {
      els.bridgeDetectBtn.focus({ preventScroll: true });
    }, 350);
  }

  function renderCards(cardsArg) {
    const cards = cardsArg || currentCards();
    const visible =
      state.filter === 'all' ? cards : cards.filter((c) => c.categories.includes(state.filter));

    els.cardsGrid.innerHTML = '';
    visible.forEach((card) => {
      const article = document.createElement('article');
      article.className = `app-card${card.badgeKind === 'oneclick' ? ' is-native' : ''}`;
      article.dataset.cardId = card.id;

      const badgeClass =
        card.badgeKind === 'oneclick'
          ? 'proto-badge is-oneclick'
          : card.badgeKind === 'web'
            ? 'proto-badge is-web'
            : 'proto-badge';

      article.innerHTML = `
        <div class="card-head">
          <div class="card-id">
            <span class="app-glyph" aria-hidden="true">${escapeHtml(card.glyph)}</span>
            <div class="card-titles">
              <h2>${escapeHtml(card.name)}</h2>
              <div class="card-sub">${escapeHtml(card.sub)}</div>
            </div>
          </div>
          <span class="${badgeClass}">${escapeHtml(card.badge)}</span>
        </div>
        <p class="card-desc">${escapeHtml(card.desc)}</p>
      `;

      const actions = document.createElement('div');
      actions.className = 'card-actions';

      // Primary action
      if (card.primary.kind === 'link' || card.primary.kind === 'link-copy') {
        const a = document.createElement('a');
        a.className = `btn card-primary${card.badgeKind === 'oneclick' ? '' : ' accent'}`;
        a.href = card.primary.href;
        a.textContent = card.primary.label;
        if (card.primary.download) a.setAttribute('download', card.primary.download);
        if (card.primary.external) {
          a.target = '_blank';
          a.rel = 'noopener noreferrer';
        }
        if (card.primary.kind === 'link-copy') {
          a.addEventListener('click', () => {
            copyText(card.primary.copyText, a, els.live, 'URL Copied — Opening');
          });
        }
        actions.appendChild(a);
      } else if (card.primary.kind === 'start-bridge') {
        const btn = document.createElement('button');
        btn.type = 'button';
        btn.className = 'btn accent card-primary';
        btn.textContent = card.primary.label;
        btn.addEventListener('click', () => {
          focusBridgePanel(card.primary.targetProvider, btn, card.primary.copyText);
        });
        actions.appendChild(btn);
      } else {
        const btn = document.createElement('button');
        btn.type = 'button';
        btn.className = 'btn secondary card-primary';
        btn.textContent = card.primary.label;
        btn.addEventListener('click', () => copyText(card.primary.text, btn, els.live));
        actions.appendChild(btn);
      }

      // Secondary actions
      if (card.secondaries && card.secondaries.length) {
        const sec = document.createElement('div');
        sec.className = 'card-secondary';
        card.secondaries.forEach((s) => {
          if (s.kind === 'link' || s.kind === 'anchor') {
            const a = document.createElement('a');
            a.className = 'btn-xs';
            a.href = s.href;
            a.textContent = s.label;
            if (s.external) {
              a.target = '_blank';
              a.rel = 'noopener noreferrer';
            }
            sec.appendChild(a);
          } else if (s.kind === 'download') {
            const b = document.createElement('button');
            b.type = 'button';
            b.className = 'btn-xs';
            b.textContent = s.label;
            b.addEventListener('click', () => downloadJson(s.filename, s.content));
            sec.appendChild(b);
          } else {
            const b = document.createElement('button');
            b.type = 'button';
            b.className = 'btn-xs';
            b.textContent = s.label;
            b.addEventListener('click', () => copyText(s.text, b, els.live));
            sec.appendChild(b);
          }
        });
        actions.appendChild(sec);
      }

      article.appendChild(actions);

      // Collapsible snippet preview
      const det = document.createElement('details');
      det.className = 'card-details';
      const sum = document.createElement('summary');
      sum.textContent = 'Show config / CLI';
      det.appendChild(sum);

      const snip = document.createElement('div');
      snip.className = 'card-snippet';

      const snipBar = document.createElement('div');
      snipBar.className = 'card-snippet-bar';
      const lbl = document.createElement('span');
      lbl.textContent = card.snippetLabel;
      const cp = document.createElement('button');
      cp.type = 'button';
      cp.className = 'btn-xs';
      cp.textContent = 'Copy';
      cp.addEventListener('click', () => copyText(card.snippet, cp, els.live));
      snipBar.appendChild(lbl);
      snipBar.appendChild(cp);

      const pre = document.createElement('pre');
      const code = document.createElement('code');
      code.textContent = card.snippet;
      pre.appendChild(code);

      snip.appendChild(snipBar);
      snip.appendChild(pre);
      det.appendChild(snip);
      article.appendChild(det);

      els.cardsGrid.appendChild(article);
    });
  }

  function renderBridgeAndSmoke() {
    const osMeta = OS_META[state.os];
    const cleanPath = state.gamePath.trim() || osMeta.presets[0].path;
    const cmd = resolveBinCmd({
      osId: state.os,
      useFullPath: state.useFullPath,
      binPath: state.binPath
    });
    const tunnelCmd = buildBridgeCommand({
      osId: state.os,
      gamePath: cleanPath,
      useFullPath: state.useFullPath,
      binPath: state.binPath
    });
    const httpCmd = buildHttpBridgeCommand({
      osId: state.os,
      gamePath: cleanPath,
      useFullPath: state.useFullPath,
      binPath: state.binPath
    });

    els.bridgeCmdPre.textContent = tunnelCmd;
    els.bridgeCfInstall.textContent = osMeta.cloudflaredInstall;
    els.bridgeHttpInline.textContent = httpCmd;
    els.bridgeHttpCopy.dataset.copyCmd = httpCmd;

    const validPublic = isValidPublicHttpsUrl(state.bridgeUrl);
    const hasEndpoint = Boolean(validPublic);

    if (hasEndpoint) {
      els.bridgeClaudeBtn.href = CLAUDE_CONNECTORS_URL;
      els.bridgeChatgptBtn.href = CHATGPT_CONNECTORS_URL;
      els.bridgeClaudeBtn.removeAttribute('role');
      els.bridgeChatgptBtn.removeAttribute('role');
      els.bridgeClaudeBtn.removeAttribute('tabindex');
      els.bridgeChatgptBtn.removeAttribute('tabindex');
    } else {
      els.bridgeClaudeBtn.removeAttribute('href');
      els.bridgeChatgptBtn.removeAttribute('href');
      els.bridgeClaudeBtn.setAttribute('role', 'button');
      els.bridgeChatgptBtn.setAttribute('role', 'button');
      els.bridgeClaudeBtn.setAttribute('tabindex', '0');
      els.bridgeChatgptBtn.setAttribute('tabindex', '0');
    }
    els.bridgeClaudeBtn.setAttribute('aria-disabled', String(!hasEndpoint));
    els.bridgeChatgptBtn.setAttribute('aria-disabled', String(!hasEndpoint));
    els.bridgeClaudeBtn.dataset.copyUrl = validPublic || '';
    els.bridgeChatgptBtn.dataset.copyUrl = validPublic || '';

    els.guideClaude.classList.toggle('is-highlighted', state.activeGuide === 'claude');
    els.guideChatgpt.classList.toggle('is-highlighted', state.activeGuide === 'chatgpt');

    const smokeCmd = cmd.includes(' ')
      ? state.os === 'windows'
        ? `& "${cmd}"`
        : shellQuotePosix(cmd)
      : cmd;
    els.smokePre.textContent =
      state.os === 'windows'
        ? `@'\n{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"cli","version":"0"}}}\n{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"kq_info","arguments":{}}}\n'@ | ${smokeCmd} mcp -i "${cleanPath}"`
        : `printf '%s\\n' \\\n  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"cli","version":"0"}}}' \\\n  '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"kq_info","arguments":{}}}' \\\n  | ${smokeCmd} mcp -i ${shellQuotePosix(cleanPath)}`;
  }

  async function probeMcpEndpoint(rawUrl) {
    const endpoint = isValidHttpEndpoint(rawUrl);
    if (!endpoint) {
      setBridgeStatus(
        'Enter a valid <code>https://.../mcp</code> URL (or <code>http://127.0.0.1:8765/mcp</code> for local testing).',
        'warn'
      );
      return false;
    }

    setBridgeStatus(`Testing MCP handshake at <code>${escapeHtml(endpoint)}</code>…`, '');

    const controller = new AbortController();
    const timer = window.setTimeout(() => controller.abort(), 5000);
    try {
      const initRes = await fetch(endpoint, {
        method: 'POST',
        signal: controller.signal,
        headers: {
          'Content-Type': 'application/json',
          Accept: 'application/json, text/event-stream'
        },
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 1,
          method: 'initialize',
          params: {
            protocolVersion: '2025-11-25',
            capabilities: {},
            clientInfo: { name: 'kotor-mcp-launchpad', version: '0.5.0' }
          }
        })
      });

      if (!initRes.ok) {
        setBridgeStatus(
          `Endpoint returned HTTP ${initRes.status}. Verify the URL ends with <code>/mcp</code> and <code>kq mcp</code> is running.`,
          'warn'
        );
        return false;
      }

      const sessionId = initRes.headers.get('Mcp-Session-Id');
      await initRes.text().catch(() => {});
      const headers = {
        'Content-Type': 'application/json',
        Accept: 'application/json, text/event-stream'
      };
      if (sessionId) {
        headers['Mcp-Session-Id'] = sessionId;
      }

      const notifRes = await fetch(endpoint, {
        method: 'POST',
        signal: controller.signal,
        headers,
        body: JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' })
      });
      await notifRes.text().catch(() => {});

      const listRes = await fetch(endpoint, {
        method: 'POST',
        signal: controller.signal,
        headers,
        body: JSON.stringify({ jsonrpc: '2.0', id: 2, method: 'tools/list' })
      });

      if (!listRes.ok) {
        setBridgeStatus(`<code>tools/list</code> returned HTTP ${listRes.status}.`, 'warn');
        return false;
      }

      const rawText = await listRes.text();
      const jsonText = rawText.startsWith('event:') || rawText.includes('\ndata:')
        ? rawText
            .split('\n')
            .filter((l) => l.startsWith('data:'))
            .map((l) => l.slice(5).trim())
            .join('\n')
        : rawText;
      const listJson = JSON.parse(jsonText);
      const tools = listJson?.result?.tools || [];
      if (!tools.length) {
        setBridgeStatus('Connected, but <code>tools/list</code> returned 0 tools.', 'warn');
        return false;
      }

      setBridgeStatus(
        `<strong>LIVE · ${tools.length} read-only tools verified</strong> at <code>${escapeHtml(endpoint)}</code>. Click a connector button below.`,
        'ok'
      );
      return true;
    } catch (err) {
      setBridgeStatus(
        `Could not reach <code>${escapeHtml(endpoint)}</code> (${escapeHtml(err.message || 'network error')}).`,
        'warn'
      );
      return false;
    } finally {
      window.clearTimeout(timer);
    }
  }

  async function detectLocalBridge({ silent = false } = {}) {
    const controller = new AbortController();
    const timer = window.setTimeout(() => controller.abort(), 2000);
    if (!silent) {
      setBridgeStatus(`Checking <code>${escapeHtml(localStatusUrl)}</code>…`, '');
    }
    try {
      const res = await fetch(localStatusUrl, { signal: controller.signal });
      if (!res.ok) {
        throw new Error(`HTTP ${res.status}`);
      }
      const data = await res.json();
      state.localBridgeUrl = data.localUrl || `http://127.0.0.1:${bridgePort}/mcp`;

      const publicUrl = isValidPublicHttpsUrl(data.publicUrl);
      if (publicUrl) {
        state.bridgeUrl = publicUrl;
        state.waitingForBridge = false;
        els.bridgeUrlInput.value = publicUrl;
        safeSet(STORAGE_KEYS.bridgeUrl, publicUrl);
        renderAllDynamic();
        await probeMcpEndpoint(publicUrl);
        return true;
      }

      if (data.tunnelError) {
        setBridgeStatus(
          `Local <code>kq</code> is running at <code>${escapeHtml(state.localBridgeUrl)}</code>, but the tunnel reported: ${escapeHtml(data.tunnelError)}`,
          'warn'
        );
        return false;
      }

      setBridgeStatus(
        `Local <code>kq</code> detected at <code>${escapeHtml(state.localBridgeUrl)}</code> (no public HTTPS tunnel yet). Run with <code>--tunnel</code> or paste your ngrok/Tailscale <code>https://.../mcp</code> URL.`,
        'warn'
      );
      return false;
    } catch {
      state.localBridgeUrl = null;
      if (!silent) {
        setBridgeStatus(
          `No local <code>kq mcp --tunnel</code> or <code>--http</code> bridge detected on <code>127.0.0.1:${bridgePort}</code> yet. Run Step 1 first.`,
          'warn'
        );
      }
      return false;
    } finally {
      window.clearTimeout(timer);
    }
  }

  function renderStatic() {
    els.verifyPills.innerHTML = '';
    VERIFY_PROMPTS.forEach((vp) => {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'btn-xs';
      btn.textContent = `Copy: ${vp.label}`;
      btn.addEventListener('click', () => copyText(vp.prompt, btn, els.live));
      els.verifyPills.appendChild(btn);
    });
    els.verifyClaudeLink.href = `https://claude.ai/new?q=${encodeURIComponent(VERIFY_PROMPTS[0].prompt)}`;
    els.verifyChatgptLink.href = `https://chatgpt.com/?q=${encodeURIComponent(VERIFY_PROMPTS[0].prompt)}`;

    els.refToolsGrid.innerHTML = TOOLS.map(
      ([name, desc]) => `
      <div class="ref-tool">
        <code>${escapeHtml(name)}</code>
        <p>${escapeHtml(desc)}</p>
      </div>
    `
    ).join('');

    els.formatsBody.innerHTML = FORMATS.map(
      ([fmt, exts, out]) => `
      <tr>
        <td><strong>${escapeHtml(fmt)}</strong></td>
        <td><code>${escapeHtml(exts)}</code></td>
        <td>${escapeHtml(out)}</td>
      </tr>
    `
    ).join('');
  }

  function renderAllDynamic() {
    const cards = currentCards();
    renderOsAndPresets();
    renderFilters(cards);
    renderCards(cards);
    renderBridgeAndSmoke();
  }

  /* Bind controls */
  els.pathInput.value = state.gamePath;
  els.fullPathToggle.checked = state.useFullPath;
  els.binPathInput.value = state.binPath;
  els.bridgeUrlInput.value = state.bridgeUrl;

  els.pathInput.addEventListener('input', () => {
    state.gamePath = els.pathInput.value;
    renderAllDynamic();
  });

  els.fullPathToggle.addEventListener('change', () => {
    state.useFullPath = els.fullPathToggle.checked;
    safeSet(STORAGE_KEYS.fullPath, String(state.useFullPath));
    renderAllDynamic();
  });

  els.binPathInput.addEventListener('input', () => {
    state.binPath = els.binPathInput.value;
    safeSet(`${STORAGE_KEYS.binPathPrefix}${state.os}`, state.binPath);
    renderAllDynamic();
  });

  els.binWhichBtn.addEventListener('click', () => {
    copyText(OS_META[state.os].whichBinCmd, els.binWhichBtn, els.live);
  });

  els.bridgeUrlInput.addEventListener('input', () => {
    state.bridgeUrl = els.bridgeUrlInput.value;
    const valid = isValidPublicHttpsUrl(state.bridgeUrl);
    if (valid) {
      safeSet(STORAGE_KEYS.bridgeUrl, valid);
      setBridgeStatus(
        `HTTPS URL ready: <code>${escapeHtml(valid)}</code>. Click <strong>Test endpoint</strong> or a connector button below.`,
        'ok'
      );
    } else if (!state.bridgeUrl.trim()) {
      safeSet(STORAGE_KEYS.bridgeUrl, '');
      setBridgeStatus(
        'Waiting for a live HTTPS tunnel URL. Run Step 1, then click <strong>Detect local kq</strong>.',
        ''
      );
    } else {
      safeSet(STORAGE_KEYS.bridgeUrl, '');
      setBridgeStatus(
        'Cloud web chats require a public <code>https://.../mcp</code> URL (not localhost or a placeholder).',
        'warn'
      );
    }
    const cards = currentCards();
    renderFilters(cards);
    renderCards(cards);
    renderBridgeAndSmoke();
  });

  els.prereqCopy.addEventListener('click', () =>
    copyText(OS_META[state.os].defaultInstallCmd, els.prereqCopy, els.live)
  );
  els.prereqCargo.addEventListener('click', () =>
    copyText(OS_META[state.os].altInstallCmd, els.prereqCargo, els.live)
  );
  els.prereqToggle.addEventListener('click', () => {
    state.prereqDismissed = !state.prereqDismissed;
    renderOsAndPresets();
  });

  els.bridgeCmdCopy.addEventListener('click', () => {
    state.waitingForBridge = true;
    copyText(els.bridgeCmdPre.textContent, els.bridgeCmdCopy, els.live);
  });
  els.bridgeHttpCopy.addEventListener('click', () => {
    state.waitingForBridge = true;
    copyText(els.bridgeHttpCopy.dataset.copyCmd || '', els.bridgeHttpCopy, els.live);
  });
  els.bridgeDetectBtn.addEventListener('click', () => detectLocalBridge({ silent: false }));
  els.bridgeTestBtn.addEventListener('click', () => {
    const target = els.bridgeUrlInput.value.trim() || state.localBridgeUrl || '';
    probeMcpEndpoint(target);
  });

  function handleProtectedBridgeClick(ev, btn) {
    const url = btn.dataset.copyUrl || '';
    if (!url) {
      ev.preventDefault();
      setBridgeStatus(
        'Start Step 1 (or paste a real <code>https://.../mcp</code> URL) before opening the cloud connector.',
        'warn'
      );
      els.bridgeUrlInput.focus();
      return;
    }
    copyText(url, btn, els.live, 'URL Copied — Opening');
  }

  els.bridgeClaudeBtn.addEventListener('click', (ev) =>
    handleProtectedBridgeClick(ev, els.bridgeClaudeBtn)
  );
  els.bridgeChatgptBtn.addEventListener('click', (ev) =>
    handleProtectedBridgeClick(ev, els.bridgeChatgptBtn)
  );
  [els.bridgeClaudeBtn, els.bridgeChatgptBtn].forEach((btn) => {
    btn.addEventListener('keydown', (ev) => {
      if ((ev.key === 'Enter' || ev.key === ' ') && !btn.dataset.copyUrl) {
        handleProtectedBridgeClick(ev, btn);
      }
    });
  });

  els.smokeCopy.addEventListener('click', () =>
    copyText(els.smokePre.textContent, els.smokeCopy, els.live)
  );

  window.addEventListener('focus', () => {
    if (state.waitingForBridge && !isValidPublicHttpsUrl(state.bridgeUrl)) {
      detectLocalBridge({ silent: true });
    }
  });
  document.addEventListener('visibilitychange', () => {
    if (
      document.visibilityState === 'visible' &&
      state.waitingForBridge &&
      !isValidPublicHttpsUrl(state.bridgeUrl)
    ) {
      detectLocalBridge({ silent: true });
    }
  });

  renderStatic();
  renderAllDynamic();
  if (state.bridgeUrl) {
    setBridgeStatus(
      `Saved HTTPS URL loaded: <code>${escapeHtml(state.bridgeUrl)}</code>. Click <strong>Test endpoint</strong> to verify.`,
      'ok'
    );
  } else if (params.has('bridgePort')) {
    detectLocalBridge({ silent: true });
  }
});
