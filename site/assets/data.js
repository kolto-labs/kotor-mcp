export const REPO_URL = 'https://github.com/kolto-labs/kotor-mcp';
export const INSTALL_SH_URL =
  'https://raw.githubusercontent.com/kolto-labs/kotor-mcp/main/scripts/install.sh';
export const INSTALL_PS1_URL =
  'https://raw.githubusercontent.com/kolto-labs/kotor-mcp/main/scripts/install.ps1';
export const MCPB_DOWNLOAD_PATH = 'downloads/kotor-mcp.mcpb';
export const CLAUDE_CONNECTORS_URL =
  'https://claude.ai/settings/connectors?modal=add-custom-connector';
export const CHATGPT_CONNECTORS_URL = 'https://chatgpt.com/#settings/Connectors';

export const OS_LIST = [
  { id: 'windows', label: 'Windows' },
  { id: 'macos', label: 'macOS' },
  { id: 'linux', label: 'Linux' }
];

export const OS_META = {
  windows: {
    label: 'Windows',
    defaultInstallCmd: `powershell -ExecutionPolicy ByPass -c "irm ${INSTALL_PS1_URL} | iex"`,
    altInstallCmd: `cargo install --git ${REPO_URL} --locked`,
    defaultFullBinPath: 'C:\\Users\\you\\.local\\bin\\kq.exe',
    whichBinCmd: 'where.exe kq',
    cloudflaredInstall: 'winget install Cloudflare.cloudflared',
    gooseConfigPath: '%APPDATA%\\Block\\goose\\config\\config.yaml',
    presets: [
      {
        label: 'KotOR I (Steam)',
        path: 'C:\\Program Files (x86)\\Steam\\steamapps\\common\\swkotor'
      },
      {
        label: 'KotOR II (Steam)',
        path: 'C:\\Program Files (x86)\\Steam\\steamapps\\common\\Knights of the Old Republic II'
      },
      {
        label: 'KotOR I (GOG)',
        path: 'C:\\GOG Games\\Star Wars - KotOR'
      },
      {
        label: 'KotOR II (GOG)',
        path: 'C:\\GOG Games\\Star Wars - KotOR2'
      }
    ]
  },
  macos: {
    label: 'macOS',
    defaultInstallCmd: `curl -LsSf ${INSTALL_SH_URL} | sh`,
    altInstallCmd: `cargo install --git ${REPO_URL} --locked`,
    defaultFullBinPath: '/Users/you/.local/bin/kq',
    whichBinCmd: 'which kq',
    cloudflaredInstall: 'brew install cloudflared',
    gooseConfigPath: '~/.config/goose/config.yaml',
    presets: [
      {
        label: 'KotOR I (Steam)',
        path: '~/Library/Application Support/Steam/steamapps/common/swkotor/Knights of the Old Republic.app/Contents/KOTOR Data'
      },
      {
        label: 'KotOR II (Steam)',
        path: '~/Library/Application Support/Steam/steamapps/common/Knights of the Old Republic II/KOTOR2.app/Contents/GameData'
      }
    ]
  },
  linux: {
    label: 'Linux',
    defaultInstallCmd: `curl -LsSf ${INSTALL_SH_URL} | sh`,
    altInstallCmd: `cargo install --git ${REPO_URL} --locked`,
    defaultFullBinPath: '/home/you/.local/bin/kq',
    whichBinCmd: 'which kq',
    cloudflaredInstall: 'sudo apt install cloudflared (or developers.cloudflare.com)',
    gooseConfigPath: '~/.config/goose/config.yaml',
    presets: [
      {
        label: 'KotOR I (Steam)',
        path: '~/.local/share/Steam/steamapps/common/swkotor'
      },
      {
        label: 'KotOR II (Steam)',
        path: '~/.local/share/Steam/steamapps/common/Knights of the Old Republic II'
      }
    ]
  }
};

export function shellQuotePosix(s) {
  return `'${String(s).replace(/'/g, "'\\''")}'`;
}

export function shellQuoteDouble(s) {
  return `"${String(s).replace(/\\/g, '\\\\').replace(/"/g, '\\"')}"`;
}

export function tomlBasicString(s) {
  return `"${String(s).replace(/\\/g, '\\\\').replace(/"/g, '\\"')}"`;
}

export function yamlDoubleString(s) {
  return `"${String(s).replace(/\\/g, '\\\\').replace(/"/g, '\\"')}"`;
}

export function toBase64Utf8(str) {
  const bytes = new TextEncoder().encode(str);
  let bin = '';
  for (let i = 0; i < bytes.length; i += 1) {
    bin += String.fromCharCode(bytes[i]);
  }
  return btoa(bin);
}

const PLACEHOLDER_HOSTS = new Set([
  'localhost',
  '127.0.0.1',
  '0.0.0.0',
  '::1',
  '[::1]',
  'example.com',
  'example.trycloudflare.com',
  'your-tunnel.trycloudflare.com'
]);

export function isValidPublicHttpsUrl(raw) {
  const trimmed = String(raw || '').trim();
  if (!trimmed) return null;
  let parsed;
  try {
    parsed = new URL(trimmed);
  } catch {
    return null;
  }
  if (parsed.protocol !== 'https:') return null;
  const host = parsed.hostname.toLowerCase();
  if (!host || PLACEHOLDER_HOSTS.has(host)) return null;
  if (host.endsWith('.example') || host.endsWith('.invalid') || host.endsWith('.localhost')) {
    return null;
  }
  return parsed.toString();
}

export function isValidHttpEndpoint(raw) {
  const pub = isValidPublicHttpsUrl(raw);
  if (pub) return pub;
  const trimmed = String(raw || '').trim();
  if (!trimmed) return null;
  let parsed;
  try {
    parsed = new URL(trimmed);
  } catch {
    return null;
  }
  if (parsed.protocol !== 'http:') return null;
  const host = parsed.hostname.toLowerCase();
  if (host === '127.0.0.1' || host === 'localhost' || host === '[::1]') {
    return parsed.toString();
  }
  return null;
}

export function resolveBinCmd({ osId, useFullPath, binPath }) {
  const os = OS_META[osId] || OS_META.windows;
  if (!useFullPath) return 'kq';
  return (binPath || '').trim() || os.defaultFullBinPath;
}

export function buildMcpServerObj(command, gamePath) {
  return {
    command,
    args: ['mcp'],
    env: {
      KQ_INSTALL: gamePath
    }
  };
}

export function buildBridgeCommand({ osId, gamePath, useFullPath, binPath }) {
  const cmd = resolveBinCmd({ osId, useFullPath, binPath });
  if (osId === 'windows') {
    const cmdPart = cmd.includes(' ') ? `& "${cmd}"` : cmd;
    return `${cmdPart} mcp --tunnel -i "${gamePath}"`;
  }
  const cmdPart = cmd.includes(' ') ? shellQuotePosix(cmd) : cmd;
  return `${cmdPart} mcp --tunnel -i ${shellQuotePosix(gamePath)}`;
}

export function buildHttpBridgeCommand({ osId, gamePath, useFullPath, binPath }) {
  const cmd = resolveBinCmd({ osId, useFullPath, binPath });
  if (osId === 'windows') {
    const cmdPart = cmd.includes(' ') ? `& "${cmd}"` : cmd;
    return `${cmdPart} mcp --http -i "${gamePath}"`;
  }
  const cmdPart = cmd.includes(' ') ? shellQuotePosix(cmd) : cmd;
  return `${cmdPart} mcp --http -i ${shellQuotePosix(gamePath)}`;
}

export const VERIFY_PROMPTS = [
  {
    label: 'Check appearance.2da',
    prompt:
      'Run kq_info on my KotOR install, then run kq_which on appearance.2da and tell me which copy actually loads.'
  },
  {
    label: 'Search Taris dialogues',
    prompt:
      'Use kq_grep to find every .dlg dialogue in Taris modules mentioning Bastila and quote the exact EntryList field path.'
  },
  {
    label: 'Audit Override mods',
    prompt:
      'Run kq_graph with source "override" and no_assets true to list any shadowed files or missing references in my Override folder.'
  },
  {
    label: 'Preview edit (dry-run)',
    prompt:
      'Use kq_set on n_bastila.utc with path "HitPoints", value "120", and dry_run true so I can review the kq-delta-1 diff before writing.'
  }
];

function buildGooseUri({ cmd, cleanPath }) {
  const pairs = [
    ['cmd', cmd],
    ['arg', 'mcp'],
    ['arg', '-i'],
    ['arg', cleanPath],
    ['id', 'kq'],
    ['name', 'kotor-mcp'],
    ['description', 'Query and edit KotOR I & II installs in place'],
    ['timeout', '300']
  ];
  return `goose://extension?${pairs
    .map(([k, v]) => `${encodeURIComponent(k)}=${encodeURIComponent(v)}`)
    .join('&')}`;
}

export function buildLaunchpadCards({ osId, gamePath, useFullPath, binPath, bridgeUrl }) {
  const os = OS_META[osId] || OS_META.windows;
  const cmd = resolveBinCmd({ osId, useFullPath, binPath });
  const cleanPath = (gamePath || '').trim() || os.presets[0].path;
  const validBridgeUrl = isValidPublicHttpsUrl(bridgeUrl);

  const stdioConfig = buildMcpServerObj(cmd, cleanPath);
  const stdioJsonStr = JSON.stringify(stdioConfig);
  const stdioB64 = encodeURIComponent(toBase64Utf8(stdioJsonStr));

  const mcpServersJson = JSON.stringify({ mcpServers: { kq: stdioConfig } }, null, 2);

  // VS Code URL-encoded JSON payload
  const vsCodePayloadObj = {
    name: 'kq',
    type: 'stdio',
    command: cmd,
    args: ['mcp'],
    env: { KQ_INSTALL: cleanPath }
  };
  const vsCodeEncoded = encodeURIComponent(JSON.stringify(vsCodePayloadObj));
  const vsCodeDirectUrl = `vscode:mcp/install?${vsCodeEncoded}`;
  const vsCodeInsidersUrl = `vscode-insiders:mcp/install?${vsCodeEncoded}`;
  const vsCodeWebUrl = `https://vscode.dev/redirect?url=${encodeURIComponent(vsCodeDirectUrl)}`;
  const vsCodeJson = JSON.stringify(
    {
      servers: {
        kq: {
          type: 'stdio',
          command: cmd,
          args: ['mcp'],
          env: { KQ_INSTALL: cleanPath }
        }
      }
    },
    null,
    2
  );

  // Cursor deeplinks (canonical /install-mcp web redirect without /en/ 308)
  const cursorDirectUrl = `cursor://anysphere.cursor-deeplink/mcp/install?name=kq&config=${stdioB64}`;
  const cursorWebUrl = `https://cursor.com/install-mcp?name=kq&config=${stdioB64}`;

  // LM Studio deeplinks (official /add-mcp web page)
  const lmStudioDirectUrl = `lmstudio://add_mcp?name=kq&config=${stdioB64}`;
  const lmStudioWebUrl = `https://lmstudio.ai/add-mcp?name=kq&config=${stdioB64}`;

  // Goose deeplink (RFC 3986 %20 encoding, never +) + config.yaml
  const gooseUrl = buildGooseUri({ cmd, cleanPath });
  const gooseYaml = [
    'extensions:',
    '  kq:',
    '    name: kotor-mcp',
    '    type: stdio',
    `    cmd: ${yamlDoubleString(cmd)}`,
    '    args:',
    '      - "mcp"',
    '      - "-i"',
    `      - ${yamlDoubleString(cleanPath)}`,
    '    enabled: true',
    '    timeout: 300',
    '    description: "Query and edit KotOR I & II installs in place"'
  ].join('\n');

  // Claude.ai & ChatGPT prompts
  const claudeTestUrl = `https://claude.ai/new?q=${encodeURIComponent(VERIFY_PROMPTS[0].prompt)}`;
  const chatgptTestUrl = `https://chatgpt.com/?q=${encodeURIComponent(VERIFY_PROMPTS[0].prompt)}`;

  // Claude Code commands (-s user so kq works across workspaces)
  const claudeCodePlugin = `/plugin marketplace add kolto-labs/kotor-mcp\n/plugin install kq@kolto-labs`;
  const claudeCodeCli =
    osId === 'windows'
      ? `claude mcp add -s user kq -e "KQ_INSTALL=${cleanPath}" -- ${cmd.includes(' ') ? `"${cmd}"` : cmd} mcp`
      : `claude mcp add -s user kq -e ${shellQuotePosix(`KQ_INSTALL=${cleanPath}`)} -- ${cmd.includes(' ') ? shellQuotePosix(cmd) : cmd} mcp`;

  // Gemini CLI commands (-s user so kq works everywhere)
  const geminiExtCmd = `gemini extensions install ${REPO_URL}`;
  const geminiAddCmd =
    osId === 'windows'
      ? `gemini mcp add -s user kq -e "KQ_INSTALL=${cleanPath}" ${cmd.includes(' ') ? `"${cmd}"` : cmd} mcp`
      : `gemini mcp add -s user kq -e ${shellQuotePosix(`KQ_INSTALL=${cleanPath}`)} ${cmd.includes(' ') ? shellQuotePosix(cmd) : cmd} mcp`;

  // Codex CLI + TOML
  const codexAddCmd =
    osId === 'windows'
      ? `codex mcp add kq --env "KQ_INSTALL=${cleanPath}" -- ${cmd.includes(' ') ? `"${cmd}"` : cmd} mcp`
      : `codex mcp add kq --env ${shellQuotePosix(`KQ_INSTALL=${cleanPath}`)} -- ${cmd.includes(' ') ? shellQuotePosix(cmd) : cmd} mcp`;
  const codexToml = [
    '[mcp_servers.kq]',
    `command = ${tomlBasicString(cmd)}`,
    'args = ["mcp"]',
    `env = { KQ_INSTALL = ${tomlBasicString(cleanPath)} }`
  ].join('\n');

  // Universal npx add-mcp (--env avoids space-splitting bug) + agent self-setup prompt
  const addMcpCmd =
    osId === 'windows'
      ? `npx -y add-mcp "${cmd.includes(' ') ? `"${cmd}"` : cmd} mcp" --name kq --env "KQ_INSTALL=${cleanPath}" -g`
      : `npx -y add-mcp ${shellQuotePosix(`${cmd.includes(' ') ? shellQuoteDouble(cmd) : cmd} mcp`)} --name kq --env ${shellQuotePosix(`KQ_INSTALL=${cleanPath}`)} -g`;

  const selfSetupPrompt = `Install kotor-mcp (kq 0.5.0+) from ${REPO_URL}, register its stdio MCP server \`kq mcp\` with KQ_INSTALL=${cleanPath}, and verify with kq_info.`;

  const bridgeCmd = buildBridgeCommand({ osId, gamePath: cleanPath, useFullPath, binPath });

  const claudeWebCard = validBridgeUrl
    ? {
        id: 'claude-web',
        name: 'Claude.ai (Web)',
        sub: 'Custom Connector Ready',
        glyph: 'CW',
        categories: ['oneclick', 'claude'],
        badge: 'BRIDGE READY',
        badgeKind: 'oneclick',
        desc: 'Copies your live HTTPS MCP URL and opens Claude.ai’s Add custom connector modal.',
        primary: {
          kind: 'link-copy',
          label: 'Copy URL & Add in Claude.ai',
          href: CLAUDE_CONNECTORS_URL,
          copyText: validBridgeUrl,
          external: true
        },
        secondaries: [
          { kind: 'anchor', label: 'Bridge Panel ↓', href: '#web-bridge' },
          { kind: 'link', label: 'Test Prompt', href: claudeTestUrl, external: true }
        ],
        snippetLabel: 'Active MCP endpoint (copied on click)',
        snippet: `${validBridgeUrl}\n\n# In Claude.ai modal:\n# Name: kotor-mcp\n# Remote MCP server URL: ${validBridgeUrl}\n# Auth: None`
      }
    : {
        id: 'claude-web',
        name: 'Claude.ai (Web)',
        sub: '1-Command HTTPS Bridge',
        glyph: 'CW',
        categories: ['claude'],
        badge: '1-CMD BRIDGE',
        badgeKind: 'web',
        desc: 'Cloud web chats need a live HTTPS URL. Click to copy the 1-command bridge and auto-detect your URL below.',
        primary: {
          kind: 'start-bridge',
          targetProvider: 'claude',
          label: '1. Start Bridge for Claude.ai',
          copyText: bridgeCmd
        },
        secondaries: [
          {
            kind: 'link',
            label: 'Open Claude.ai Connectors',
            href: CLAUDE_CONNECTORS_URL,
            external: true
          },
          { kind: 'link', label: 'Test Prompt', href: claudeTestUrl, external: true }
        ],
        snippetLabel: '1-command HTTPS bridge for Claude.ai',
        snippet: bridgeCmd
      };

  const chatgptWebCard = validBridgeUrl
    ? {
        id: 'chatgpt-web',
        name: 'ChatGPT (Web)',
        sub: 'Connectors & Developer Mode',
        glyph: 'GP',
        categories: ['oneclick', 'chatgpt'],
        badge: 'BRIDGE READY',
        badgeKind: 'oneclick',
        desc: 'Copies your live HTTPS MCP URL and opens ChatGPT Connectors (requires Developer Mode on Plus/Pro/Business/Edu).',
        primary: {
          kind: 'link-copy',
          label: 'Copy URL & Open ChatGPT',
          href: CHATGPT_CONNECTORS_URL,
          copyText: validBridgeUrl,
          external: true
        },
        secondaries: [
          { kind: 'anchor', label: 'Bridge Panel ↓', href: '#web-bridge' },
          { kind: 'link', label: 'Test Prompt', href: chatgptTestUrl, external: true }
        ],
        snippetLabel: 'Active MCP endpoint (copied on click)',
        snippet: `${validBridgeUrl}\n\n# In ChatGPT (Developer Mode enabled):\n# Name: kotor-mcp\n# MCP Server URL: ${validBridgeUrl}\n# Authentication: No Auth`
      }
    : {
        id: 'chatgpt-web',
        name: 'ChatGPT (Web)',
        sub: 'Connectors & Developer Mode',
        glyph: 'GP',
        categories: ['chatgpt'],
        badge: '1-CMD BRIDGE',
        badgeKind: 'web',
        desc: 'Requires Developer Mode (Plus/Pro/Business/Edu) and a live HTTPS bridge — zero setup placeholders.',
        primary: {
          kind: 'start-bridge',
          targetProvider: 'chatgpt',
          label: '1. Start Bridge for ChatGPT',
          copyText: bridgeCmd
        },
        secondaries: [
          {
            kind: 'link',
            label: 'Open ChatGPT Settings',
            href: CHATGPT_CONNECTORS_URL,
            external: true
          },
          { kind: 'link', label: 'Test Prompt', href: chatgptTestUrl, external: true }
        ],
        snippetLabel: '1-command HTTPS bridge for ChatGPT',
        snippet: bridgeCmd
      };

  return [
    {
      id: 'cursor',
      name: 'Cursor',
      sub: 'Desktop IDE',
      glyph: 'CU',
      categories: ['oneclick', 'editors'],
      badge: '1-CLICK DIALOG',
      badgeKind: 'oneclick',
      desc: 'Opens Cursor’s native "Install MCP Server?" confirmation with your game folder prefilled.',
      primary: {
        kind: 'link',
        label: 'Add to Cursor',
        href: cursorDirectUrl
      },
      secondaries: [
        { kind: 'link', label: 'Web Link', href: cursorWebUrl, external: true },
        { kind: 'copy', label: 'Copy .cursor/mcp.json', text: mcpServersJson }
      ],
      snippetLabel: '.cursor/mcp.json',
      snippet: mcpServersJson
    },
    {
      id: 'vscode',
      name: 'VS Code',
      sub: 'Copilot MCP',
      glyph: 'VS',
      categories: ['oneclick', 'editors'],
      badge: '1-CLICK DIALOG',
      badgeKind: 'oneclick',
      desc: 'Triggers VS Code’s native MCP trust & install dialog using the top-level servers schema.',
      primary: {
        kind: 'link',
        label: 'Install in VS Code',
        href: vsCodeDirectUrl
      },
      secondaries: [
        { kind: 'link', label: 'Insiders', href: vsCodeInsidersUrl },
        { kind: 'link', label: 'vscode.dev', href: vsCodeWebUrl, external: true },
        { kind: 'copy', label: 'Copy .vscode/mcp.json', text: vsCodeJson }
      ],
      snippetLabel: '.vscode/mcp.json',
      snippet: vsCodeJson
    },
    {
      id: 'claude-desktop',
      name: 'Claude Desktop',
      sub: 'macOS & Windows',
      glyph: 'CD',
      categories: ['oneclick', 'claude'],
      badge: '.MCPB BUNDLE',
      badgeKind: 'oneclick',
      desc: 'Double-click the .mcpb extension to open Claude’s "Install Extension?" modal with a native folder picker.',
      primary: {
        kind: 'link',
        label: 'Download .mcpb Extension',
        href: MCPB_DOWNLOAD_PATH,
        download: 'kotor-mcp.mcpb'
      },
      secondaries: [
        { kind: 'copy', label: 'Copy config.json', text: mcpServersJson },
        {
          kind: 'download',
          label: 'Download JSON',
          filename: 'claude_desktop_config.json',
          content: mcpServersJson
        }
      ],
      snippetLabel:
        osId === 'macos'
          ? '~/Library/Application Support/Claude/claude_desktop_config.json'
          : osId === 'windows'
            ? '%APPDATA%\\Claude\\claude_desktop_config.json'
            : '~/.config/Claude/claude_desktop_config.json',
      snippet: mcpServersJson
    },
    claudeWebCard,
    chatgptWebCard,
    {
      id: 'chatgpt-codex',
      name: 'ChatGPT / Codex CLI',
      sub: 'Local Stdio (No Tunnel)',
      glyph: 'CX',
      categories: ['chatgpt'],
      badge: 'LOCAL STDIO',
      badgeKind: 'std',
      desc: 'Connects ChatGPT’s Codex Desktop & CLI directly to your local kq binary over stdio.',
      primary: {
        kind: 'copy',
        label: 'Copy codex mcp add',
        text: codexAddCmd
      },
      secondaries: [{ kind: 'copy', label: 'Copy config.toml', text: codexToml }],
      snippetLabel:
        osId === 'windows' ? '%USERPROFILE%\\.codex\\config.toml' : '~/.codex/config.toml',
      snippet: `${codexAddCmd}\n\n# Or ~/.codex/config.toml:\n${codexToml}`
    },
    {
      id: 'claude-code',
      name: 'Claude Code',
      sub: 'Plugin + Skills + Explorer',
      glyph: 'CC',
      categories: ['claude'],
      badge: 'PLUGIN',
      badgeKind: 'std',
      desc: 'Installs the MCP server plus 5 KotOR skills (kq-query, review, merge-mods) and kq-explorer.',
      primary: {
        kind: 'copy',
        label: 'Copy Plugin Install',
        text: claudeCodePlugin
      },
      secondaries: [{ kind: 'copy', label: 'Copy claude mcp add', text: claudeCodeCli }],
      snippetLabel: 'Claude Code commands',
      snippet: `${claudeCodePlugin}\n\n# Or user-scoped MCP server only:\n${claudeCodeCli}`
    },
    {
      id: 'gemini-cli',
      name: 'Gemini CLI & Antigravity',
      sub: 'gemini-extension.json',
      glyph: 'GM',
      categories: ['gemini'],
      badge: 'EXTENSION CLI',
      badgeKind: 'std',
      desc: 'Installs directly from the repo’s gemini-extension.json and prompts for your KotOR folder.',
      primary: {
        kind: 'copy',
        label: 'Copy Extension Install',
        text: geminiExtCmd
      },
      secondaries: [
        { kind: 'copy', label: 'Copy gemini mcp add', text: geminiAddCmd },
        { kind: 'copy', label: 'Copy Antigravity JSON', text: mcpServersJson }
      ],
      snippetLabel: 'Gemini CLI & ~/.gemini/antigravity/mcp_config.json',
      snippet: `${geminiExtCmd}\n\n# Or user-scoped MCP server:\n${geminiAddCmd}`
    },
    {
      id: 'lmstudio',
      name: 'LM Studio',
      sub: 'Local Models (v0.3.17+)',
      glyph: 'LM',
      categories: ['oneclick', 'editors'],
      badge: '1-CLICK DIALOG',
      badgeKind: 'oneclick',
      desc: 'Launches LM Studio’s native "Add MCP Server" prompt and writes directly into mcp.json.',
      primary: {
        kind: 'link',
        label: 'Add to LM Studio',
        href: lmStudioDirectUrl
      },
      secondaries: [
        { kind: 'link', label: 'Web Link', href: lmStudioWebUrl, external: true },
        { kind: 'copy', label: 'Copy mcp.json', text: mcpServersJson }
      ],
      snippetLabel: 'lmstudio://add_mcp payload',
      snippet: mcpServersJson
    },
    {
      id: 'goose',
      name: 'Goose (Block)',
      sub: 'Desktop & CLI Agent',
      glyph: 'GS',
      categories: ['oneclick', 'editors'],
      badge: '1-CLICK DIALOG',
      badgeKind: 'oneclick',
      desc: 'Opens Goose’s native extension confirmation dialog with kq mcp and your game path.',
      primary: {
        kind: 'link',
        label: 'Install in Goose',
        href: gooseUrl
      },
      secondaries: [
        { kind: 'copy', label: 'Copy goose:// URI', text: gooseUrl },
        { kind: 'copy', label: 'Copy config.yaml', text: gooseYaml }
      ],
      snippetLabel: os.gooseConfigPath,
      snippet: gooseYaml
    },
    {
      id: 'raycast',
      name: 'Raycast',
      sub: 'Raycast AI (macOS / Win)',
      glyph: 'RC',
      categories: ['editors'],
      badge: 'CONFIG JSON',
      badgeKind: 'std',
      desc: 'Open Raycast → Manage MCP Servers → Show Config File in Finder (or Install MCP Server) and paste this JSON.',
      primary: {
        kind: 'copy',
        label: 'Copy mcp-config.json',
        text: mcpServersJson
      },
      secondaries: [
        {
          kind: 'download',
          label: 'Download JSON',
          filename: 'mcp-config.json',
          content: mcpServersJson
        }
      ],
      snippetLabel: 'Raycast mcp-config.json',
      snippet: mcpServersJson
    },
    {
      id: 'universal',
      name: 'Any Agent (Windsurf, Zed, Cline)',
      sub: 'npx add-mcp + Agent Self-Setup',
      glyph: 'MX',
      categories: ['editors'],
      badge: 'UNIVERSAL CLI',
      badgeKind: 'std',
      desc: 'Detects Windsurf, Zed, Cline, Roo Code, OpenCode, Claude, Cursor & Codex in one command.',
      primary: {
        kind: 'copy',
        label: 'Copy npx add-mcp',
        text: addMcpCmd
      },
      secondaries: [
        { kind: 'copy', label: 'Copy AI Self-Setup Prompt', text: selfSetupPrompt },
        { kind: 'copy', label: 'Copy JSON', text: mcpServersJson }
      ],
      snippetLabel: 'Universal CLI & agent prompt',
      snippet: `${addMcpCmd}\n\n# Or paste into any coding agent:\n${selfSetupPrompt}`
    }
  ];
}

export const TOOLS = [
  ['kq_info', 'Verify the resolved target, detect KotOR I vs II, and count resources by source or type.'],
  ['kq_ls', 'List resources inside BIF, ERF, RIM, MOD, SAV, and Override without extracting anything.'],
  ['kq_which', 'Show every copy of a ResRef in engine precedence order and star the exact loaded copy.'],
  ['kq_cat', 'Decode GFF, 2DA, TLK, decompiled NCS (to NSS), MDL, SSF, LIP, and BWM into text.'],
  ['kq_get', 'Read a single GFF field, 2DA cell, TLK entry, SSF slot, or full decoded resource.'],
  ['kq_export', 'Export a resource as lossless kq-typed-1 JSON, decoded JSON, or 2DA CSV.'],
  ['kq_grep', 'Regex search over decoded resource text, returning exact field paths like EntryList[4].Text.'],
  ['kq_graph', 'Trace live reachability from engine roots to find used, unused, overshadowed, and missing refs.'],
  ['kq_delta', 'Structured field/row diff between two resources, loaded vs shadowed, or two installs.'],
  ['kq_set', 'Update a GFF field, 2DA cell, TLK field, or SSF slot (Override by default, dry_run supported).'],
  ['kq_unset', 'Delete a GFF field/list item, clear a 2DA cell/SSF slot, or remove an archive member.'],
  ['kq_add', 'Append a GFF list struct, 2DA row, TLK entry, or archive member.'],
  ['kq_new', 'Create a blank or cloned GFF, 2DA, TLK, SSF, or archive resource.'],
  ['kq_import', 'Encode kq-typed-1 JSON, 2DA CSV, or native bytes into native KotOR format.'],
  ['kq_pack', 'Pack a directory of resource files into a .mod, .erf, .rim, or .sav archive.'],
  ['kq_unpack', 'Extract all resources from a .mod, .erf, .rim, .sav, or .bif archive into a directory.'],
  ['kq_rm', 'Remove a resource from Override or a writable container archive (with backup).']
];

export const FORMATS = [
  ['GFF', 'utc utd ute uti utm utp uts utt utw dlg are git ifo jrl gui pth fac …', 'Field tree (JSON, gron, outline)'],
  ['2DA', '2da', 'Rows as objects with _row index'],
  ['TLK', 'tlk', 'strref + text + sound ResRef'],
  ['NCS', 'ncs', 'Decompiled NSS source by default; instruction tree via disasm'],
  ['MDL / MDX', 'mdl', 'Model IR (nodes, meshes, controllers, animations)'],
  ['BWM', 'wok dwk pwk', 'Walkmesh vertices, faces, materials, transition edges'],
  ['SSF / LIP / LTR', 'ssf lip ltr', 'Sound-event StrRefs, mouth keyframes, name tables'],
  ['TPC / WAV / BMU', 'tpc wav bmu', 'Dimensions, TXI text, rate, channels (metadata only)'],
  ['Plain text', 'nss lyt vis txi ini txt', 'Passed through directly']
];
