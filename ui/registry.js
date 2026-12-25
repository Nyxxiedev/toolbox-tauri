// Tool catalogue: drives the sidebar, the home dashboard and the Ctrl+K palette.

const S = (body) =>
  `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${body}</svg>`;

export const ICON = {
  home: S('<path d="M3 10.5 12 3l9 7.5"/><path d="M5 9.5V21h14V9.5"/><path d="M9.5 21v-6h5v6"/>'),
  convert: S('<path d="M4 8h13l-3-3"/><path d="M20 16H7l3 3"/><rect x="3" y="3" width="18" height="18" rx="3" opacity=".0"/>'),
  effects: S('<path d="M5 3v4M3 5h4M6 17v4M4 19h4"/><path d="m14 4 6 6-9.5 9.5a2.1 2.1 0 0 1-3-3L17 7"/><path d="m12.5 5.5 6 6"/>'),
  gif: S('<rect x="3" y="4" width="18" height="16" rx="3"/><path d="M10 9.5v5M7 9.5v5M13.5 14.5v-5h3.5M13.5 12h2.5"/>'),
  voice: S('<path d="M12 3a3 3 0 0 0-3 3v6a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3Z"/><path d="M5 11a7 7 0 0 0 14 0"/><path d="M12 18v3M8 21h8"/>'),
  audioclean: S('<path d="M4 10v4M8 6v12M12 3v18M16 7v10M20 10v4"/>'),
  youtube: S('<rect x="2.5" y="5.5" width="19" height="13" rx="4"/><path d="m10 9.2 5 2.8-5 2.8z" fill="currentColor" stroke="none"/>'),
  archive: S('<rect x="3" y="4" width="18" height="5" rx="1.5"/><path d="M5 9v9a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V9"/><path d="M10 13h4"/>'),
  rename: S('<path d="M4 7h9M4 12h6M4 17h9"/><path d="m15 14 3 3-3 3M14 17h5"/>'),
  bgremove: S('<rect x="3" y="3" width="18" height="18" rx="3"/><path d="M3 16 8 11l4 4 3-3 6 6"/><circle cx="15.5" cy="8" r="1.4" fill="currentColor" stroke="none"/><path d="M20 20 4 4" opacity=".0"/>'),
  palette: S('<path d="M12 3a9 9 0 1 0 0 18c1.3 0 2-.8 2-1.8 0-1.5-1.2-2-1.2-3.2 0-1 .8-1.8 2-1.8H17a4 4 0 0 0 4-4.2C20.6 6 16.8 3 12 3Z"/><circle cx="7.8" cy="11" r="1.1" fill="currentColor" stroke="none"/><circle cx="10.5" cy="7.3" r="1.1" fill="currentColor" stroke="none"/><circle cx="15" cy="7.8" r="1.1" fill="currentColor" stroke="none"/>'),
  passwords: S('<rect x="4" y="10" width="16" height="10" rx="2.5"/><path d="M8 10V7a4 4 0 0 1 8 0v3"/><circle cx="12" cy="15" r="1.3" fill="currentColor" stroke="none"/>'),
  crypto: S('<path d="M12 2.5 4.5 6v6c0 4.3 3.1 7.7 7.5 9.5 4.4-1.8 7.5-5.2 7.5-9.5V6L12 2.5Z"/><path d="m9 12 2.2 2.2L15.5 10"/>'),
  texttools: S('<path d="M4 6h16M4 12h10M4 18h13"/><path d="M19 15v6M16 18h6" opacity=".9"/>'),
  qr: S('<rect x="3" y="3" width="7" height="7" rx="1.4"/><rect x="14" y="3" width="7" height="7" rx="1.4"/><rect x="3" y="14" width="7" height="7" rx="1.4"/><path d="M14 14h3v3h-3zM20 14v.01M14 20h3M20 17.5V21"/>'),
  units: S('<path d="M4 7h16v10H4z" opacity="0"/><path d="M3 16 16 3l5 5L8 21z"/><path d="m7.5 11.5 2 2M10.5 8.5l2 2M13.5 5.5l2 2"/>'),
  random: S('<rect x="3" y="3" width="18" height="18" rx="4"/><circle cx="8.3" cy="8.3" r="1.3" fill="currentColor" stroke="none"/><circle cx="15.7" cy="15.7" r="1.3" fill="currentColor" stroke="none"/><circle cx="12" cy="12" r="1.3" fill="currentColor" stroke="none"/><circle cx="15.7" cy="8.3" r="1.3" fill="currentColor" stroke="none"/><circle cx="8.3" cy="15.7" r="1.3" fill="currentColor" stroke="none"/>'),
  python: S('<path d="M12 3c-4.5 0-4.6 2-4.6 2v3h5v1H6.5S3 8.6 3 13s3.1 4.5 3.1 4.5H8v-2.2s-.1-3.1 3.1-3.1h4.8s2.7 0 2.7-2.7V5.4S19 3 12 3Z"/><path d="M12 21c4.5 0 4.6-2 4.6-2v-3h-5v-1h5.9s3.5.4 3.5-4-3.1-4.5-3.1-4.5H16v2.2s.1 3.1-3.1 3.1H8.1s-2.7 0-2.7 2.7v4.1S5 21 12 21Z"/><circle cx="9.2" cy="5.4" r=".7" fill="currentColor" stroke="none"/><circle cx="14.8" cy="18.6" r=".7" fill="currentColor" stroke="none"/>'),
  stream: S('<rect x="2.5" y="4" width="19" height="13" rx="2.5"/><path d="M8 21h8M12 17v4"/><circle cx="12" cy="10.5" r="2.2"/><path d="M8 15a5.5 5.5 0 0 1 8 0M5.6 12.6a9 9 0 0 1 12.8 0" opacity=".8"/>'),
  colorpicker: S('<path d="M19.5 4.5a2.1 2.1 0 0 0-3 0L9 12l-1 4 4-1 7.5-7.5a2.1 2.1 0 0 0 0-3Z"/><path d="m6 17-2.5 2.5"/><path d="M13 8.5 15.5 11"/>'),
  speedtest: S('<path d="M4.5 17a8.5 8.5 0 1 1 15 0"/><path d="m12 13 4-4"/><circle cx="12" cy="13" r="1.3" fill="currentColor" stroke="none"/><path d="M4 20h16"/>'),
};

export const GROUPS = ['Create', 'Files', 'Developer', 'System'];

export const TOOLS = [
  {
    id: 'convert', title: 'File Conversion', group: 'Create', tint: 'amber', icon: 'convert',
    sub: 'Images, audio, video, documents and data files — one at a time or a whole folder.',
    keywords: 'convert image video audio mp3 wav png jpg webp pdf html json csv yaml markdown',
  },
  {
    id: 'effects', title: 'Image Effects', group: 'Create', tint: 'violet', icon: 'effects',
    sub: 'Blur, pixelate, CRT scanlines, glitch, VHS, grain and retro palettes with live preview.',
    keywords: 'effects crt scanlines blur pixelate glitch vhs vignette grain retro palette pico8 gameboy',
  },
  {
    id: 'youtube', title: 'YouTube → MP4 / MP3', group: 'Create', tint: 'rose', icon: 'youtube',
    sub: 'Paste a video link, pick a quality, download it as MP4 or extract MP3.',
    keywords: 'youtube download mp4 mp3 video audio yt-dlp music rip',
  },
  {
    id: 'gif', title: 'GIF Maker', group: 'Create', tint: 'teal', icon: 'gif',
    sub: 'Turn a list of images or a video into a sharp, palette-optimised GIF.',
    keywords: 'gif animation images video loop',
  },
  {
    id: 'voice', title: 'Voice Changer', group: 'Create', tint: 'blue', icon: 'voice',
    sub: 'Pitch shift, robot buzz and echo — presets like Deep, Chipmunk and Monster.',
    keywords: 'voice changer audio pitch robot deep high echo chipmunk monster',
  },
  {
    id: 'audioclean', title: 'Audio Clean-up', group: 'Create', tint: 'green', icon: 'audioclean',
    sub: 'Reduce background noise and normalise loudness for streaming or podcasts.',
    keywords: 'audio noise reduction normalise loudness afftdn loudnorm clean',
  },

  {
    id: 'archive', title: 'Archive Manager', group: 'Files', tint: 'amber', icon: 'archive',
    sub: 'Create, list and safely extract ZIP, TAR and TAR.GZ archives.',
    keywords: 'zip unzip tar gz archive compress extract',
  },
  {
    id: 'rename', title: 'Bulk Rename', group: 'Files', tint: 'teal', icon: 'rename',
    sub: 'Find & replace, prefixes, suffixes and numbering with a live conflict-checked preview.',
    keywords: 'rename bulk files prefix suffix numbering find replace',
  },
  {
    id: 'bgremove', title: 'Background Remover', group: 'Files', tint: 'green', icon: 'bgremove',
    sub: 'Knock out a plain or even background by colour distance and save a transparent PNG.',
    keywords: 'background remover transparent png chroma key cutout',
  },
  {
    id: 'palette', title: 'Palette Extractor', group: 'Files', tint: 'violet', icon: 'palette',
    sub: 'Pull the dominant colours out of any image, with HEX/RGB values and CSS export.',
    keywords: 'palette colours colors extract dominant swatch css image',
  },

  {
    id: 'passwords', title: 'Passwords & Hashes', group: 'Developer', tint: 'blue', icon: 'passwords',
    sub: 'Strong passwords and passphrases, plus SHA/MD5/BLAKE2 hashing and checksum checks.',
    keywords: 'password passphrase generator hash sha256 md5 sha1 blake2 checksum',
  },
  {
    id: 'crypto', title: 'Cryptography', group: 'Developer', tint: 'violet', icon: 'crypto',
    sub: 'Encrypt text or files with AES-256-GCM, and sign/verify messages with Ed25519 keys.',
    keywords: 'crypto encrypt decrypt aes gcm argon2 sign verify ed25519 key random token',
  },
  {
    id: 'texttools', title: 'Text Tools', group: 'Developer', tint: 'teal', icon: 'texttools',
    sub: 'Case transforms, sorting, de-duplication, find & replace and live text statistics.',
    keywords: 'text upper lower title sort unique dedupe replace count words characters',
  },
  {
    id: 'python', title: 'Python Runner', group: 'Developer', tint: 'blue', icon: 'python',
    sub: 'Run a local Python script with arguments and inspect its output and exit code.',
    keywords: 'python script run execute interpreter stdout stderr terminal developer code',
  },
  {
    id: 'qr', title: 'QR Code Maker', group: 'Developer', tint: 'amber', icon: 'qr',
    sub: 'Text or URL to a crisp QR code with custom colours, size and error correction.',
    keywords: 'qr code generate barcode url',
  },
  {
    id: 'units', title: 'Unit Converter', group: 'Developer', tint: 'blue', icon: 'units',
    sub: 'Length, weight, temperature, data, speed, time and more — instant conversion.',
    keywords: 'units converter length weight temperature data speed time metric imperial',
  },
  {
    id: 'random', title: 'Random Picker', group: 'Developer', tint: 'green', icon: 'random',
    sub: 'Pick winners from a list, shuffle, flip a coin or roll dice — cryptographically random.',
    keywords: 'random picker choose winner shuffle coin dice roll list',
  },

  {
    id: 'stream', title: 'Stream Setup', group: 'System', tint: 'rose', icon: 'stream',
    sub: 'One button: launch OBS with your profile and scene, start your script, open your apps.',
    keywords: 'stream obs setup launch profile scene recording apps',
  },
  {
    id: 'colorpicker', title: 'Colour Picker', group: 'System', tint: 'violet', icon: 'colorpicker',
    sub: 'Load an image or capture the screen, hover to inspect, click to copy HEX/RGB/HSL.',
    keywords: 'colour color picker eyedropper hex rgb hsl screen capture image',
  },
  {
    id: 'speedtest', title: 'Speed Test', group: 'System', tint: 'teal', icon: 'speedtest',
    sub: 'Measure download, upload, latency and jitter against Cloudflare\'s test network.',
    keywords: 'speed test internet download upload latency ping jitter network',
  },
];

export const toolById = Object.fromEntries(TOOLS.map((t) => [t.id, t]));
