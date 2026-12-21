pub(super) const CSS: &str = r##"/* ==========================================================================
   PDF Studio — design system v2
   Inter typography · graphite surfaces · blue accent · layered depth
   ========================================================================== */

/* --------------------------------------------------------------------------
   1. Tokens
   -------------------------------------------------------------------------- */
:root {
  color-scheme: light dark;

  /* Surfaces */
  --canvas: #f4f6f9;
  --surface: #ffffff;
  --muted: #eef1f5;
  --hover: #e6eaf0;

  /* Text */
  --ink: #182233;
  --secondary: #5a6779;

  /* Lines */
  --line: #e2e6ec;
  --line-strong: #c9d1db;

  /* Accent — blue, used sparingly */
  --accent: #2b5cc7;
  --accent-soft: #e9effc;
  --accent-solid: #2e63d6;
  --accent-solid-hover: #3a71e0;
  --accent-deep: #234f9e;

  /* Status */
  --positive: #1f7a46;
  --positive-soft: #e5f4eb;
  --danger: #bb3a3a;
  --danger-soft: #fdeeee;
  --danger-solid: #c03d3d;
  --danger-solid-hover: #d14b4b;
  --warning: #92610f;
  --warning-soft: #faf0dc;

  /* Overlays & elevation */
  --overlay: rgba(15, 20, 29, 0.55);
  --shadow-xs: 0 1px 2px rgba(20, 29, 45, 0.05);
  --shadow-sm: 0 1px 2px rgba(20, 29, 45, 0.05), 0 2px 6px rgba(20, 29, 45, 0.06);
  --shadow-md: 0 2px 4px rgba(20, 29, 45, 0.04), 0 6px 16px rgba(20, 29, 45, 0.08);
  --shadow-lg: 0 4px 10px rgba(20, 29, 45, 0.06), 0 16px 40px rgba(20, 29, 45, 0.14);
  --shadow-xl: 0 8px 18px rgba(20, 29, 45, 0.08), 0 28px 70px rgba(20, 29, 45, 0.18);
  --shadow-pop: var(--shadow-xl);
  --shadow-toast: var(--shadow-lg);
  --page-glow: rgba(46, 99, 214, 0.055);

  /* Geometry & motion */
  --r-sm: 8px;
  --r-md: 10px;
  --r-lg: 14px;
  --r-xl: 18px;
  --t: 150ms cubic-bezier(0.25, 0.1, 0.25, 1);

  /* Chapter palette (8 hue pairs, theme-aware) */
  --ch-1-bg: #e7eefb; --ch-1-ink: #1e56b8; --ch-1-border: #c3d4f2;
  --ch-2-bg: #eaeafc; --ch-2-ink: #4653c9; --ch-2-border: #ccd0f4;
  --ch-3-bg: #e0f4f4; --ch-3-ink: #147a74; --ch-3-border: #b8e2e0;
  --ch-4-bg: #e6f4ea; --ch-4-ink: #22763f; --ch-4-border: #bfe3c9;
  --ch-5-bg: #fbf1dc; --ch-5-ink: #92610f; --ch-5-border: #ecd9ad;
  --ch-6-bg: #fceee2; --ch-6-ink: #a4531c; --ch-6-border: #f2d4ba;
  --ch-7-bg: #fbe9ec; --ch-7-ink: #b23a52; --ch-7-border: #f2c6ce;
  --ch-8-bg: #f1eafb; --ch-8-ink: #7439b4; --ch-8-border: #dcc8f1;
}

:root[data-theme="dark"] {
  color-scheme: dark;
  --canvas: #12151a;
  --surface: #1a1f26;
  --muted: #222834;
  --hover: #2b333f;
  --ink: #e8ecf2;
  --secondary: #98a3b3;
  --line: #2c3440;
  --line-strong: #4a5563;
  --accent: #8fb4f5;
  --accent-soft: #22334c;
  --accent-solid: #3e6fd0;
  --accent-solid-hover: #4d7fdd;
  --accent-deep: #a8c6ff;
  --positive: #7cc79a;
  --positive-soft: #1d3327;
  --danger: #f19a93;
  --danger-soft: #3c2426;
  --danger-solid: #c4453f;
  --danger-solid-hover: #d35550;
  --warning: #e3bd7c;
  --warning-soft: #362b15;
  --overlay: rgba(4, 7, 12, 0.72);
  --shadow-xs: 0 1px 2px rgba(0, 0, 0, 0.28);
  --shadow-sm: 0 1px 2px rgba(0, 0, 0, 0.28), 0 2px 6px rgba(0, 0, 0, 0.28);
  --shadow-md: 0 2px 4px rgba(0, 0, 0, 0.3), 0 6px 16px rgba(0, 0, 0, 0.32);
  --shadow-lg: 0 4px 10px rgba(0, 0, 0, 0.32), 0 16px 40px rgba(0, 0, 0, 0.42);
  --shadow-xl: 0 8px 18px rgba(0, 0, 0, 0.35), 0 28px 70px rgba(0, 0, 0, 0.48);
  --shadow-pop: var(--shadow-xl);
  --shadow-toast: var(--shadow-lg);
  --page-glow: rgba(143, 180, 245, 0.05);
  --ch-1-bg: #1d2c47; --ch-1-ink: #9db9f0; --ch-1-border: #31456b;
  --ch-2-bg: #232a4a; --ch-2-ink: #a3acf0; --ch-2-border: #3a4270;
  --ch-3-bg: #14332f; --ch-3-ink: #7fd0c7; --ch-3-border: #24504a;
  --ch-4-bg: #1b3323; --ch-4-ink: #8fd0a4; --ch-4-border: #2c5238;
  --ch-5-bg: #382c14; --ch-5-ink: #e3bd7c; --ch-5-border: #57451f;
  --ch-6-bg: #3a2413; --ch-6-ink: #e5a878; --ch-6-border: #5c3b1e;
  --ch-7-bg: #381c23; --ch-7-ink: #eb9aa8; --ch-7-border: #5c2f3a;
  --ch-8-bg: #2b1f42; --ch-8-ink: #c5a4ec; --ch-8-border: #453363;
}

/* Follow the OS until the user picks a theme explicitly */
@media (prefers-color-scheme: dark) {
  :root:not([data-theme="light"]):not([data-theme="dark"]) {
    color-scheme: dark;
    --canvas: #12151a;
    --surface: #1a1f26;
    --muted: #222834;
    --hover: #2b333f;
    --ink: #e8ecf2;
    --secondary: #98a3b3;
    --line: #2c3440;
    --line-strong: #4a5563;
    --accent: #8fb4f5;
    --accent-soft: #22334c;
    --accent-solid: #3e6fd0;
    --accent-solid-hover: #4d7fdd;
    --accent-deep: #a8c6ff;
    --positive: #7cc79a;
    --positive-soft: #1d3327;
    --danger: #f19a93;
    --danger-soft: #3c2426;
    --danger-solid: #c4453f;
    --danger-solid-hover: #d35550;
    --warning: #e3bd7c;
    --warning-soft: #362b15;
    --overlay: rgba(4, 7, 12, 0.72);
    --shadow-xs: 0 1px 2px rgba(0, 0, 0, 0.28);
    --shadow-sm: 0 1px 2px rgba(0, 0, 0, 0.28), 0 2px 6px rgba(0, 0, 0, 0.28);
    --shadow-md: 0 2px 4px rgba(0, 0, 0, 0.3), 0 6px 16px rgba(0, 0, 0, 0.32);
    --shadow-lg: 0 4px 10px rgba(0, 0, 0, 0.32), 0 16px 40px rgba(0, 0, 0, 0.42);
    --shadow-xl: 0 8px 18px rgba(0, 0, 0, 0.35), 0 28px 70px rgba(0, 0, 0, 0.48);
    --shadow-pop: var(--shadow-xl);
    --shadow-toast: var(--shadow-lg);
    --page-glow: rgba(143, 180, 245, 0.05);
    --ch-1-bg: #1d2c47; --ch-1-ink: #9db9f0; --ch-1-border: #31456b;
    --ch-2-bg: #232a4a; --ch-2-ink: #a3acf0; --ch-2-border: #3a4270;
    --ch-3-bg: #14332f; --ch-3-ink: #7fd0c7; --ch-3-border: #24504a;
    --ch-4-bg: #1b3323; --ch-4-ink: #8fd0a4; --ch-4-border: #2c5238;
    --ch-5-bg: #382c14; --ch-5-ink: #e3bd7c; --ch-5-border: #57451f;
    --ch-6-bg: #3a2413; --ch-6-ink: #e5a878; --ch-6-border: #5c3b1e;
    --ch-7-bg: #381c23; --ch-7-ink: #eb9aa8; --ch-7-border: #5c2f3a;
    --ch-8-bg: #2b1f42; --ch-8-ink: #c5a4ec; --ch-8-border: #453363;
  }
}

/* --------------------------------------------------------------------------
   2. Base & typography
   -------------------------------------------------------------------------- */
* { box-sizing: border-box; }
html, body, #root { margin: 0; width: 100%; min-height: 100%; }
/* A single wide child must never pan the whole page sideways on phones.
   `clip` (unlike `hidden`) doesn't turn the page into a scroll container,
   so inner overflow scroll areas and sticky elements keep working. */
html, body { overflow-x: clip; }
body {
  font-family: 'Inter', -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, 'Helvetica Neue', Arial, sans-serif;
  font-size: 15px;
  line-height: 1.55;
  letter-spacing: -0.006em;
  font-feature-settings: 'cv02', 'cv03', 'cv04', 'cv11';
  font-variant-numeric: tabular-nums;
  text-rendering: optimizeLegibility;
  background: var(--canvas);
  color: var(--ink);
  -webkit-font-smoothing: antialiased;
}
button, input, select, textarea { font: inherit; letter-spacing: inherit; font-feature-settings: inherit; }
button { cursor: pointer; touch-action: manipulation; }
button:disabled { cursor: not-allowed; opacity: 0.55; }
svg { flex-shrink: 0; }
h1, h2, h3, h4, p, fieldset { margin: 0; }
code, .mono { font-family: 'JetBrains Mono', ui-monospace, SFMono-Regular, Consolas, monospace; }
::selection { background: var(--accent-soft); color: var(--ink); }

/* Keyboard focus */
button:focus-visible, a:focus-visible, [tabindex]:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}
input:focus-visible, select:focus-visible, textarea:focus-visible {
  outline: none;
  border-color: var(--accent);
  box-shadow: 0 0 0 3px var(--accent-soft);
}
input[type="checkbox"]:focus-visible, input[type="range"]:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
  box-shadow: none;
}

/* Form controls */
input:not([type="checkbox"]):not([type="range"]), select, textarea {
  min-height: 34px;
  padding: 5px 10px;
  border: 1px solid var(--line-strong);
  border-radius: var(--r-sm);
  background: var(--surface);
  color: var(--ink);
  box-shadow: var(--shadow-xs);
  transition: border-color var(--t), box-shadow var(--t);
}
input:hover:not([type="checkbox"]):not([type="range"]), select:hover { border-color: var(--line-strong); }
input::placeholder { color: var(--secondary); }
input[type="checkbox"] { accent-color: var(--accent-solid); width: 16px; height: 16px; }
input[type="range"] { accent-color: var(--accent); width: 100%; min-height: 0; }
input[type="number"]::-webkit-outer-spin-button,
input[type="number"]::-webkit-inner-spin-button { -webkit-appearance: none; margin: 0; }
input[type="number"] { -moz-appearance: textfield; appearance: textfield; }

/* Scrollbars */
* { scrollbar-width: thin; scrollbar-color: var(--line-strong) transparent; }
::-webkit-scrollbar { width: 9px; height: 9px; }
::-webkit-scrollbar-track { background: transparent; }
::-webkit-scrollbar-thumb { background: var(--line-strong); border-radius: 8px; border: 2px solid transparent; background-clip: content-box; }
::-webkit-scrollbar-thumb:hover { background-color: var(--secondary); }

/* Motion */
@keyframes spin { to { transform: rotate(360deg); } }
@keyframes fadeIn { from { opacity: 0; } }
@keyframes popIn { from { opacity: 0; transform: translateY(10px) scale(0.985); } }
@keyframes toastIn { from { opacity: 0; transform: translateX(14px); } }
@keyframes shimmer { from { background-position: 200% 0; } to { background-position: -200% 0; } }
@keyframes barShimmer { from { background-position: 200% 0; } to { background-position: -200% 0; } }
.animate-fadeIn { animation: fadeIn 0.22s ease; }
/* Quiet first-load placeholder: reserves space so the layout doesn't jump. */
.app-screen-loading { min-height: 60vh; }
.thumb-skeleton {
  background: linear-gradient(100deg, var(--muted) 40%, var(--hover) 50%, var(--muted) 60%);
  background-size: 200% 100%;
  animation: shimmer 1.8s linear infinite;
}

/* --------------------------------------------------------------------------
   3. Shared controls
   -------------------------------------------------------------------------- */
.btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 7px;
  padding: 0 14px;
  min-height: 38px;
  border: 1px solid transparent;
  border-radius: var(--r-md);
  font-size: 14px;
  font-weight: 600;
  letter-spacing: -0.01em;
  line-height: 1;
  white-space: nowrap;
  transition: background var(--t), border-color var(--t), color var(--t), box-shadow var(--t), transform var(--t), filter var(--t);
}
.btn:active:not(:disabled) { transform: translateY(1px); }
.btn-sm { min-height: 30px; padding: 0 10px; border-radius: var(--r-sm); font-size: 13px; gap: 6px; }

.btn.primary {
  color: #fff;
  background: linear-gradient(180deg, var(--accent-solid-hover), var(--accent-solid) 55%, var(--accent-deep, var(--accent-solid)));
  box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.18), var(--shadow-sm);
}
:root[data-theme="dark"] .btn.primary {
  background: linear-gradient(180deg, var(--accent-solid-hover), var(--accent-solid));
}
.btn.primary:hover { filter: brightness(1.07); box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.18), var(--shadow-md); }
.btn.primary:active { filter: brightness(0.98); box-shadow: inset 0 2px 4px rgba(0, 0, 0, 0.18), var(--shadow-xs); }

.btn.secondary {
  background: var(--surface);
  border-color: var(--line-strong);
  color: var(--ink);
  box-shadow: var(--shadow-xs);
}
.btn.secondary:hover { background: var(--muted); border-color: var(--line-strong); box-shadow: var(--shadow-sm); }

.btn.quiet { background: transparent; color: var(--secondary); }
.btn.quiet:hover { background: var(--muted); color: var(--ink); }

.btn.danger { background: transparent; color: var(--secondary); }
.btn.danger:hover { background: var(--danger-soft); color: var(--danger); }
.btn.danger-solid { background: linear-gradient(180deg, var(--danger-solid-hover), var(--danger-solid)); color: #fff; box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.14), var(--shadow-sm); }
.btn.danger-solid:hover { filter: brightness(1.06); }

.icon-button {
  display: grid;
  place-items: center;
  width: 34px;
  height: 34px;
  padding: 0;
  border: 1px solid transparent;
  border-radius: var(--r-sm);
  background: transparent;
  color: var(--secondary);
  transition: background var(--t), color var(--t), border-color var(--t), box-shadow var(--t);
}
.icon-button:hover { background: var(--muted); color: var(--ink); }
.icon-button.bordered { border-color: var(--line); background: var(--surface); box-shadow: var(--shadow-xs); }
.icon-button.bordered:hover { border-color: var(--line-strong); box-shadow: var(--shadow-sm); }

.icon-btn-sm {
  display: grid;
  place-items: center;
  width: 28px;
  height: 28px;
  padding: 0;
  border: 0;
  border-radius: 7px;
  background: transparent;
  color: var(--secondary);
  transition: background var(--t), color var(--t);
}
.icon-btn-sm:hover { background: var(--muted); color: var(--ink); }
.icon-btn-sm.accent:hover { color: var(--accent); }
.icon-btn-sm.warning:hover, .icon-btn-sm.active { background: var(--warning-soft); color: var(--warning); }
.icon-btn-sm.danger:hover { background: var(--danger-soft); color: var(--danger); }

.chip {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 22px;
  padding: 0 9px;
  border-radius: 999px;
  border: 1px solid transparent;
  background: var(--muted);
  color: var(--secondary);
  font-size: 12px;
  font-weight: 500;
  white-space: nowrap;
}
.chip.accent { background: var(--accent-soft); color: var(--accent); }
.chip.danger { background: var(--danger-soft); color: var(--danger); }
.chip-btn { height: 28px; padding: 0 11px; cursor: pointer; font-weight: 600; transition: background var(--t), color var(--t), border-color var(--t), box-shadow var(--t); }
.chip-btn[aria-pressed="true"], .chip-btn.on { background: var(--accent-soft); color: var(--accent); box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--accent) 28%, transparent); }
button.chip:hover { border-color: var(--line-strong); }
button.chip[aria-pressed="true"]:hover { border-color: transparent; }

.segmented {
  display: inline-flex;
  gap: 2px;
  padding: 3px;
  background: var(--muted);
  border: 1px solid var(--line);
  border-radius: 11px;
  box-shadow: inset 0 1px 2px rgba(20, 29, 45, 0.05);
}
.segmented button {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  padding: 0 13px;
  min-height: 28px;
  border: 0;
  border-radius: 8px;
  background: transparent;
  color: var(--secondary);
  font-size: 13px;
  font-weight: 500;
  letter-spacing: -0.006em;
  white-space: nowrap;
  transition: background var(--t), color var(--t), box-shadow var(--t);
}
.segmented button:hover { color: var(--ink); }
.segmented button[aria-pressed="true"], .segmented button[aria-current] {
  background: var(--surface);
  color: var(--ink);
  font-weight: 600;
  box-shadow: var(--shadow-sm);
}

.search-field { position: relative; }
.search-field svg {
  position: absolute;
  left: 10px;
  top: 50%;
  transform: translateY(-50%);
  color: var(--secondary);
  pointer-events: none;
}
.search-field input { width: 230px; max-width: 100%; padding-left: 31px; }

/* --------------------------------------------------------------------------
   4. App shell & header
   -------------------------------------------------------------------------- */
.app-shell { height: 100dvh; width: 100%; display: flex; flex-direction: column; overflow: hidden; background: var(--canvas); }
.app-main {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  background:
    radial-gradient(1000px 340px at 50% -120px, var(--page-glow), transparent 70%),
    var(--canvas);
}

.studio-header {
  flex-shrink: 0;
  border-bottom: 1px solid var(--line);
  background: var(--surface);
  /* Opaque instead of backdrop blur: a blurred sticky header re-composites on
     every scroll frame, which costs GPU time and battery. */
  z-index: 30;
}
.header-inner {
  max-width: 1440px;
  min-height: 38px;
  padding: 2px 20px;
  margin: auto;
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr);
  align-items: center;
  gap: 12px;
}
.brand { display: flex; align-items: center; gap: 7px; min-width: 0; }
.brand-icon {
  display: grid;
  place-items: center;
  width: 26px;
  height: 26px;
  border-radius: 7px;
  background: linear-gradient(140deg, var(--accent-solid-hover), var(--accent-solid) 55%, var(--accent-deep, var(--accent-solid)));
  color: #fff;
  flex-shrink: 0;
  box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.3), var(--shadow-sm);
}
.brand-copy { display: flex; align-items: baseline; gap: 8px; min-width: 0; font-size: 14px; line-height: 1.2; }
.brand-copy > span { flex-shrink: 0; white-space: nowrap; }
.brand strong { font-weight: 700; }
.brand small {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  border-inline-start: 1px solid var(--line);
  padding-inline-start: 8px;
  font-size: 11px;
  color: var(--secondary);
}
.header-actions { display: flex; align-items: center; justify-content: flex-end; flex-shrink: 0; gap: 3px; }
.header-inner .segmented.mode-nav { min-width: 0; padding: 2px; }
.header-inner .mode-nav button { min-width: 0; min-height: 26px; padding: 0 8px; gap: 5px; font-size: 12px; white-space: nowrap; }
.header-inner .header-actions .icon-button { width: 30px; min-width: 30px; height: 30px; min-height: 30px; }
.header-inner .header-actions .btn-sm { height: 30px; min-height: 30px; padding: 0 7px; white-space: nowrap; }

.document-bar {
  padding: 8px 24px;
  border-top: 1px solid var(--line);
  background: color-mix(in srgb, var(--canvas) 65%, transparent);
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 12px;
  flex-wrap: wrap;
}
.document-name, .document-actions { display: flex; align-items: center; gap: 8px; min-width: 0; flex-wrap: wrap; }
.document-name { font-size: 13.5px; font-weight: 500; }
.document-name svg { color: var(--secondary); }
.document-name > span {
  max-width: 320px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

/* --------------------------------------------------------------------------
   5. Upload page
   -------------------------------------------------------------------------- */
.upload-page { flex: 1; overflow: auto; padding: 0 32px; }
.upload-workspace { max-width: 880px; margin: 0 auto; }

.welcome { padding: 52px 0 28px; }
.eyebrow {
  display: flex;
  align-items: center;
  gap: 7px;
  font-size: 11.5px;
  font-weight: 600;
  letter-spacing: 0.09em;
  text-transform: uppercase;
  color: var(--secondary);
}
.eyebrow > span { height: 5px; width: 5px; border-radius: 50%; background: var(--accent); }
.welcome h1 { font-size: 32px; letter-spacing: -0.032em; line-height: 1.15; font-weight: 700; margin: 12px 0 8px; }
.welcome p { font-size: 15px; line-height: 1.65; color: var(--secondary); max-width: 56ch; }

.section-label { display: flex; align-items: baseline; justify-content: space-between; gap: 16px; margin-bottom: 10px; }
.section-label h2 { font-size: 13px; font-weight: 600; letter-spacing: 0.01em; }
.section-label > span { font-size: 13px; color: var(--secondary); }

.tool-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(228px, 1fr)); gap: 12px; }
.tool-card {
  position: relative;
  display: flex;
  align-items: flex-start;
  gap: 13px;
  padding: 17px 46px 17px 17px;
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: var(--r-lg);
  box-shadow: var(--shadow-xs);
  text-align: left;
  color: var(--ink);
  transition: border-color var(--t), background var(--t), box-shadow var(--t), transform var(--t);
}
.tool-card:hover { border-color: var(--line-strong); box-shadow: var(--shadow-md); transform: translateY(-1px); }
.tool-card.active {
  background: var(--accent-soft);
  border-color: color-mix(in srgb, var(--accent) 55%, transparent);
  box-shadow: 0 0 0 1px color-mix(in srgb, var(--accent) 45%, transparent), var(--shadow-sm);
}
.tool-icon {
  display: grid;
  place-items: center;
  width: 40px;
  height: 40px;
  flex-shrink: 0;
  border: 1px solid var(--line);
  background: linear-gradient(180deg, var(--surface), var(--muted));
  border-radius: var(--r-md);
  color: var(--secondary);
  box-shadow: var(--shadow-xs);
  transition: color var(--t), border-color var(--t), background var(--t);
}
.active .tool-icon {
  color: var(--accent);
  border-color: transparent;
  background: var(--surface);
}
.tool-copy { display: flex; flex-direction: column; }
.tool-copy strong { font-size: 14.5px; font-weight: 600; letter-spacing: -0.01em; margin-bottom: 3px; }
.tool-copy > span { font-size: 13px; line-height: 1.55; color: var(--secondary); }
.tool-copy small { font-size: 12px; font-weight: 500; color: var(--secondary); margin-top: 9px; letter-spacing: 0.01em; }
.selection-dot {
  position: absolute;
  right: 15px;
  top: 50%;
  transform: translateY(-50%);
  width: 19px;
  height: 19px;
  border: 1.5px solid var(--line-strong);
  border-radius: 50%;
  display: grid;
  place-items: center;
  color: #fff;
  transition: background var(--t), border-color var(--t), box-shadow var(--t);
}
.active .selection-dot {
  background: linear-gradient(180deg, var(--accent-solid-hover), var(--accent-solid));
  border-color: transparent;
  box-shadow: var(--shadow-sm);
}

.upload-panel {
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: var(--r-xl);
  box-shadow: var(--shadow-sm);
  margin-top: 24px;
  padding: 22px;
}
.panel-heading { display: flex; justify-content: space-between; align-items: baseline; gap: 16px; margin-bottom: 16px; }
.panel-heading h2 { font-size: 16px; font-weight: 600; letter-spacing: -0.015em; }
.panel-heading p { font-size: 13px; margin-top: 3px; color: var(--secondary); }
.panel-heading > span { font-size: 13px; color: var(--secondary); white-space: nowrap; }

.dropzone {
  border: 2px dashed var(--line-strong);
  border-radius: var(--r-lg);
  background:
    radial-gradient(420px 180px at 50% -60px, var(--page-glow), transparent 70%),
    var(--muted);
  padding: 44px 16px 40px;
  display: flex;
  flex-direction: column;
  align-items: center;
  text-align: center;
  transition: border-color var(--t), background var(--t), box-shadow var(--t);
}
.dropzone.dragging {
  border-color: var(--accent);
  background: var(--accent-soft);
  box-shadow: 0 0 0 4px color-mix(in srgb, var(--accent) 14%, transparent);
}
.dropzone.invalid { border-color: var(--danger); }
.upload-icon {
  display: grid;
  place-items: center;
  width: 54px;
  height: 54px;
  border-radius: 16px;
  background: linear-gradient(180deg, var(--surface), var(--accent-soft));
  border: 1px solid color-mix(in srgb, var(--accent) 25%, var(--line));
  color: var(--accent);
  margin-bottom: 14px;
  box-shadow: var(--shadow-sm);
}
.dropzone h3 { font-size: 16px; font-weight: 600; letter-spacing: -0.015em; }
.dropzone > p { font-size: 13px; color: var(--secondary); margin-top: 3px; }
.dropzone .btn { margin-top: 16px; min-width: 156px; }
.dropzone small { display: flex; align-items: center; gap: 6px; font-size: 12.5px; font-weight: 500; color: var(--secondary); margin-top: 14px; }

.upload-options { display: flex; justify-content: space-between; align-items: center; flex-wrap: wrap; gap: 12px; margin-top: 16px; padding: 0 4px; font-size: 13px; color: var(--secondary); }
.upload-options > span, .upload-options label { display: flex; gap: 8px; align-items: center; }

.steps-line {
  display: flex;
  align-items: center;
  justify-content: center;
  flex-wrap: wrap;
  gap: 10px;
  padding: 22px 4px;
  color: var(--secondary);
  font-size: 13px;
  font-weight: 500;
}
.steps-line > span { display: inline-flex; align-items: center; gap: 7px; }
.steps-line svg { color: var(--line-strong); }
.workspace-footer {
  display: flex;
  justify-content: space-between;
  gap: 16px;
  border-top: 1px solid var(--line);
  padding: 14px 0 28px;
  color: var(--secondary);
  font-size: 13px;
}

/* --------------------------------------------------------------------------
   6. Notices & empty states
   -------------------------------------------------------------------------- */
.notice {
  display: flex;
  align-items: flex-start;
  gap: 10px;
  background: var(--danger-soft);
  color: var(--danger);
  border: 1px solid color-mix(in srgb, var(--danger) 32%, transparent);
  border-radius: var(--r-md);
  box-shadow: var(--shadow-xs);
  padding: 12px 14px;
  font-size: 13.5px;
  margin-top: 12px;
}
.notice > span { flex: 1; }
.app-notice { margin: 14px 24px 0; flex-shrink: 0; }
.notice button { background: transparent; border: 0; color: inherit; min-width: 32px; min-height: 32px; margin: -10px -8px; border-radius: 7px; }
.notice button:hover { background: color-mix(in srgb, var(--danger) 12%, transparent); }
/* In-app browser warning: informational, not an error */
.webview-warning { background: var(--warning-soft); color: var(--warning); border-color: color-mix(in srgb, var(--warning) 32%, transparent); }
.webview-warning svg { color: var(--warning); }

.empty-results { margin: 48px auto; max-width: 560px; padding: 32px 24px; text-align: center; }
.empty-results > svg:first-child {
  display: block;
  margin: 0 auto 16px;
  padding: 14px;
  border-radius: 50%;
  background: var(--muted);
  color: var(--secondary);
  box-shadow: var(--shadow-xs);
}
.empty-results h2 { font-size: 19px; font-weight: 600; letter-spacing: -0.02em; margin-bottom: 10px; }
.empty-results p { color: var(--secondary); margin-bottom: 20px; }

/* --------------------------------------------------------------------------
   7. Modals
   -------------------------------------------------------------------------- */
.modal-backdrop {
  position: fixed;
  inset: 0;
  background: var(--overlay);
  backdrop-filter: blur(3px);
  -webkit-backdrop-filter: blur(3px);
  z-index: 60;
  display: flex;
  justify-content: center;
  align-items: center;
  padding: 24px;
  animation: fadeIn 0.16s ease;
}
.modal-panel {
  background: var(--surface);
  border: 1px solid color-mix(in srgb, var(--line-strong) 55%, transparent);
  border-radius: var(--r-xl);
  box-shadow: var(--shadow-pop);
  max-height: calc(100dvh - 48px);
  width: 100%;
  max-width: 560px;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  animation: popIn 0.2s cubic-bezier(0.25, 0.1, 0.25, 1);
}
.modal-panel.sm { max-width: 420px; }
.modal-panel.lg { max-width: 1020px; }
.modal-panel.full { max-width: 1400px; height: calc(100dvh - 48px); }
.modal-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  padding: 16px 20px;
  border-bottom: 1px solid var(--line);
  flex-shrink: 0;
}
.modal-heading h2 { font-size: 16.5px; font-weight: 600; letter-spacing: -0.02em; margin-top: 2px; }
.modal-header-actions { display: flex; align-items: center; gap: 8px; flex-shrink: 0; }
.modal-body { padding: 20px; overflow-y: auto; min-height: 0; flex: 1; }
.modal-footer {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 16px;
  border-top: 1px solid var(--line);
  padding: 13px 20px;
  flex-shrink: 0;
}
.modal-footer > span { font-size: 13px; color: var(--secondary); }
.modal-footer > div { display: flex; gap: 8px; }
.preview-modal { max-width: 1000px; }

/* Confirm dialog */
.confirm-panel { max-width: 420px; }
.confirm-body { display: flex; gap: 13px; padding: 22px 22px 6px; }
.confirm-icon {
  display: grid;
  place-items: center;
  width: 38px;
  height: 38px;
  border-radius: 50%;
  background: var(--accent-soft);
  color: var(--accent);
  flex-shrink: 0;
  box-shadow: var(--shadow-xs);
}
.confirm-icon.danger { background: var(--danger-soft); color: var(--danger); }
.confirm-body h2 { font-size: 15.5px; font-weight: 600; letter-spacing: -0.015em; margin-bottom: 6px; }
.confirm-body p { font-size: 13.5px; color: var(--secondary); line-height: 1.55; }
.confirm-actions { display: flex; justify-content: flex-end; gap: 8px; padding: 16px 22px 22px; }

/* Settings & fieldsets */
.settings-tabs {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
  padding: 3px;
  margin-bottom: 16px;
  background: var(--muted);
  border-radius: var(--r-md);
}
.settings-tabs button {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  flex: 1 1 auto;
  justify-content: center;
  padding: 6px 12px;
  border: 0;
  border-radius: var(--r-sm);
  background: transparent;
  color: var(--secondary);
  font-size: 12.5px;
  font-weight: 600;
  cursor: pointer;
  transition: background-color var(--t), border-color var(--t), color var(--t), box-shadow var(--t);
}
.settings-tabs button:hover { color: var(--ink); }
.settings-tabs button.active {
  background: var(--surface);
  color: var(--accent);
  box-shadow: var(--shadow-xs);
}
.settings-body fieldset { padding: 0; margin: 0 0 22px; border: 0; }
.settings-body legend { font-size: 14px; font-weight: 600; letter-spacing: -0.01em; padding: 0; margin-bottom: 4px; }
.settings-body fieldset > p { font-size: 13px; color: var(--secondary); margin-bottom: 10px; }
.setting-grid { display: grid; gap: 8px; }
.setting-grid.two { grid-template-columns: 1fr 1fr; }
.setting-grid.three { grid-template-columns: repeat(3, 1fr); }
.setting-choice {
  display: flex;
  flex-direction: column;
  gap: 3px;
  border: 1px solid var(--line);
  background: var(--surface);
  color: var(--ink);
  padding: 10px 12px;
  border-radius: var(--r-sm);
  text-align: left;
  font-size: 13.5px;
  box-shadow: var(--shadow-xs);
  transition: border-color var(--t), background var(--t), box-shadow var(--t), transform var(--t);
}
.setting-choice:hover { border-color: var(--line-strong); box-shadow: var(--shadow-sm); }
.setting-choice.selected {
  border-color: color-mix(in srgb, var(--accent) 55%, transparent);
  background: var(--accent-soft);
  box-shadow: 0 0 0 1px color-mix(in srgb, var(--accent) 45%, transparent);
}
.setting-choice strong { font-weight: 600; }
.setting-choice span { font-size: 13px; color: var(--secondary); }
.setting-choice.compact { align-items: center; justify-content: center; font-weight: 600; }
.setting-choice.row { flex-direction: row; align-items: center; justify-content: space-between; gap: 8px; flex-wrap: wrap; }
.setting-choice code { font-size: 12.5px; color: var(--secondary); overflow-wrap: anywhere; }
.settings-note { display: flex; gap: 10px; background: var(--muted); border-radius: var(--r-sm); padding: 14px; font-size: 13px; color: var(--secondary); }
.gemini-link {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 13.5px;
  font-weight: 600;
  color: var(--accent);
  text-decoration: underline;
  text-underline-offset: 3px;
}
.gemini-link:hover { text-decoration-thickness: 2px; }

/* Image preview modal */
.preview-canvas { padding: 20px; overflow: auto; min-height: 0; background: var(--canvas); text-align: center; }
.preview-canvas img { max-width: 100%; max-height: 65dvh; object-fit: contain; background: white; margin: auto; border-radius: 4px; box-shadow: var(--shadow-md); }

/* --------------------------------------------------------------------------
   8. Toasts
   -------------------------------------------------------------------------- */
.toast-region {
  position: fixed;
  top: 16px;
  right: 16px;
  z-index: 100;
  display: flex;
  flex-direction: column;
  gap: 8px;
  width: min(360px, calc(100vw - 32px));
}
.toast {
  display: flex;
  align-items: flex-start;
  gap: 10px;
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: var(--r-md);
  box-shadow: var(--shadow-toast);
  padding: 11px 12px;
  font-size: 13.5px;
  animation: toastIn 0.2s cubic-bezier(0.25, 0.1, 0.25, 1);
}
.toast svg { margin-top: 1px; color: var(--accent); }
.toast.success { border-color: color-mix(in srgb, var(--positive) 30%, var(--line)); }
.toast.success svg { color: var(--positive); }
.toast.error { border-color: color-mix(in srgb, var(--danger) 30%, var(--line)); }
.toast.error svg { color: var(--danger); }
.toast > span { flex: 1; }
.toast .toast-close { display: grid; place-items: center; width: 24px; height: 24px; margin: -2px -4px 0 0; border: 0; border-radius: 6px; background: transparent; color: var(--secondary); }
.toast .toast-close:hover { background: var(--muted); color: var(--ink); }

/* --------------------------------------------------------------------------
   9. Processing
   -------------------------------------------------------------------------- */
.processing-card {
  width: 100%;
  max-width: 600px;
  margin: auto;
  border: 1px solid var(--line);
  border-radius: var(--r-xl);
  background: var(--surface);
  box-shadow: var(--shadow-md);
  padding: 34px;
}
.processing-card .eyebrow { margin-bottom: 8px; }
.processing-card h1 { font-size: 22px; font-weight: 700; letter-spacing: -0.025em; line-height: 1.3; }
.processing-card p { margin-top: 10px; font-size: 13.5px; color: var(--secondary); overflow-wrap: anywhere; }
.progress-meta { display: flex; justify-content: space-between; gap: 16px; font-size: 13px; margin: 28px 0 10px; color: var(--secondary); font-variant-numeric: tabular-nums; }
.progress-meta strong { color: var(--accent); font-weight: 600; }
.progress-track { height: 7px; border-radius: 4px; overflow: hidden; background: var(--muted); box-shadow: inset 0 1px 2px rgba(20, 29, 45, 0.06); }
.progress-track span {
  display: block;
  height: 100%;
  border-radius: 4px;
  position: relative;
  overflow: hidden;
  background: var(--accent-solid);
  transition: width 0.25s ease;
}
/* Shimmer via transform runs on the compositor instead of repainting the bar each frame. */
.progress-track span::after {
  content: '';
  position: absolute;
  inset: 0;
  background: linear-gradient(90deg, transparent, rgba(255, 255, 255, 0.28), transparent);
  transform: translateX(-100%);
  animation: barSweep 1.8s linear infinite;
}
@keyframes barSweep { to { transform: translateX(100%); } }
.processing-summary, .processing-tip { display: flex; gap: 8px; align-items: center; font-size: 13px; color: var(--secondary); margin-top: 22px; }
.processing-tip { padding-top: 18px; border-top: 1px solid var(--line); }
.spinner { animation: spin 1.4s linear infinite; }

/* --------------------------------------------------------------------------
   10. Question results gallery
   -------------------------------------------------------------------------- */
.question-results {
  flex: 1;
  width: 100%;
  max-width: 1280px;
  margin: 0 auto;
  padding: 18px 24px 48px;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 14px;
}
.gallery-toolbar {
  position: sticky;
  top: 0;
  z-index: 5;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
  padding: 10px 12px;
  background: var(--surface);
  background: color-mix(in srgb, var(--surface) 88%, transparent);
  backdrop-filter: blur(10px);
  -webkit-backdrop-filter: blur(10px);
  border: 1px solid var(--line);
  border-radius: var(--r-lg);
  box-shadow: var(--shadow-sm);
}
.gallery-toolbar .field-group { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
.selection-bar {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
  padding: 8px 12px;
  background: var(--accent-soft);
  border: 1px solid color-mix(in srgb, var(--accent) 22%, transparent);
  border-radius: var(--r-lg);
}
.selection-bar .spacer { flex: 1; }

.question-card {
  display: flex;
  flex-direction: column;
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: var(--r-lg);
  box-shadow: var(--shadow-xs);
  overflow: hidden;
  transition: border-color var(--t), box-shadow var(--t), transform var(--t);
}
.question-card:hover { border-color: var(--line-strong); box-shadow: var(--shadow-md); transform: translateY(-2px); }
.question-card.selected {
  border-color: color-mix(in srgb, var(--accent) 55%, transparent);
  box-shadow: 0 0 0 1px color-mix(in srgb, var(--accent) 45%, transparent), var(--shadow-sm);
}
.question-card > header {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 8px;
  padding: 10px 14px;
  border-bottom: 1px solid var(--line);
  font-size: 13.5px;
}
.question-card > header label { display: flex; align-items: center; gap: 9px; min-width: 0; cursor: pointer; }
.question-card > header strong { overflow-wrap: anywhere; font-weight: 600; letter-spacing: -0.01em; }
.question-card > header input { flex-shrink: 0; }
.question-card > header > span { font-size: 12.5px; color: var(--secondary); white-space: nowrap; }
.question-preview {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 100%;
  position: relative;
  background: var(--canvas);
  border: 0;
  height: 205px;
  padding: 18px;
  color: var(--secondary);
  transition: background var(--t);
}
.question-preview:hover { background: var(--hover); }
.question-preview img { max-width: 100%; max-height: 100%; object-fit: contain; background: white; border-radius: 3px; box-shadow: var(--shadow-xs); transition: transform var(--t); }
.question-preview:hover img { transform: scale(1.02); }
.question-preview > span {
  display: flex;
  gap: 5px;
  align-items: center;
  position: absolute;
  bottom: 10px;
  right: 10px;
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: 6px;
  padding: 4px 8px;
  font-size: 12px;
  font-weight: 500;
  color: var(--secondary);
  box-shadow: var(--shadow-xs);
}
.question-details { padding: 12px 14px 0; flex: 1; }
.question-details p { font-size: 13.5px; line-height: 1.55; display: -webkit-box; -webkit-line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
.question-details small { display: block; font-size: 12.5px; color: var(--secondary); margin-top: 6px; }
.question-actions { display: flex; justify-content: space-between; align-items: center; padding: 6px 10px; }
.question-card > footer { display: flex; justify-content: space-between; gap: 10px; border-top: 1px solid var(--line); padding: 10px 14px; background: color-mix(in srgb, var(--muted) 40%, var(--surface)); }
.question-card footer select { min-height: 30px; padding: 3px 8px; font-size: 13px; box-shadow: none; }
.copy-status, .question-warnings { font-size: 12.5px; color: var(--secondary); padding: 0 14px 10px; }
.question-warnings summary { min-height: 32px; cursor: pointer; display: flex; align-items: center; }

/* --------------------------------------------------------------------------
   11. Chapter mapper workspace
   -------------------------------------------------------------------------- */
.chapter-workspace { min-height: 0; flex: 1; display: flex; flex-direction: column; background: var(--canvas); overflow: hidden; }

.ws-toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  flex-wrap: wrap;
  padding: 5px 12px;
  background: var(--surface);
  border-bottom: 1px solid var(--line);
  flex-shrink: 0;
}
.ws-title { display: flex; align-items: center; gap: 8px; min-width: 0; }
.ws-title-icon {
  display: grid;
  place-items: center;
  width: 26px;
  height: 26px;
  border-radius: var(--r-sm);
  background: linear-gradient(180deg, var(--accent-soft), color-mix(in srgb, var(--accent-soft) 55%, var(--surface)));
  border: 1px solid color-mix(in srgb, var(--accent) 22%, transparent);
  color: var(--accent);
  flex-shrink: 0;
}
.ws-book-title {
  font-size: 13px;
  font-weight: 600;
  letter-spacing: -0.015em;
  margin: 0;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  max-width: min(260px, 34vw);
}
.ws-title-meta { display: flex; align-items: center; gap: 5px; flex-wrap: nowrap; min-width: 0; }
.ws-subtitle { display: none; }
.ws-actions { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
.ws-actions .btn.btn-sm {
  box-sizing: border-box;
  min-height: 28px;
  height: 28px;
  padding: 0 9px;
  font-size: 12px;
  line-height: 1;
  gap: 5px;
  white-space: nowrap;
  margin: 0;
}
.ws-btn-group {
  display: inline-flex;
  align-items: center;
  border-radius: var(--r-sm);
}
.ws-btn-group > .btn {
  border-radius: 0;
  margin-left: -1px;
  position: relative;
}
.ws-btn-group > .btn:first-child { margin-left: 0; border-radius: var(--r-sm) 0 0 var(--r-sm); }
.ws-btn-group > .btn:last-child { border-radius: 0 var(--r-sm) var(--r-sm) 0; }
.ws-btn-group > .btn:hover,
.ws-btn-group > .btn:focus-within { z-index: 1; }
.ws-import-json { position: relative; overflow: hidden; cursor: pointer; }
.ws-import-json .ws-file-input {
  position: absolute;
  width: 1px;
  height: 1px;
  padding: 0;
  margin: -1px;
  overflow: hidden;
  clip: rect(0, 0, 0, 0);
  white-space: nowrap;
  border: 0;
  opacity: 0;
  pointer-events: none;
}

.ws-toolbar .jump-form { display: inline-flex; align-items: center; height: 28px; margin: 0; }
.ws-toolbar .jump-form input[type="number"] {
  box-sizing: border-box;
  width: 64px;
  height: 28px;
  min-height: 28px;
  max-height: 28px;
  margin: 0;
  padding: 0 8px;
  font-size: 12px;
  line-height: 26px;
  border-radius: var(--r-sm) 0 0 var(--r-sm);
  border-right: 0;
}
.ws-toolbar .jump-form input[type="number"]:focus { border-right-color: var(--accent); }
.ws-toolbar .jump-form .btn.btn-sm {
  box-sizing: border-box;
  height: 28px;
  min-height: 28px;
  border-radius: 0 var(--r-sm) var(--r-sm) 0;
  padding: 0 10px;
}

.grid-toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  flex-wrap: wrap;
  padding: 5px 12px;
  background: var(--surface);
  border-bottom: 1px solid var(--line);
  flex-shrink: 0;
  font-size: 12px;
}
.grid-toolbar-label { display: flex; align-items: center; gap: 6px; font-weight: 600; white-space: nowrap; }
.grid-toolbar-label svg { color: var(--accent); }
.grid-toolbar-label small { font-weight: 400; color: var(--secondary); }
.grid-toolbar-tools { display: flex; align-items: center; gap: 8px; min-width: 0; }
.grid-toolbar .segmented { padding: 2px; gap: 2px; border-radius: var(--r-sm); }
.grid-toolbar .segmented button {
  box-sizing: border-box;
  min-width: 56px;
  min-height: 24px;
  height: 24px;
  padding: 0 9px;
  font-size: 11.5px;
  line-height: 1;
  border-radius: calc(var(--r-sm) - 2px);
}

.page-thumb {
  position: relative;
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 6px;
  border-radius: var(--r-md);
  border: 1px solid var(--line);
  background: var(--surface);
  box-shadow: var(--shadow-xs);
  cursor: pointer;
  user-select: none;
  transition: border-color var(--t), box-shadow var(--t), background var(--t), transform var(--t);
}
.page-thumb:hover { border-color: var(--line-strong); box-shadow: var(--shadow-md); transform: translateY(-1px); }
.page-thumb.selected { border-color: color-mix(in srgb, var(--accent) 60%, transparent); box-shadow: 0 0 0 1.5px color-mix(in srgb, var(--accent) 55%, transparent), var(--shadow-sm); }
.page-thumb.filtered { border-color: var(--warning); box-shadow: 0 0 0 1.5px color-mix(in srgb, var(--warning) 45%, transparent); }
.page-thumb-meta { display: flex; align-items: center; justify-content: space-between; gap: 4px; font-size: 12px; line-height: 1.2; padding: 0 1px; }
.page-num { color: var(--secondary); font-family: 'JetBrains Mono', ui-monospace, monospace; font-size: 11px; }
.page-thumb-tag {
  max-width: 82px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  padding: 1px 6px;
  border-radius: 5px;
  font-size: 11px;
  font-weight: 600;
}
.page-thumb-overlay {
  position: absolute;
  inset: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--r-md);
  background: var(--overlay);
  opacity: 0;
  transition: opacity var(--t);
}
.page-thumb:hover .page-thumb-overlay { opacity: 1; }
.page-thumb-overlay > span {
  display: grid;
  place-items: center;
  width: 32px;
  height: 32px;
  border-radius: 50%;
  background: linear-gradient(180deg, var(--accent-solid-hover), var(--accent-solid));
  color: #fff;
  box-shadow: var(--shadow-md);
}

.chapter-sidebar { display: flex; flex-direction: column; flex-shrink: 0; background: var(--surface); overflow: hidden; }
.chapter-sidebar.collapsed { display: none; }

/* Mobile pane switcher for the chapter workspace (hidden ≥1024px) */
.ws-mobile-tabs { display: none; }
.sidebar-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  padding: 6px 10px;
  border-bottom: 1px solid var(--line);
  flex-shrink: 0;
  flex-wrap: wrap;
}
.sidebar-head-label { display: flex; align-items: center; gap: 7px; font-size: 13px; font-weight: 600; }
.sidebar-head-label svg { color: var(--accent); }
.sidebar-head-actions { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }

.chapter-rows { flex: 1; overflow-y: auto; }
.chapter-row { padding: 12px 14px; border-bottom: 1px solid var(--line); display: flex; flex-direction: column; gap: 8px; transition: background var(--t); }
.chapter-row:hover { background: color-mix(in srgb, var(--muted) 55%, transparent); }
.chapter-row.filtered { background: var(--warning-soft); }
.chapter-row-top { display: flex; align-items: center; gap: 7px; }
.chapter-badge {
  display: inline-grid;
  place-items: center;
  min-width: 32px;
  height: 23px;
  padding: 0 7px;
  border-radius: 6px;
  font-family: 'JetBrains Mono', ui-monospace, monospace;
  font-size: 11.5px;
  font-weight: 600;
  flex-shrink: 0;
}
.chapter-title-input { flex: 1; min-width: 0; min-height: 28px; padding: 3px 9px; font-size: 13px; font-weight: 500; box-shadow: none; background: transparent; border-color: transparent; }
.chapter-title-input:hover { border-color: var(--line); }
.chapter-title-input:focus { background: var(--surface); border-color: var(--accent); }
.chapter-row-bottom { display: flex; align-items: center; gap: 8px; font-size: 12.5px; color: var(--secondary); flex-wrap: wrap; }
.chapter-row-bottom label { display: flex; align-items: center; gap: 4px; }
.chapter-row-bottom label > span { font-size: 11.5px; font-weight: 500; }
.page-field {
  width: 60px;
  min-height: 27px;
  padding: 2px 4px;
  font-size: 12.5px;
  text-align: center;
  font-family: 'JetBrains Mono', ui-monospace, monospace;
  box-shadow: none;
  background: color-mix(in srgb, var(--muted) 40%, var(--surface));
}
.page-count-pill { margin-left: auto; font-size: 11.5px; font-weight: 500; padding: 2px 9px; border-radius: 999px; background: var(--muted); border: 1px solid var(--line); color: var(--secondary); white-space: nowrap; }

.sidebar-empty { padding: 36px 20px; display: flex; flex-direction: column; align-items: center; text-align: center; gap: 8px; }
.sidebar-empty .icon { display: grid; place-items: center; width: 42px; height: 42px; border-radius: var(--r-md); background: var(--muted); border: 1px solid var(--line); color: var(--accent); box-shadow: var(--shadow-xs); }
.sidebar-empty h4 { font-size: 13px; font-weight: 600; }
.sidebar-empty p { font-size: 12.5px; color: var(--secondary); max-width: 230px; }

.ws-divider {
  position: relative;
  width: 7px;
  flex-shrink: 0;
  cursor: col-resize;
  user-select: none;
  touch-action: none;
  background: var(--canvas);
  border-left: 1px solid var(--line);
  border-right: 1px solid var(--line);
  display: none;
  align-items: center;
  justify-content: center;
  color: var(--line-strong);
  transition: background var(--t), color var(--t);
}
@media (min-width: 1024px) { .ws-divider { display: flex; } }
.ws-divider:hover, .ws-divider.dragging { background: var(--accent-soft); color: var(--accent); }
.ws-divider .divider-collapse {
  position: absolute;
  top: 12px;
  display: grid;
  place-items: center;
  width: 18px;
  height: 26px;
  border: 1px solid var(--line);
  border-radius: var(--r-sm);
  background: var(--surface);
  color: var(--secondary);
  box-shadow: var(--shadow-xs);
  z-index: 5;
}
.ws-divider .divider-collapse:hover { background: var(--muted); color: var(--ink); }

.sidebar-tab {
  position: absolute;
  right: 0;
  top: 33%;
  z-index: 30;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
  padding: 13px 7px;
  background: var(--surface);
  border: 1px solid var(--line);
  border-right: 0;
  border-radius: var(--r-md) 0 0 var(--r-md);
  box-shadow: var(--shadow-md);
  color: var(--secondary);
  transition: color var(--t), transform var(--t);
}
.sidebar-tab:hover { color: var(--accent); transform: translateX(-2px); }
.sidebar-tab > span { font-size: 10.5px; font-weight: 600; letter-spacing: 0.07em; text-transform: uppercase; writing-mode: vertical-lr; }

/* Inspector modal */
.inspector-pager {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  padding: 2px;
  border-radius: 9px;
  border: 1px solid var(--line);
  background: color-mix(in srgb, var(--muted) 65%, var(--surface));
}
.inspector-pager-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 28px;
  height: 28px;
  padding: 0;
  border: 0;
  border-radius: 7px;
  background: transparent;
  color: var(--ink);
  cursor: pointer;
  transition: background-color var(--t), color var(--t);
}
.inspector-pager-btn:hover:not(:disabled) {
  background: var(--surface);
  box-shadow: var(--shadow-xs);
}
.inspector-pager-btn:disabled {
  opacity: 0.35;
  cursor: not-allowed;
}
.inspector-pager-pos {
  min-width: 56px;
  padding: 0 6px;
  font-size: 12px;
  font-weight: 500;
  font-variant-numeric: tabular-nums;
  color: var(--secondary);
  text-align: center;
  white-space: nowrap;
  user-select: none;
}
.inspector-body { display: flex; min-height: 0; flex: 1; padding: 0; overflow: hidden; }
.inspector-canvas { flex: 1; min-width: 0; background: var(--canvas); display: flex; align-items: center; justify-content: center; padding: 20px; overflow: auto; }
.inspector-canvas .page-frame { max-width: 100%; border: 1px solid var(--line); border-radius: var(--r-sm); overflow: hidden; background: white; box-shadow: var(--shadow-md); }
.inspector-rail {
  width: 320px;
  flex-shrink: 0;
  border-left: 1px solid var(--line);
  background: var(--surface);
  padding: 16px;
  display: flex;
  flex-direction: column;
  gap: 12px;
  overflow-y: auto;
}
.rail-heading { font-size: 11px; font-weight: 600; text-transform: uppercase; letter-spacing: 0.08em; color: var(--secondary); }
.text-pane {
  flex: 1;
  min-height: 120px;
  max-height: 300px;
  background: var(--muted);
  border: 1px solid var(--line);
  border-radius: var(--r-sm);
  padding: 11px;
  font-family: 'JetBrains Mono', ui-monospace, monospace;
  font-size: 11.5px;
  line-height: 1.65;
  color: var(--secondary);
  overflow-y: auto;
  white-space: pre-wrap;
  user-select: text;
}
.chapter-ref { font-size: 12.5px; color: var(--secondary); }
.chapter-ref strong { color: var(--ink); font-weight: 600; }

/* Bounding box editor */
.bounding-box-editor {
  position: relative;
}
.bounding-box-editor .auto-orient-btn-prominent {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-weight: 600;
  letter-spacing: -0.01em;
  transition: background-color 0.15s ease-in-out, border-color 0.15s ease-in-out, color 0.15s ease-in-out, box-shadow 0.15s ease-in-out, transform 0.15s ease-in-out;
}
.editor-body { display: grid; grid-template-columns: minmax(0, 1fr) 360px; flex: 1; min-height: 0; overflow: hidden; padding: 0; }
.editor-canvas { background: var(--canvas); display: flex; align-items: center; justify-content: center; padding: 20px; overflow: auto; }
.editor-canvas .page-frame { position: relative; display: inline-block; border: 1px solid var(--line); background: white; max-height: 100%; border-radius: var(--r-sm); box-shadow: var(--shadow-md); }
.editor-canvas img { max-height: calc(100dvh - 220px); width: auto; display: block; }
.editor-rail {
  border-left: 1px solid var(--line);
  background: var(--surface);
  padding: 18px;
  display: flex;
  flex-direction: column;
  gap: 16px;
  overflow-y: auto;
}
.rail-block-heading { display: flex; align-items: center; justify-content: space-between; gap: 8px; font-size: 11px; font-weight: 600; text-transform: uppercase; letter-spacing: 0.08em; color: var(--secondary); }
.crop-preview {
  width: 100%;
  height: 176px;
  border: 1px solid var(--line);
  border-radius: var(--r-md);
  background: var(--canvas);
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 8px;
  overflow: hidden;
  box-shadow: inset 0 1px 3px rgba(20, 29, 45, 0.05);
}
.crop-preview img { max-height: 100%; max-width: 100%; object-fit: contain; background: white; border-radius: 3px; box-shadow: var(--shadow-xs); }
.range-row { display: flex; flex-direction: column; gap: 3px; font-size: 12.5px; color: var(--secondary); }
.range-row .range-values { display: flex; justify-content: space-between; font-family: 'JetBrains Mono', ui-monospace, monospace; font-size: 11.5px; }
.range-row .range-values span:first-child { font-family: inherit; font-size: 12.5px; }
.box-label {
  position: absolute;
  top: -23px;
  left: 0;
  padding: 1px 7px;
  border-radius: 5px;
  font-family: 'JetBrains Mono', ui-monospace, monospace;
  font-size: 10.5px;
  font-weight: 600;
  white-space: nowrap;
  box-shadow: var(--shadow-xs);
}
.editor-footer-hint { font-size: 12.5px; color: var(--secondary); }
.editor-canvas.drawing { touch-action: none; cursor: crosshair; }
.editor-canvas .q-box { touch-action: none; }
/* Responsive label helpers for tight footers on phones */
.show-sm { display: none; }
@media (max-width: 720px) {
  .hide-sm { display: none !important; }
  .show-sm { display: inline; }
}

/* --------------------------------------------------------------------------
   12. Responsive
   -------------------------------------------------------------------------- */
@media (max-width: 1100px) {
  .header-inner { padding-inline: 14px; }
  .document-bar { padding: 8px 16px; }
  .app-notice { margin: 12px 16px 0; }
}

@media (max-width: 760px) {
  .brand small { display: none; }
}

@media (max-width: 1023px) {
  /* Chapter workspace: one full-height pane at a time, switched by tabs */
  .ws-mobile-tabs {
    display: flex;
    gap: 6px;
    padding: 10px 12px 0;
  }
  .ws-mobile-back-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    padding: 0 12px;
    min-height: 44px;
    border: 1px solid var(--line);
    border-radius: var(--r-sm);
    background: var(--surface);
    color: var(--secondary);
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
    flex-shrink: 0;
    box-shadow: var(--shadow-xs);
  }
  .ws-mobile-back-btn:hover {
    background: var(--hover);
    color: var(--ink);
  }
  .ws-mobile-tabs button {
    flex: 1;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 7px;
    min-height: 44px;
    border: 1px solid var(--line);
    border-radius: var(--r-sm);
    background: var(--surface);
    color: var(--secondary);
    font-size: 13px;
    font-weight: 600;
    box-shadow: var(--shadow-xs);
  }
  .ws-mobile-tabs button.active {
    background: var(--accent-soft);
    color: var(--accent);
    border-color: color-mix(in srgb, var(--accent) 35%, transparent);
  }
  .ws-toolbar .ws-panel-toggle { display: none; }
  .ws-pane-pages:not(.pane-active) { display: none; }
  .ws-pane-chapters { display: none; }
  .ws-pane-chapters.pane-active {
    display: flex;
    width: 100% !important;
    min-width: 0;
    max-width: 100%;
    flex: 1;
    max-height: none;
    border-top: 1px solid var(--line);
  }
  .sidebar-tab { display: none; }

  /* Crop editor: stack canvas above the rail, page scrolls as one unit */
  .editor-body { grid-template-columns: 1fr; overflow-y: auto; }
  .editor-rail { border-left: 0; border-top: 1px solid var(--line); }
  .editor-canvas img { max-height: none; max-width: 100%; height: auto; }
}

@media (max-width: 767px) {
  .ws-toolbar { padding: 10px 12px; gap: 8px; }
  .ws-actions { width: 100%; gap: 6px; }
  .ws-actions .jump-form { flex: 1 1 120px; min-width: 0; }
  .ws-actions .btn { min-height: 40px; }
  .sidebar-head { flex-wrap: wrap; gap: 8px; padding: 10px 12px; }
  .sidebar-head-actions { flex-wrap: wrap; width: 100%; gap: 6px; }
  .sidebar-head-actions .btn { flex: 1 1 auto; min-height: 38px; justify-content: center; }
  .inspector-body { flex-direction: column; overflow-y: auto; }
  .inspector-canvas { padding: 12px; }
  .inspector-rail { width: 100%; border-left: 0; border-top: 1px solid var(--line); }
}

@media (max-width: 720px) {
  .header-inner {
    min-height: 46px;
    padding: 2px max(6px, env(safe-area-inset-left), env(safe-area-inset-right));
    gap: 4px;
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr);
    align-items: center;
  }
  .header-inner .brand { min-width: 0; justify-self: start; }
  .brand { gap: 5px; }
  .brand-copy { font-size: 13px; }
  .brand-icon { width: 24px; height: 24px; }
  .brand-icon svg { width: 14px; height: 14px; }
  .header-inner .segmented.mode-nav { justify-self: center; }
  .header-inner .mode-nav button { min-height: 36px; padding-inline: 7px; }
  .header-inner .header-actions { justify-self: end; }
  .header-actions { min-width: 0; flex-wrap: nowrap; gap: 3px; }
  .header-inner .header-actions .icon-button {
    width: 32px;
    min-width: 32px;
    height: 32px;
    min-height: 32px;
    padding: 0;
  }
  .header-inner .header-actions .btn-sm {
    width: auto;
    min-width: 0;
    height: 32px;
    min-height: 32px;
    padding: 0 7px;
    font-size: 11.5px;
    white-space: nowrap;
  }
  .header-actions .offline-pill { border: 0; padding: 0 4px; background: transparent; white-space: nowrap; }
  .header-actions .offline-pill > span { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
  /* Hide the preview metadata and the account name on narrow screens. */
  .latex-pane-meta { display: none; }
  .account-chip-name { display: none; }
  .btn { min-height: 42px; }
  .btn-sm { min-height: 36px; }
  .upload-page { padding: 0 20px; }
  .welcome { padding: 30px 0 20px; }
  .welcome h1 { font-size: 26px; }
  .tool-grid { grid-template-columns: 1fr; }
  .upload-panel { padding: 16px; }
  .panel-heading { align-items: flex-start; }
  .panel-heading > span { display: none; }
  .dropzone { padding: 28px 12px 26px; }
  .section-label { align-items: flex-start; }
  .document-bar { padding: 8px 16px; }
  .document-name > span { max-width: 200px; }
  .document-actions { width: 100%; }
  .modal-backdrop { padding: 12px; }
  .modal-panel { max-height: calc(100dvh - 24px); }
  .modal-panel.full { height: calc(100dvh - 24px); }
  .modal-header, .modal-body { padding: 14px; }
  .setting-grid.two, .setting-grid.three { grid-template-columns: 1fr; }
  .processing-card { padding: 22px; }
  .question-results { padding: 14px 16px 40px; }
  .ws-book-title { max-width: 200px; }
  .preview-modal .modal-header { flex-wrap: wrap; }
  .app-notice { margin: 12px 16px 0; }
  .toast-region { top: auto; bottom: 16px; }
  /* Touch ergonomics: roomier hit targets, tighter page chrome */
  .icon-button, .icon-btn-sm { min-width: 40px; min-height: 40px; }
  .editor-canvas { padding: 10px; }
  .modal-footer { flex-wrap: wrap; gap: 8px; }
  .question-results { padding: 14px 16px calc(40px + env(safe-area-inset-bottom)); }
  .latex-studio { padding: 10px 12px calc(12px + env(safe-area-inset-bottom)); }
  /* The account popover is measured and fixed-positioned from the account
     chip in JSX (centered on it, clamped to the viewport) — no per-breakpoint
     placement needed here. */
}

@media (max-width: 480px) {
  /* Portrait phones: icon-only Dashboard nav and avatar-only account pill so
     the brand, nav, and right-side header controls never crowd or clip. */
  .header-nav-label { display: none; }
  .header-sync-cloud-icon { display: none; }
}

/* Touch keyboards: iOS Safari zooms the page when a focused control's font
   is under 16px. Bump form controls on touch devices (the code editor is
   excluded — its metrics must stay in sync with the line-number gutter). */
@media (hover: none) and (pointer: coarse) {
  input:not([type="checkbox"]):not([type="range"]),
  select,
  textarea:not(.latex-editor) { font-size: 16px; }
}

@media (prefers-reduced-motion: reduce) {
  *, *::before, *::after { animation: none !important; transition: none !important; scroll-behavior: auto !important; }
}

/* --------------------------------------------------------------------------
   13. LaTeX Studio (Overleaf-style editor + PDF preview)
   -------------------------------------------------------------------------- */
.latex-studio {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 6px 20px 16px;
  max-width: 1600px;
  width: 100%;
  margin: 0 auto;
}

.latex-split {
  flex: 1;
  min-height: 0;
  display: grid;
  grid-template-columns: var(--side-w, 248px) 8px minmax(200px, var(--split-a, 1fr)) 8px minmax(200px, var(--split-b, 1fr));
  gap: 0;
}
.latex-split.no-side {
  grid-template-columns: minmax(200px, var(--split-a, 1fr)) 8px minmax(200px, var(--split-b, 1fr));
}
.latex-split.dragging { cursor: col-resize; user-select: none; }
.latex-split.dragging .latex-editor,
.latex-split.dragging .latex-pdf-frame,
.latex-split.dragging .latex-in-app-pdf-viewer { pointer-events: none; }

/* Cloud sync failure banner */
.cloud-sync-error {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 12px;
  border: 1px solid var(--danger, #dc2626);
  border-radius: 8px;
  background: color-mix(in srgb, var(--danger, #dc2626) 8%, transparent);
  color: var(--danger, #dc2626);
  font-size: 12.5px;
  font-weight: 500;
}
.cloud-sync-error span { flex: 1; min-width: 0; }
.cloud-sync-error button {
  border: 1px solid currentColor;
  background: transparent;
  color: inherit;
  border-radius: 6px;
  padding: 3px 10px;
  font-size: 12px;
  font-weight: 600;
  cursor: pointer;
}
.cloud-sync-error button:hover { background: color-mix(in srgb, currentColor 12%, transparent); }

.latex-divider {
  display: flex;
  align-items: center;
  justify-content: center;
  cursor: col-resize;
  touch-action: none;
  border-radius: 6px;
  outline: none;
}
.latex-divider::after {
  content: '';
  width: 2px;
  height: 32px;
  border-radius: 2px;
  background: var(--line-strong);
  transition: background var(--t), height var(--t);
}
.latex-divider:hover::after,
.latex-divider:focus-visible::after,
.latex-split.dragging .latex-divider::after {
  background: var(--accent);
  height: 44px;
}

/* Project sidebar */
.latex-side {
  min-height: 0;
  min-width: 0;
  display: flex;
  flex-direction: column;
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: var(--r-lg);
  box-shadow: var(--shadow-xs);
  overflow: hidden;
}
.latex-side-head {
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 8px;
  border-bottom: 1px solid var(--line);
  background: var(--muted);
}
.latex-section-title {
  flex: 0 0 auto;
  margin: 0;
  padding: 3px 7px;
  border: 1px solid var(--line);
  border-radius: 6px;
  background: var(--surface);
  color: var(--ink);
  font: inherit;
  font-size: 13px;
  font-weight: 750;
  line-height: 1.2;
  letter-spacing: 0;
}
.latex-side-head .latex-section-title { margin-inline-end: auto; }
.latex-side-head select {
  flex: 1;
  min-width: 0;
  min-height: 30px;
  padding: 0 6px;
  font-size: 12.5px;
  font-weight: 600;
  box-shadow: none;
}
.latex-side-tools {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 6px;
  padding: 8px;
  border-bottom: 1px solid var(--line);
}
.latex-side .btn-sm { min-height: 30px; }
.latex-file-count { font-size: 11.5px; font-weight: 500; color: var(--secondary); white-space: nowrap; }

.latex-tree { flex: 1; min-height: 0; overflow: auto; padding: 6px 4px; }
.latex-tree-row {
  display: flex;
  align-items: center;
  gap: 6px;
  height: 30px;
  padding-right: 6px;
  border-radius: var(--r-sm);
  font-size: 13px;
  color: var(--ink);
  cursor: pointer;
  user-select: none;
  white-space: nowrap;
}
.latex-tree-row:hover { background: var(--muted); }
.latex-tree-row:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
.latex-tree-row.file.active {
  background: var(--accent-soft);
  color: var(--accent);
  font-weight: 600;
  box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--accent) 25%, transparent);
}
.latex-chevron { flex-shrink: 0; color: var(--secondary); transition: transform var(--t); }
.latex-chevron.open { transform: rotate(90deg); }
.latex-tree-icon { flex-shrink: 0; color: var(--secondary); }
.latex-tree-row.file.active .latex-tree-icon { color: var(--accent); }
.latex-tree-name { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; }
.latex-tree-actions { display: inline-flex; gap: 2px; opacity: 0; transition: opacity var(--t); }
.latex-tree-row:hover .latex-tree-actions,
.latex-tree-row:focus-within .latex-tree-actions { opacity: 1; }
.latex-tree-action {
  display: grid;
  place-items: center;
  width: 22px;
  height: 22px;
  padding: 0;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--secondary);
  cursor: pointer;
}
.latex-tree-action:hover { background: var(--surface); color: var(--ink); box-shadow: var(--shadow-xs); }

/* Create dropdown (new project / new folder) */
.latex-create-wrap { position: relative; }
.latex-create-wrap .latex-tree-action {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 1px;
  width: auto;
  padding: 0 6px;
}
.latex-create-caret { margin-left: -3px; opacity: 0.7; }
.latex-create-menu {
  position: absolute;
  top: calc(100% + 6px);
  right: 0;
  min-width: 150px;
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: var(--r-md);
  box-shadow: 0 10px 25px -5px rgba(0, 0, 0, 0.15), 0 8px 10px -6px rgba(0, 0, 0, 0.1);
  z-index: 60;
  padding: 4px;
  display: flex;
  flex-direction: column;
  animation: fadeIn 0.15s ease-out;
}
.latex-create-menu button {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  padding: 7px 10px;
  border: 0;
  border-radius: var(--r-sm);
  background: transparent;
  color: var(--ink);
  font-size: 12.5px;
  font-weight: 500;
  text-align: left;
  cursor: pointer;
}
.latex-create-menu button:hover { background: var(--muted); color: var(--accent); }
.latex-create-menu button svg { flex-shrink: 0; color: var(--secondary); }
.latex-create-menu button:hover svg { color: var(--accent); }
.latex-tree-check { flex-shrink: 0; width: 13px; height: 13px; margin: 0; accent-color: var(--accent-solid); }
.latex-tree-empty { padding: 14px 10px; font-size: 12.5px; color: var(--secondary); line-height: 1.6; }
.latex-tree-count { flex-shrink: 0; font-size: 11px; font-weight: 600; color: var(--secondary); background: var(--muted); border: 1px solid var(--line); border-radius: 999px; padding: 1px 7px; }
.latex-tree-grip { flex-shrink: 0; color: var(--line-strong); opacity: 0; transition: opacity var(--t); cursor: grab; }
.latex-tree-row:hover .latex-tree-grip,
.latex-tree-row:focus-within .latex-tree-grip { opacity: 1; }

/* Drag & drop */
.latex-tree-row[draggable="true"] { cursor: grab; }
.latex-tree-row.dragging { opacity: 0.4; }
.latex-tree-row.drop-target {
  background: var(--accent-soft);
  box-shadow: inset 0 0 0 2px var(--accent);
}
.latex-tree-row.drop-target .latex-tree-name { color: var(--accent); }
.latex-tree.drop-root {
  outline: 2px dashed var(--accent);
  outline-offset: -3px;
  border-radius: var(--r-md);
}

.latex-side-foot {
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  flex-wrap: wrap;
  padding: 8px;
  border-top: 1px solid var(--line);
  background: var(--muted);
}
.latex-side-foot .field-group { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
.latex-side-foot .latex-deselect { color: var(--danger); }
.latex-side-foot .latex-deselect:hover { color: var(--danger); background: var(--danger-soft); }
.latex-foot-info { font-size: 12px; color: var(--secondary); }
.latex-batch { display: flex; align-items: center; gap: 8px; font-size: 12px; font-weight: 500; color: var(--secondary); min-width: 0; }
.latex-batch .spinner { color: var(--accent); flex-shrink: 0; }
.latex-batch span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
@media (hover: none) {
  .latex-tree-actions { opacity: 1; }
  /* Touch devices have no hover - keep inspect affordance visible on page thumbs */
  .page-thumb-overlay { opacity: 1; }
  /* Drag affordances are desktop-only visuals; on touch the row menu is the
     mechanism, so keep the grip visible as a hint and enlarge the row actions */
  .latex-tree-grip { opacity: 1; }
}

/* Touch ergonomics: roomier tap targets for the small tree/toolbar controls
   (44px is the minimum comfortable finger target; these sit inside larger rows) */
@media (hover: none) and (pointer: coarse) {
  .latex-tree-row { height: 38px; }
  .latex-tree-action { width: 30px; height: 30px; }
  .latex-tree-check { width: 16px; height: 16px; }
  .segmented button { min-height: 38px; }
  .chip-btn { height: 34px; }
  .icon-button, .icon-btn-sm { min-width: 40px; min-height: 40px; }
}

/* Name/rename dialog */
.latex-name-dialog { padding: 18px; display: flex; flex-direction: column; gap: 14px; }
.latex-name-dialog h2 { font-size: 16px; font-weight: 600; letter-spacing: -0.015em; }
.latex-name-dialog label { display: flex; flex-direction: column; gap: 6px; font-size: 13px; font-weight: 500; color: var(--secondary); }
.latex-name-dialog input { width: 100%; }
.latex-name-dialog footer { display: flex; justify-content: flex-end; gap: 8px; }
.latex-pane {
  min-height: 0;
  min-width: 0;
  display: flex;
  flex-direction: column;
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: var(--r-lg);
  box-shadow: var(--shadow-xs);
  overflow: hidden;
}
.latex-pane-head {
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  min-height: 50px;
  padding: 9px 12px;
  border-bottom: 1px solid var(--line);
  background: var(--muted);
  font-size: 12.5px;
  font-weight: 600;
  letter-spacing: 0.01em;
  color: var(--secondary);
}
.latex-pane-head .field-group { display: flex; align-items: center; gap: 8px; }
.latex-pane-head .btn-sm { min-height: 32px; }
.latex-icon-btn { width: 32px; min-width: 32px; padding: 0; }
.latex-pane-meta { font-weight: 500; font-size: 12px; white-space: nowrap; line-height: 32px; }
.latex-editor-pane .latex-source-head {
  container: latex-source / inline-size;
  flex-wrap: nowrap;
  min-height: 40px;
  padding-block: 4px;
}
.latex-source-title,
.latex-source-actions {
  display: flex;
  align-items: center;
  gap: 6px;
}
.latex-source-title { flex: 1 1 auto; min-width: 0; }
.latex-source-title .latex-entry-pill,
.latex-source-meta {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.latex-source-meta { font-weight: 500; font-size: 12px; }
.latex-source-actions { flex: 0 0 auto; gap: 4px; }
.latex-source-head .latex-source-action {
  min-width: 30px;
  min-height: 30px;
  padding-inline: 6px;
  gap: 4px;
  font-size: 12px;
}
.latex-source-action > svg { flex-shrink: 0; }
.latex-source-action:focus-visible { outline-offset: -2px; }
.latex-source-clear:hover:not(:disabled) {
  background: var(--danger-soft);
  color: var(--danger);
}
@container latex-source (max-width: 355px) {
  .latex-source-cloud-meta { display: none; }
}
@container latex-source (max-width: 290px) {
  .latex-source-action > span { display: none; }
}

/* Unified slim Preview header (Left: title+meta | Center: nav+zoom | Right: fit+open+PDF) */
.latex-preview-pane .latex-preview-head {
  container: latex-preview / inline-size;
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  min-height: 40px;
  padding: 4px 10px;
  gap: 4px 8px;
  overflow: hidden;
}
.latex-preview-title {
  display: flex;
  align-items: center;
  gap: 6px;
  flex: 0 1 auto;
  min-width: 0;
  overflow: hidden;
}
.latex-preview-meta {
  font-size: 11.5px;
  font-weight: 500;
  color: var(--secondary);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  min-width: 0;
}
.latex-preview-controls,
.latex-preview-ctrl-group,
.latex-preview-actions {
  display: flex;
  align-items: center;
  flex-shrink: 0;
}
.latex-preview-controls { gap: 4px; }
.latex-preview-ctrl-group { gap: 2px; }
.latex-preview-actions { gap: 3px; }
.latex-preview-sep {
  width: 1px;
  height: 15px;
  background: var(--line);
  margin: 0 2px;
  flex-shrink: 0;
}
.latex-preview-head .latex-preview-icon {
  width: 24px;
  min-width: 24px;
  height: 24px;
  min-height: 24px;
  padding: 0;
  border-radius: 6px;
}
.latex-preview-head .latex-preview-zoom {
  height: 24px;
  min-height: 24px;
  padding: 0 5px;
  font-size: 11.5px;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  border-radius: 6px;
  min-width: 40px;
}
.latex-preview-page {
  font-size: 11.5px;
  font-weight: 500;
  font-variant-numeric: tabular-nums;
  color: var(--ink);
  white-space: nowrap;
  padding: 0 3px;
}
.latex-preview-head .latex-preview-download {
  height: 26px;
  min-height: 26px;
  padding: 0 8px;
  gap: 4px;
  font-size: 11.5px;
  border-radius: 6px;
  margin-inline-start: 2px;
}
@container latex-preview (max-width: 620px) {
  .latex-preview-meta { display: none; }
}
@container latex-preview (max-width: 450px) {
  .latex-preview-fit { display: none; }
}
@container latex-preview (max-width: 380px) {
  .latex-preview-ext { display: none; }
}
@container latex-preview (max-width: 340px) {
  .latex-preview-title { flex-basis: 100%; }
}

.latex-editor-wrap {
  flex: 1;
  min-height: 0;
  display: flex;
  background: var(--surface);
}
.latex-gutter {
  flex-shrink: 0;
  width: 44px;
  overflow: hidden;
  padding: 12px 0;
  text-align: right;
  background: var(--muted);
  border-right: 1px solid var(--line);
  color: var(--line-strong);
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, 'Liberation Mono', monospace;
  font-size: 12px;
  line-height: 1.55;
  user-select: none;
}
.latex-gutter span { display: block; padding-right: 10px; }
.latex-editor {
  flex: 1;
  min-width: 0;
  border: 0;
  outline: none;
  resize: none;
  padding: 12px 14px;
  background: var(--surface);
  color: var(--ink);
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, 'Liberation Mono', monospace;
  font-size: 13px;
  line-height: 1.55;
  tab-size: 2;
  white-space: pre;
  overflow: auto;
}
.latex-editor::placeholder { color: var(--secondary); opacity: 0.7; }

.latex-preview-body { flex: 1; min-height: 0; position: relative; background: var(--muted); }
.latex-pdf-frame { position: absolute; inset: 0; width: 100%; height: 100%; border: 0; }
.latex-in-app-pdf-viewer {
  position: absolute;
  inset: 0;
  display: flex;
  flex-direction: column;
  background: var(--muted);
  overflow: hidden;
}
.latex-pdf-controls-bar {
  background: var(--surface);
  border-bottom: 1px solid var(--line);
}
.latex-pdf-scroll-area {
  scroll-behavior: smooth;
}
.latex-pdf-page-card {
  transition: transform 0.1s ease-out;
}
.latex-preview-empty {
  position: absolute;
  inset: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 8px;
  text-align: center;
  padding: 24px;
  color: var(--secondary);
}
.latex-preview-empty p { font-weight: 600; color: var(--ink); }
.latex-preview-empty small { font-size: 13px; max-width: 34ch; line-height: 1.6; }

.latex-error {
  position: absolute;
  inset: 0;
  overflow: auto;
  padding: 16px;
  display: flex;
  flex-direction: column;
  gap: 10px;
  background: var(--surface);
}
.latex-error-head { display: flex; align-items: center; gap: 8px; color: var(--danger); }
.latex-error-head strong { color: var(--ink); font-size: 14.5px; }
.latex-error-head .btn { margin-left: auto; }
.latex-error > p { font-size: 13.5px; line-height: 1.6; color: var(--secondary); }
.latex-log {
  margin: 0;
  padding: 12px;
  border: 1px solid var(--line);
  border-radius: var(--r-md);
  background: var(--muted);
  color: var(--ink);
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, 'Liberation Mono', monospace;
  font-size: 11.5px;
  line-height: 1.5;
  white-space: pre-wrap;
  word-break: break-word;
  overflow: auto;
}

/* Mobile tab switcher for the LaTeX studio (hidden >900px) */
.latex-mobile-tabs { display: none; }

@media (max-width: 900px) {
  .latex-studio { padding: 6px 10px 10px; gap: 6px; }

  /* One pane at a time, switched by a sleek low-profile segmented control */
  .latex-mobile-tabs {
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 3px;
    background: var(--muted);
    border: 1px solid var(--line);
    border-radius: var(--r-md);
    width: 100%;
    min-width: 0;
  }

  .latex-mobile-tabs button {
    flex: 1;
    min-width: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    height: 30px;
    min-height: 30px;
    padding: 0 8px;
    border: 1px solid transparent;
    border-radius: calc(var(--r-md) - 3px);
    background: transparent;
    color: var(--secondary);
    font-size: 12px;
    font-weight: 600;
    line-height: 1;
    white-space: nowrap;
    box-shadow: none;
    transition: background var(--t), color var(--t), border-color var(--t), box-shadow var(--t);
  }
  .latex-mobile-tabs button > svg {
    width: 13px;
    height: 13px;
    flex-shrink: 0;
  }
  .latex-mobile-tabs button:hover:not(.active) {
    color: var(--ink);
  }
  .latex-mobile-tabs button.active {
    background: var(--surface);
    color: var(--accent);
    border-color: color-mix(in srgb, var(--line) 85%, transparent);
    box-shadow: var(--shadow-xs);
  }

  .latex-split,
  .latex-split.no-side {
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  .latex-divider { display: none !important; }
  .latex-side,
  .latex-pane {
    display: none;
    flex: 1;
    min-height: 0;
    max-height: none;
  }
  .latex-split.mobile-pane-files .latex-side { display: flex; }
  .latex-split.mobile-pane-editor .latex-editor-pane { display: flex; }
  .latex-split.mobile-pane-preview .latex-preview-pane { display: flex; }

  /* Pane headers: meta text + buttons must wrap, not run past the screen edge */
  .latex-pane-head { flex-wrap: wrap; row-gap: 4px; }
  .latex-pane-head .field-group { flex-wrap: wrap; min-width: 0; row-gap: 4px; }

  /* Unified Preview header on small screens: allow clean wrap with touchable controls */
  .latex-preview-pane .latex-preview-head {
    flex-wrap: wrap;
    padding: 5px 8px;
    row-gap: 4px;
    overflow: visible;
  }
  .latex-preview-head .latex-preview-icon {
    min-width: 28px;
    min-height: 28px;
  }
}

.latex-toolbar {
  --latex-control: 28px;
  --latex-icon-size: 13px;
  --latex-control-padding: 8px;
  --latex-control-font: 12px;
  --latex-control-radius: 6px;
  --latex-toolbar-gap: 8px;
  position: relative;
  display: flex;
  flex: 0 0 auto;
  align-items: center;
  gap: var(--latex-toolbar-gap);
  width: 100%;
  min-width: 0;
  padding: 3px 6px;
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: var(--r-md);
  box-shadow: var(--shadow-xs);
}
.latex-toolbar-context,
.latex-toolbar-tools,
.latex-toolbar .auth-header-toggle {
  display: flex;
  align-items: center;
  gap: var(--latex-toolbar-gap);
}
.latex-toolbar-context {
  flex: 1 1 auto;
  min-width: 0;
}
.latex-toolbar-context > button { flex: none; }
.latex-toolbar-tools {
  flex: none;
  padding-inline-start: var(--latex-toolbar-gap);
  border-inline-start: 1px solid var(--line);
}
.latex-toolbar .auth-header-toggle {
  gap: 3px;
  padding: 0;
  border: 0;
  background: transparent;
}
.latex-toolbar :is(.btn-sm, .latex-toolbar-icon, .latex-switcher-btn),
.latex-toolbar .auth-header-toggle > .btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  box-sizing: border-box;
  min-width: var(--latex-control);
  height: var(--latex-control);
  min-height: var(--latex-control);
  padding: 0 var(--latex-control-padding);
  gap: 4px;
  border-radius: var(--latex-control-radius);
  font-size: var(--latex-control-font);
  line-height: 1;
  white-space: nowrap;
}
.latex-toolbar button > svg { flex-shrink: 0; }
.latex-toolbar :is(.btn-sm, .latex-toolbar-icon, .latex-switcher-btn) > svg {
  display: block;
  width: var(--latex-icon-size);
  height: var(--latex-icon-size);
}
.latex-toolbar .latex-breadcrumb-back { font-weight: 600; }
.latex-toolbar .latex-switcher-btn {
  max-width: clamp(140px, 22vw, 240px);
  border: 1px solid transparent;
  border-start-end-radius: 0;
  border-end-end-radius: 0;
  background: transparent;
  color: var(--ink);
  font-weight: 600;
  cursor: pointer;
}
.latex-toolbar .latex-switcher-btn:hover,
.latex-toolbar .latex-switcher-btn[aria-expanded="true"] { background: var(--muted); }
.latex-switcher-label {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  line-height: 1.15;
}
.latex-toolbar .latex-toolbar-icon {
  width: var(--latex-control);
  padding: 0;
  border: 1px solid transparent;
  background: transparent;
  color: var(--secondary);
}
.latex-toolbar .latex-toolbar-icon:hover:not(:disabled) {
  background: var(--muted);
  color: var(--ink);
}
.latex-toolbar .latex-toolbar-icon[aria-pressed="true"],
.latex-toolbar .latex-toolbar-icon[aria-expanded="true"] {
  background: var(--accent-soft);
  color: var(--accent);
  border-color: color-mix(in srgb, var(--accent) 22%, transparent);
}
.latex-toolbar .latex-toolbar-rename > .latex-toolbar-icon {
  border-inline-start-color: var(--line);
  border-start-start-radius: 0;
  border-end-start-radius: 0;
}
.latex-toolbar .latex-toolbar-import { box-shadow: none; }
.latex-toolbar #btn-compile { min-width: 98px; }
.latex-toolbar .latex-account-profile {
  border-color: color-mix(in srgb, var(--accent) 24%, transparent);
  background: var(--accent-soft);
  color: var(--accent);
  font-weight: 700;
}
.latex-toolbar .latex-account-profile:hover,
.latex-toolbar .latex-account-profile[aria-expanded="true"] {
  border-color: var(--accent);
  background: var(--accent-soft);
  color: var(--accent);
}
.latex-toolbar button:focus:not(:focus-visible) { outline: none; }
.latex-toolbar button:focus-visible {
  outline: 1.5px solid var(--accent);
  outline-offset: -1px;
}
.latex-toolbar-account {
  position: relative;
  display: flex;
}
.latex-toolbar .latex-mobile-files-toggle { display: none; }
.latex-toolbar-status {
  position: absolute;
  width: 1px;
  height: 1px;
  overflow: hidden;
  clip-path: inset(50%);
}
.latex-rename-popover {
  position: absolute;
  top: calc(100% + 5px);
  inset-inline-start: 0;
  z-index: 66;
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: var(--r-md);
  box-shadow: var(--shadow-md);
  display: grid;
  gap: 6px;
  width: 340px;
  padding: 8px;
}
.latex-rename-popover label { font-size: 12px; font-weight: 600; }
.latex-rename-field { display: flex; align-items: center; gap: 4px; }
.latex-rename-field input { flex: 1; width: 0; min-width: 0; min-height: 32px; }

@media (max-width: 900px) {
  .latex-toolbar .latex-sidebar-toggle,
  .latex-toolbar .auth-header-toggle .latex-toolbar-label { display: none; }
  .latex-toolbar .latex-mobile-files-toggle { display: inline-flex; }
  .latex-toolbar .auth-header-toggle > .btn {
    width: var(--latex-control);
    padding: 0;
  }
}
@media (max-width: 600px) {
  .latex-studio {
    padding: 5px 8px calc(6px + env(safe-area-inset-bottom, 0px));
    gap: 5px;
    overflow: hidden;
  }
  .latex-toolbar {
    --latex-icon-size: 12px;
    --latex-control-padding: 6px;
    --latex-control-font: 11px;
    --latex-toolbar-gap: 4px;
    padding: 3px 4px;
    box-shadow: none;
  }
  .latex-toolbar .latex-breadcrumb { gap: 3px; }
  .latex-toolbar .latex-switcher-wrap,
  .latex-toolbar-account { position: static; }
  .latex-rename-popover { width: min(340px, 100%); }
  .latex-toolbar #btn-compile { min-width: 88px; }
  .latex-side,
  .latex-pane {
    border-radius: var(--r-md);
  }
  .latex-pane-head {
    min-height: 32px;
    padding: 5px 10px;
    gap: 6px;
    font-size: 12px;
  }
}
@media (max-width: 480px) {
  .latex-studio {
    padding: 4px 6px calc(6px + env(safe-area-inset-bottom, 0px));
    gap: 4px;
  }
  .latex-mobile-tabs { padding: 2px; }
  .latex-mobile-tabs button {
    height: 28px;
    min-height: 28px;
    padding: 0 6px;
    gap: 4px;
    font-size: 12px;
  }
}

/* Import Modal */
.import-dialog-panel {
  max-width: 640px;
  width: 92%;
  max-height: calc(100dvh - 36px);
  display: flex;
  flex-direction: column;
}
.import-modal-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 16px 20px;
  border-bottom: 1px solid var(--line);
  background: var(--surface);
}
.import-modal-title {
  display: flex;
  align-items: center;
  gap: 12px;
}
.import-modal-icon {
  display: grid;
  place-items: center;
  width: 36px;
  height: 36px;
  border-radius: var(--r-md);
  background: var(--accent-soft);
  color: var(--accent);
  flex-shrink: 0;
}
.import-dropzone {
  transition: background-color var(--t), border-color var(--t), color var(--t), box-shadow var(--t);
  cursor: pointer;
}
.import-dropzone.active {
  border-color: var(--accent) !important;
  background: var(--accent-soft) !important;
}

/* Account Dropdown & Cloud Sync — anchored right so it never clips off-viewport */
.account-menu-popover {
  position: absolute;
  top: calc(100% + 6px);
  right: 0;
  left: auto;
  transform: none;
  width: 270px;
  max-width: calc(100vw - 24px);
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: 8px;
  box-shadow: 0 8px 24px -8px rgba(0, 0, 0, 0.16), 0 2px 6px rgba(0, 0, 0, 0.04);
  z-index: 120;
  padding: 14px;
  display: flex;
  flex-direction: column;
  gap: 10px;
  animation: fadeIn 0.15s ease-out;
}
@media (max-width: 600px) {
  .account-menu-popover {
    width: min(290px, 100%);
    max-height: calc(100dvh - 100px);
    overflow-y: auto;
    z-index: 140;
  }
}
/* The mobile toolbar turns its buttons into icon tiles; the account menu
   lives inside that toolbar, so restore normal button shapes here. */
.latex-toolbar .account-menu-popover .btn {
  width: auto;
  min-width: 0;
  height: auto;
  min-height: 36px;
  padding: 8px 10px;
  border-radius: 4px;
  gap: 9px;
  position: static;
  font-size: 12px;
  font-weight: 500;
  white-space: nowrap;
  justify-content: flex-start;
  background: transparent;
  border: 1px solid transparent;
  box-shadow: none;
  color: var(--primary);
}
.latex-toolbar .account-menu-popover .btn:hover:not(:disabled) {
  background: var(--surface-sunken);
  border-color: transparent;
  transform: none;
}
.latex-toolbar .account-menu-popover .btn:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 1px;
}
.account-menu-actions,
.account-menu-secondary-actions {
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.latex-toolbar .account-menu-popover .account-signout {
  color: var(--secondary);
}
.latex-toolbar .account-menu-popover .account-signout:hover:not(:disabled) {
  color: var(--negative, #b91c1c);
}
.latex-toolbar .account-menu-popover .btn > svg {
  width: 14px;
  height: 14px;
}
.latex-toolbar .account-menu-popover .btn > span {
  display: inline;
  position: static;
  transform: none;
  font-size: inherit;
  color: inherit;
  line-height: inherit;
}
.account-profile-row {
  display: flex;
  align-items: center;
  gap: 10px;
  padding-bottom: 10px;
  border-bottom: 1px solid var(--line);
}
.account-avatar {
  width: 34px;
  height: 34px;
  border-radius: 5px;
  background: var(--accent-soft);
  color: var(--accent);
  display: grid;
  place-items: center;
  font-weight: 600;
  font-size: 14px;
  flex-shrink: 0;
}
.account-info {
  display: flex;
  flex-direction: column;
  min-width: 0;
}
.account-email {
  font-size: 13px;
  font-weight: 600;
  color: var(--primary);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.account-provider-tag {
  font-size: 11px;
  color: var(--secondary);
  display: flex;
  align-items: center;
  gap: 4px;
}
.account-sync-status-box {
  padding: 2px 0 12px;
  border-bottom: 1px solid var(--line);
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.account-sync-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 12px;
}
.sync-badge {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-weight: 600;
  font-size: 11.5px;
}
.sync-badge.synced { color: #10b981; }
.sync-badge.syncing { color: #f59e0b; }
.sync-badge.error { color: #ef4444; }
.sync-badge.local { color: var(--secondary); }
.sync-badge.offline { color: var(--warning); }

.offline-pill {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 28px;
  padding: 0 10px;
  border-radius: 999px;
  font-size: 12px;
  font-weight: 600;
  color: var(--warning);
  background: var(--warning-soft);
  border: 1px solid color-mix(in srgb, var(--warning) 30%, transparent);
}

.notice.offline-notice {
  background: var(--warning-soft);
  color: var(--ink);
  border-color: color-mix(in srgb, var(--warning) 35%, transparent);
}
.notice.offline-notice > svg { color: var(--warning); flex-shrink: 0; margin-top: 1px; }
.notice.offline-notice button:hover { background: color-mix(in srgb, var(--warning) 14%, transparent); }

.auth-modal-panel .btn.secondary {
  transition: background-color 0.15s ease, border-color 0.15s ease, transform 0.1s ease;
}
.auth-modal-panel .btn.secondary:hover:not(:disabled) {
  background: var(--surface-sunken);
  border-color: var(--line-strong);
  transform: translateY(-0.5px);
}

/* Header User Badge & Auth Toggle */
.header-user-badge {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  padding: 4px 10px 4px 5px;
  border-radius: 9999px;
  border: 1px solid var(--line);
  background: var(--surface-sunken);
  color: var(--primary);
  font-weight: 500;
  font-size: 12.5px;
  cursor: pointer;
  transition: background 0.15s ease, border-color 0.15s ease;
}
.header-user-badge:hover {
  background: var(--surface);
  border-color: var(--line-strong);
}
.user-avatar-dot {
  width: 22px;
  height: 22px;
  border-radius: 50%;
  background: linear-gradient(135deg, var(--accent) 0%, #6366f1 100%);
  color: #fff;
  font-size: 11px;
  font-weight: 700;
  display: grid;
  place-items: center;
}
.header-user-email-text {
  max-width: 120px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.auth-header-toggle {
  display: inline-flex;
  border-radius: var(--r-sm);
  background: var(--surface-sunken);
  border: 1px solid var(--line);
  padding: 2px;
  gap: 2px;
}
.auth-header-toggle .btn {
  padding: 3px 9px;
  font-size: 12px;
  border-radius: calc(var(--r-sm) - 2px);
  height: 28px;
  display: inline-flex;
  align-items: center;
  gap: 5px;
}





/* ==========================================================================
   Dashboard — landing screen (mode launcher, stats, activity feed)
   ========================================================================== */

.dashboard-page {
  width: 100%;
  max-width: 980px;
  margin: 0 auto;
  padding: clamp(16px, 3vw, 32px);
  display: flex;
  flex-direction: column;
  gap: 26px;
  overflow-y: auto;
}

/* Mode launcher cards */
.dashboard-cards {
  display: grid;
  grid-template-columns: repeat(6, minmax(0, 1fr));
  gap: 14px;
  padding: 20px 24px 24px;
  align-items: stretch;
}
.dashboard-card {
  grid-column: span 2;
  display: flex;
  align-items: flex-start;
  gap: 14px;
  width: 100%;
  height: 100%;
  min-width: 0;
  text-align: left;
  padding: 18px;
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: var(--r-lg);
  box-shadow: var(--shadow-sm);
  cursor: pointer;
  transition: transform var(--t), box-shadow var(--t), border-color var(--t);
}
.dashboard-card:nth-child(4):nth-last-child(2),
.dashboard-card:nth-child(5):last-child {
  grid-column: span 3;
}
.dashboard-card:hover {
  transform: translateY(-2px);
  border-color: var(--accent);
  box-shadow: var(--shadow-md);
}
.dashboard-card:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}
.dashboard-card-icon {
  flex: none;
  width: 40px;
  height: 40px;
  border-radius: var(--r-md);
  display: grid;
  place-items: center;
  border: 1px solid transparent;
}
.ch-tint-1 { background: var(--ch-1-bg); color: var(--ch-1-ink); border-color: var(--ch-1-border); }
.ch-tint-3 { background: var(--ch-3-bg); color: var(--ch-3-ink); border-color: var(--ch-3-border); }
.ch-tint-4 { background: var(--ch-4-bg); color: var(--ch-4-ink); border-color: var(--ch-4-border); }
.ch-tint-6 { background: var(--ch-6-bg); color: var(--ch-6-ink); border-color: var(--ch-6-border); }
.ch-tint-8 { background: var(--ch-8-bg); color: var(--ch-8-ink); border-color: var(--ch-8-border); }
.dashboard-card-body { display: flex; flex: 1 1 auto; flex-direction: column; gap: 6px; min-width: 0; }
.dashboard-card-title {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  width: 100%;
  font-weight: 650;
  font-size: 14.5px;
  line-height: 1.3;
  color: var(--ink);
}
.dashboard-card-title svg { flex: none; color: var(--secondary); transition: transform var(--t), color var(--t); }
.dashboard-card:hover .dashboard-card-title svg { transform: translateX(3px); color: var(--accent); }
.dashboard-card-desc { font-size: 12.8px; line-height: 1.5; color: var(--secondary); overflow-wrap: anywhere; }

/* Sections & headings */
.dashboard-section { display: flex; flex-direction: column; gap: 12px; }
.dashboard-heading {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  margin: 0;
  font-size: 13px;
  font-weight: 650;
  letter-spacing: 0.02em;
  text-transform: uppercase;
  color: var(--secondary);
}
.dashboard-feed-head { display: flex; align-items: center; justify-content: space-between; gap: 10px; }

/* Stat tiles */
.dashboard-stats {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
  gap: 12px;
}
.dashboard-stat {
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: var(--r-md);
  padding: 14px 16px;
  display: flex;
  flex-direction: column;
  gap: 3px;
  box-shadow: var(--shadow-xs);
}
.dashboard-stat-value { font-size: 24px; font-weight: 700; color: var(--ink); line-height: 1.15; }
.dashboard-stat-label { font-size: 12px; color: var(--secondary); }

/* Activity feed */
.dashboard-feed {
  list-style: none;
  margin: 0;
  padding: 0;
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: var(--r-md);
  box-shadow: var(--shadow-xs);
  overflow: hidden;
}
.dashboard-feed-item {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 11px 14px;
  border-bottom: 1px solid var(--line);
}
.dashboard-feed-item:last-child { border-bottom: none; }
.dashboard-feed-icon {
  flex: none;
  width: 30px;
  height: 30px;
  border-radius: var(--r-sm);
  display: grid;
  place-items: center;
  background: var(--accent-soft);
  color: var(--accent);
}
.dashboard-feed-icon.error { background: var(--danger-soft); color: var(--danger); }
.dashboard-feed-text { min-width: 0; display: flex; flex-direction: column; gap: 2px; }
.dashboard-feed-title {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 13.5px;
  font-weight: 600;
  color: var(--ink);
}
.dashboard-feed-desc {
  font-size: 12.3px;
  color: var(--secondary);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.dashboard-feed-time { margin-left: auto; flex: none; font-size: 12px; color: var(--secondary); }

.dashboard-empty {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 22px 18px;
  color: var(--secondary);
  font-size: 13.5px;
  background: var(--muted);
  border: 1px dashed var(--line-strong);
  border-radius: var(--r-md);
}
.dashboard-empty svg { flex: none; color: var(--line-strong); }

.dashboard-sync-hint {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  margin: 0;
  font-size: 12.5px;
  color: var(--secondary);
  flex-wrap: wrap;
}
.link-btn {
  background: none;
  border: none;
  padding: 0;
  font: inherit;
  font-size: 12.5px;
  color: var(--accent);
  cursor: pointer;
  text-decoration: underline;
  text-underline-offset: 2px;
}
.link-btn:hover { color: var(--accent-deep); }

@media (max-width: 640px) {
  .dashboard-feed-time { display: none; }
}

/* ==========================================================================
   Projects browser — dashboard landing (folders -> projects -> studio).
   Single column: no sidebar; folders and unfiled projects are listed in one
   panel, a folder click drills in, and a project click opens the studio.
   ========================================================================== */

.projects-page {
  width: 100%;
  max-width: 960px;
  margin: 0 auto;
  padding: clamp(20px, 4vw, 44px) clamp(16px, 3vw, 28px);
  display: flex;
  flex-direction: column;
  gap: 20px;
  overflow-y: auto;
}

.projects-layout {
  display: flex;
  flex-direction: column;
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: var(--r-lg);
  box-shadow: var(--shadow-sm);
  overflow: hidden;
  min-height: auto;
}

/* Main panel */
.projects-main { display: flex; flex-direction: column; min-width: 0; flex: 1; }
.projects-main-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
  padding: 20px 24px 16px;
  border-bottom: 1px solid var(--line);
}
.projects-title {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 0;
  font-size: 17px;
  font-weight: 700;
  color: var(--ink);
  min-width: 0;
}
.projects-back {
  border: none;
  background: transparent;
  color: var(--secondary);
  width: 26px;
  height: 26px;
  border-radius: var(--r-sm);
  display: grid;
  place-items: center;
  cursor: pointer;
  flex: none;
}
.projects-back:hover { background: var(--muted); color: var(--ink); }
.projects-title-meta { display: block; margin-top: 3px; font-size: 12.5px; color: var(--secondary); }
/* Title row: title on the left, (mobile-only) search toggle on the right */
.projects-title-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex: 1 1 auto;
  min-width: 0;
}
.projects-search-toggle { display: none; }
.projects-head-actions { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
.projects-search { position: relative; }
.projects-search svg { display: none; }
.projects-search input {
  width: 220px;
  max-width: 100%;
  padding: 7px 10px;
  border: 1px solid var(--line);
  border-radius: var(--r-sm);
  background: var(--surface-sunken);
  color: var(--ink);
  font: inherit;
  font-size: 13px;
}
.projects-search input:focus { outline: none; border-color: var(--accent); }

/* Rows: two-line layout (name over meta) so long names never fight the
   action buttons for space */
.projects-list { display: flex; flex-direction: column; overflow-y: auto; flex: 1; }
.projects-group-label {
  padding: 14px 18px 6px;
  font-size: 11.5px;
  font-weight: 650;
  letter-spacing: 0.03em;
  text-transform: uppercase;
  color: var(--secondary);
}
.projects-row {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 11px 18px;
  border-bottom: 1px solid var(--line);
  cursor: pointer;
  transition: background var(--t);
}
.projects-list > .projects-row:last-child { border-bottom: none; }
.projects-row:hover { background: var(--muted); }
.projects-row-icon { flex: none; color: var(--accent); }
.projects-row-icon.folder { color: #60a5fa; }
.projects-row-main { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
.projects-row-name-line { display: flex; align-items: center; gap: 8px; min-width: 0; }
.projects-row-name {
  font-weight: 600;
  font-size: 14px;
  color: var(--ink);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.projects-row-path {
  flex: none;
  font-size: 11.5px;
  color: var(--secondary);
  background: var(--muted);
  border: 1px solid var(--line);
  padding: 2px 8px;
  border-radius: 999px;
}
.projects-row-meta { font-size: 12.3px; color: var(--secondary); }
.projects-row-chevron { flex: none; color: var(--secondary); }
.projects-row:hover .projects-row-chevron { color: var(--accent); }
.projects-row-actions { display: none; align-items: center; gap: 2px; flex: none; }
.projects-row:hover .projects-row-actions,
.projects-row:focus-within .projects-row-actions { display: inline-flex; }
.projects-row-action {
  border: none;
  background: transparent;
  color: var(--secondary);
  width: 27px;
  height: 27px;
  border-radius: var(--r-sm);
  display: grid;
  place-items: center;
  cursor: pointer;
  transition: background var(--t), color var(--t);
}
.projects-row-action:hover { background: var(--surface); color: var(--ink); }
.projects-row-action.danger:hover { color: var(--danger); }

.projects-empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
  text-align: center;
  padding: 48px 24px;
  color: var(--secondary);
  font-size: 13.5px;
}
.projects-empty svg { color: var(--line-strong); margin-bottom: 4px; }
.projects-empty h2 { margin: 0; font-size: 16px; color: var(--ink); }
.projects-empty p { margin: 0 0 10px; max-width: 380px; line-height: 1.5; }

/* ==========================================================================
   LaTeX Studio — Projects Hub (2-Column Rail + Project Table)
   ========================================================================== */
.hub-page {
  display: flex;
  flex: 1 1 auto;
  min-height: 0;
  width: 100%;
  height: 100%;
  background: var(--bg);
  overflow: hidden;
}

.hub-rail {
  width: 228px;
  flex: 0 0 228px;
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 14px 10px;
  background: var(--surface);
  border-right: 1px solid var(--line);
  overflow-y: auto;
}

.hub-rail-group {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.hub-rail-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  width: 100%;
  padding: 7px 10px;
  border: 1px solid transparent;
  border-radius: var(--r-sm);
  background: transparent;
  color: var(--ink);
  font-size: 13px;
  font-weight: 500;
  text-align: left;
  cursor: pointer;
  transition: background var(--t), color var(--t), border-color var(--t);
}
.hub-rail-item:hover { background: var(--muted); }
.hub-rail-item.active {
  background: var(--accent-soft);
  color: var(--accent);
  font-weight: 600;
}
.hub-rail-item-label {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.hub-rail-count {
  flex-shrink: 0;
  font-size: 11px;
  font-weight: 600;
  color: var(--secondary);
  background: var(--muted);
  border: 1px solid var(--line);
  border-radius: 999px;
  padding: 0 7px;
  line-height: 18px;
}
.hub-rail-item.active .hub-rail-count,
.hub-rail-folder.active .hub-rail-count {
  color: var(--accent);
  border-color: color-mix(in srgb, var(--accent) 30%, transparent);
  background: color-mix(in srgb, var(--accent) 10%, transparent);
}

.hub-rail-section-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 6px 8px 2px;
  font-size: 11px;
  font-weight: 700;
  letter-spacing: 0.05em;
  text-transform: uppercase;
  color: var(--secondary);
}

.hub-rail-folders {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.hub-rail-empty {
  padding: 8px 10px;
  font-size: 12px;
  color: var(--secondary);
}

.hub-rail-folder {
  display: flex;
  align-items: center;
  gap: 2px;
  border-radius: var(--r-sm);
  transition: background var(--t);
}
.hub-rail-folder:hover { background: var(--muted); }
.hub-rail-folder.active { background: var(--accent-soft); }

.hub-rail-folder-btn {
  flex: 1 1 auto;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 6px 8px;
  border: none;
  background: transparent;
  color: var(--ink);
  font-size: 13px;
  font-weight: 500;
  text-align: left;
  cursor: pointer;
}
.hub-rail-folder.active .hub-rail-folder-btn {
  color: var(--accent);
  font-weight: 600;
}
.hub-rail-folder-name {
  flex: 1 1 auto;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.hub-rail-folder-actions {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  padding-right: 4px;
  opacity: 0;
  transition: opacity var(--t);
}
.hub-rail-folder:hover .hub-rail-folder-actions,
.hub-rail-folder:focus-within .hub-rail-folder-actions {
  opacity: 1;
}

.hub-icon-btn {
  display: inline-grid;
  place-items: center;
  width: 26px;
  height: 26px;
  border: none;
  border-radius: var(--r-sm);
  background: transparent;
  color: var(--secondary);
  cursor: pointer;
  transition: background var(--t), color var(--t);
}
.hub-icon-btn:hover { background: var(--surface); color: var(--ink); box-shadow: var(--shadow-xs); }
.hub-icon-btn.danger:hover { color: var(--danger); background: var(--danger-soft); }

.hub-main {
  flex: 1 1 auto;
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  padding: clamp(14px, 2.2vw, 24px);
  gap: 14px;
  overflow-y: auto;
}

.hub-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: nowrap;
}
.hub-header-title {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
  flex-shrink: 0;
}
.hub-header-title h1 {
  margin: 0;
  font-size: 20px;
  font-weight: 700;
  color: var(--ink);
  letter-spacing: -0.015em;
  white-space: nowrap;
}
.hub-storage-pill {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 11.5px;
  font-weight: 500;
  color: var(--secondary);
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: 999px;
  padding: 2px 9px;
  white-space: nowrap;
}

.hub-toolbar {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 8px;
  flex-wrap: nowrap;
  flex: 1 1 auto;
  min-width: 0;
}
.hub-toolbar .btn {
  height: 34px;
  min-height: 34px;
  white-space: nowrap;
  flex-shrink: 0;
}
.hub-search {
  position: relative;
  flex: 0 1 240px;
  width: 240px;
  min-width: 150px;
  display: flex;
  align-items: center;
}
.hub-search svg {
  position: absolute;
  left: 11px;
  top: 50%;
  transform: translateY(-50%);
  color: var(--secondary);
  pointer-events: none;
  z-index: 1;
}
.hub-search input:not([type="checkbox"]):not([type="range"]) {
  width: 100%;
  height: 34px;
  min-height: 34px;
  padding: 0 10px 0 34px;
  border: 1px solid var(--line);
  border-radius: var(--r-sm);
  background: var(--surface);
  color: var(--ink);
  font-size: 13px;
}
.hub-search input:not([type="checkbox"]):not([type="range"]):focus {
  outline: none;
  border-color: var(--accent);
}
.hub-sort-select {
  height: 34px;
  min-height: 34px;
  padding: 0 10px;
  border: 1px solid var(--line);
  border-radius: var(--r-sm);
  background: var(--surface);
  color: var(--ink);
  font-size: 12.5px;
  cursor: pointer;
  flex-shrink: 0;
  white-space: nowrap;
}

.hub-folders-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(260px, 1fr));
  gap: 12px;
  padding: 14px;
  overflow-y: auto;
  align-content: start;
}
.hub-folder-card {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 14px;
  border: 1px solid var(--line);
  border-radius: var(--r-md);
  background: var(--surface);
  cursor: pointer;
  transition: border-color var(--t), background var(--t), box-shadow var(--t);
}
.hub-folder-card:hover {
  border-color: var(--accent);
  background: var(--muted);
  box-shadow: var(--shadow-xs);
}
.hub-folder-card-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}
.hub-folder-card-title {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  color: var(--ink);
  font-size: 14px;
  font-weight: 600;
}
.hub-folder-card-title svg {
  flex-shrink: 0;
  color: var(--accent);
}
.hub-folder-card-title span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.hub-folder-card-actions {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  flex-shrink: 0;
  opacity: 0;
  transition: opacity var(--t);
}
.hub-folder-card:hover .hub-folder-card-actions,
.hub-folder-card:focus-within .hub-folder-card-actions {
  opacity: 1;
}
.hub-folder-card-projects {
  display: flex;
  flex-direction: column;
  gap: 4px;
  min-height: 28px;
}
.hub-folder-project-chip {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  width: 100%;
  padding: 4px 8px;
  border: 1px solid transparent;
  border-radius: var(--r-sm);
  background: var(--muted);
  color: var(--ink);
  font-size: 12.5px;
  text-align: left;
  transition: border-color var(--t), background var(--t);
}
.hub-folder-card:hover .hub-folder-project-chip {
  background: var(--surface);
}
.hub-folder-project-chip:hover {
  border-color: var(--accent);
  color: var(--accent);
}
.hub-folder-project-chip svg {
  flex-shrink: 0;
  color: var(--secondary);
}
.hub-folder-project-chip span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.hub-folder-card-empty {
  font-size: 12.5px;
  color: var(--secondary);
  padding: 4px 0;
}
.hub-folder-card-more {
  font-size: 11.5px;
  color: var(--secondary);
  padding: 2px 8px 0;
}
.hub-folder-card-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  margin-top: auto;
  padding-top: 8px;
  border-top: 1px solid var(--line);
  font-size: 12px;
  color: var(--secondary);
}

.hub-table-wrap {
  flex: 1 1 auto;
  min-height: 0;
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: var(--r-md);
  overflow: hidden;
  display: flex;
  flex-direction: column;
}

.hub-table {
  display: flex;
  flex-direction: column;
  width: 100%;
  overflow-y: auto;
}

.hub-table-head,
.hub-table-row {
  display: grid;
  grid-template-columns: minmax(180px, 2.2fr) minmax(110px, 1fr) 82px 120px 132px;
  align-items: center;
  gap: 10px;
  padding: 0 14px;
}

.hub-table-head {
  min-height: 36px;
  font-size: 11.5px;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  color: var(--secondary);
  background: var(--muted);
  border-bottom: 1px solid var(--line);
}
.hub-col-actions { text-align: right; }

.hub-table-row {
  min-height: 48px;
  border-bottom: 1px solid var(--line);
  cursor: pointer;
  transition: background var(--t);
}
.hub-table-row:last-child { border-bottom: none; }
.hub-table-row:hover { background: var(--muted); }
.hub-table-row:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }

.hub-cell-name {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  color: var(--ink);
  font-size: 13.5px;
  font-weight: 600;
}
.hub-cell-name svg { flex-shrink: 0; color: var(--accent); }
.hub-open-button {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  padding: 0;
  border: 0;
  background: transparent;
  color: inherit;
  text-align: start;
  cursor: pointer;
}
.hub-open-button:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
.hub-project-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.hub-cell-folder { min-width: 0; }
.hub-folder-badge {
  display: inline-flex;
  align-items: center;
  max-width: 100%;
  padding: 2px 8px;
  border-radius: 999px;
  font-size: 11.5px;
  font-weight: 500;
  background: var(--muted);
  border: 1px solid var(--line);
  color: var(--ink);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.hub-folder-badge.unfiled {
  color: var(--secondary);
  background: transparent;
  border-style: dashed;
}

.hub-cell-meta {
  font-size: 12.5px;
  color: var(--secondary);
  white-space: nowrap;
}

.hub-cell-actions {
  display: inline-flex;
  align-items: center;
  justify-content: flex-end;
  gap: 2px;
}

.hub-move-dialog {
  display: flex;
  flex-direction: column;
  padding: 0;
  overflow: hidden;
  border-radius: var(--r-md);
}
.hub-move-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  padding: 18px 20px 14px;
  border-bottom: 1px solid var(--line);
}
.hub-move-head-copy {
  display: flex;
  flex-direction: column;
  gap: 3px;
  min-width: 0;
}
.hub-move-head h2 {
  margin: 0;
  font-size: 15.5px;
  font-weight: 600;
  letter-spacing: -0.015em;
  color: var(--ink);
  line-height: 1.3;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.hub-move-sub {
  margin: 0;
  font-size: 12.5px;
  color: var(--secondary);
  line-height: 1.4;
}
.hub-move-close {
  font-size: 18px;
  line-height: 1;
  flex-shrink: 0;
  margin-top: -2px;
}
.hub-move-list {
  display: flex;
  flex-direction: column;
  gap: 3px;
  padding: 10px 12px;
  max-height: 300px;
  overflow-y: auto;
}
.hub-move-section-label {
  padding: 8px 10px 4px;
  font-size: 11px;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.05em;
  color: var(--secondary);
}
.hub-move-option {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  padding: 8px 10px;
  border: 1px solid transparent;
  border-radius: var(--r-sm);
  background: transparent;
  color: var(--ink);
  font-size: 13.5px;
  font-weight: 500;
  text-align: left;
  cursor: pointer;
  transition: background var(--t), border-color var(--t), color var(--t);
}
.hub-move-option:hover {
  background: var(--muted);
}
.hub-move-option.active {
  border-color: color-mix(in srgb, var(--accent) 32%, transparent);
  background: var(--accent-soft);
  color: var(--accent);
  font-weight: 600;
}
.hub-move-opt-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 28px;
  height: 28px;
  border-radius: var(--r-sm);
  background: var(--muted);
  color: var(--secondary);
  flex-shrink: 0;
  transition: background var(--t), color var(--t);
}
.hub-move-option:hover .hub-move-opt-icon {
  background: var(--surface);
  color: var(--ink);
}
.hub-move-option.active .hub-move-opt-icon {
  background: color-mix(in srgb, var(--accent) 14%, transparent);
  color: var(--accent);
}
.hub-move-opt-name {
  flex: 1 1 auto;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.hub-move-opt-right {
  display: inline-flex;
  align-items: center;
  flex-shrink: 0;
}
.hub-move-current-pill {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 2px 8px;
  border-radius: 999px;
  background: color-mix(in srgb, var(--accent) 14%, transparent);
  color: var(--accent);
  font-size: 11.5px;
  font-weight: 600;
}
.hub-move-opt-count {
  min-width: 22px;
  padding: 1px 7px;
  border-radius: 999px;
  background: var(--muted);
  color: var(--secondary);
  font-size: 11.5px;
  font-weight: 500;
  text-align: center;
}
.hub-move-foot {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 8px;
  padding: 12px 16px;
  border-top: 1px solid var(--line);
  background: var(--muted);
}

/* ==========================================================================
   LaTeX Studio — Scoped Editor Breadcrumb, Project Switcher & Virtual Tree
   ========================================================================== */
.latex-breadcrumb,
.latex-breadcrumb-parent {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}
.latex-breadcrumb-back,
.latex-breadcrumb-sep { flex: none; }
.latex-breadcrumb-sep {
  color: var(--line-strong);
  font-size: 12px;
  user-select: none;
}
.latex-breadcrumb-folder {
  max-width: clamp(100px, 14vw, 200px);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 12px;
  color: var(--secondary);
}

.latex-switcher-wrap {
  position: relative;
  display: flex;
  align-items: center;
  min-width: calc(2 * var(--latex-control));
  border-radius: var(--latex-control-radius);
  background: var(--surface-sunken);
  box-shadow: inset 0 0 0 1px var(--line);
}
.latex-toolbar-rename {
  display: flex;
  flex: none;
}

.latex-switcher-menu {
  position: absolute;
  top: calc(100% + 4px);
  inset-inline-start: 0;
  z-index: 65;
  min-width: 220px;
  max-width: 300px;
  max-height: 320px;
  overflow-y: auto;
  padding: 6px;
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: var(--r-md);
  box-shadow: var(--shadow-md);
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.latex-switcher-group-title {
  padding: 3px 8px;
  font-size: 10.5px;
  font-weight: 700;
  text-align: start;
  text-transform: uppercase;
  letter-spacing: 0.05em;
  color: var(--secondary);
}
.latex-switcher-menu .latex-switcher-item {
  display: flex;
  align-items: center;
  justify-content: flex-start;
  gap: 7px;
  width: 100%;
  padding: 6px 8px;
  border: none;
  border-radius: var(--r-sm);
  background: transparent;
  color: var(--ink);
  font-size: 12.5px;
  line-height: 1.25;
  text-align: start;
  cursor: pointer;
}
.latex-switcher-item:hover { background: var(--muted); }
.latex-switcher-item.active {
  background: var(--accent-soft);
  color: var(--accent);
  font-weight: 600;
}
.latex-switcher-item span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.latex-main-badge {
  flex-shrink: 0;
  font-size: 10px;
  font-weight: 700;
  letter-spacing: 0.02em;
  padding: 1px 6px;
  border-radius: 999px;
  background: var(--accent-soft);
  color: var(--accent);
  border: 1px solid color-mix(in srgb, var(--accent) 28%, transparent);
}

.latex-entry-pill {
  font-size: 11px;
  font-weight: 500;
  color: var(--accent);
  background: var(--accent-soft);
  border-radius: 999px;
  padding: 1px 8px;
  white-space: nowrap;
}

.latex-tree-row.vdir {
  font-weight: 600;
  color: var(--ink);
}
.latex-tree-row.vdir.open .latex-chevron {
  transform: rotate(90deg);
}

.hub-page > .hub-folders-toggle { display: none; }

@media (max-width: 820px) {
  .hub-page {
    display: grid;
    grid-template: auto minmax(0, 1fr) / minmax(0, 1fr);
    --hub-inset: 12px;
  }
  .hub-page > .hub-folders-toggle {
    display: inline-flex;
    justify-self: start;
    margin: 10px var(--hub-inset) 0;
    min-height: 40px;
  }
  .hub-main, .hub-rail {
    grid-row: 2;
    min-height: 0;
    padding: 10px var(--hub-inset) calc(16px + env(safe-area-inset-bottom));
    overscroll-behavior-y: contain;
  }
  .hub-main { gap: 10px; }
  .hub-page:not(.hub-folders-open) .hub-rail,
  .hub-folders-open .hub-main { display: none; }
  .hub-rail { width: auto; border: 0; }
  .hub-header {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    flex: none;
    gap: 9px;
  }
  .hub-header-title { gap: 6px 10px; flex-wrap: wrap; }
  .hub-header-title h1 { font-size: 18px; white-space: normal; overflow-wrap: anywhere; }
  .hub-toolbar {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 6px;
  }
  .hub-search, .hub-sort-select { min-width: 0; width: 100%; }
  .hub-toolbar .btn, .hub-sort-select,
  .hub-search input:not([type="checkbox"]):not([type="range"]) { min-height: 42px; }
  .hub-toolbar .btn { justify-content: center; }
  .hub-import-local { grid-column: 1 / -1; }
  .hub-table-wrap { flex: none; }
  .hub-table, .hub-folders-grid { overflow: visible; }
  .hub-folders-grid { grid-template-columns: repeat(auto-fill, minmax(min(100%, 245px), 1fr)); padding: 8px; gap: 8px; }
  .hub-folder-card { min-width: 0; padding: 10px; gap: 8px; }
  .hub-folder-card-actions, .hub-rail-folder-actions { opacity: 1; }
  .hub-rail-item, .hub-rail-folder-btn, .hub-folder-project-chip, .hub-open-button { min-height: 42px; }
  .hub-page .hub-icon-btn { width: 40px; height: 40px; }
  .hub-table-head, .hub-table-row {
    grid-template-columns: minmax(0, 1fr) minmax(65px, auto) auto;
    padding-inline: 10px;
    gap: 7px;
  }
  .hub-table-head > :nth-child(2),
  .hub-table-row > :nth-child(2),
  .hub-table-head > :nth-child(3),
  .hub-table-row > :nth-child(3) { display: none; }
}

@media (max-width: 480px) {
  .hub-table-head, .hub-table-row { grid-template-columns: minmax(0, 1fr) auto; }
  .hub-table-row .hub-cell-name { grid-column: 1 / -1; }
  .hub-table-head > :nth-child(4) { display: none; }
  .hub-table-row .hub-cell-actions { justify-self: end; }
}

@media (max-width: 600px) {
  .latex-breadcrumb-parent { display: none; }
  .latex-switcher-menu {
    min-width: 0;
    width: min(280px, 100%);
  }
}
@media (max-width: 420px) {
  .latex-toolbar :is(.latex-breadcrumb-back, .latex-toolbar-import) {
    width: var(--latex-control);
    padding: 0;
  }
  .latex-toolbar :is(.latex-breadcrumb-back, .latex-toolbar-import) > .latex-toolbar-label {
    display: none;
  }
}
/* --------------------------------------------------------------------------
   Mobile optimisation (<= 820px): one tight scroll, thumb-sized targets.
   -------------------------------------------------------------------------- */
@media (max-width: 820px) {
  .projects-page { padding: 10px; gap: 12px; }
  .projects-layout {
    flex: 0 0 auto;
    min-height: 0;
    border-radius: var(--r-md);
  }
  /* Use the page as the only vertical scroller on mobile. A nested flexible
     list can collapse and hide later folders/projects in short viewports. */
  .projects-list {
    flex: none;
    overflow-y: visible;
  }

  /* Head: title row, then search on its own line, then two equal buttons */
  .projects-main-head {
    display: grid;
    grid-template-columns: 1fr;
    padding: 12px 12px 10px;
  }
  .projects-title {
    font-size: 16px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .projects-title-meta { margin-top: 1px; font-size: 11.5px; }
  .projects-back { width: 24px; height: 24px; }

  /* Search lives behind an icon button opposite the title; tapping it
     expands the full-width input above the create buttons */
  .projects-search-toggle {
    display: grid;
    place-items: center;
    width: 38px;
    height: 38px;
    flex: none;
    border: 1px solid var(--line);
    border-radius: var(--r-sm);
    background: var(--surface);
    color: var(--secondary);
  }
  .projects-search-toggle:hover { color: var(--ink); }
  .projects-search-toggle.active {
    color: var(--accent);
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .projects-search { display: none; }
  .projects-search.open { display: block; grid-column: 1 / -1; }

  .projects-head-actions {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
    margin-top: 10px;
  }
  .projects-head-actions .btn {
    width: 100%;
    justify-content: center;
    min-height: 38px;
  }
  .projects-search { grid-column: 1 / -1; }
  .projects-search svg { display: none; }
  .projects-search input {
    width: 100%;
    padding: 8px 10px;
  }

  /* Rows: 56px two-line rows with always-visible 32px action buttons */
  .projects-row {
    padding: 10px 12px;
    gap: 10px;
    min-height: 56px;
    align-items: center;
  }
  .projects-row-actions { display: inline-flex; }
  .projects-row-action { width: 32px; height: 32px; }
  .projects-row-meta { font-size: 11.5px; }
  .projects-row-name { font-size: 13.5px; }
  .projects-row-chevron { width: 18px; height: 18px; }
  .projects-row-path { font-size: 11px; padding: 1px 7px; }
  .projects-row-open { display: none !important; }
  .projects-group-label { padding: 10px 12px 4px; font-size: 11px; }
  .projects-empty { padding: 30px 16px; }
  .projects-empty h2 { font-size: 15px; }
  .projects-empty p { font-size: 12.5px; }

  /* Tool cards: two columns on tablets (odd last card spans full row), single column on phones */
  .dashboard-cards { grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 10px; }
  .dashboard-card { grid-column: auto; padding: 14px; gap: 12px; align-items: flex-start; }
  .dashboard-card:nth-child(4):nth-last-child(2),
  .dashboard-card:nth-child(5):last-child { grid-column: auto; }
  .dashboard-card:last-child:nth-child(odd) { grid-column: 1 / -1; }
  .dashboard-card-icon { width: 36px; height: 36px; }
  .dashboard-card-icon svg { width: 18px; height: 18px; }
  .dashboard-card-title { font-size: 13.5px; }
  .dashboard-card-desc {
    font-size: 12.2px;
    line-height: 1.45;
  }
}

@media (max-width: 640px) {
  .dashboard-cards { grid-template-columns: 1fr; gap: 8px; }
  .dashboard-card:last-child:nth-child(odd) { grid-column: auto; }
}

/* Very narrow phones (<= 400px): buttons keep their labels but shrink */
@media (max-width: 400px) {
  .projects-head-actions .btn span { font-size: 12px; }
  .projects-head-actions .btn { padding-inline: 8px; }
}

/* --------------------------------------------------------------------------
   Cam Scanner mode
   -------------------------------------------------------------------------- */
.spin { animation: spin 1.4s linear infinite; }
.danger-text { color: var(--danger); }

.scanner-page {
  width: 100%; max-width: 1200px; margin: 0 auto; padding: 18px 16px 28px;
  display: flex; flex-direction: column; gap: 14px;
  min-height: 0; flex: 1 1 auto;
  overflow-y: auto; /* the app shell never scrolls — each mode scrolls itself */
  overscroll-behavior: contain;
}
.scanner-page.editor-mode {
  overflow: hidden;
  padding: 12px 16px;
  gap: 10px;
  height: 100%;
}
.scanner-page.editor-mode .scanner-workspace {
  display: flex; gap: 14px; align-items: stretch; min-height: 0; flex: 1; overflow: hidden;
}
.scanner-page.editor-mode .scanner-preview-col {
  flex: 1 1 auto; min-width: 0; display: flex; flex-direction: column; gap: 8px; min-height: 0; overflow: hidden;
}
.scanner-page.editor-mode .scanner-canvas-wrap {
  position: relative; background: var(--muted); border: 1px solid var(--line); border-radius: var(--r-lg);
  padding: 8px; display: grid; place-items: center; flex: 1; min-height: 0; overflow: hidden;
}
/* Keep edge handles and their focus rings inside the clipped canvas wrap. */
.scanner-page.editor-mode.crop-active .scanner-canvas-wrap { padding: 18px; }
.scanner-page.editor-mode .scanner-side {
  flex: 0 0 250px; display: flex; flex-direction: column; gap: 8px; min-width: 0; min-height: 0; overflow: hidden;
}
.scanner-page.editor-mode .scanner-side .scanner-panel {
  flex: 1; min-height: 0; overflow-y: auto; background: var(--surface); border: 1px solid var(--line); border-radius: var(--r-lg); padding: 12px; display: flex; flex-direction: column; gap: 8px; box-shadow: var(--shadow-xs);
}
.scanner-page.editor-mode .scanner-strip {
  display: flex; gap: 8px; overflow-x: auto; padding: 2px 2px 4px; flex-shrink: 0;
}
/* Children keep natural height; the page scrolls instead of crushing them. */
.scanner-page:not(.editor-mode) > * { flex-shrink: 0; }

/* Landing */
.scanner-landing {
  margin: auto; max-width: 460px; text-align: center;
  background: var(--surface); border: 1px dashed var(--line-strong); border-radius: var(--r-xl);
  padding: 44px 32px 30px; display: flex; flex-direction: column; align-items: center; gap: 12px;
  box-shadow: var(--shadow-sm); transition: border-color var(--t), background var(--t);
}
.scanner-landing.drag { border-color: var(--accent); background: var(--accent-soft); }
.scanner-page.editor-mode.editor-drag-over {
  position: relative;
}
.scanner-drop-overlay {
  position: absolute;
  inset: 8px;
  z-index: 100;
  border: 2.5px dashed var(--accent);
  background: color-mix(in srgb, var(--surface) 90%, var(--accent));
  backdrop-filter: blur(4px);
  border-radius: var(--r-xl);
  display: flex;
  align-items: center;
  justify-content: center;
  box-shadow: var(--shadow-lg);
  pointer-events: none;
}
.scanner-drop-overlay-card {
  display: flex;
  flex-direction: column;
  align-items: center;
  text-align: center;
  background: var(--surface);
  border: 1px solid var(--line);
  padding: 28px 36px;
  border-radius: var(--r-lg);
  box-shadow: var(--shadow-md);
}
.scanner-drop-overlay-icon {
  width: 56px;
  height: 56px;
  border-radius: 50%;
  background: var(--accent-soft);
  color: var(--accent);
  display: grid;
  place-items: center;
  margin-bottom: 12px;
}
.scanner-landing-icon { width: 52px; height: 52px; border-radius: 14px; border: 1px solid transparent; display: grid; place-items: center; }
.scanner-landing h2 { margin: 2px 0 0; font-size: 19px; }
.scanner-landing p { margin: 0; color: var(--secondary); font-size: 13.5px; line-height: 1.55; }
.scanner-landing-actions { display: flex; gap: 10px; flex-wrap: wrap; justify-content: center; margin-top: 6px; }
.scanner-landing-hint { color: var(--secondary); font-size: 12px; }
.scanner-camera-error { display: flex; align-items: center; gap: 8px; color: var(--danger); font-size: 12.5px; background: var(--danger-soft); border-radius: var(--r-sm); padding: 8px 12px; }

/* Camera view */
.scanner-camera {
  position: relative; margin: auto; width: 100%; max-width: 760px; border-radius: var(--r-xl);
  overflow: hidden; background: #000; box-shadow: var(--shadow-lg);
}
.scanner-camera-video { display: block; width: 100%; max-height: 64dvh; object-fit: contain; background: #000; }
.scanner-camera-hint { position: absolute; top: 12px; left: 50%; transform: translateX(-50%); color: #fff; font-size: 12.5px; background: rgba(0,0,0,0.55); padding: 6px 12px; border-radius: 999px; white-space: nowrap; }
.scanner-camera-count { position: absolute; top: 12px; left: 12px; z-index: 2; }
.scanner-camera-actions { position: absolute; bottom: 14px; left: 0; right: 0; display: flex; align-items: center; justify-content: center; gap: 22px; }
.scanner-camera-actions .btn.quiet { color: #fff; background: rgba(0,0,0,0.5); border-color: rgba(255,255,255,0.25); }
.scanner-shutter {
  width: 62px; height: 62px; border-radius: 50%; border: 3px solid rgba(255,255,255,0.9);
  background: var(--accent-solid); color: #fff; display: grid; place-items: center; cursor: pointer;
  box-shadow: var(--shadow-lg); transition: transform var(--t), background var(--t);
}
.scanner-shutter:hover { transform: scale(1.06); background: var(--accent-solid-hover); }
.scanner-shutter:active { transform: scale(0.96); }

/* Toolbar */
.scanner-toolbar { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
.scanner-busy {
  position: fixed; top: 84px; left: 50%; transform: translateX(-50%); z-index: 60;
  max-width: min(92vw, 480px);
  display: flex; align-items: center; gap: 8px; padding: 8px 16px;
  background: var(--surface); border: 1px solid var(--line); border-radius: 999px;
  box-shadow: var(--shadow-lg); font-size: 13px; color: var(--ink);
}
.scanner-busy span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.scanner-busy .spin { color: var(--accent); }
.scanner-toolbar .field-group { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
.scanner-name-input {
  height: 34px; padding: 0 11px; border: 1px solid var(--line); border-radius: var(--r-sm);
  background: var(--surface); color: var(--ink); font-size: 13.5px; width: 200px; max-width: 45vw;
}
.scanner-name-input:focus { outline: none; border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-soft); }

.scanner-rename-btn { display: inline-flex; align-items: center; justify-content: center; flex-shrink: 0; }
.scanner-export-wrap { position: relative; }
.scanner-export-caret { margin-left: 2px; opacity: 0.85; }

/* Export Progress Floating Bubble at Top of Screen */
.scanner-mode-chip {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  max-width: 100%;
  padding: 6px 9px;
  border: 1px solid var(--line);
  border-radius: var(--r-sm);
  background: var(--surface);
  color: var(--secondary);
  font-size: 12px;
  font-weight: 500;
  line-height: 1.25;
  white-space: nowrap;
  vertical-align: middle;
}
.scanner-mode-chip > svg {
  flex-shrink: 0;
  color: var(--accent);
}
.scanner-mode-chip > span {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}
@media (max-width: 600px) {
  .scanner-mode-chip {
    gap: 4px;
    height: var(--scanner-edit-target, 32px);
    box-sizing: border-box;
    padding: 4px 8px;
    font-size: 11px;
  }
  .scanner-toolbar button.scanner-rename-btn-compact {
    width: var(--scanner-edit-target, 32px);
    height: var(--scanner-edit-target, 32px);
    min-width: var(--scanner-edit-target, 32px);
    min-height: var(--scanner-edit-target, 32px);
    padding: 0;
    border-radius: var(--r-sm);
  }
  .scanner-toolbar .scanner-rename-btn-compact > svg {
    width: 14px;
    height: 14px;
  }
}

.scanner-export-top-bubble {
  position: fixed;
  top: 76px;
  left: 50%;
  transform: translateX(-50%);
  z-index: 100;
  width: min(92vw, 390px);
  padding: 11px 15px;
  background: var(--surface);
  backdrop-filter: blur(16px);
  -webkit-backdrop-filter: blur(16px);
  border: 1px solid var(--line);
  border-radius: var(--r-xl);
  box-shadow: 0 16px 36px -4px rgba(0, 0, 0, 0.18), 0 6px 14px -2px rgba(0, 0, 0, 0.08);
  pointer-events: auto;
  animation: exportTopBubbleSlide 0.25s cubic-bezier(0.16, 1, 0.3, 1);
}

@keyframes exportTopBubbleSlide {
  0% {
    opacity: 0;
    transform: translateX(-50%) translateY(-10px) scale(0.96);
  }
  100% {
    opacity: 1;
    transform: translateX(-50%) translateY(0) scale(1);
  }
}

.scanner-export-top-bubble-inner {
  display: flex;
  align-items: center;
  gap: 12px;
}

.scanner-export-top-bubble-icon {
  display: grid;
  place-items: center;
  width: 36px;
  height: 36px;
  flex-shrink: 0;
  border-radius: 12px;
  background: var(--accent-soft);
  border: 1px solid color-mix(in srgb, var(--accent) 30%, transparent);
  color: var(--accent);
}

.scanner-export-top-bubble-main {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 3px;
}

.scanner-export-top-bubble-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.scanner-export-top-bubble-title {
  font-size: 13px;
  font-weight: 600;
  color: var(--ink);
  letter-spacing: -0.01em;
  display: inline-flex;
  align-items: center;
}

.scanner-export-top-bubble-pct {
  font-size: 12px;
  font-weight: 700;
  font-family: var(--font-mono, ui-monospace, SFMono-Regular, monospace);
  padding: 1px 8px;
  border-radius: 999px;
  background: var(--accent-soft);
  color: var(--accent);
  border: 1px solid color-mix(in srgb, var(--accent) 25%, transparent);
}

.scanner-export-top-bubble-msg {
  font-size: 11.5px;
  color: var(--secondary);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  line-height: 1.3;
}

.scanner-export-top-bubble-track {
  width: 100%;
  height: 4px;
  background: var(--muted);
  border-radius: 999px;
  overflow: hidden;
  margin-top: 3px;
}

.scanner-export-top-bubble-bar {
  height: 100%;
  background: linear-gradient(90deg, var(--accent), var(--accent-solid-hover, var(--accent)));
  border-radius: 999px;
  transition: width 0.22s ease-out;
}

.scanner-loading-dots {
  display: inline-flex;
  margin-left: 1px;
}

.scanner-loading-dots span {
  animation: loadingDotPulse 1.4s infinite ease-in-out both;
  font-weight: 700;
  color: var(--accent);
}

.scanner-loading-dots span:nth-child(1) { animation-delay: -0.32s; }
.scanner-loading-dots span:nth-child(2) { animation-delay: -0.16s; }
.scanner-loading-dots span:nth-child(3) { animation-delay: 0s; }

@keyframes loadingDotPulse {
  0%, 80%, 100% { opacity: 0.2; transform: scale(0.85); }
  40% { opacity: 1; transform: scale(1.18); }
}

.scanner-menu-backdrop { position: fixed; inset: 0; z-index: 69; background: transparent; }
.scanner-export-menu {
  position: absolute; top: calc(100% + 6px); left: 0; z-index: 70;
  background: var(--surface); border: 1px solid var(--line); border-radius: var(--r-md);
  box-shadow: var(--shadow-lg); padding: 5px; display: flex; flex-direction: column; min-width: 210px;
}
.scanner-export-menu button {
  display: flex; align-items: center; gap: 9px; padding: 9px 11px; border: none; border-radius: var(--r-sm);
  background: transparent; color: var(--ink); font-size: 13px; font-weight: 600; cursor: pointer; text-align: left;
  transition: background var(--t);
}
.scanner-export-menu button:hover { background: var(--hover); }
.scanner-export-menu button svg { color: var(--secondary); flex-shrink: 0; }

/* Settings → Cam scanner: fine-tune quality slider */
.settings-slider { margin-top: 12px; }
.settings-slider-head {
  display: flex; justify-content: space-between; align-items: center; gap: 10px;
  font-size: 12.8px; color: var(--secondary); margin-bottom: 6px;
}
.settings-slider-value { font-weight: 700; color: var(--ink); }
.settings-slider input[type="range"] { width: 100%; accent-color: var(--accent); }
.settings-slider-scale {
  display: flex; justify-content: space-between; font-size: 11px; color: var(--secondary); margin-top: 3px;
}
@media (max-width: 720px) {
  .scanner-name-input { display: none; }
  .scanner-rename-btn { display: inline-flex; align-items: center; justify-content: center; }
}

/* Workspace */
.scanner-workspace { display: flex; gap: 14px; align-items: flex-start; min-height: 0; }
.scanner-preview-col { flex: 1 1 auto; min-width: 0; display: flex; flex-direction: column; gap: 10px; }
.scanner-canvas-wrap {
  position: relative; background: var(--muted); border: 1px solid var(--line); border-radius: var(--r-lg);
  padding: 10px; display: grid; place-items: center; min-height: 220px; overflow: hidden;
}
.scanner-canvas-frame { position: relative; display: grid; place-items: center; max-width: 100%; line-height: 0; }
/* Display box is set explicitly by fitCanvasDisplay() in CamScanner — do not
   add max-width/max-height here, they would fight the computed size. */
.scanner-canvas { display: block; border-radius: 6px; box-shadow: var(--shadow-md); background: #fff; }
.scanner-preview-spinner { position: absolute; inset: 0; display: grid; place-items: center; color: var(--accent); background: color-mix(in srgb, var(--canvas) 45%, transparent); pointer-events: none; }

/* Crop overlay — perspective quad editor */
.scanner-crop-layer { position: absolute; inset: 0; cursor: crosshair; touch-action: none; }
/* Beats `.scanner-page button { touch-action: manipulation }` so handle drags
   never turn into page pans, text selection or native image drags. */
.scanner-page .scanner-crop-layer,
.scanner-page .scanner-crop-layer *,
.scanner-page.crop-active .scanner-canvas {
  touch-action: none; user-select: none; -webkit-user-select: none;
  -webkit-touch-callout: none; -webkit-user-drag: none;
}
.scanner-crop-svg { position: absolute; inset: 0; width: 100%; height: 100%; display: block; }
.scanner-crop-mask { fill: rgba(0, 0, 0, 0.55); }
.scanner-crop-handle {
  position: absolute; width: 22px; height: 22px; border-radius: 50%;
  background: #fff; border: 3px solid var(--accent-solid);
  box-shadow: 0 1px 6px rgba(0, 0, 0, 0.45); transform: translate(-50%, -50%);
  pointer-events: none; transition: transform var(--t);
}
.scanner-crop-handle.active { transform: translate(-50%, -50%) scale(1.25); background: var(--accent-soft); }
.scanner-crop-handle.snapped {
  border-color: #10b981 !important;
  background: #ecfdf5 !important;
  box-shadow: 0 0 0 4px rgba(16, 185, 129, 0.4), 0 2px 8px rgba(0, 0, 0, 0.4) !important;
  transform: translate(-50%, -50%) scale(1.35) !important;
}
.scanner-crop-handle.mid { width: 30px; height: 12px; border-radius: 7px; border-width: 2px; opacity: 0.85; }
button.scanner-crop-handle { pointer-events: auto; padding: 0; cursor: move; }
button.scanner-crop-handle:focus-visible { outline: 3px solid #fff; outline-offset: 4px; box-shadow: 0 0 0 7px var(--accent-solid); }
.scanner-crop-magnifier { position: absolute; width: 128px; height: 128px; border: 2px solid #fff; border-radius: 12px; overflow: hidden; pointer-events: none; box-shadow: var(--shadow-lg); z-index: 4; }
.scanner-crop-magnifier.at-left { left: 14px; }
.scanner-crop-magnifier.at-right { right: 14px; }
.scanner-crop-magnifier.at-top { top: 14px; }
.scanner-crop-magnifier.at-bottom { bottom: 14px; }
.scanner-crop-magnifier canvas { display: block; width: 100%; height: 100%; }
.scanner-magnifier-crosshair { position: absolute; inset: 0; }
.scanner-magnifier-crosshair::before, .scanner-magnifier-crosshair::after { content: ''; position: absolute; background: #10b981; box-shadow: 0 0 0 1px #fff; }
.scanner-magnifier-crosshair::before { width: 28px; height: 1px; left: calc(50% - 14px); top: 50%; }
.scanner-magnifier-crosshair::after { width: 1px; height: 28px; left: 50%; top: calc(50% - 14px); }
.scanner-magnifier-label { position: absolute; bottom: 0; inset-inline: 0; padding: 5px 0; background: rgba(0,0,0,.7); color: #fff; text-align: center; font-size: 10px; line-height: 1.2; }
.scanner-detection-status { color: var(--secondary); line-height: 1.5; }
  .scanner-detection-status.needs-review { color: var(--ink); font-weight: 600; }
  .scanner-toolbar-editing { flex-wrap: nowrap; }
  .scanner-toolbar-editing > .field-group { flex-wrap: nowrap; min-width: 0; }
  .scanner-toolbar-editing > .field-group:first-child { flex-shrink: 0; }
  .scanner-toolbar .scanner-mode-status { flex: 1; min-width: 0; flex-wrap: nowrap; gap: 6px; }
  .scanner-mode-status .scanner-mode-chip { min-width: 0; }
  .scanner-snap-status { display: inline-flex; align-items: center; gap: 4px; width: 78px; flex-shrink: 0; color: #15803d; font-size: 11px; white-space: nowrap; }
  @media (max-width: 600px) {
    .scanner-toolbar-editing { gap: 6px; }
    .scanner-toolbar-editing > .field-group { gap: 6px; }
  }
@media (max-width: 720px) { .scanner-crop-magnifier { width: 100px; height: 100px; } }
.scanner-crop-actions, .scanner-page-actions { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; flex-shrink: 0; }
.scanner-page-actions .spacer { flex: 1; }
.scanner-crop-actions {
  padding: 8px; border: 1px solid var(--line); border-radius: var(--r-lg); background: var(--surface);
}
.scanner-crop-tools { display: flex; align-items: center; gap: 4px; flex-wrap: wrap; }
.scanner-crop-tool-btn { display: inline-flex; align-items: center; justify-content: center; gap: 6px; }
.scanner-crop-tools .scanner-crop-tool-btn[aria-pressed="true"] {
  background: var(--accent-soft); color: var(--accent); border-color: currentColor;
}
.scanner-crop-done-btn { font-weight: 600; padding: 5px 12px; }
.scanner-crop-confirm-actions { display: flex; gap: 6px; }
.scanner-crop-confirm-actions .btn { min-height: 34px; justify-content: center; }
.scanner-crop-hint { font-size: 12.5px; }


.scanner-crop-navigation { display: flex; align-items: center; gap: 5px; flex-shrink: 0; }
.scanner-crop-nav {
  width: 34px; height: 34px; border-radius: var(--r-sm);
  display: grid; place-items: center; padding: 0;
  background: var(--surface); color: var(--ink); border: 1px solid var(--line);
  cursor: pointer; transition: background var(--t);
}
.scanner-crop-nav:hover:not(:disabled) { background: var(--hover); }
.scanner-crop-nav:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
.scanner-crop-nav:disabled { opacity: 0.4; cursor: not-allowed; }
.scanner-crop-pagechip {
  font-size: 12px; font-weight: 600; white-space: nowrap; font-variant-numeric: tabular-nums;
}
.scanner-crop-actions .scanner-crop-hint { min-width: 0; flex-basis: 100%; min-height: 20px; order: 3; }

/* Side panel */
.scanner-side { flex: 0 0 250px; display: flex; flex-direction: column; gap: 10px; min-width: 0; }
.scanner-panel { background: var(--surface); border: 1px solid var(--line); border-radius: var(--r-lg); padding: 14px; display: flex; flex-direction: column; gap: 10px; box-shadow: var(--shadow-xs); }
.scanner-panel-title { margin: 0; font-size: 12px; font-weight: 700; letter-spacing: 0.04em; text-transform: uppercase; color: var(--secondary); display: flex; align-items: center; gap: 6px; }
.scanner-filter-grid { display: grid; grid-template-columns: repeat(2, 1fr); gap: 8px; }
.scanner-filter-tile {
  display: flex; flex-direction: column; gap: 4px; padding: 5px;
  border-radius: var(--r-sm); border: 2px solid var(--line); background: var(--canvas);
  cursor: pointer; transition: background-color var(--t), border-color var(--t), color var(--t), box-shadow var(--t);
}
.scanner-filter-tile:hover { border-color: var(--line-strong); background: var(--hover); }
.scanner-filter-tile.on { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-soft); }
.scanner-filter-thumb {
  width: 100%; aspect-ratio: 4 / 3; border-radius: 5px; overflow: hidden;
  background: var(--muted); display: grid; place-items: center;
}
.scanner-filter-thumb img { width: 100%; height: 100%; object-fit: cover; display: block; }
.scanner-filter-thumb-ph { color: var(--secondary); display: grid; place-items: center; }
.scanner-filter-name { font-size: 11.5px; font-weight: 600; color: var(--ink); text-align: center; }
.scanner-filter-tile.on .scanner-filter-name { color: var(--accent); }
.scanner-filter-hint { margin: -4px 0 0; font-size: 12px; color: var(--secondary); }
.scanner-apply-all { align-self: flex-start; }
.scanner-panel-actions { display: flex; gap: 8px; flex-wrap: wrap; }
/* Manual clean-up eraser (Adobe Scan–style nearest-color brush) */
.scanner-erase-layer { position: absolute; inset: 0; z-index: 5; touch-action: none; cursor: none; }
.scanner-erase-ring {
  position: absolute; left: 0; top: 0; box-sizing: border-box;
  width: var(--scanner-ring-size, 22px); height: var(--scanner-ring-size, 22px);
  border-radius: 50%; border: 1.5px solid rgba(255, 255, 255, 0.95);
  box-shadow: 0 0 0 1px rgba(15, 23, 42, 0.65), inset 0 0 0 1px rgba(15, 23, 42, 0.45);
  transform: translate3d(-200px, -200px, 0); will-change: transform; pointer-events: none; opacity: 0;
}
.scanner-erase-ring[data-mode="restore"] {
  border-color: rgba(110, 231, 183, 0.98);
  background: rgba(16, 185, 129, 0.12);
  box-shadow: 0 0 0 1px rgba(6, 95, 70, 0.9), inset 0 0 0 1px rgba(236, 253, 245, 0.8);
}
/* Erase bar - sleek, modular desktop & mobile toolbar */
.scanner-erase-bar {
  display: flex;
  flex-direction: column;
  gap: 6px;
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: var(--r-md);
  padding: 8px 12px;
  box-shadow: var(--shadow-sm);
  flex-shrink: 0;
}

.scanner-erase-row-main {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  width: 100%;
}

.scanner-brush-switch {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  padding: 3px;
  border: 1px solid var(--line);
  border-radius: var(--r-md);
  background: var(--muted);
  flex-shrink: 0;
}

.scanner-brush-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  padding: 5px 12px;
  border-radius: var(--r-sm);
  border: 1px solid transparent;
  background: transparent;
  color: var(--secondary);
  font-size: 12.5px;
  font-weight: 600;
  cursor: pointer;
  transition: background-color var(--t), border-color var(--t), color var(--t), box-shadow var(--t);
  white-space: nowrap;
  user-select: none;
}

.scanner-brush-btn:hover {
  color: var(--ink);
  background: var(--hover);
}

.scanner-brush-btn.active {
  background: var(--surface);
  color: var(--accent);
  border-color: var(--line);
  box-shadow: var(--shadow-xs);
}

.scanner-erase-sep {
  width: 1px;
  height: 18px;
  background: var(--line);
  flex-shrink: 0;
}

.scanner-erase-size {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  color: var(--secondary);
  flex-shrink: 0;
}

.scanner-erase-label {
  font-size: 11.5px;
  font-weight: 600;
  color: var(--secondary);
}

.scanner-erase-slider {
  width: 84px;
  height: 24px;
  accent-color: var(--accent);
  cursor: pointer;
}

.scanner-erase-val {
  font-size: 11.5px;
  font-weight: 700;
  color: var(--ink);
  min-width: 28px;
  font-variant-numeric: tabular-nums;
}

.scanner-hardness-btn {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 12px;
  font-weight: 600;
  padding: 5px 10px;
  border-radius: var(--r-sm);
  flex-shrink: 0;
}

.scanner-hardness-btn.active {
  background: var(--accent-soft);
  color: var(--accent);
  border-color: color-mix(in srgb, var(--accent) 40%, transparent);
}

.scanner-erase-actions {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  flex-shrink: 0;
}

.scanner-erase-actions-history {
  display: inline-flex;
  align-items: center;
  gap: 4px;
}

.scanner-erase-done {
  margin-left: 4px;
  padding: 6px 14px;
  font-weight: 600;
}

/* Inline expandable hardness drawer */
.scanner-hardness-drawer {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 6px 12px;
  background: var(--muted);
  border: 1px solid var(--line);
  border-radius: var(--r-sm);
  font-size: 12px;
  width: 100%;
}

.scanner-hardness-drawer-title {
  display: flex;
  align-items: center;
  gap: 5px;
  font-weight: 600;
  color: var(--ink);
  font-size: 12px;
  white-space: nowrap;
}

.scanner-hardness-slider {
  flex: 1;
  min-width: 60px;
  height: 28px;
  accent-color: var(--accent);
  cursor: pointer;
}

.scanner-hardness-close {
  width: 24px;
  height: 24px;
  display: grid;
  place-items: center;
  padding: 0;
  color: var(--secondary);
  border: none;
  background: transparent;
  cursor: pointer;
  border-radius: 4px;
}
.scanner-hardness-close:hover {
  background: var(--hover);
  color: var(--ink);
}

.scanner-zoom-label {
  min-width: 40px; text-align: center; font-size: 11.5px; font-weight: 700;
  color: var(--secondary); font-variant-numeric: tabular-nums; user-select: none;
}
/* Erase-mode zoom: the transformed canvas is clipped to the frame viewport,
   and the transform gets its own compositor layer for smooth pinch panning. */
.scanner-page.erase-active .scanner-canvas-frame { overflow: hidden; }
.scanner-page.erase-active .scanner-canvas { will-change: transform; }
.scanner-slider { display: grid; grid-template-columns: 74px 1fr; align-items: center; gap: 10px; font-size: 12.8px; color: var(--secondary); }
.scanner-slider input[type="range"] { width: 100%; accent-color: var(--accent); }
.scanner-side-note { margin: 0; font-size: 12px; color: var(--secondary); line-height: 1.5; padding: 0 4px; }

/* Mobile non-overlap safeguards across feature apps (Scanner, Book Mapper, Question Extractor, Modals) */
@media (max-width: 720px) {
  .scanner-page {
    padding: 12px 10px calc(24px + env(safe-area-inset-bottom, 0px));
    gap: 10px;
  }
  .scanner-erase-bar,
  .scanner-hardness-drawer,
  .document-bar,
  .document-actions {
    flex-wrap: wrap;
    row-gap: 6px;
    min-width: 0;
    max-width: 100%;
  }
  .scanner-erase-sep { display: none; }
  .scanner-erase-actions {
    width: 100%;
    justify-content: flex-end;
    flex-wrap: wrap;
  }
  .modal-panel {
    width: calc(100vw - 20px);
    max-width: calc(100vw - 20px);
    max-height: calc(100dvh - 24px);
    overflow-y: auto;
  }
}

/* Page strip */
.scanner-strip { display: flex; gap: 10px; overflow-x: auto; padding: 4px 2px 8px; }
.scanner-thumb {
  position: relative; flex: 0 0 auto; width: 108px; height: 108px; border-radius: var(--r-md);
  border: 2px solid var(--line); background: var(--surface); overflow: hidden; cursor: pointer;
  display: grid; place-items: center; transition: border-color var(--t), box-shadow var(--t); padding: 0;
}
.scanner-thumb img { max-width: 100%; max-height: 100%; object-fit: contain; display: block; }
.scanner-thumb.on { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-soft); }
.scanner-thumb-num { position: absolute; top: 5px; left: 5px; z-index: 2; min-width: 18px; height: 18px; padding: 0 4px; border-radius: 9px; background: rgba(0,0,0,0.6); color: #fff; font-size: 10.5px; font-weight: 700; display: grid; place-items: center; }
.scanner-thumb-filter { position: absolute; bottom: 0; left: 0; right: 0; font-size: 10px; text-align: center; padding: 3px 2px; background: rgba(0,0,0,0.55); color: #fff; }
.scanner-thumb-actions { position: absolute; top: 5px; right: 5px; z-index: 2; display: none; gap: 3px; }
.scanner-thumb:hover .scanner-thumb-actions, .scanner-thumb:focus-visible .scanner-thumb-actions { display: flex; }
.scanner-thumb-actions button { width: 20px; height: 20px; border-radius: 6px; border: none; background: rgba(0,0,0,0.6); color: #fff; display: grid; place-items: center; cursor: pointer; }
.scanner-thumb-actions button:disabled { opacity: 0.35; cursor: default; }
.scanner-thumb-add { border-style: dashed; color: var(--secondary); background: var(--canvas); }
.scanner-thumb-add:hover { color: var(--accent); border-color: var(--accent); }
.scanner-mobile-note { margin: 0; }

/* Mobile & PC responsive refinements across modes */
.scanner-page,
.workspace-page,
.question-results {
  min-width: 0;
  overflow-x: hidden;
}

@media (max-width: 900px) {
  .scanner-workspace {
    flex-direction: column;
    align-items: stretch;
  }
  .scanner-toolbar-editing {
    flex-wrap: wrap;
    row-gap: 6px;
  }
  .scanner-toolbar-editing > .field-group {
    flex-wrap: wrap;
  }
  .scanner-crop-tools {
    flex-wrap: wrap;
  }
  .scanner-slider {
    grid-template-columns: 68px 1fr;
  }
}

@media (max-width: 600px) {
  .scanner-thumb {
    width: 84px;
    height: 84px;
  }
}

/* Rearrange mode */
.scanner-arrange-head { display: flex; align-items: flex-start; justify-content: space-between; gap: 12px; flex-wrap: wrap; }
.scanner-arrange-title { margin: 0 0 2px; font-size: 16.5px; }
.scanner-arrange-body { display: flex; align-items: flex-start; gap: 16px; margin-top: 12px; }
.scanner-arrange-grid { flex: 1 1 auto; min-width: 0; display: grid; grid-template-columns: repeat(auto-fill, minmax(150px, 1fr)); gap: 12px; }
.scanner-arrange-tile {
  position: relative; border: 2px solid var(--line); border-radius: var(--r-md);
  background: var(--surface); padding: 8px 8px 6px; display: flex; flex-direction: column; align-items: stretch; gap: 6px;
  cursor: grab; transition: border-color var(--t), box-shadow var(--t), opacity var(--t);
  user-select: none; -webkit-user-select: none; -webkit-touch-callout: none;
}
.scanner-arrange-tile:active { cursor: grabbing; }
.scanner-arrange-tile:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
.scanner-arrange-img {
  display: grid; place-items: center; aspect-ratio: 3 / 4; width: 100%;
  background: var(--canvas); border-radius: 6px; overflow: hidden;
}
.scanner-arrange-tile img { width: 100%; height: 100%; object-fit: contain; pointer-events: none; -webkit-user-drag: none; }
.scanner-arrange-label { font-size: 11.5px; font-weight: 600; color: var(--secondary); text-align: center; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; padding-right: 16px; }
.scanner-arrange-tile.selected { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-soft); }
.scanner-arrange-tile.selected .scanner-arrange-label { color: var(--accent); }
.scanner-arrange-tile.dragging { opacity: 0.35; border-style: dashed; }
.scanner-arrange-tile.over { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-soft); transform: scale(1.02); }
.scanner-arrange-preview {
  flex: 0 0 min(42%, 460px); position: sticky; top: 12px; display: flex; flex-direction: column; gap: 8px;
  border: 1px solid var(--line); border-radius: var(--r-md); background: var(--surface); padding: 10px;
}
.scanner-arrange-preview-head { display: flex; align-items: baseline; justify-content: space-between; gap: 8px; font-size: 13px; }
.scanner-arrange-preview-frame {
  display: grid; place-items: center; background: var(--canvas); border-radius: 6px; overflow: hidden;
  max-height: calc(100vh - 220px); min-height: 220px;
}
.scanner-arrange-preview-frame img { max-width: 100%; max-height: calc(100vh - 220px); object-fit: contain; display: block; }
.scanner-sort-ghost {
  position: fixed; z-index: 9999; pointer-events: none; object-fit: contain; background: var(--surface);
  border-radius: 8px; box-shadow: 0 12px 32px rgba(0, 0, 0, 0.35); transform: translate(-50%, -50%) rotate(-3deg) scale(1.04);
  opacity: 0.92;
}
.scanner-thumb { user-select: none; -webkit-user-select: none; -webkit-touch-callout: none; }
.scanner-thumb img { -webkit-user-drag: none; pointer-events: none; }
.scanner-thumb.dragging { opacity: 0.35; border-style: dashed; }
.scanner-thumb.over { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-soft); }
.scanner-arrange-actions { position: absolute; top: 6px; right: 6px; display: flex; gap: 4px; }
.scanner-arrange-actions button {
  width: 24px; height: 24px; border-radius: 7px; border: none; background: rgba(0, 0, 0, 0.55);
  color: #fff; display: grid; place-items: center; cursor: pointer;
}
.scanner-arrange-actions button:hover { background: rgba(0, 0, 0, 0.75); }
.scanner-arrange-actions button:disabled { opacity: 0.35; cursor: default; }
.scanner-arrange-grip { position: absolute; bottom: 8px; right: 8px; color: var(--secondary); }

@media (max-width: 900px) {
  .scanner-workspace { flex-direction: column; }
  .scanner-side { flex: 1 1 auto; width: 100%; }
  /* No max-height on .scanner-canvas here: fitCanvasDisplay() already sizes
     the display box (and reserves room for the mobile bar + strip). A CSS cap
     fights the inline height and squishes the preview out of aspect. */
  .scanner-name-input { width: 150px; }
  .scanner-arrange-body { flex-direction: column-reverse; }
  .scanner-arrange-preview { position: static; flex: none; width: 100%; }
  .scanner-arrange-preview-frame, .scanner-arrange-preview-frame img { max-height: 55vh; }
}

@media (max-height: 480px) and (min-width: 721px) {
  .scanner-page.editor-mode.crop-active { overflow-y: auto; }
  .scanner-page.editor-mode.crop-active .scanner-workspace { flex: 1 0 auto; }
  .scanner-page.editor-mode.crop-active .scanner-canvas-wrap { min-height: 120px; contain: size; }
}

/* --------------------------------------------------------------------------
   Cam Scanner — touch & mobile ergonomics
   -------------------------------------------------------------------------- */
/* Mobile-only surfaces (base hides; the ≤720px block below reveals them) */
.scanner-mobile-bar { display: none; }
.scanner-sheet-head { display: none; }
.scanner-page button { touch-action: manipulation; }
.scanner-page { padding-bottom: max(28px, env(safe-area-inset-bottom)); }
.scanner-strip {
  overscroll-behavior-x: contain; /* horizontal swipes must not trigger pull-to-refresh */
  -webkit-overflow-scrolling: touch;
  scroll-snap-type: x proximity;
}
.scanner-thumb { scroll-snap-align: start; }
.scanner-export-menu button { min-height: 44px; }
.scanner-export-wrap .btn > span {
  max-width: 52vw; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
}
.scanner-camera-actions { padding-bottom: max(14px, env(safe-area-inset-bottom)); }

@media (max-width: 720px) {
  /* Reorder the stacked layout: preview and its actions first, then the page
     strip, then the filter/adjust panels — the editing flow top-to-bottom. */
  .scanner-page:not(.editor-mode) .scanner-workspace { display: contents; }
  .scanner-page.editor-mode {
    --scanner-inset-left: max(8px, env(safe-area-inset-left));
    --scanner-inset-right: max(8px, env(safe-area-inset-right));
    box-sizing: border-box;
    overflow-y: auto;
    padding: 12px var(--scanner-inset-right) calc(76px + env(safe-area-inset-bottom)) var(--scanner-inset-left);
  }
  .scanner-page.editor-mode .scanner-workspace { display: contents; }
  .scanner-page.editor-mode .scanner-preview-col { order: 1; flex: 1 0 auto; }
  .scanner-page.editor-mode .scanner-canvas-wrap {
    contain: size;
    flex: 1 0 160px;
    min-height: 160px;
    padding: 6px;
  }
  .scanner-page.editor-mode:is(.crop-active, .erase-active) .scanner-preview-col {
    flex: 1 1 0;
    min-height: 0;
    gap: 3px;
    overflow: visible;
  }
  .scanner-page.editor-mode:is(.crop-active, .erase-active) .scanner-canvas-wrap {
    flex: 1 1 0;
    min-height: 0;
    padding: 4px;
  }
  .scanner-page.editor-mode.crop-active .scanner-canvas-wrap {
    padding: 6px;
    overflow: visible;
  }
  .scanner-page.editor-mode:is(.crop-active, .erase-active) .scanner-toolbar {
    gap: 4px;
    margin: 0;
    padding: 0;
  }
  .scanner-page.editor-mode:is(.crop-active, .erase-active) .scanner-toolbar .scanner-mode-chip {
    min-height: 28px;
    height: 28px;
    padding: 0 8px;
    font-size: 11.5px;
  }
  .scanner-page.editor-mode:is(.crop-active, .erase-active) .scanner-toolbar button.scanner-rename-btn-compact {
    width: 28px;
    height: 28px;
    min-width: 28px;
    min-height: 28px;
    inline-size: 28px;
    block-size: 28px;
    min-inline-size: 28px;
    min-block-size: 28px;
  }
  .scanner-page.editor-mode .scanner-strip { order: 2; flex-shrink: 0; }
  .scanner-page.editor-mode .scanner-side { order: 3; display: none; }
  .scanner-page.editor-mode .scanner-side.sheet-open { display: flex; flex-direction: column; gap: 4px; }
  .scanner-page.editor-mode .scanner-mobile-note { order: 4; }

  /* Natural height only: the desktop rule (flex: 1 1 auto) would make the
     preview column stretch and leave a huge blank gap above the strip. */
  .scanner-page:not(.editor-mode) .scanner-preview-col { order: 1; flex: 0 0 auto; }
  .scanner-page:not(.editor-mode) .scanner-strip { order: 2; }
  .scanner-page:not(.editor-mode) .scanner-side { order: 3; display: none; } /* panels live in the bottom sheet on mobile */
  .scanner-page:not(.editor-mode) .scanner-side.sheet-open { display: flex; flex-direction: column; gap: 4px; }
  .scanner-page:not(.editor-mode) .scanner-mobile-note { order: 4; }

  /* The toolbar Export control is replaced by the bottom-bar Export on phones */
  .scanner-toolbar .scanner-export-wrap { display: none; }
  /* The in-preview action row is replaced by the bottom bar (crop actions stay) */
  .scanner-page-actions { display: none; }
  .scanner-page.crop-active .scanner-mobile-bar { display: none; }
  .scanner-thumb-actions { display: flex; } /* no hover on touch — always show */

  /* Uniform slim button sizing across PDF Studio / CamScanner mobile editing views */
  .scanner-page.editor-mode { --scanner-edit-target: 32px; }
  .scanner-toolbar { flex-shrink: 0; gap: 6px; }
  .scanner-toolbar > .field-group { min-width: 0; max-width: 100%; gap: 6px; }
  .scanner-toolbar .scanner-mode-status { position: relative; flex: 1 1 auto; flex-wrap: nowrap; }
  .scanner-toolbar .scanner-snap-status { position: absolute; inset-inline-end: 0; }
  .scanner-page.crop-active .scanner-mode-status .scanner-mode-chip { margin-inline-end: 84px; }
  .scanner-toolbar .btn,
  .scanner-toolbar .icon-button,
  .scanner-toolbar button.scanner-rename-btn-compact {
    inline-size: var(--scanner-edit-target);
    block-size: var(--scanner-edit-target);
    min-inline-size: var(--scanner-edit-target);
    min-block-size: var(--scanner-edit-target);
    box-sizing: border-box;
    justify-content: center;
    padding: 0;
  }
  .scanner-page-actions .btn,
  .scanner-crop-actions .btn {
    min-block-size: var(--scanner-edit-target);
    min-inline-size: var(--scanner-edit-target);
    justify-content: center;
  }

  /* Toolbar is icon-only on phones (app-wide .hide-sm applies): the rename
     pencil, Camera, Add and Rearrange icons then fit one serial row. */

  .scanner-crop-actions {
    display: flex;
    flex-direction: row;
    flex-wrap: wrap;
    width: 100%;
    max-width: 100%;
    min-width: 0;
    margin: 0;
    box-sizing: border-box;
    align-items: center;
    justify-content: space-between;
    gap: 4px;
    padding: 0;
    border: 0;
    background: transparent;
  }
  .scanner-crop-actions .scanner-crop-hint {
    position: absolute;
    width: 1px;
    height: 1px;
    min-height: 0;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .scanner-toolbar-editing .scanner-rename-btn-compact,
  .scanner-crop-nav,
  .scanner-crop-actions .scanner-crop-confirm-actions .btn,
  .scanner-crop-actions .scanner-crop-confirm-actions .btn.primary,
  .scanner-crop-actions .scanner-crop-done-btn,
  .scanner-crop-tools .scanner-crop-tool-btn,
  .scanner-erase-bar .scanner-brush-btn,
  .scanner-erase-bar .scanner-hardness-btn,
  .scanner-erase-bar .scanner-erase-actions .btn,
  .scanner-erase-bar .scanner-erase-done,
  .scanner-erase-bar .scanner-hardness-close {
    flex: 0 0 auto;
    width: var(--scanner-edit-target);
    height: var(--scanner-edit-target);
    min-width: var(--scanner-edit-target);
    max-width: var(--scanner-edit-target);
    min-height: var(--scanner-edit-target);
    inline-size: var(--scanner-edit-target);
    block-size: var(--scanner-edit-target);
    min-inline-size: var(--scanner-edit-target);
    min-block-size: var(--scanner-edit-target);
    box-sizing: border-box;
    justify-content: center;
    padding: 0;
    border-radius: var(--r-sm);
  }
  .scanner-crop-actions .scanner-crop-confirm-actions .btn.primary,
  .scanner-crop-actions .scanner-crop-done-btn {
    order: 0;
    font-size: 13px;
  }
  .scanner-crop-nav > svg { width: 16px; height: 16px; }
  .scanner-crop-confirm-actions .btn > svg { width: 15px; height: 15px; }
  .scanner-crop-confirm-actions {
    order: 0;
    flex: 0 0 auto;
    width: auto;
    margin-inline-start: auto;
    gap: 4px;
  }
  .scanner-crop-tools {
    order: 1;
    flex: 0 0 100%;
    width: 100%;
    max-width: 100%;
    min-width: 0;
    height: auto;
    margin: 0;
    box-sizing: border-box;
    display: grid;
    grid-template-columns: repeat(6, minmax(0, 1fr));
    grid-auto-flow: column;
    justify-items: center;
    align-items: center;
    gap: 4px;
    padding: 4px 6px;
    border: 1px solid var(--line);
    border-radius: var(--r-md);
    background: var(--surface);
    box-shadow: var(--shadow-xs);
    overflow: hidden;
  }
  .scanner-crop-tools .scanner-crop-tool-btn {
    flex: none;
    width: min(100%, var(--scanner-edit-target));
    height: var(--scanner-edit-target);
    inline-size: min(100%, var(--scanner-edit-target));
    min-inline-size: 0;
    min-width: 0;
    max-width: var(--scanner-edit-target);
    block-size: var(--scanner-edit-target);
    min-block-size: var(--scanner-edit-target);
    min-height: var(--scanner-edit-target);
    padding: 0;
    background: var(--surface);
    border: 1px solid var(--line);
    color: var(--ink);
  }
  .scanner-crop-tool-btn > span,
  .scanner-crop-confirm-actions .btn > span,
  .scanner-erase-bar .scanner-brush-btn > span,
  .scanner-erase-bar .scanner-hardness-btn > span,
  .scanner-erase-actions .btn > span { display: none; }
  .scanner-crop-tools .scanner-crop-tool-btn:hover:not([aria-pressed="true"]) { background: var(--hover); }
  /* Brush settings and history stay in two sleek, compact rows. */
  .scanner-erase-bar {
    width: 100%;
    max-width: 100%;
    min-width: 0;
    box-sizing: border-box;
    padding: 4px 6px;
    gap: 4px;
    border-radius: var(--r-md);
    box-shadow: var(--shadow-xs);
  }

  .scanner-erase-row-main {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 4px;
  }

  .scanner-erase-row-main > .scanner-erase-sep,
  .scanner-erase-row-main > .spacer { display: none; }
  .scanner-brush-switch { order: 0; padding: 2px; gap: 2px; }
  .scanner-erase-size { order: 0; min-width: 0; gap: 4px; }
  .scanner-erase-size .scanner-erase-slider { margin-inline: 0; }
  .scanner-erase-size .scanner-erase-val,
  .scanner-hardness-drawer .scanner-erase-val { min-width: 30px; }
  .scanner-erase-slider, .scanner-hardness-drawer .scanner-hardness-slider {
    flex: 1;
    min-width: 0;
    width: 100%;
    height: var(--scanner-edit-target);
  }
  .scanner-erase-bar .scanner-hardness-btn { order: 0; border: 1px solid var(--line); background: var(--surface); }
  .scanner-hardness-btn svg { flex-shrink: 0; }
  .scanner-erase-actions {
    order: 0;
    grid-column: 1 / -1;
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: nowrap;
    gap: 4px;
    margin-top: 0;
    padding-top: 4px;
    border-top: 1px solid var(--line);
  }
  .scanner-erase-actions .btn {
    border: 1px solid var(--line);
  }
  .scanner-erase-actions .scanner-erase-done {
    margin-left: 0;
    border-color: transparent;
  }
  .scanner-hardness-drawer { order: 0; padding: 3px 6px; gap: 4px; box-sizing: border-box; }

  @media (max-width: 350px) {
    .scanner-erase-label,
    .scanner-hardness-drawer-title { display: none; }
  }

  /* Erase mode mirrors crop mode: hide the bottom bar, keep the actions row. */
  .scanner-page.erase-active .scanner-mobile-bar { display: none; }

  .scanner-canvas-wrap { padding: 6px; min-height: 150px; }
  .scanner-crop-handle { width: 20px; height: 20px; }
  .scanner-crop-handle.mid { width: 24px; height: 12px; }
  .scanner-crop-navigation { order: 0; flex: 0 0 auto; justify-content: flex-start; gap: 4px; }
  .scanner-crop-pagechip { font-size: 11.5px; }

  .scanner-slider { grid-template-columns: 88px 1fr; }
  .scanner-slider input[type="range"] { height: 32px; }

  .scanner-thumb { width: 92px; height: 92px; }
  .scanner-thumb-actions button { width: 28px; height: 28px; }

  .scanner-arrange-grid { grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 10px; }
  .scanner-arrange-tile { min-height: 132px; padding: 6px; }
  .scanner-arrange-tile img { max-height: 118px; }
  .scanner-arrange-actions button { width: 32px; height: 32px; }

  .scanner-camera-actions { gap: 18px; }
  .scanner-shutter { width: 68px; height: 68px; }
  .scanner-landing { padding: 30px 18px 22px; }
  .scanner-landing-actions .btn { flex: 1 1 100%; justify-content: center; min-height: 48px; }

  /* Mobile bottom action bar: Crop · Filter · Adjust · Rotate · Export */
  .scanner-mobile-bar {
    position: fixed; left: 0; right: 0; bottom: 0; z-index: 40;
    display: flex; align-items: stretch; gap: 2px;
    padding: 8px var(--scanner-inset-right, 8px) calc(8px + env(safe-area-inset-bottom)) var(--scanner-inset-left, 8px);
    background: var(--surface); border-top: 1px solid var(--line);
    box-shadow: 0 -6px 20px rgba(20, 29, 45, 0.08);
  }
  .scanner-page.editor-mode.crop-active,
  .scanner-page.editor-mode.erase-active {
    --scanner-inset-left: max(4px, env(safe-area-inset-left));
    --scanner-inset-right: max(4px, env(safe-area-inset-right));
    flex: 1 1 0;
    min-height: 0;
    height: 100%;
    overflow: hidden;
    padding: 2px var(--scanner-inset-right) calc(4px + env(safe-area-inset-bottom)) var(--scanner-inset-left);
    gap: 2px;
  }
  .bar-btn {
    flex: 1; min-width: 0; min-height: 54px;
    display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 3px;
    background: none; border: none; border-radius: 10px;
    color: var(--secondary); font-size: 10px; line-height: 1.1; font-weight: 600; padding: 4px 1px;
    transition: background var(--t), color var(--t);
  }
  .bar-btn span {
    display: block;
    width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    text-align: center;
  }
  .bar-btn .bar-label-wrap {
    max-width: 48px;
    overflow: visible;
    text-overflow: clip;
    white-space: normal;
    line-height: 1.05;
  }
  .bar-btn.active { color: var(--accent); background: var(--accent-soft); }
  .bar-btn.primary {
    background: var(--accent-solid); color: #fff; border-radius: 12px; flex: 1.15;
    box-shadow: var(--shadow-sm);
  }
  .bar-btn.primary:hover { background: var(--accent-solid-hover); }
  .bar-btn.primary:disabled { opacity: 0.7; }

  /* Room for the fixed bar at the bottom of the scrolling page */
  .scanner-page { padding-bottom: calc(88px + env(safe-area-inset-bottom)); }

  /* Filter / Adjust open as bottom sheets over the page */
  .scanner-sheet-backdrop { position: fixed; inset: 0; z-index: 79; background: var(--overlay); }
  .scanner-page .scanner-side.sheet-open {
    position: fixed; left: 0; right: 0; bottom: 0; z-index: 80;
    box-sizing: border-box; width: auto; max-height: 74vh; max-height: 74dvh;
    overflow: hidden auto; overscroll-behavior-y: contain;
    background: var(--surface); border-radius: 16px 16px 0 0;
    padding: 4px max(16px, env(safe-area-inset-right)) calc(16px + env(safe-area-inset-bottom)) max(16px, env(safe-area-inset-left));
    box-shadow: 0 -12px 44px rgba(20, 29, 45, 0.3);
    animation: scanner-sheet-up 200ms cubic-bezier(0.25, 0.1, 0.25, 1);
  }
  .scanner-page .scanner-side.sheet-open .scanner-panel {
    flex: none; overflow: visible; border: none; box-shadow: none; padding: 6px 0 10px; background: none;
  }
  .scanner-side.sheet-open .scanner-filter-grid { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .scanner-side.sheet-open .scanner-filter-name { overflow-wrap: anywhere; }
  .scanner-side.sheet-open .scanner-slider { grid-template-columns: minmax(0, 88px) minmax(0, 1fr); }
  .scanner-side.sheet-open .scanner-slider input[type="range"] { min-width: 0; margin-inline: 0; }
  .scanner-sheet-head {
    display: flex; align-items: center; justify-content: space-between;
    padding: 10px 2px 6px;
  }
  .scanner-sheet-head strong { font-size: 14.5px; }
}

/* Upward-opening export menu variant (mobile bottom bar). Anchored to the
   viewport's right edge so its 210px width grows leftward into the screen —
   with left:0 it extended past the right edge and got clipped. */
.scanner-export-wrap.up .scanner-export-menu {
  top: auto; bottom: calc(100% + 8px); left: auto; right: 0;
  box-sizing: border-box;
  max-width: calc(100vw - var(--scanner-inset-left, 8px) - var(--scanner-inset-right, 8px));
  max-height: calc(100dvh - 88px - env(safe-area-inset-top) - env(safe-area-inset-bottom));
  overflow-y: auto;
}

@keyframes scanner-sheet-up {
  from { transform: translateY(45%); opacity: 0.4; }
  to { transform: none; opacity: 1; }
}

/* --------------------------------------------------------------------------
   Rendering performance
   -------------------------------------------------------------------------- */

/* Off-screen result cards skip layout/paint until scrolled near. */
.question-card {
  content-visibility: auto;
  contain-intrinsic-size: auto 420px;
}

/* Touch devices: backdrop blur re-samples everything behind the element on
   every scroll frame and is the main source of scroll jank on phone GPUs.
   Solid surfaces look nearly identical at a fraction of the cost. The
   endless progress shimmer is also dropped so heavy processing isn't
   competing with continuous repaints. */
@media (hover: none), (pointer: coarse) {
  .studio-header,
  .modal-backdrop,
  .gallery-toolbar,
  .scanner-drop-overlay,
  .scanner-export-top-bubble,
  .scanner-crop-nav,
  .scanner-crop-pagechip {
    backdrop-filter: none;
    -webkit-backdrop-filter: none;
  }
  .studio-header,
  .gallery-toolbar {
    background: var(--surface);
  }
  .progress-track span {
    animation: none;
  }
  html, body {
    -webkit-tap-highlight-color: transparent;
  }
}



/* Compress dialog: every row shrinks to the panel width, nothing scrolls sideways */
.compress-modal .modal-body { overflow-x: hidden; }
.compress-modal .modal-body > *, .compress-grid > * { min-width: 0; }
.compress-intro { margin: 0 0 12px; font-size: 13px; line-height: 1.4; color: var(--secondary); }
.compress-note { margin: 0; font-size: 13px; }
.compress-loading { display: flex; align-items: center; gap: 8px; padding: 18px 0; font-size: 13px; }
.compress-grid { display: grid; grid-template-columns: minmax(0, 1fr); gap: 16px; }
.compress-sizes { display: flex; flex-wrap: wrap; justify-content: space-between; gap: 4px 12px; font-size: 13px; }
.compress-field { display: grid; grid-template-columns: minmax(0, 1fr); gap: 8px; font-size: 13px; }
.compress-field-head { display: flex; flex-wrap: wrap; justify-content: space-between; gap: 2px 12px; }
.compress-range { display: block; width: 100%; max-width: 100%; margin: 0; box-sizing: border-box; }
.compress-target { display: grid; grid-template-columns: minmax(0, 1fr) 76px; gap: 8px; align-items: center; }
.compress-target > * { min-width: 0; box-sizing: border-box; }
.compress-target-input { width: 100%; }
.compress-hint { margin: 0; font-size: 12px; line-height: 1.4; color: var(--secondary); }
.compress-modal .modal-footer { justify-content: flex-end; }
@media (max-width: 640px) {
  .compress-modal .modal-header, .compress-modal .modal-body { padding: 12px; }
  .compress-intro { font-size: 12px; margin-bottom: 10px; }
  .compress-grid { gap: 14px; }
  .compress-modal .modal-footer { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; padding: 12px; }
  .compress-modal .modal-footer .btn { width: 100%; justify-content: center; }
  .compress-modal .modal-footer .btn:first-child:nth-last-child(3) { grid-column: 1 / -1; }
}

.gallery-toolbar .gallery-options-toggle, .modal-mobile-panes { display: none; }

@media (max-width: 720px) {
  .projects-page {
    flex: 1;
    min-height: 0;
    padding-bottom: calc(12px + env(safe-area-inset-bottom));
  }
  .dashboard-cards { padding: 10px; }
  .upload-page { min-height: 0; padding: 0 12px env(safe-area-inset-bottom); }
  .app-notice, .workspace-footer { overflow-wrap: anywhere; }
  .document-bar { padding: 5px 8px; gap: 5px; flex-wrap: nowrap; }
  .document-name { flex: 1; gap: 4px; }
  .document-name > span:first-of-type { flex: 1; min-width: 0; }
  .document-actions { width: auto; flex: none; }
  .document-actions .btn { padding-inline: 6px; min-height: 40px; }

  .question-results { min-height: 0; padding-inline: 10px; gap: 8px; }
  .gallery-toolbar {
    position: static;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 6px;
    padding: 8px;
  }
  .gallery-toolbar .field-group {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    min-width: 0;
    gap: 6px;
  }
  .gallery-toolbar .search-field, .gallery-toolbar .segmented { grid-column: 1 / -1; }
  .gallery-toolbar .search-field input, .gallery-toolbar select { min-width: 0; width: 100%; }
  .gallery-toolbar :is(.btn, .chip-btn, input, select) { min-height: 42px; }
  .gallery-toolbar :is(.btn, .chip-btn) { justify-content: center; padding-inline: 5px; }
  .gallery-toolbar .gallery-options-toggle { display: inline-flex; }
  .gallery-toolbar:not(.gallery-options-open) > .field-group:first-child > :not(.search-field),
  .gallery-toolbar:not(.gallery-options-open) > .field-group:last-child > :not(.gallery-add-question, .gallery-options-toggle) { display: none; }
  .gallery-toolbar .segmented button { flex: 1; min-width: 0; min-height: 40px; }
  .selection-bar { gap: 6px; }
  .selection-bar .spacer { display: none; }

  .ws-toolbar { padding: 6px 8px; gap: 6px; }
  .ws-book-title { flex: 1 1 100%; max-width: 100%; }
  .ws-title-meta { gap: 3px 5px; }
  .ws-actions { display: grid; width: 100%; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 4px; }
  .ws-actions .ws-btn-group { display: contents; }
  .ws-actions .ws-btn-group > .btn { border-radius: var(--r-sm); margin-left: 0; }
  .chapter-workspace .ws-panel-toggle { display: none; }
  .ws-actions #export-zip-btn { grid-column: span 2; }
  .ws-actions .btn { min-height: 38px; height: auto; min-width: 0; padding-inline: 4px; gap: 4px; white-space: nowrap; }
  .ws-actions .jump-form { min-width: 0; }
  .ws-actions .jump-form input { width: 0; height: auto; min-height: 38px; padding-inline: 4px; flex: 1; min-width: 0; }
  .ws-import-json:focus-within { outline: 2px solid var(--accent); outline-offset: -2px; }
  .ws-mobile-tabs { padding: 6px 8px; flex-shrink: 0; }
  .ws-mobile-tabs button { min-width: 0; padding-inline: 6px; }
  .grid-toolbar { padding: 4px 8px; gap: 4px; }
  .grid-toolbar-tools { min-width: 0; gap: 6px; flex-wrap: wrap; }
  .ws-pane-chapters .chapter-rows, .ws-pane-pages .overflow-y-auto { padding-bottom: env(safe-area-inset-bottom); }

  .modal-mobile-panes {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    flex: none;
    gap: 4px;
    padding: 4px 8px;
    border-bottom: 1px solid var(--line);
  }
  .modal-mobile-panes .btn { min-width: 0; min-height: 40px; }
  .modal-mobile-panes [aria-pressed="true"] { background: var(--accent-soft); color: var(--accent); }
  .modal-mobile-panes + :is(.editor-body, .inspector-body) {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    align-content: start;
    overflow: hidden auto;
  }
  .modal-mobile-panes + :is(.editor-body, .inspector-body):not(.modal-controls-active) > aside,
  .modal-mobile-panes + .modal-controls-active > :is(.editor-canvas, .inspector-canvas) { display: none; }
  .modal-mobile-panes + :is(.editor-body, .inspector-body) > * { min-width: 0; max-width: 100%; }
  .modal-mobile-panes + :is(.editor-body, .inspector-body) > aside { border: 0; }
  :is(.editor-canvas, .inspector-canvas) .page-frame { max-width: 100%; }
  .bounding-box-editor .modal-header, .bounding-box-editor .modal-footer { padding: 6px 8px; gap: 4px; }
  .bounding-box-editor .modal-header-actions { min-width: 0; flex-wrap: wrap; gap: 4px; }
  .bounding-box-editor .auto-orient-btn-prominent { max-width: 100%; white-space: normal; }
  .bounding-box-editor .editor-footer-hint { flex: 1 1 100%; }
  .bounding-box-editor .modal-footer .btn { min-height: 40px; padding-inline: 6px; }

  .latex-studio { --latex-mobile-target: 40px; }

  /* Compact Files | Source | Preview tab switcher strip on mobile */
  .latex-studio .latex-mobile-tabs {
    width: fit-content;
    max-width: 100%;
    align-self: center;
    padding: 2px;
    gap: 2px;
    border-radius: 7px;
  }
  .latex-studio .latex-mobile-tabs button {
    flex: 0 0 auto;
    height: 26px;
    min-height: 26px;
    padding: 0 10px;
    gap: 4px;
    font-size: 11.5px;
    border-radius: 5px;
  }
  .latex-studio .latex-mobile-tabs button > svg {
    width: 12px;
    height: 12px;
  }

  /* Ultra-thin single-line workspace toolbar on mobile */
  .latex-studio .latex-toolbar {
    --latex-control: 26px;
    --latex-icon-size: 13px;
    --latex-control-padding: 5px;
    --latex-control-font: 11.5px;
    --latex-control-radius: 6px;
    --latex-toolbar-gap: 3px;
    display: flex;
    flex-wrap: nowrap;
    align-items: center;
    padding: 2px 4px;
    min-height: 32px;
    box-shadow: none;
  }
  .latex-studio .latex-toolbar-context {
    flex: 1 1 auto;
    min-width: 0;
    gap: 3px;
  }
  .latex-studio .latex-toolbar .latex-breadcrumb {
    flex: 0 1 auto;
    min-width: 0;
    gap: 3px;
  }
  .latex-studio .latex-toolbar .latex-breadcrumb-parent {
    display: none;
  }
  .latex-studio .latex-toolbar .latex-switcher-wrap {
    flex: 0 1 auto;
    min-width: 0;
    max-width: min(148px, 100%);
    position: static;
  }
  .latex-studio .latex-toolbar .latex-switcher-btn {
    flex: 0 1 auto;
    min-width: 0;
    max-width: 118px;
    justify-content: flex-start;
    padding: 0 5px;
    gap: 3px;
  }
  .latex-studio .latex-toolbar .latex-switcher-label {
    flex: 0 1 auto;
    min-width: 0;
    text-align: left;
  }
  .latex-studio .latex-toolbar .latex-toolbar-tools {
    flex: 0 0 auto;
    gap: 3px;
    padding-inline-start: 4px;
    border-inline-start: 1px solid var(--line);
  }
  .latex-studio .latex-toolbar .latex-toolbar-account {
    position: static;
  }
  .latex-studio .latex-toolbar :is(.latex-breadcrumb-back, .latex-toolbar-import) {
    width: var(--latex-control);
    min-width: var(--latex-control);
    padding: 0;
  }
  .latex-studio .latex-toolbar :is(.latex-breadcrumb-back, .latex-toolbar-import) > .latex-toolbar-label {
    display: none;
  }
  .latex-studio .latex-toolbar #btn-compile {
    min-width: var(--latex-control);
    padding: 0 7px;
  }

  /* Match Files & Source panel header strips identically to Preview strip on mobile */
  .latex-studio .latex-side-head,
  .latex-studio .latex-editor-pane .latex-source-head,
  .latex-studio .latex-preview-pane .latex-preview-head {
    flex-wrap: nowrap;
    align-items: center;
    justify-content: space-between;
    min-height: 30px;
    padding: 3px 6px;
    gap: 4px;
    row-gap: 0;
    overflow: hidden;
  }
  .latex-studio :is(.latex-side-head, .latex-source-head, .latex-preview-head) .latex-section-title {
    padding: 2px 5px;
    font-size: 11px;
    line-height: 1.15;
    border-radius: 5px;
  }
  .latex-studio .latex-side-head {
    gap: 3px;
  }
  .latex-studio .latex-side-head .latex-tree-action {
    width: 22px;
    min-width: 22px;
    height: 22px;
    min-height: 22px;
    padding: 0;
    border-radius: 5px;
  }
  .latex-studio .latex-side-head .latex-tree-action > svg {
    width: 12px;
    height: 12px;
  }
  .latex-studio .latex-source-head .latex-source-title {
    flex: 1 1 auto;
    min-width: 0;
    gap: 4px;
  }
  .latex-studio .latex-source-head .latex-entry-pill {
    font-size: 10.5px;
    padding: 1px 5px;
    line-height: 1.2;
  }
  .latex-studio .latex-source-head .latex-source-meta {
    font-size: 11px;
    line-height: 1.15;
  }
  .latex-studio .latex-source-head .latex-source-cloud-meta {
    display: none;
  }
  .latex-studio .latex-source-head .latex-source-actions {
    flex: 0 0 auto;
    gap: 3px;
  }
  .latex-studio .latex-source-head .latex-source-action {
    height: 22px;
    min-height: 22px;
    min-width: 22px;
    padding: 0 6px;
    gap: 3px;
    font-size: 11px;
    border-radius: 5px;
  }
  .latex-studio .latex-source-head .latex-source-action > svg {
    width: 11px;
    height: 11px;
  }

  /* Compact single-line Preview toolbar on mobile */
  .latex-studio .latex-preview-head .latex-preview-title {
    flex: 0 0 auto;
    flex-basis: auto;
    gap: 4px;
  }
  .latex-studio .latex-preview-head .latex-preview-meta,
  .latex-studio .latex-preview-head .latex-preview-fit {
    display: none;
  }
  .latex-studio .latex-preview-head .latex-preview-controls {
    flex: 0 1 auto;
    min-width: 0;
    gap: 3px;
  }
  .latex-studio .latex-preview-head .latex-preview-ctrl-group {
    gap: 1px;
  }
  .latex-studio .latex-preview-head .latex-preview-sep {
    height: 12px;
    margin: 0 1px;
  }
  .latex-studio .latex-preview-head .latex-preview-icon {
    width: 22px;
    min-width: 22px;
    height: 22px;
    min-height: 22px;
    padding: 0;
    border-radius: 5px;
  }
  .latex-studio .latex-preview-head .latex-preview-icon > svg {
    width: 12px;
    height: 12px;
  }
  .latex-studio .latex-preview-head .latex-preview-page {
    font-size: 11px;
    padding: 0 2px;
  }
  .latex-studio .latex-preview-head .latex-preview-zoom {
    height: 22px;
    min-height: 22px;
    min-width: 34px;
    padding: 0 3px;
    font-size: 11px;
    border-radius: 5px;
  }
  .latex-studio .latex-preview-head .latex-preview-actions {
    flex: 0 0 auto;
    gap: 3px;
  }
  .latex-studio .latex-preview-head .latex-preview-ext {
    display: inline-flex;
  }
  .latex-studio .latex-preview-head .latex-preview-download {
    height: 22px;
    min-height: 22px;
    padding: 0 6px;
    gap: 3px;
    font-size: 11px;
    border-radius: 5px;
    margin-inline-start: 0;
  }
  .latex-studio .latex-preview-head .latex-preview-download > svg {
    width: 11px;
    height: 11px;
  }

  .latex-side-tools, .latex-side-foot { flex-wrap: wrap; }
  .latex-tree-row { min-height: 40px; }

  .scanner-page.editor-mode:is(.crop-active, .erase-active) { overflow-y: auto; }
  .scanner-page.editor-mode:is(.crop-active, .erase-active) .scanner-preview-col { flex: 1 0 auto; }
  .scanner-page.editor-mode:is(.crop-active, .erase-active) .scanner-canvas-wrap { min-height: 160px; }
  .scanner-page:not(.editor-mode) { padding-bottom: calc(16px + env(safe-area-inset-bottom)); }
  .scanner-arrange-preview-frame { min-height: 0; }
  .scanner-arrange-preview-frame, .scanner-arrange-preview-frame img { max-height: min(200px, 30dvh); }
  .scanner-arrange-preview { width: 100%; }
  .scanner-strip, .scanner-slider > input { min-width: 0; }
}

@media (max-width: 520px) {
  .latex-studio .latex-toolbar #btn-compile {
    width: var(--latex-control);
    min-width: var(--latex-control);
    padding: 0;
  }
  .latex-studio .latex-toolbar #btn-compile > .latex-toolbar-label {
    display: none;
  }
}

/* ==========================================================================
   Notebook & Infinite Whiteboard (Excalidraw-parity + LaTeX Studio tree)
   ========================================================================== */
.wb-shell {
  position: relative;
  display: flex;
  flex: 1 1 0;
  min-height: 0;
  width: 100%;
  height: 100%;
  overflow: hidden;
  background: var(--canvas);
  color: var(--ink);
  user-select: none;
}

.wb-sidebar {
  width: 248px;
  flex-shrink: 0;
  display: flex;
  flex-direction: column;
  min-height: 0;
  background: var(--surface);
  border-right: 1px solid var(--line);
  overflow: visible;
  z-index: 25;
}
.wb-sidebar-head {
  position: relative;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 4px;
  padding: 8px 8px 7px;
  border-bottom: 1px solid var(--line);
  overflow: visible;
}
.wb-sidebar-title {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 12.5px;
  font-weight: 600;
  color: var(--ink);
  min-width: 0;
  padding-left: 2px;
}
.wb-sidebar-actions {
  display: flex;
  align-items: center;
  gap: 2px;
  flex-shrink: 0;
}
.wb-icon-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 26px;
  height: 26px;
  border-radius: 6px;
  border: 1px solid transparent;
  background: transparent;
  color: var(--secondary);
  cursor: pointer;
  transition: background var(--t), color var(--t), border-color var(--t);
}
.wb-icon-btn:hover {
  background: var(--muted);
  color: var(--ink);
}
.wb-icon-btn.danger:hover {
  background: var(--danger-soft);
  color: var(--danger);
}
.wb-sidebar-search {
  padding: 6px 8px;
  border-bottom: 1px solid var(--line);
}
.wb-search-wrap {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 0 7px;
  height: 28px;
  border-radius: 7px;
  border: 1px solid var(--line);
  background: var(--muted);
  color: var(--secondary);
  transition: border-color var(--t), background var(--t), box-shadow var(--t);
}
.wb-search-wrap:focus-within {
  border-color: var(--accent);
  background: var(--surface);
  box-shadow: 0 0 0 2px color-mix(in srgb, var(--accent) 16%, transparent);
}
.wb-search-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
  color: var(--secondary);
  pointer-events: none;
}
.wb-sidebar .wb-search-wrap input[type="text"],
.wb-search-wrap input {
  flex: 1 1 auto;
  width: 100%;
  min-width: 0;
  border: 0 !important;
  border-radius: 0 !important;
  background: transparent !important;
  box-shadow: none !important;
  color: var(--ink);
  font-size: 12px;
  line-height: 1;
  outline: none !important;
  margin: 0;
  padding: 0 !important;
  height: 100%;
  appearance: none;
}
.wb-tree {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 6px;
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.wb-tree-row {
  display: flex;
  align-items: center;
  gap: 5px;
  min-height: 30px;
  padding: 3px 6px;
  border-radius: 7px;
  font-size: 12.5px;
  color: var(--secondary);
  cursor: pointer;
  transition: background var(--t), color var(--t);
}
.wb-tree-row:hover {
  background: var(--muted);
  color: var(--ink);
}
.wb-tree-row.active {
  background: var(--accent-soft);
  color: var(--accent);
  font-weight: 600;
}
.wb-tree-label {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  text-align: left;
  background: transparent;
  border: 0;
  color: inherit;
  font: inherit;
  cursor: pointer;
  padding: 0;
}
.wb-tree-count {
  font-size: 10.5px;
  opacity: 0.65;
  font-variant-numeric: tabular-nums;
}
.wb-tree-row-actions {
  display: none;
  align-items: center;
  gap: 1px;
  flex-shrink: 0;
}
.wb-tree-row:hover .wb-tree-row-actions,
.wb-tree-row.active .wb-tree-row-actions {
  display: inline-flex;
}
.wb-tree-mini-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 20px;
  height: 20px;
  border-radius: 4px;
  border: 0;
  background: transparent;
  color: var(--secondary);
  cursor: pointer;
}
.wb-tree-mini-btn:hover {
  background: var(--surface);
  color: var(--ink);
}
.wb-tree-mini-btn.danger:hover {
  background: var(--danger-soft);
  color: var(--danger);
}
.wb-tree-input {
  flex: 1;
  min-width: 0;
  height: 24px;
  padding: 0 6px;
  border-radius: 5px;
  border: 1px solid var(--accent);
  background: var(--surface);
  color: var(--ink);
  font-size: 12px;
  outline: none;
  user-select: text;
}
.wb-tree-select {
  max-width: 82px;
  height: 20px;
  font-size: 10.5px;
  border-radius: 4px;
  border: 1px solid var(--line);
  background: var(--surface);
  color: var(--ink);
  padding: 0 3px;
}
.wb-tree-empty {
  padding: 18px 10px;
  text-align: center;
  font-size: 12px;
  color: var(--secondary);
}

.wb-stage {
  position: relative;
  flex: 1 1 0;
  min-width: 0;
  min-height: 0;
  height: 100%;
  overflow: hidden;
}
.wb-canvas {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  display: block;
  touch-action: none;
  contain: layout style;
}
.wb-overlay-canvas {
  background: transparent;
}
.wb-dom-cursor {
  position: absolute;
  top: 0;
  left: 0;
  z-index: 15;
  pointer-events: none;
  border-radius: 9999px;
  box-sizing: border-box;
  will-change: transform;
  display: none;
  align-items: center;
  justify-content: center;
  contain: layout style;
}
.wb-dom-cursor-dot {
  width: 4px;
  height: 4px;
  border-radius: 9999px;
  pointer-events: none;
  display: none;
}

.wb-hidden-input {
  display: none;
}

.wb-text-editor {
  position: absolute;
  z-index: 35;
  background: transparent;
  border: 1.5px dashed var(--accent);
  border-radius: 3px;
  padding: 1px 3px;
  margin: 0;
  box-sizing: border-box;
  outline: none;
  resize: none;
  overflow: hidden;
  line-height: 1.32;
}

/* Floating top-left sidebar opener & active file pill */
/* Responsive non-overlapping top overlay bar */
@font-face {
  font-family: 'Virgil';
  src: local('Virgil'), url('https://cdn.jsdelivr.net/npm/@excalidraw/excalidraw@0.17.6/dist/excalidraw-assets/Virgil.woff2') format('woff2');
  font-display: swap;
}
@font-face {
  font-family: 'Nunito';
  src: local('Nunito Regular'), url('https://cdn.jsdelivr.net/npm/@fontsource/nunito@5/files/nunito-latin-400-normal.woff2') format('woff2');
  font-display: swap;
}
@font-face {
  font-family: 'Cascadia Code';
  src: local('Cascadia Code'), url('https://cdn.jsdelivr.net/npm/@excalidraw/excalidraw@0.17.6/dist/excalidraw-assets/Cascadia.woff2') format('woff');
  font-display: swap;
}
@media (prefers-reduced-motion: no-preference) {
  .wb-topbar button,
  .wb-sidebar .wb-icon-btn,
  .wb-tree-mini-btn {
    transition: scale 130ms ease-out, background-color 130ms ease-out;
  }
  .wb-topbar button:enabled:active,
  .wb-sidebar .wb-icon-btn:enabled:active,
  .wb-tree-mini-btn:enabled:active {
    scale: 0.95;
    transition-duration: 65ms;
  }
  .wb-tree-row {
    transition: background-color 140ms ease-out;
  }
}
.wb-topbar {
  position: absolute;
  top: 10px;
  left: 12px;
  right: 12px;
  z-index: 36;
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr);
  align-items: center;
  gap: 8px;
  box-sizing: border-box;
  max-width: calc(100% - 24px);
  pointer-events: none;
  contain: layout style;
}
.wb-top-left {
  grid-column: 1;
  justify-self: start;
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  max-width: 100%;
  position: relative;
  pointer-events: auto;
}

/* Floating Excalidraw-style top tool dock */
.wb-dock {
  grid-column: 2;
  justify-self: center;
  display: flex;
  align-items: center;
  justify-content: center;
  flex-wrap: nowrap;
  gap: 2px;
  padding: 4px 6px;
  margin: 0;
  border-radius: 12px;
  border: 1px solid var(--line);
  background: var(--surface);
  box-shadow: var(--shadow-md);
  contain: layout paint style;
  min-width: 0;
  max-width: 100%;
  overflow: visible;
  pointer-events: auto;
}
.wb-dock::-webkit-scrollbar {
  display: none;
}
.wb-dock-sep {
  width: 1px;
  height: 20px;
  background: var(--line);
  margin: 0 3px;
  flex-shrink: 0;
}
.wb-dock-btn {
  position: relative;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 34px;
  height: 34px;
  border-radius: 8px;
  border: 1px solid transparent;
  background: transparent;
  color: var(--ink);
  cursor: pointer;
  flex-shrink: 0;
  touch-action: manipulation;
  transition: background var(--t), color var(--t), border-color var(--t);
}
.wb-dock-btn:hover {
  background: var(--muted);
}
.wb-dock-btn.active {
  background: var(--accent);
  color: #ffffff;
  box-shadow: var(--shadow-xs);
}
.wb-dock-btn.locked-on {
  background: var(--accent-soft);
  color: var(--accent);
  border-color: color-mix(in srgb, var(--accent) 35%, transparent);
}
.wb-dock-kbd {
  position: absolute;
  bottom: 2px;
  right: 3px;
  font-size: 8.5px;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  line-height: 1;
  opacity: 0.65;
  pointer-events: none;
}
.wb-tool-toast {
  position: absolute;
  top: 62px;
  left: 50%;
  transform: translateX(-50%);
  max-width: calc(100% - 24px);
  padding: 5px 11px;
  border-radius: 999px;
  background: var(--ink);
  color: var(--surface);
  font-size: 11.5px;
  font-weight: 500;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  pointer-events: none;
  box-shadow: var(--shadow-md);
  z-index: 55;
}
.wb-tool-toast.has-subbar {
  top: 106px;
}

/* Top-right controls */
.wb-top-right {
  grid-column: 3;
  justify-self: end;
  display: flex;
  align-items: center;
  justify-content: flex-end;
  flex-wrap: nowrap;
  gap: 6px;
  margin-left: 0;
  min-width: 0;
  max-width: 100%;
  pointer-events: auto;
}
.wb-pill-btn {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 34px;
  padding: 0 10px;
  border-radius: 9px;
  border: 1px solid var(--line);
  background: var(--surface);
  color: var(--ink);
  font-size: 12px;
  font-weight: 500;
  white-space: nowrap;
  flex-shrink: 0;
  cursor: pointer;
  box-shadow: var(--shadow-xs);
  transition: transform 110ms ease-out, opacity 110ms ease-out, background-color 110ms ease-out, border-color 110ms ease-out, color 110ms ease-out;
}
.wb-pill-btn:hover {
  background: var(--muted);
}
.wb-pill-btn.active {
  background: var(--accent-soft);
  color: var(--accent);
  border-color: color-mix(in srgb, var(--accent) 45%, transparent);
}
.wb-pill-btn.primary {
  background: var(--accent);
  color: #ffffff;
  border-color: transparent;
}
.wb-pill-btn.primary:hover {
  filter: brightness(1.06);
}
.wb-top-icon-btn {
  width: 34px;
  height: 34px;
  padding: 0;
  justify-content: center;
}

.wb-menu-wrap {
  position: relative;
  z-index: 50;
}
.wb-menu-icon-btn {
  width: 34px;
  height: 34px;
  padding: 0;
  justify-content: center;
  touch-action: manipulation;
}
.wb-menu {
  position: absolute;
  top: calc(100% + 6px);
  right: 0;
  width: 244px;
  max-height: min(72vh, calc(100vh - 96px));
  overflow-y: auto;
  overscroll-behavior: contain;
  scroll-behavior: smooth;
  scrollbar-width: thin;
  padding: 6px;
  border-radius: 12px;
  border: 1px solid var(--line);
  background: var(--surface);
  box-shadow: var(--shadow-lg);
  display: flex;
  flex-direction: column;
  gap: 2px;
  z-index: 70;
  font-size: 12px;
}
.wb-menu::-webkit-scrollbar {
  width: 6px;
}
.wb-menu::-webkit-scrollbar-thumb {
  background: var(--line);
  border-radius: 999px;
}
.wb-menu-scroll-cue {
  position: sticky;
  bottom: -6px;
  left: 0;
  right: 0;
  margin: 4px -6px -6px;
  padding: 5px 8px;
  border: 0;
  border-top: 1px solid var(--line);
  background: linear-gradient(to bottom, transparent, var(--surface) 38%);
  color: var(--secondary);
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 4px;
  font-size: 11px;
  cursor: pointer;
  z-index: 2;
}
.wb-menu-scroll-cue:hover {
  color: var(--ink);
}
.wb-menu-item {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  padding: 7px 9px;
  border-radius: 7px;
  border: 0;
  background: transparent;
  color: var(--ink);
  font-size: 12px;
  text-align: left;
  cursor: pointer;
}
.wb-menu-item:hover {
  background: var(--muted);
}
.wb-menu-item.danger {
  color: var(--danger);
}
.wb-menu-item.danger:hover {
  background: var(--danger-soft);
}
.wb-menu-kbd {
  margin-left: auto;
  font-size: 10.5px;
  color: var(--secondary);
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
}
.wb-menu-sep {
  height: 1px;
  background: var(--line);
  margin: 4px 2px;
}
.wb-menu-section-label {
  padding: 4px 8px 2px;
  font-size: 10.5px;
  font-weight: 600;
  color: var(--secondary);
}
.wb-menu-submenu {
  display: flex;
  flex-direction: column;
  gap: 2px;
  margin: 2px 0 4px 12px;
  padding: 4px 4px 4px 8px;
  border-left: 1.5px solid var(--line);
  border-radius: 0 6px 6px 0;
  background: color-mix(in srgb, var(--muted) 40%, transparent);
}
.wb-menu-item:focus:not(:focus-visible) {
  outline: none;
}
.wb-menu-item:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: -2px;
}
.wb-menu-item.active {
  background: var(--accent-soft);
  color: var(--accent);
}
.wb-menu-flyout {
  position: absolute;
  top: calc(100% + 6px);
  right: calc(244px + 10px);
  width: 268px;
  max-width: calc(100vw - 24px);
  padding: 6px;
  border-radius: 12px;
  border: 1px solid var(--line);
  background: var(--surface);
  box-shadow: var(--shadow-lg);
  display: flex;
  flex-direction: column;
  gap: 2px;
  z-index: 96;
  font-size: 12px;
}
.wb-menu-flyout.wb-menu-flyout-export {
  top: var(--flyout-top, calc(100% + 6px));
}
.wb-menu-flyout-back {
  display: none;
  align-items: center;
  gap: 8px;
  width: 100%;
  padding: 7px 9px;
  border-radius: 7px;
  border: 0;
  background: transparent;
  color: var(--ink);
  font-size: 12px;
  font-weight: 600;
  cursor: pointer;
}
.wb-menu-flyout-back:hover {
  background: var(--muted);
}
.wb-menu-toggle-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  width: 100%;
  padding: 6px 8px;
  border-radius: 7px;
  font-size: 12px;
  color: var(--ink);
  cursor: pointer;
  transition: background 120ms ease;
}
.wb-menu-toggle-row:hover {
  background: var(--muted);
}
.wb-menu-toggle-row.is-on .wb-menu-toggle-label {
  font-weight: 500;
}
.wb-menu-toggle-label {
  line-height: 1.3;
  user-select: none;
}
.wb-menu-switch {
  position: relative;
  display: inline-flex;
  align-items: center;
  flex-shrink: 0;
  width: 30px;
  height: 17px;
}
.wb-menu-switch-input {
  position: absolute;
  inset: 0;
  opacity: 0;
  margin: 0;
  cursor: pointer;
}
.wb-menu-switch-track {
  position: relative;
  width: 30px;
  height: 17px;
  border-radius: 999px;
  background: var(--line-strong);
  transition: background 150ms ease;
}
.wb-menu-switch-thumb {
  position: absolute;
  top: 2px;
  left: 2px;
  width: 13px;
  height: 13px;
  border-radius: 999px;
  background: #ffffff;
  box-shadow: 0 1px 2px rgba(15, 20, 29, 0.22);
  transition: transform 150ms cubic-bezier(0.2, 0.8, 0.2, 1);
}
.wb-menu-switch-input:checked + .wb-menu-switch-track {
  background: var(--accent);
}
.wb-menu-switch-input:checked + .wb-menu-switch-track .wb-menu-switch-thumb {
  transform: translateX(13px);
}
.wb-menu-switch-input:focus-visible + .wb-menu-switch-track {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}
.wb-menu-flyout .wb-menu-flyout-more {
  margin-top: 3px;
  padding: 6px 8px;
  border-top: 1px solid var(--line);
  border-radius: 0 0 6px 6px;
  font-size: 11.5px;
  color: var(--secondary);
}
.wb-menu-flyout .wb-menu-flyout-more:hover {
  color: var(--ink);
  background: var(--muted);
}
.wb-pen-dialog {
  padding: 0;
  border: 0;
  background: transparent;
  width: min(540px, calc(100vw - 24px - env(safe-area-inset-left, 0px) - env(safe-area-inset-right, 0px)));
  max-width: 100%;
  max-height: min(88vh, 700px);
  max-height: min(88dvh, 700px);
  margin: auto;
  overflow: visible;
  color: var(--ink);
}
.wb-pen-dialog::backdrop {
  background: rgba(15, 23, 42, 0.52);
  backdrop-filter: blur(3px);
}
.wb-pen-modal-shell {
  width: 100%;
  max-height: min(88vh, 700px);
  max-height: min(88dvh, 700px);
  border-radius: 14px;
  border: 1px solid var(--line);
  background: var(--surface);
  color: var(--ink);
  box-shadow: var(--shadow-lg);
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.wb-pen-modal-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 13px 16px 10px;
  border-bottom: 1px solid var(--line);
  flex-shrink: 0;
}
.wb-pen-modal-title {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}
.wb-pen-modal-title h2 {
  margin: 0;
  font-size: 14px;
  font-weight: 600;
  line-height: 1.3;
}
.wb-pen-modal-close {
  width: 30px;
  height: 30px;
  border-radius: 7px;
  border: 0;
  background: transparent;
  color: var(--secondary);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  flex-shrink: 0;
}
.wb-pen-modal-close:hover {
  background: var(--muted);
  color: var(--ink);
}
.wb-pen-tabs {
  display: flex;
  gap: 6px;
  padding: 8px 16px 0;
  border-bottom: 1px solid var(--line);
  flex-shrink: 0;
}
.wb-pen-tab {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 7px 14px;
  border: 0;
  border-bottom: 2px solid transparent;
  background: transparent;
  color: var(--secondary);
  font-size: 12.5px;
  font-weight: 600;
  cursor: pointer;
}
.wb-pen-tab.active {
  color: var(--ink);
  border-bottom-color: var(--accent, #2563eb);
}
.wb-pen-tab-dot {
  width: 7px;
  height: 7px;
  border-radius: 999px;
  background: var(--accent, #2563eb);
  flex-shrink: 0;
}
.wb-pen-body {
  padding: 14px 16px calc(16px + env(safe-area-inset-bottom, 0px));
  display: flex;
  flex-direction: column;
  gap: 14px;
  flex: 1 1 auto;
  min-height: 0;
  overflow-y: auto;
  overflow-x: hidden;
  -webkit-overflow-scrolling: touch;
}
.wb-pen-section {
  display: flex;
  flex-direction: column;
  gap: 8px;
  min-width: 0;
}
.wb-pen-section-title {
  font-size: 11px;
  font-weight: 600;
  color: var(--secondary);
  text-transform: uppercase;
  letter-spacing: 0.03em;
}
.wb-pen-presets,
.wb-pen-toggles-list {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.wb-pen-manual-row {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.wb-pen-preset-btn {
  padding: 8px 10px;
  border-radius: 8px;
  border: 1px solid var(--line);
  background: transparent;
  color: var(--ink);
  font-size: 12px;
  text-align: left;
  cursor: pointer;
  overflow-wrap: anywhere;
}
.wb-pen-preset-btn:hover {
  background: var(--muted);
}
.wb-pen-preset-btn.active {
  border-color: var(--accent, #2563eb);
  background: var(--muted);
  font-weight: 600;
}
.wb-pen-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 9px 10px;
  border-radius: 9px;
  border: 1px solid var(--line);
  min-width: 0;
}
.wb-pen-row-info {
  display: flex;
  flex-direction: column;
  gap: 5px;
  min-width: 0;
  flex: 1 1 auto;
}
.wb-pen-row-label {
  font-size: 12.5px;
  font-weight: 500;
  color: var(--ink);
  overflow-wrap: anywhere;
}
.wb-pen-capture-wrap {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
}
.wb-pen-capture-pill {
  padding: 3px 9px;
  border-radius: 999px;
  border: 1px solid var(--line);
  background: var(--muted);
  color: var(--ink);
  font-size: 11px;
  cursor: pointer;
  max-width: 100%;
  overflow-wrap: anywhere;
}
.wb-pen-capture-pill.listening {
  border-color: var(--accent, #2563eb);
  color: var(--accent, #2563eb);
  font-weight: 600;
}
.wb-pen-clear-btn {
  padding: 2px 7px;
  border-radius: 6px;
  border: 0;
  background: transparent;
  color: var(--secondary);
  font-size: 11px;
  cursor: pointer;
}
.wb-pen-clear-btn:hover {
  color: var(--danger);
}
.wb-pen-select {
  padding: 6px 8px;
  border-radius: 7px;
  border: 1px solid var(--line);
  background: var(--surface);
  color: var(--ink);
  font-size: 12px;
  min-width: 144px;
  max-width: 100%;
  flex-shrink: 0;
}
.wb-pen-status-card {
  padding: 12px;
  border-radius: 10px;
  border: 1px solid var(--line);
  background: var(--muted);
  display: flex;
  flex-direction: column;
  gap: 8px;
  min-width: 0;
}
.wb-pen-status-card.detected {
  border-color: var(--accent, #2563eb);
}
.wb-pen-status-head {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 7px;
  font-size: 13px;
  font-weight: 600;
  min-width: 0;
}
.wb-pen-status-title {
  flex: 1 1 160px;
  min-width: 0;
  overflow-wrap: anywhere;
}
.wb-pen-status-badge {
  font-size: 10.5px;
  font-weight: 600;
  padding: 2px 7px;
  border-radius: 999px;
  border: 1px solid var(--line);
  background: var(--surface);
  color: var(--secondary);
  white-space: nowrap;
}
.wb-pen-status-sub {
  margin: 0;
  font-size: 11.5px;
  color: var(--secondary);
  line-height: 1.4;
  overflow-wrap: anywhere;
}
.wb-pen-test-pad {
  padding: 10px 12px;
  border-radius: 8px;
  border: 1px dashed var(--line);
  background: var(--surface);
  color: var(--secondary);
  font-size: 11.5px;
  text-align: center;
  user-select: none;
  touch-action: none;
  cursor: crosshair;
}
.wb-pen-telemetry-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(110px, 1fr));
  gap: 8px;
}
.wb-pen-telemetry-item {
  padding: 7px 9px;
  border-radius: 8px;
  background: var(--surface);
  border: 1px solid var(--line);
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}
.wb-pen-telemetry-label {
  font-size: 10.5px;
  color: var(--secondary);
}
.wb-pen-telemetry-val {
  font-size: 12.5px;
  font-weight: 600;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  overflow-wrap: anywhere;
}
.wb-pen-toggle-row {
  display: flex;
  align-items: flex-start;
  gap: 10px;
  padding: 9px 10px;
  border-radius: 9px;
  border: 1px solid var(--line);
  cursor: pointer;
  min-width: 0;
}
.wb-pen-toggle-text {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}
.wb-pen-shortcuts-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(136px, 1fr));
  gap: 6px;
}
.wb-pen-shortcut-item {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 6px 8px;
  border-radius: 7px;
  border: 1px solid var(--line);
  font-size: 11.5px;
  min-width: 0;
}
.wb-pen-shortcut-item span {
  overflow-wrap: anywhere;
}
.wb-pen-kbd {
  padding: 2px 5px;
  border-radius: 4px;
  background: var(--muted);
  border: 1px solid var(--line);
  font-size: 10.5px;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  flex-shrink: 0;
}
@media (max-width: 520px) {
  .wb-pen-dialog {
    width: calc(100vw - 16px - env(safe-area-inset-left, 0px) - env(safe-area-inset-right, 0px));
    max-height: 92vh;
    max-height: 92dvh;
  }
  .wb-pen-modal-shell {
    max-height: 92vh;
    max-height: 92dvh;
  }
  .wb-pen-row {
    flex-direction: column;
    align-items: stretch;
  }
  .wb-pen-select {
    width: 100%;
    min-width: 0;
  }
}
@media (max-height: 540px) {
  .wb-pen-dialog {
    max-height: 94vh;
    max-height: 94dvh;
  }
  .wb-pen-modal-shell {
    max-height: 94vh;
    max-height: 94dvh;
  }
  .wb-pen-modal-header {
    padding: 8px 14px;
  }
  .wb-pen-tabs {
    padding: 4px 14px 0;
  }
  .wb-pen-tab {
    padding: 5px 12px;
  }
  .wb-pen-body {
    padding: 10px 14px calc(12px + env(safe-area-inset-bottom, 0px));
    gap: 10px;
  }
}
.wb-shell.in-library .wb-stage {
  display: none;
}
.wb-lib-shell {
  width: 100%;
  height: 100%;
  min-width: 0;
  display: flex;
  flex-direction: column;
  background: var(--canvas);
  color: var(--ink);
  overflow: hidden;
}
.wb-lib-header {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px 8px;
  padding: 6px 16px;
  border-bottom: 1px solid var(--line);
  background: var(--surface);
  flex-shrink: 0;
  min-width: 0;
}
/* Single-line toolbar flow: brand + tabs + path on the left, search + sync + io + create actions on the right */
.wb-lib-brand { order: 1; }
.wb-lib-tabs { order: 2; }
.wb-lib-header > .wb-lib-breadcrumbs {
  order: 3;
  min-width: 0;
  max-width: 240px;
  flex-wrap: nowrap;
  overflow-x: auto;
  scrollbar-width: none;
}
.wb-lib-header > .wb-lib-breadcrumbs::-webkit-scrollbar { display: none; }
.wb-lib-header > .wb-lib-subbar-note { order: 3; }
.wb-lib-search-wrap { order: 4; position: relative; flex-shrink: 0; }
.wb-lib-search-wrap > .wb-lib-btn { width: 30px; padding: 0; justify-content: center; }
.wb-lib-search-wrap > .wb-lib-btn.active { border-color: var(--accent); color: var(--accent); background: var(--accent-soft); }
.wb-lib-search-popover {
  position: absolute;
  top: calc(100% + 6px);
  right: 0;
  width: min(320px, calc(100vw - 24px));
  max-width: none;
  z-index: 60;
  box-shadow: 0 12px 32px rgba(0,0,0,0.28);
}
.wb-lib-search { order: 4; }
.wb-lib-header > .wb-lib-btn { order: 5; width: 30px; padding: 0; justify-content: center; flex-shrink: 0; }
.wb-lib-header > .wb-sidebar-io-wrap { order: 6; flex-shrink: 0; }
.wb-lib-header > .wb-sidebar-io-wrap > .wb-lib-btn { width: 30px; padding: 0; justify-content: center; }
.wb-lib-header > .wb-lib-header-actions { order: 7; flex-shrink: 0; }
.wb-lib-brand {
  display: flex;
  align-items: center;
  gap: 7px;
  flex-shrink: 0;
}
.wb-lib-brand > svg {
  color: var(--accent);
}
.wb-lib-brand h1 {
  margin: 0;
  font-size: 14px;
  font-weight: 700;
  white-space: nowrap;
}
.wb-lib-tabs {
  display: flex;
  align-items: center;
  gap: 2px;
  padding: 2px;
  border-radius: 8px;
  background: var(--muted);
  border: 1px solid var(--line);
  flex-shrink: 0;
}
.wb-lib-tab {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 24px;
  padding: 0 9px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--secondary);
  font-size: 12px;
  font-weight: 600;
  white-space: nowrap;
  cursor: pointer;
}
.wb-lib-tab.active {
  background: var(--surface);
  color: var(--ink);
  box-shadow: 0 1px 2px rgba(0, 0, 0, 0.08);
}
.wb-lib-badge {
  font-size: 10.5px;
  padding: 1px 6px;
  border-radius: 999px;
  background: var(--muted);
  border: 1px solid var(--line);
  color: var(--secondary);
}
.wb-lib-header-actions {
  display: flex;
  align-items: center;
  flex-wrap: nowrap;
  gap: 6px;
  flex-shrink: 0;
}
.wb-lib-subbar-note {
  font-size: 12px;
  font-weight: 600;
  color: var(--secondary);
  white-space: nowrap;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}
.wb-lib-search {
  display: flex;
  align-items: center;
  gap: 5px;
  height: 30px;
  padding: 0 9px;
  border-radius: 7px;
  border: 1px solid var(--line);
  background: var(--muted);
  flex: 1 1 210px;
  max-width: 340px;
  min-width: 170px;
  margin-left: auto;
  transition: border-color var(--t), background var(--t), box-shadow var(--t);
}
.wb-lib-search:focus-within {
  border-color: var(--accent);
  background: var(--surface);
  box-shadow: 0 0 0 3px var(--accent-soft);
}
.wb-lib-search input {
  flex: 1 1 auto;
  width: 100%;
  min-width: 0;
  border: 0 !important;
  outline: none !important;
  border-radius: 0 !important;
  background: transparent !important;
  box-shadow: none !important;
  color: var(--ink);
  font-size: 12.5px;
  height: auto;
  min-height: 0;
  padding: 0 !important;
  margin: 0;
  user-select: text;
}
.wb-lib-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  min-height: 30px;
  padding: 0 10px;
  border-radius: 7px;
  border: 1px solid var(--line);
  background: var(--surface);
  color: var(--ink);
  font-size: 12px;
  font-weight: 500;
  white-space: nowrap;
  cursor: pointer;
  transition: background var(--t), border-color var(--t), color var(--t);
}
.wb-lib-header .wb-lib-btn {
  height: 30px;
  padding: 0 9px;
}
.wb-lib-header > .wb-lib-btn,
.wb-lib-header > .wb-sidebar-io-wrap > .wb-lib-btn {
  width: 30px;
  padding: 0;
}
.wb-lib-btn:hover {
  background: var(--muted);
}
.wb-lib-btn.primary {
  background: var(--accent, #2563eb);
  border-color: var(--accent, #2563eb);
  color: #fff;
}
.wb-lib-btn.danger {
  color: var(--danger);
}
.wb-lib-banner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 8px 20px;
  border-bottom: 1px solid var(--line);
  background: var(--muted);
  font-size: 12.5px;
}
.wb-lib-main {
  flex: 1 1 auto;
  min-height: 0;
  overflow-y: auto;
  padding: 20px;
  overscroll-behavior-y: contain;
}
.wb-lib-browser,
.wb-lib-sections,
.wb-lib-search-results {
  width: 100%;
  max-width: 1200px;
  min-width: 0;
  margin: 0 auto;
  display: flex;
  flex-direction: column;
  gap: 18px;
}
.wb-lib-breadcrumbs {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 4px;
}
.wb-lib-crumb {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 3px 8px;
  border-radius: 6px;
  border: 1px solid transparent;
  background: transparent;
  color: var(--secondary);
  font-size: 12px;
  font-weight: 500;
  white-space: nowrap;
  flex-shrink: 0;
  cursor: pointer;
}
.wb-lib-crumb:hover {
  background: var(--muted);
  color: var(--ink);
}
.wb-lib-crumb.current {
  color: var(--ink);
  font-weight: 600;
  background: var(--muted);
  border-color: var(--line);
}
.wb-lib-crumb-sep {
  color: var(--secondary);
  font-size: 12px;
}
.wb-lib-section {
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.wb-lib-section-title {
  margin: 0;
  font-size: 11.5px;
  font-weight: 700;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  color: var(--secondary);
}
.wb-lib-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(260px, 1fr));
  gap: 14px;
}
.wb-lib-card {
  display: flex;
  flex-direction: column;
  justify-content: space-between;
  gap: 10px;
  width: 100%;
  min-width: 0;
  padding: 13px 14px;
  border-radius: 11px;
  border: 1px solid var(--line);
  background: var(--surface);
  color: var(--ink);
  text-align: left;
  transition: border-color 120ms ease, background-color 120ms ease;
}
.wb-lib-card:hover {
  border-color: var(--accent, #2563eb);
}
.wb-lib-card-main {
  display: flex;
  flex-direction: column;
  gap: 6px;
  cursor: pointer;
  min-width: 0;
}
.wb-lib-card-head {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}
.wb-lib-card-head > svg {
  color: var(--accent);
  flex-shrink: 0;
}
.wb-lib-card-name {
  font-size: 13.5px;
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.wb-lib-card-meta {
  font-size: 11.5px;
  color: var(--secondary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.wb-lib-card-actions {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 4px;
  padding-top: 6px;
  border-top: 1px solid var(--line);
}
.wb-lib-card-actions .wb-tree-mini-btn {
  width: 28px;
  height: 28px;
  border-radius: 6px;
}
.wb-lib-empty {
  max-width: 420px;
  margin: 48px auto;
  padding: 28px 20px;
  border-radius: 14px;
  border: 1px dashed var(--line);
  background: var(--surface);
  text-align: center;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
  color: var(--secondary);
}
.wb-lib-empty h3 {
  margin: 0;
  font-size: 15px;
  color: var(--ink);
}
.wb-lib-empty p {
  margin: 0;
  font-size: 12.5px;
}
.wb-lib-empty-prompt {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 8px;
  border-radius: 8px;
  background: var(--muted);
  font-size: 11.5px;
}
.wb-lib-empty-prompt-btns {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.wb-lib-bin-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 13px;
  color: var(--secondary);
}
.wb-lib-header .wb-sidebar-io-wrap {
  position: relative;
  flex-shrink: 0;
}
.wb-lib-header .wb-sidebar-io-menu {
  top: calc(100% + 6px);
  left: auto;
  right: 0;
  width: 244px;
  max-width: calc(100vw - 20px);
}
.wb-lib-header .wb-lib-create-wrap {
  position: relative;
  display: flex;
  flex-shrink: 0;
}
.wb-lib-header .wb-lib-create-wrap > .wb-lib-btn {
  width: 100%;
  justify-content: center;
}
.wb-lib-header .wb-lib-create-menu {
  top: calc(100% + 6px);
  left: auto;
  right: 0;
  width: 208px;
  max-width: calc(100vw - 20px);
  z-index: 90;
}

/* Notebook Library responsive breakpoints: multi-column cards on wide landscape,
   2-col on portrait tablets, 1-col on phones, with stacked header rows. */
@media (max-width: 1099px) {
  .wb-lib-grid { grid-template-columns: repeat(auto-fill, minmax(230px, 1fr)); gap: 12px; }
  .wb-lib-main { padding: 16px; }
  .wb-lib-header { padding-inline: 16px; }
}
@media (max-width: 768px) {
  .wb-lib-header {
    padding: 8px 12px;
    row-gap: 8px;
  }
  .wb-lib-brand { order: 1; margin-right: auto; }
  .wb-lib-search-wrap { order: 2; }
  .wb-lib-header > .wb-lib-btn { order: 3; }
  .wb-lib-header > .wb-sidebar-io-wrap { order: 4; display: inline-flex; flex-shrink: 0; }
  .wb-lib-tabs { order: 5; flex: 0 0 100%; overflow-x: auto; scrollbar-width: none; }
  .wb-lib-tabs::-webkit-scrollbar { display: none; }
  .wb-lib-tabs .wb-lib-tab { flex: 1 1 0; justify-content: center; min-width: 0; height: 30px; white-space: nowrap; }
  .wb-lib-search { order: 5; flex: 0 0 100%; max-width: none; min-width: 0; height: 36px; margin-left: 0; }
  .wb-lib-search-wrap > .wb-lib-btn,
  .wb-lib-btn { min-height: 36px; }
  .wb-lib-search-wrap > .wb-lib-btn,
  .wb-lib-header > .wb-lib-btn,
  .wb-lib-header > .wb-sidebar-io-wrap > .wb-lib-btn { width: 36px; height: 36px; }
  .wb-lib-search-popover { position: fixed; top: auto; left: 12px; right: 12px; width: auto; max-width: none; margin-top: 6px; }
  .wb-lib-header .wb-sidebar-io-menu { right: 0; left: auto; max-width: calc(100vw - 24px); }
  .wb-lib-header > .wb-lib-header-actions {
    order: 6;
    flex: 0 0 100%;
    width: 100%;
    margin-left: 0;
  }
  .wb-lib-header .wb-lib-create-wrap {
    flex: 1 1 auto;
  }
  .wb-lib-header .wb-lib-create-wrap .wb-lib-btn {
    height: 36px;
    justify-content: center;
    font-size: 12px;
    min-width: 0;
  }
  .wb-lib-header .wb-lib-create-menu {
    left: 0;
    right: 0;
    width: auto;
    max-width: calc(100vw - 24px);
  }
  .wb-lib-header > .wb-lib-breadcrumbs,
  .wb-lib-header > .wb-lib-subbar-note {
    order: 7;
    flex: 0 0 100%;
    max-width: none;
  }
  .wb-lib-main { padding: 14px 14px 22px; }
  .wb-lib-card-actions { justify-content: flex-start; }
  .wb-lib-card-actions .wb-tree-mini-btn { width: 34px; height: 34px; border-radius: 7px; flex-shrink: 0; }
}
@media (max-width: 639px) {
  .wb-lib-grid { grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 10px; }
}
@media (max-width: 479px) {
  .wb-lib-grid { grid-template-columns: minmax(0, 1fr); }
}
@media (max-width: 400px) {
  .wb-lib-header .wb-lib-create-wrap .wb-lib-btn span { display: none; }
}
@media (hover: none) and (pointer: coarse) {
  .wb-lib-search input { font-size: 16px; }
}
.wb-pages-popover {
  position: absolute;
  top: calc(100% + 8px);
  left: 0;
  width: min(280px, calc(100vw - 24px));
  max-height: min(62dvh, calc(100dvh - 130px));
  border-radius: 12px;
  border: 1px solid var(--line);
  background: var(--surface);
  box-shadow: var(--shadow-lg);
  display: flex;
  flex-direction: column;
  overflow: hidden;
  z-index: 80;
}
.wb-pages-popover-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 9px 12px;
  border-bottom: 1px solid var(--line);
  font-size: 12.5px;
  font-weight: 600;
}
.wb-pages-popover-title {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.wb-pages-popover-add {
  display: flex;
  gap: 6px;
  padding: 8px 10px;
  border-bottom: 1px solid var(--line);
}
.wb-pages-popover-add .wb-lib-btn {
  flex: 1 1 0;
  justify-content: center;
  padding: 5px 8px;
  font-size: 11.5px;
}
.wb-pages-popover-list {
  flex: 1 1 auto;
  overflow-y: auto;
  padding: 6px;
  display: flex;
  flex-direction: column;
  gap: 3px;
}
.wb-pages-row {
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 4px 6px;
  border-radius: 7px;
}
.wb-pages-row.active {
  background: var(--muted);
  font-weight: 600;
}
.wb-pages-row-btn {
  flex: 1 1 auto;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 7px;
  border: 0;
  background: transparent;
  color: var(--ink);
  font-size: 12.5px;
  text-align: left;
  cursor: pointer;
  padding: 3px 4px;
}
.wb-pages-row-btn span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.wb-ctx-menu {
  position: absolute;
  width: max-content;
  min-width: 196px;
  max-width: calc(100vw - 16px);
  max-height: calc(100dvh - 16px);
  overflow-y: auto;
  overflow-x: hidden;
  padding: 4px;
  border-radius: 9px;
  border: 1px solid var(--line);
  background: var(--surface);
  box-shadow: var(--shadow-lg);
  display: flex;
  flex-direction: column;
  gap: 1px;
  z-index: 65;
  font-size: 11.5px;
  user-select: none;
}
.wb-ctx-menu .wb-menu-item {
  padding: 4px 8px;
  border-radius: 5px;
  font-size: 11.5px;
  line-height: 1.25;
  gap: 7px;
  white-space: nowrap;
  min-height: 26px;
}
.wb-ctx-menu .wb-menu-item > svg {
  flex-shrink: 0;
  width: 13px;
  height: 13px;
}
.wb-ctx-menu .wb-menu-item > span:first-of-type {
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  min-width: 0;
}
.wb-ctx-menu .wb-menu-kbd {
  flex-shrink: 0;
  white-space: nowrap;
  font-size: 10px;
  padding-left: 10px;
  opacity: 0.72;
}
.wb-ctx-menu .wb-menu-sep {
  margin: 3px 2px;
}
@media (max-width: 640px) {
  .wb-ctx-menu {
    min-width: 180px;
    max-width: calc(100vw - 16px);
    padding: 3px;
  }
  .wb-ctx-menu .wb-menu-item {
    padding: 4px 7px;
    font-size: 11px;
    gap: 6px;
    min-height: 24px;
  }
  .wb-ctx-menu .wb-menu-kbd {
    font-size: 9.5px;
    padding-left: 6px;
  }
}
.wb-ctx-menu .wb-menu-item:disabled,
.wb-ctx-menu .wb-menu-item.disabled {
  opacity: 0.42;
  cursor: default;
  pointer-events: none;
}
.wb-ctx-submenu-wrap {
  position: relative;
}
.wb-ctx-submenu {
  position: absolute;
  top: -5px;
  left: calc(100% + 4px);
  width: 176px;
  padding: 5px;
  border-radius: 10px;
  border: 1px solid var(--line);
  background: var(--surface);
  box-shadow: var(--shadow-lg);
  display: flex;
  flex-direction: column;
  gap: 1px;
  z-index: 70;
}
.wb-ctx-submenu.flip-left {
  left: auto;
  right: calc(100% + 4px);
}
.wb-ctx-toast {
  position: absolute;
  bottom: 64px;
  left: 50%;
  transform: translateX(-50%);
  padding: 7px 14px;
  border-radius: 999px;
  border: 1px solid var(--line);
  background: var(--surface);
  color: var(--ink);
  box-shadow: var(--shadow-lg);
  font-size: 12px;
  font-weight: 500;
  z-index: 75;
  pointer-events: none;
}
.wb-bg-swatches {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 4px 8px 6px;
}

/* Left floating Excalidraw properties panel */
.wb-props {
  position: absolute;
  top: 62px;
  left: 12px;
  z-index: 22;
  width: 228px;
  max-height: min(calc(100% - 126px), calc(100dvh - 150px));
  overflow-y: auto;
  overscroll-behavior: contain;
  scrollbar-width: thin;
  padding: 12px;
  border-radius: 12px;
  border: 1px solid var(--line);
  background: var(--surface);
  box-shadow: var(--shadow-md);
  contain: layout paint style;
  display: flex;
  flex-direction: column;
  gap: 11px;
  font-size: 11.5px;
  color: var(--ink);
}
.wb-prop-group {
  display: flex;
  flex-direction: column;
  gap: 5px;
}
.wb-width-slider-row {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-top: 6px;
}
.wb-width-slider-row .wb-range {
  flex: 1;
  min-width: 0;
}
input[type="number"].wb-brush-num {
  width: 40px;
  min-height: 0;
  height: 24px;
  padding: 0 4px;
  border-radius: 6px;
  border: 1px solid color-mix(in srgb, var(--line) 80%, transparent);
  background: color-mix(in srgb, var(--muted) 70%, transparent);
  color: var(--ink);
  box-shadow: none;
  font-family: inherit;
  font-size: 11px;
  font-weight: 500;
  font-variant-numeric: tabular-nums;
  letter-spacing: -0.01em;
  line-height: 1;
  text-align: center;
  flex-shrink: 0;
  -moz-appearance: textfield;
  appearance: textfield;
  transition: border-color var(--t), background-color var(--t), box-shadow var(--t);
}
input[type="number"].wb-brush-num:hover {
  border-color: var(--line-strong);
  background: var(--surface);
}
input[type="number"].wb-brush-num:focus,
input[type="number"].wb-brush-num:focus-visible {
  outline: none;
  border-color: var(--accent);
  background: var(--surface);
  box-shadow: 0 0 0 2px color-mix(in srgb, var(--accent) 20%, transparent);
}
input[type="number"].wb-brush-num::-webkit-inner-spin-button,
input[type="number"].wb-brush-num::-webkit-outer-spin-button {
  -webkit-appearance: none;
  margin: 0;
}
.wb-prop-label {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 11px;
  font-weight: 600;
  color: var(--secondary);
}
.wb-swatches {
  display: flex;
  align-items: center;
  flex-wrap: nowrap;
  gap: 5px;
}
.wb-swatch-sep {
  width: 1px;
  height: 20px;
  background: var(--line);
  margin: 0 3px;
  flex-shrink: 0;
}
.wb-swatch {
  width: 22px;
  height: 22px;
  border-radius: 6px;
  border: 1px solid color-mix(in srgb, var(--ink) 20%, transparent);
  cursor: pointer;
  padding: 0;
  flex-shrink: 0;
}
.wb-swatch.active {
  outline: 2px solid var(--accent);
  outline-offset: 1px;
}
.wb-swatch.transparent {
  background: repeating-conic-gradient(#d4d4d8 0% 25%, #ffffff 0% 50%) 50% / 8px 8px;
}
.wb-color-trigger {
  width: 26px;
  height: 26px;
  border-radius: 6px;
  border: 1px solid color-mix(in srgb, var(--ink) 24%, transparent);
  cursor: pointer;
  padding: 0;
  flex-shrink: 0;
  box-shadow: inset 0 0 0 1px rgba(255, 255, 255, 0.35);
}
.wb-color-trigger.open {
  outline: 2px solid var(--accent);
  outline-offset: 1px;
}
.wb-color-trigger.transparent {
  background: repeating-conic-gradient(#d4d4d8 0% 25%, #ffffff 0% 50%) 50% / 8px 8px;
}
.wb-color-popover {
  margin-top: 6px;
  padding: 10px;
  border-radius: 10px;
  border: 1px solid var(--line);
  background: var(--surface);
  box-shadow: var(--shadow-lg);
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.wb-color-pop-title {
  font-size: 10.5px;
  font-weight: 600;
  color: var(--secondary);
}
.wb-color-grid {
  display: grid;
  grid-template-columns: repeat(5, 1fr);
  gap: 5px;
}
.wb-shade-row {
  display: grid;
  grid-template-columns: repeat(5, 1fr);
  gap: 5px;
}
.wb-shade-btn {
  height: 24px;
  border-radius: 6px;
  border: 1px solid color-mix(in srgb, var(--ink) 18%, transparent);
  cursor: pointer;
  padding: 0;
  font-size: 9px;
  font-weight: 600;
  display: flex;
  align-items: flex-end;
  justify-content: flex-end;
  padding-right: 3px;
  padding-bottom: 1px;
  color: rgba(255, 255, 255, 0.85);
  text-shadow: 0 1px 2px rgba(0, 0, 0, 0.55);
}
.wb-shade-btn.active {
  outline: 2px solid var(--accent);
  outline-offset: 1px;
}
.wb-hex-row {
  display: flex;
  align-items: center;
  gap: 6px;
}
.wb-hex-input {
  flex: 1;
  min-width: 0;
  height: 26px;
  padding: 0 7px;
  border-radius: 6px;
  border: 1px solid var(--line);
  background: var(--muted);
  color: var(--ink);
  font-size: 11px;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
}
.wb-color-picker {
  width: 26px;
  height: 26px;
  padding: 0;
  border: 1px solid var(--line);
  border-radius: 6px;
  background: transparent;
  cursor: pointer;
  flex-shrink: 0;
}
.wb-seg {
  display: grid;
  gap: 4px;
}
.wb-seg-2 { grid-template-columns: repeat(2, minmax(0, 1fr)); }
.wb-seg-3 { grid-template-columns: repeat(3, minmax(0, 1fr)); }
.wb-seg-4 { grid-template-columns: repeat(4, minmax(0, 1fr)); }
.wb-seg-5 { grid-template-columns: repeat(5, minmax(0, 1fr)); }
.wb-seg-6 { grid-template-columns: repeat(6, minmax(0, 1fr)); }
.wb-seg-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  height: 26px;
  padding: 0 5px;
  border-radius: 6px;
  border: 1px solid transparent;
  background: var(--muted);
  color: var(--ink);
  font-size: 11px;
  font-weight: 500;
  white-space: nowrap;
  cursor: pointer;
  transition: background var(--t), color var(--t);
}
.wb-seg-btn svg {
  flex-shrink: 0;
}
.wb-seg-btn:hover {
  background: color-mix(in srgb, var(--accent-soft) 70%, var(--muted));
}
.wb-seg-btn.active {
  background: var(--accent);
  color: #ffffff;
}
.wb-seg-btn.danger {
  background: var(--danger-soft);
  color: var(--danger);
}
.wb-range {
  width: 100%;
  accent-color: var(--accent);
}
.wb-prop-divider {
  height: 1px;
  background: var(--line);
  margin: 2px 0;
}

/* Bottom-left zoom + undo/redo */
.wb-bottom-left {
  position: absolute;
  bottom: 12px;
  left: 12px;
  z-index: 22;
  display: flex;
  align-items: center;
  gap: 6px;
}
.wb-pill-group {
  display: flex;
  align-items: center;
  gap: 2px;
  padding: 3px;
  border-radius: 10px;
  border: 1px solid var(--line);
  background: var(--surface);
  box-shadow: var(--shadow-sm);
  contain: layout paint style;
}
.wb-ctrl-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 28px;
  height: 28px;
  padding: 0 6px;
  border-radius: 7px;
  border: 0;
  background: transparent;
  color: var(--ink);
  font-size: 11.5px;
  cursor: pointer;
  touch-action: manipulation;
}
.wb-ctrl-btn.active {
  background: var(--accent-soft);
  color: var(--accent);
}
.wb-ctrl-btn:hover:not(:disabled) {
  background: var(--muted);
}
.wb-ctrl-btn:disabled {
  opacity: 0.35;
  cursor: default;
}
.wb-zoom-val {
  min-width: 48px;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 11.5px;
  font-weight: 500;
}
.wb-zoom-menu {
  position: absolute;
  bottom: 56px;
  top: auto;
  left: 12px;
  right: auto;
  width: 212px;
  z-index: 75;
}
.wb-zoom-presets {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 4px;
  padding: 2px 4px 4px;
}
.wb-zoom-preset-btn {
  height: 28px;
  padding: 0 4px;
  border-radius: 7px;
  border: 1px solid var(--line);
  background: var(--bg);
  color: var(--ink);
  font-size: 11px;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-weight: 500;
  cursor: pointer;
  touch-action: manipulation;
  transition: background-color 110ms ease-out, border-color 110ms ease-out, color 110ms ease-out;
}
.wb-zoom-preset-btn:hover {
  background: var(--muted);
}
.wb-zoom-preset-btn.active {
  background: var(--accent);
  color: #ffffff;
  border-color: transparent;
}

/* Bottom-right status & Zen/View badges */
.wb-bottom-right {
  position: absolute;
  bottom: 12px;
  right: 12px;
  z-index: 22;
  display: flex;
  align-items: center;
  gap: 6px;
}
.wb-status-badge {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 30px;
  padding: 0 10px;
  border-radius: 999px;
  border: 1px solid var(--line);
  background: color-mix(in srgb, var(--surface) 94%, transparent);
  color: var(--secondary);
  font-size: 11.5px;
  font-weight: 500;
  box-shadow: var(--shadow-xs);
}

/* Sidebar Explorer Tabs, Undo Banner, Quick Notes, Recycle Bin, & I/O Menu */
.wb-sidebar-tabs {
  display: flex;
  gap: 3px;
  padding: 5px 8px;
  border-bottom: 1px solid var(--line);
}
.wb-qnote-item {
  display: flex;
  flex-direction: column;
  gap: 3px;
}
.wb-qnote-move-box {
  margin: 0 4px 4px 16px;
  padding: 5px;
  border-radius: 7px;
  border: 1px solid var(--line);
  background: var(--muted);
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.wb-qnote-move-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 1px 4px 3px;
  font-size: 10.5px;
  font-weight: 600;
  color: var(--secondary);
}
.wb-qnote-move-item {
  display: flex;
  align-items: center;
  gap: 6px;
  width: 100%;
  padding: 4px 6px;
  border: 0;
  border-radius: 5px;
  background: transparent;
  color: var(--ink);
  font-size: 11.5px;
  text-align: left;
  cursor: pointer;
}
.wb-qnote-move-item span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.wb-qnote-move-item:hover {
  background: var(--surface);
}
.wb-qnote-move-item.create {
  color: var(--accent);
  font-weight: 600;
}
.wb-sidebar-tab {
  flex: 1;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 4px;
  height: 27px;
  padding: 0 6px;
  border-radius: 7px;
  border: 1px solid transparent;
  background: transparent;
  color: var(--secondary);
  font-size: 11px;
  font-weight: 600;
  cursor: pointer;
}
.wb-sidebar-tab:hover {
  background: var(--surface-hover);
  color: var(--ink);
}
.wb-sidebar-tab.active {
  background: var(--accent-soft);
  color: var(--accent);
  border-color: color-mix(in srgb, var(--accent) 30%, transparent);
}
.wb-sidebar-io-wrap {
  position: static;
  overflow: visible;
}
.wb-sidebar-io-menu {
  top: calc(100% + 4px);
  left: 8px;
  right: 8px;
  width: auto;
  min-width: 0;
  max-width: calc(100vw - 16px);
  padding: 4px;
  z-index: 90;
  box-sizing: border-box;
}
.wb-sidebar-io-menu .wb-menu-section-label {
  padding: 4px 8px 2px;
}
.wb-sidebar-io-menu .wb-menu-item {
  padding: 6px 8px;
  gap: 7px;
  font-size: 12px;
}
.wb-undo-banner {
  display: flex;
  align-items: center;
  gap: 6px;
  margin: 6px 8px 0;
  padding: 6px 8px;
  border-radius: 8px;
  border: 1px solid color-mix(in srgb, var(--accent) 35%, transparent);
  background: var(--accent-soft);
  color: var(--ink);
  font-size: 11px;
}
.wb-undo-banner-text {
  flex: 1 1 auto;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.wb-undo-banner-btn {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 22px;
  padding: 0 8px;
  border-radius: 6px;
  border: 1px solid var(--accent);
  background: var(--accent);
  color: #ffffff;
  font-size: 11px;
  font-weight: 600;
  cursor: pointer;
  flex-shrink: 0;
}
.wb-sidebar-status {
  margin: 6px 8px 0;
  padding: 5px 8px;
  border-radius: 7px;
  background: var(--muted);
  color: var(--ink);
  font-size: 11px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.wb-tree-icon {
  display: inline-flex;
  flex-shrink: 0;
  opacity: 0.8;
}
.wb-tree-rename-wrap {
  display: flex;
  align-items: center;
  gap: 3px;
  flex: 1 1 auto;
  min-width: 0;
}
.wb-sidebar-cta {
  margin-top: 8px;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 28px;
  padding: 0 11px;
  border-radius: 7px;
  border: 1px solid var(--accent);
  background: var(--accent-soft);
  color: var(--accent);
  font-size: 11.5px;
  font-weight: 600;
  cursor: pointer;
}
.wb-sidebar-cta:hover {
  background: var(--accent);
  color: #ffffff;
}
.wb-section-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 2px 4px 6px;
  font-size: 11px;
  font-weight: 600;
  color: var(--secondary);
}
.wb-section-btn {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 22px;
  padding: 0 7px;
  border-radius: 6px;
  border: 1px solid var(--line);
  background: var(--surface);
  color: var(--ink);
  font-size: 11px;
  font-weight: 500;
  cursor: pointer;
}
.wb-section-btn:hover {
  background: var(--muted);
}
.wb-section-btn.danger {
  color: var(--danger, #dc2626);
}
.wb-notes-panel,
.wb-bin-panel {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.wb-qnote-card {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 7px;
  border-radius: 8px;
  border: 1px solid var(--line);
  background: var(--surface);
}
.wb-qnote-card.pinned {
  border-color: color-mix(in srgb, var(--accent) 45%, transparent);
  background: color-mix(in srgb, var(--accent-soft) 40%, var(--surface));
}
.wb-qnote-head {
  display: flex;
  align-items: center;
  gap: 3px;
}
.wb-qnote-title {
  flex: 1 1 auto;
  min-width: 0;
  border: none;
  background: transparent;
  color: var(--ink);
  font-size: 12px;
  font-weight: 600;
  outline: none;
}
.wb-qnote-body {
  width: 100%;
  resize: vertical;
  border: 1px solid transparent;
  border-radius: 6px;
  background: transparent;
  color: var(--ink);
  font-size: 11.5px;
  line-height: 1.45;
  padding: 3px 4px;
  outline: none;
}
.wb-qnote-body:focus {
  border-color: var(--line);
  background: var(--muted);
}
.wb-bin-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  padding: 6px 8px;
  border-radius: 7px;
  border: 1px solid var(--line);
  background: var(--surface);
}
.wb-bin-info {
  display: flex;
  flex-direction: column;
  min-width: 0;
  flex: 1 1 auto;
}
.wb-bin-name {
  font-size: 12px;
  font-weight: 500;
  color: var(--ink);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.wb-bin-origin {
  font-size: 10.5px;
  color: var(--secondary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.wb-bin-actions {
  display: flex;
  align-items: center;
  gap: 3px;
  flex-shrink: 0;
}
.wb-sidebar-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  padding: 8px 10px;
  border-top: 1px solid var(--line);
  font-size: 11px;
  color: var(--secondary);
  flex-shrink: 0;
}
.wb-foot-btn {
  padding: 2px 6px;
  font-size: 11px;
  height: auto;
  display: inline-flex;
  align-items: center;
  gap: 4px;
}

/* More tools dropdown wrapper */
.wb-more-wrap {
  position: relative;
  z-index: 40;
}
.wb-more-menu {
  position: absolute;
  top: 58px;
  bottom: auto;
  left: 50%;
  right: auto;
  transform: translateX(88px);
  width: 224px;
  z-index: 75;
}

/* Scroll back to content pill */
.wb-scroll-back-pill {
  position: absolute;
  left: 50%;
  bottom: 20px;
  transform: translateX(-50%);
  z-index: 25;
  white-space: nowrap;
  max-width: calc(100% - 24px);
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 7px 14px;
  border-radius: 999px;
  border: 1px solid var(--line);
  background: color-mix(in srgb, var(--surface) 96%, transparent);
  color: var(--ink);
  font-size: 12.5px;
  font-weight: 500;
  box-shadow: var(--shadow-sm);
  cursor: pointer;
  pointer-events: auto;
  transition: background var(--t), transform var(--t), box-shadow var(--t);
}
.wb-scroll-back-pill:hover {
  background: var(--muted);
  box-shadow: var(--shadow-md, var(--shadow-sm));
}

/* Two-mode Eraser floating sub-bar */
.wb-eraser-bar {
  position: absolute;
  top: 58px;
  left: 50%;
  transform: translateX(-50%);
  z-index: 25;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 5px 8px;
  border-radius: 10px;
  border: 1px solid var(--line);
  background: var(--surface);
  box-shadow: var(--shadow-sm);
  contain: layout paint style;
}
.wb-eraser-btn {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 26px;
  padding: 0 9px;
  border-radius: 7px;
  border: 1px solid transparent;
  background: transparent;
  color: var(--secondary);
  font-size: 11.5px;
  font-weight: 600;
  cursor: pointer;
}
.wb-eraser-btn:hover {
  background: var(--surface-hover);
  color: var(--ink);
}
.wb-eraser-btn.active {
  background: var(--accent-soft);
  color: var(--accent);
  border-color: color-mix(in srgb, var(--accent) 32%, transparent);
}
.wb-eraser-size {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding-left: 6px;
  border-left: 1px solid var(--line);
  font-size: 11px;
  color: var(--secondary);
}
.wb-eraser-size input[type="range"] {
  width: 72px;
}

/* Drag-and-drop overlay */
.wb-drop-overlay {
  position: absolute;
  inset: 12px;
  z-index: 40;
  border-radius: 14px;
  border: 2px dashed var(--accent);
  background: color-mix(in srgb, var(--accent) 10%, var(--surface) 82%);
  backdrop-filter: blur(4px);
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 6px;
  color: var(--ink);
  font-size: 14px;
  font-weight: 600;
  pointer-events: none;
}
.wb-drop-overlay span {
  font-size: 12px;
  font-weight: 400;
  color: var(--secondary);
}

/* Interactive Minimap */
.wb-minimap-wrap {
  display: flex;
  flex-direction: column;
  border-radius: 10px;
  border: 1px solid var(--line);
  background: color-mix(in srgb, var(--surface) 95%, transparent);
  box-shadow: var(--shadow-sm);
  overflow: hidden;
}
.wb-minimap-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 4px 8px;
  border-bottom: 1px solid var(--line);
  font-size: 10.5px;
  font-weight: 600;
  color: var(--secondary);
}
.wb-minimap-canvas {
  display: block;
  width: 176px;
  height: 112px;
  cursor: pointer;
}

/* ==========================================================================
   Whiteboard Portrait & Tablet/Mobile Responsive Layout Revamp
   ========================================================================== */

/* Narrow desktop windows (landscape <= 960px): slide-over sidebar + compact top toolbar */
@media (max-width: 960px) and (orientation: landscape) {
  .wb-sidebar {
    position: fixed;
    top: 0;
    left: 0;
    bottom: 0;
    width: min(290px, calc(100% - 40px));
    max-width: 86vw;
    z-index: 90;
    overflow-y: auto;
    scrollbar-width: thin;
    box-shadow: var(--shadow-lg);
  }
  .wb-topbar {
    top: 8px;
    left: 8px;
    right: 8px;
    max-width: calc(100% - 16px);
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
  }
  .wb-dock {
    order: 3;
    flex: 0 1 auto;
    width: fit-content;
    max-width: 100%;
    margin: 0 auto;
    overflow-x: auto;
    -webkit-overflow-scrolling: touch;
    scrollbar-width: none;
    justify-content: safe center;
    padding: 4px 6px;
  }
  .wb-dock-kbd {
    display: none;
  }
  .wb-pill-btn {
    padding: 0 8px;
    min-width: 34px;
    justify-content: center;
  }
}

/* ==========================================================================
   Unified Portrait Mode Layout (ALL portrait dimensions: 320px phones to
   1180px portrait tablets, plus narrow <= 768px windows)
   - Top row: [Sidebar]  [Sheet · Zoom · Undo/Redo · Minimap]  [Inspector]
   - Center: 100% uncluttered writing canvas
   - Bottom: Single centered fit-content floating tool dock (never stretched)
   ========================================================================== */
@media (orientation: portrait), (max-width: 768px) {
  .wb-sidebar {
    position: fixed;
    top: 0;
    left: 0;
    bottom: 0;
    width: min(320px, calc(100vw - 56px));
    max-width: 86vw;
    z-index: 90;
    padding-top: env(safe-area-inset-top, 0px);
    overflow-y: auto;
    scrollbar-width: thin;
    box-shadow: var(--shadow-lg);
  }
  .wb-topbar {
    position: absolute;
    inset: 8px 8px max(8px, env(safe-area-inset-bottom)) 8px;
    max-width: calc(100% - 16px);
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    grid-template-rows: 42px 1fr auto;
    align-items: center;
    gap: 8px;
    pointer-events: none;
    contain: none;
    z-index: 40;
  }
  .wb-top-left {
    grid-column: 1;
    grid-row: 1;
    justify-self: start;
    align-self: center;
    min-width: 0;
    gap: 4px;
    z-index: 42;
    pointer-events: auto;
  }
  .wb-top-right {
    grid-column: 3;
    grid-row: 1;
    justify-self: end;
    align-self: center;
    flex-shrink: 0;
    gap: 4px;
    z-index: 45;
  }
  .wb-menu {
    z-index: 95;
  }
  .wb-dock-kbd {
    display: none;
  }
  .wb-pill-btn,
  .wb-menu-icon-btn {
    height: 38px;
    min-height: 38px;
    min-width: 38px;
    padding: 0 10px;
    justify-content: center;
    border-radius: 11px;
    flex-shrink: 0;
  }
  .wb-top-icon-btn {
    width: 38px;
    padding: 0;
  }
  /* Single centered auto-fit bottom tool dock (wraps tightly around tools, scrolls cleanly on phones) */
  .wb-dock {
    grid-column: 1 / -1;
    grid-row: 3;
    align-self: end;
    justify-self: center;
    order: initial;
    flex: initial;
    width: fit-content;
    max-width: 100%;
    overflow-x: auto;
    -webkit-overflow-scrolling: touch;
    scrollbar-width: none;
    justify-content: safe center;
    gap: 3px;
    padding: 5px 7px;
    border-radius: 16px;
    box-shadow: var(--shadow-lg);
    z-index: 40;
  }
  .wb-dock-btn {
    width: 38px;
    height: 38px;
    border-radius: 10px;
    flex-shrink: 0;
  }
  /* Row 1 Primary Header center strip: Undo, Redo, Zoom, Sheet, Minimap — zero overlap with left/right buttons */
  .wb-bottom-left {
    top: 8px;
    bottom: auto;
    left: 94px;
    right: 54px;
    height: 42px;
    max-width: none;
    display: flex;
    align-items: center;
    justify-content: safe center;
    gap: 6px;
    overflow-x: auto;
    overflow-y: hidden;
    -webkit-overflow-scrolling: touch;
    scrollbar-width: none;
    z-index: 41;
    pointer-events: auto;
  }
  .wb-bottom-left::-webkit-scrollbar {
    display: none;
  }
  /* Ensure every chrome control stays tappable under the pointer-events:none topbar overlay */
  .wb-pill-group,
  .wb-pill-btn,
  .wb-ctrl-btn,
  .wb-menu-icon-btn {
    pointer-events: auto;
    touch-action: manipulation;
  }
  /* Stage-level Zoom popover opens cleanly below Row 1 without clipping or overlap */
  .wb-zoom-menu {
    position: absolute;
    top: 56px;
    bottom: auto;
    left: 50%;
    right: auto;
    transform: translateX(-50%);
    z-index: 95;
  }
  .wb-pill-group {
    padding: 2px;
    border-radius: 11px;
    height: 38px;
    align-items: center;
    flex-shrink: 0;
    gap: 2px;
  }
  .wb-ctrl-btn {
    min-width: 34px;
    height: 34px;
    padding: 0 7px;
    font-size: 12px;
    border-radius: 9px;
    flex-shrink: 0;
  }
  .wb-zoom-val {
    min-width: 44px;
    font-size: 12px;
    flex-shrink: 0;
  }
  /* Minimap & mode banners float cleanly above the bottom tool bars */
  .wb-bottom-right {
    bottom: calc(122px + env(safe-area-inset-bottom, 0px));
    right: 10px;
    gap: 6px;
  }
  .wb-eraser-bar {
    top: auto;
    bottom: calc(64px + env(safe-area-inset-bottom, 0px));
    left: 50%;
    transform: translateX(-50%);
    width: fit-content;
    max-width: calc(100vw - 16px);
    overflow-x: auto;
    scrollbar-width: none;
    white-space: nowrap;
    padding: 5px 8px;
    gap: 6px;
    z-index: 36;
  }
  .wb-tool-toast,
  .wb-tool-toast.has-subbar {
    top: auto;
    bottom: calc(118px + env(safe-area-inset-bottom, 0px));
    z-index: 55;
  }
  .wb-pdf-float-bar {
    max-width: calc(100% - 20px);
    overflow-x: auto;
    scrollbar-width: none;
  }
  .wb-scroll-back-pill {
    bottom: calc(122px + env(safe-area-inset-bottom, 0px));
    padding: 6px 12px;
    font-size: 11.5px;
  }
  .wb-ctx-toast {
    bottom: calc(122px + env(safe-area-inset-bottom, 0px));
    max-width: calc(100% - 24px);
    text-align: center;
  }
  .wb-menu,
  .wb-more-menu {
    max-width: calc(100vw - 24px);
    max-height: min(60dvh, calc(100dvh - 140px));
  }
  /* Open stage-level More-tools menu upward above the bottom dock without clipping */
  .wb-more-menu {
    position: absolute;
    top: auto;
    bottom: calc(64px + env(safe-area-inset-bottom, 0px));
    right: 12px;
    left: auto;
    transform: none;
    z-index: 75;
  }
  .wb-minimap-canvas {
    width: 140px;
    height: 88px;
  }
}

/* Tablets & Phones ONLY (touch devices + portrait tablets/phones + phone landscape; never PC/laptop):
   Modern GoodNotes/Freeform-style floating capsule toolbar for stroke/style properties */
@media (hover: none) and (pointer: coarse), (orientation: portrait) and (max-width: 1180px), (max-width: 960px) {
  .wb-props {
    position: absolute;
    top: auto;
    bottom: calc(64px + env(safe-area-inset-bottom, 0px));
    left: 0;
    right: 0;
    transform: none;
    width: fit-content;
    max-width: calc(100vw - 16px);
    min-height: 42px;
    height: auto;
    max-height: none;
    margin: 0 auto;
    padding: 5px 12px;
    border-radius: 14px;
    z-index: 35;
    border: 1px solid color-mix(in srgb, var(--line) 85%, transparent);
    background: color-mix(in srgb, var(--surface) 97%, transparent);
    contain: none;
    box-shadow: 0 8px 24px rgba(15, 23, 42, 0.12), 0 1px 3px rgba(15, 23, 42, 0.06);
    display: flex;
    flex-direction: row;
    align-items: center;
    flex-wrap: nowrap;
    overflow-x: auto;
    overflow-y: hidden;
    -webkit-overflow-scrolling: touch;
    touch-action: pan-x;
    overscroll-behavior-x: contain;
    scroll-snap-type: none;
    user-select: none;
    -webkit-user-select: none;
    scrollbar-width: none;
    gap: 8px;
  }
  .wb-props button {
    touch-action: pan-x;
  }
  .wb-props input[type="range"] {
    touch-action: none;
  }
  .wb-props::-webkit-scrollbar {
    display: none;
  }
  .wb-props .wb-prop-group {
    display: flex;
    flex-direction: row;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
    padding-right: 10px;
    border-right: 1px solid color-mix(in srgb, var(--line) 80%, transparent);
  }
  .wb-props .wb-prop-group:last-child {
    border-right: none;
    padding-right: 0;
  }
  .wb-props .wb-prop-label {
    font-size: 10.5px;
    font-weight: 600;
    letter-spacing: 0.02em;
    color: var(--secondary);
    margin-bottom: 0;
    white-space: nowrap;
    gap: 4px;
    flex-shrink: 0;
  }
  .wb-props .wb-prop-label span + span {
    color: var(--accent);
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .wb-props .wb-swatches {
    display: flex;
    flex-wrap: nowrap;
    align-items: center;
    gap: 7px;
    flex-shrink: 0;
  }
  .wb-props .wb-swatch,
  .wb-props .wb-color-trigger {
    width: 22px;
    height: 22px;
    min-width: 22px;
    min-height: 22px;
    border-radius: 999px;
    flex-shrink: 0;
    touch-action: manipulation;
    transition: transform 120ms ease, box-shadow 120ms ease;
  }
  .wb-props .wb-swatches > .wb-swatch.active,
  .wb-props .wb-swatches > .wb-color-trigger.open {
    outline: none;
    box-shadow: 0 0 0 2px var(--surface), 0 0 0 3.5px var(--accent);
    transform: scale(1.06);
  }
  .wb-props .wb-swatch-sep {
    height: 16px;
    margin: 0 1px;
    flex-shrink: 0;
  }
  .wb-props .wb-seg {
    display: flex;
    flex-wrap: nowrap;
    flex-shrink: 0;
    width: auto;
    gap: 2px;
    padding: 2px;
    border-radius: 999px;
    background: var(--muted);
  }
  .wb-props .wb-seg-btn {
    height: 28px;
    min-height: 28px;
    min-width: 28px;
    padding: 0 7px;
    border-radius: 999px;
    font-size: 11px;
    flex-shrink: 0;
    touch-action: manipulation;
  }
  .wb-props .wb-seg-btn:has(span) {
    padding: 0 10px;
  }
  .wb-props .wb-width-slider-row {
    margin-top: 0;
    gap: 6px;
    flex-shrink: 0;
  }
  .wb-props input[type="range"] {
    -webkit-appearance: none;
    appearance: none;
    width: 72px;
    height: 16px;
    background: transparent;
    flex-shrink: 0;
  }
  .wb-props input[type="range"]::-webkit-slider-runnable-track {
    height: 4px;
    border-radius: 999px;
    background: var(--line-strong);
  }
  .wb-props input[type="range"]::-webkit-slider-thumb {
    -webkit-appearance: none;
    width: 16px;
    height: 16px;
    margin-top: -6px;
    border-radius: 999px;
    background: var(--accent);
    border: 2.5px solid var(--surface);
    box-shadow: 0 1px 3px rgba(15, 23, 42, 0.3);
  }
  .wb-props input[type="range"]::-moz-range-track {
    height: 4px;
    border-radius: 999px;
    background: var(--line-strong);
  }
  .wb-props input[type="range"]::-moz-range-thumb {
    width: 11px;
    height: 11px;
    border-radius: 999px;
    background: var(--accent);
    border: 2.5px solid var(--surface);
    box-shadow: 0 1px 3px rgba(15, 23, 42, 0.3);
  }
  .wb-props input[type="number"].wb-brush-num {
    width: 38px;
    min-height: 0;
    height: 24px;
    border-radius: 6px;
    font-size: 11px;
    font-weight: 500;
    font-variant-numeric: tabular-nums;
    text-align: center;
    padding: 0 4px;
    box-shadow: none;
    flex-shrink: 0;
  }
  /* Eraser mode bar: matching floating capsule with roomy touch targets */
  .wb-eraser-bar {
    padding: 6px 10px;
    border-radius: 16px;
    border: 1px solid color-mix(in srgb, var(--line) 85%, transparent);
    background: color-mix(in srgb, var(--surface) 94%, transparent);
    backdrop-filter: blur(12px);
    -webkit-backdrop-filter: blur(12px);
    box-shadow: 0 8px 24px rgba(15, 23, 42, 0.12), 0 1px 3px rgba(15, 23, 42, 0.06);
    gap: 8px;
  }
  .wb-eraser-btn {
    height: 34px;
    min-height: 34px;
    min-width: 34px;
    padding: 0 14px;
    border-radius: 999px;
    font-size: 12px;
    gap: 6px;
    touch-action: manipulation;
  }
  .wb-eraser-btn.active {
    background: var(--accent);
    color: #ffffff;
    border-color: transparent;
    box-shadow: var(--shadow-xs);
  }
  .wb-eraser-size {
    height: 34px;
    font-size: 11.5px;
    gap: 8px;
  }
  .wb-eraser-size input[type="range"] {
    width: 90px;
    height: 28px;
  }
  /* Stage-level floating color popover on touch layouts: escapes the strip's
     overflow/rounding (contain & backdrop-filter reset above) and floats cleanly
     above the bottom bar, centered, never clipped */
  .wb-color-popover {
    position: fixed;
    bottom: calc(114px + env(safe-area-inset-bottom, 0px));
    top: auto;
    left: 0;
    right: 0;
    margin: 0 auto;
    width: min(268px, calc(100vw - 24px));
    max-width: calc(100vw - 24px);
    max-height: min(52dvh, calc(100dvh - 210px));
    overflow-y: auto;
    scrollbar-width: thin;
    border-radius: 14px;
    z-index: 60;
    box-shadow: var(--shadow-lg);
  }
  .wb-color-popover .wb-swatch {
    width: 26px;
    height: 26px;
    border-radius: 999px;
    justify-self: center;
  }
  .wb-color-popover .wb-swatch.active {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
    box-shadow: none;
    transform: none;
  }
  .wb-color-popover .wb-shade-btn {
    height: 26px;
    border-radius: 7px;
  }
  .wb-color-popover .wb-hex-input {
    font-size: 16px;
    height: 32px;
  }
  .wb-color-popover .wb-color-picker {
    width: 30px;
    height: 30px;
  }
}

/* Tablet Landscape (coarse-pointer landscape tablets with top .wb-dock, width >= 769px):
   Keep .wb-props, .wb-eraser-bar, and .wb-color-popover directly below the top tool dock */
@media (orientation: landscape) and (min-width: 769px) and (hover: none) and (pointer: coarse),
       (orientation: landscape) and (min-width: 769px) and (max-width: 960px) {
  .wb-props {
    top: calc(58px + env(safe-area-inset-top, 0px));
    bottom: auto;
  }
  .wb-eraser-bar {
    top: calc(58px + env(safe-area-inset-top, 0px));
    bottom: auto;
  }
  .wb-color-popover {
    top: calc(112px + env(safe-area-inset-top, 0px));
    bottom: auto;
  }
  .wb-tool-toast,
  .wb-tool-toast.has-subbar {
    top: calc(110px + env(safe-area-inset-top, 0px));
    bottom: auto;
  }
}

/* Compact Phones (<= 560px) */
@media (max-width: 560px) {
  /* Pen & Stylus drill-down on phones only (tablets keep the side flyout):
     swaps in place of the parent menu so toggles never clip off-screen */
  .wb-menu-wrap.flyout-open > .wb-menu {
    display: none;
  }
  .wb-menu-flyout,
  .wb-menu-flyout.wb-menu-flyout-export {
    position: absolute;
    top: calc(100% + 6px);
    right: 0;
    left: auto;
    width: min(300px, calc(100vw - 24px));
    max-width: calc(100vw - 24px);
    max-height: min(60dvh, calc(100dvh - 140px));
    overflow-y: auto;
    scrollbar-width: thin;
    z-index: 97;
  }
  .wb-menu-flyout-back {
    display: inline-flex;
  }
  .wb-status-badge {
    display: none;
  }
  .wb-topbar {
    inset: 8px 8px max(8px, env(safe-area-inset-bottom)) 8px;
    max-width: calc(100% - 16px);
  }
  .wb-pill-btn,
  .wb-menu-icon-btn {
    height: 36px;
    min-height: 36px;
    min-width: 36px;
    padding: 0 8px;
    border-radius: 10px;
  }
  .wb-top-icon-btn {
    width: 36px;
    padding: 0;
  }
  .wb-bottom-left {
    top: 8px;
    left: 50%;
    right: auto;
    transform: translateX(-50%);
    height: 40px;
    justify-content: center;
    gap: 4px;
  }
  .wb-pill-group {
    height: 36px;
    border-radius: 10px;
  }
  .wb-ctrl-btn {
    min-width: 32px;
    height: 32px;
    padding: 0 6px;
    font-size: 11.5px;
  }
  .wb-zoom-val {
    min-width: 40px;
    font-size: 11.5px;
  }
  .wb-dock {
    gap: 2px;
    padding: 4px 6px;
    border-radius: 14px;
  }
  .wb-dock-btn {
    width: 34px;
    height: 34px;
    border-radius: 9px;
  }
  .wb-dock-sep {
    height: 18px;
    margin: 0 2px;
  }
  .wb-bottom-right {
    bottom: 58px;
    right: 8px;
  }
  .wb-zoom-menu {
    top: 46px;
  }
  .wb-more-menu {
    bottom: calc(58px + env(safe-area-inset-bottom, 0px));
    right: 8px;
  }
  .wb-props {
    max-width: calc(100vw - 16px);
    padding: 4px 10px;
    gap: 6px;
    border-radius: 12px;
  }
  /* De-congest phone strip: hide descriptive labels, keep the crisp value chip */
  .wb-props .wb-prop-label:not(:has(> span)) {
    display: none;
  }
  .wb-props .wb-prop-label > span:first-child {
    display: none;
  }
  .wb-props .wb-prop-label span + span {
    background: var(--muted);
    padding: 2px 7px;
    border-radius: 6px;
    font-size: 11px;
  }
  .wb-props .wb-prop-group {
    gap: 5px;
    padding-right: 7px;
  }
  .wb-props .wb-swatch,
  .wb-props .wb-color-trigger {
    width: 20px;
    height: 20px;
    min-width: 20px;
    min-height: 20px;
  }
  .wb-props .wb-seg-btn {
    height: 26px;
    min-height: 26px;
    min-width: 26px;
    padding: 0 6px;
  }
  .wb-props input[type="range"] {
    width: 64px;
  }
  .wb-props input[type="number"].wb-brush-num {
    width: 34px;
    min-height: 0;
    height: 22px;
    border-radius: 5px;
    font-size: 10.5px;
    padding: 0 3px;
  }
  .wb-sidebar {
    width: min(280px, calc(100% - 28px));
  }
}

/* Ultra-Compact Small Phones (<= 390px) */
@media (max-width: 390px) {
  .wb-dock-btn {
    width: 31px;
    height: 31px;
  }
  .wb-ctrl-btn {
    min-width: 24px;
    height: 25px;
    padding: 0 4px;
    font-size: 10.5px;
  }
  .wb-zoom-val {
    min-width: 33px;
    font-size: 10.5px;
  }
}

/* ==========================================================================
   Phone Portrait & Phone Landscape: Excalidraw-Parity Two-Tier Contextual Dock
   Hidden on desktop and tablets (tablets get a separate dedicated layout).
   ========================================================================== */
.wb-phone-dock-stack,
.wb-phone-only-item,
.wb-tablet-rail-only {
  display: none;
}

/* Shared contextual button & popover styling for phone dock and portrait tablet rail */
.wb-phone-sub-btn {
  width: 32px;
  height: 32px;
  min-width: 32px;
  min-height: 32px;
  border-radius: 8px;
  border: 1px solid color-mix(in srgb, var(--line) 80%, transparent);
  background: color-mix(in srgb, var(--surface) 96%, transparent);
  color: var(--ink);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  cursor: pointer;
  box-shadow: 0 1px 3px rgba(15, 23, 42, 0.06);
  transition: background 120ms ease, border-color 120ms ease, color 120ms ease;
}
.wb-phone-sub-btn.active {
  background: color-mix(in srgb, var(--accent) 16%, var(--surface));
  border-color: color-mix(in srgb, var(--accent) 45%, transparent);
  color: var(--accent);
}
.wb-phone-sub-btn:disabled {
  opacity: 0.35;
  pointer-events: none;
}
.wb-phone-swatch {
  width: 18px;
  height: 18px;
  border-radius: 5px;
  border: 1px solid color-mix(in srgb, var(--ink) 22%, transparent);
  display: block;
}
.wb-phone-swatch.transparent {
  background-image:
    linear-gradient(45deg, #cbd5e1 25%, transparent 25%),
    linear-gradient(-45deg, #cbd5e1 25%, transparent 25%),
    linear-gradient(45deg, transparent 75%, #cbd5e1 75%),
    linear-gradient(-45deg, transparent 75%, #cbd5e1 75%);
  background-size: 8px 8px;
  background-position: 0 0, 0 4px, 4px -4px, -4px 0;
}
.wb-phone-txt-ic {
  font-size: 13px;
  font-weight: 600;
  line-height: 1;
}
.wb-phone-txt-ic.sm sub {
  font-size: 9px;
}
.wb-phone-chip {
  height: 30px;
  padding: 0 10px;
  border-radius: 8px;
  border: 1px solid color-mix(in srgb, var(--line) 85%, transparent);
  background: color-mix(in srgb, var(--surface) 96%, transparent);
  color: var(--ink);
  font-size: 12px;
  font-weight: 500;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  cursor: pointer;
}
.wb-phone-chip.active {
  background: color-mix(in srgb, var(--accent) 16%, var(--surface));
  border-color: color-mix(in srgb, var(--accent) 45%, transparent);
  color: var(--accent);
}
.wb-phone-mini-range {
  width: 72px;
  accent-color: var(--accent);
}
.wb-phone-popover {
  position: absolute;
  left: 0;
  bottom: calc(100% + 3px);
  width: min(232px, calc(100vw - 24px));
  max-height: min(52dvh, calc(100dvh - 140px));
  overflow-y: auto;
  padding: 12px;
  border-radius: 12px;
  border: 1px solid color-mix(in srgb, var(--line) 85%, transparent);
  background: var(--surface);
  box-shadow: 0 10px 28px rgba(15, 23, 42, 0.14), 0 2px 6px rgba(15, 23, 42, 0.06);
  display: flex;
  flex-direction: column;
  gap: 10px;
  z-index: 70;
  animation: wb-pop-in 120ms ease-out;
}
.wb-phone-pop-sec {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.wb-phone-pop-label {
  font-size: 11px;
  font-weight: 500;
  color: var(--ink-muted, #64748b);
  line-height: 1.2;
}
.wb-phone-opt-row {
  display: flex;
  align-items: center;
  gap: 6px;
}
.wb-phone-opt-row.wrap {
  flex-wrap: wrap;
}
.wb-phone-opt-btn {
  width: 34px;
  height: 32px;
  min-width: 34px;
  border-radius: 8px;
  border: 1px solid color-mix(in srgb, var(--line) 75%, transparent);
  background: color-mix(in srgb, var(--muted) 75%, transparent);
  color: var(--ink);
  font-size: 12px;
  font-weight: 500;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  cursor: pointer;
}
.wb-phone-opt-btn.wide {
  width: auto;
  flex: 1;
  padding: 0 8px;
}
.wb-phone-opt-btn.active {
  background: color-mix(in srgb, var(--accent) 18%, var(--surface));
  border-color: color-mix(in srgb, var(--accent) 50%, transparent);
  color: var(--accent);
}
.wb-phone-opt-btn.danger {
  color: #ef4444;
}
.wb-phone-align-grid {
  display: grid;
  grid-template-columns: repeat(3, 34px);
  gap: 6px;
}
.wb-phone-range {
  width: 100%;
  accent-color: var(--accent);
}
.wb-phone-range-ends {
  display: flex;
  justify-content: space-between;
  font-size: 10.5px;
  color: var(--ink-muted, #64748b);
  margin-top: -2px;
}

/* Portrait Tablets (561px–1180px):
   Placed after .wb-phone-dock-stack { display: none; } so it cleanly overrides
   the default hidden rule and shows the Excalidraw-style vertical contextual
   properties rail directly below the top-left back/page controls. */
@media (orientation: portrait) and (min-width: 561px) and (max-width: 1180px) {
  .wb-dock {
    grid-column: 1 / -1;
    grid-row: 1;
    align-self: center;
    justify-self: center;
    max-width: calc(100vw - 160px);
  }
  .wb-bottom-left {
    top: auto;
    bottom: calc(12px + env(safe-area-inset-bottom, 0px));
    left: 12px;
    right: auto;
    transform: none;
    height: auto;
    max-width: calc(100vw - 240px);
    justify-content: flex-start;
  }
  .wb-zoom-menu {
    top: auto;
    bottom: calc(60px + env(safe-area-inset-bottom, 0px));
    left: 12px;
    right: auto;
    transform: none;
  }
  .wb-more-menu {
    top: 58px;
    bottom: auto;
    right: 64px;
    left: auto;
    transform: none;
    animation: wb-pop-in 130ms cubic-bezier(0.16, 1, 0.3, 1) both;
  }
  .wb-bottom-right {
    bottom: calc(12px + env(safe-area-inset-bottom, 0px));
    right: 12px;
  }
  .wb-props,
  .wb-eraser-bar {
    display: none !important;
  }
  .wb-phone-dock-stack {
    position: absolute;
    left: 8px;
    top: 58px;
    bottom: auto;
    right: auto;
    transform: none;
    width: auto;
    z-index: 42;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    pointer-events: none;
    user-select: none;
    -webkit-user-select: none;
  }
  .wb-phone-dock-stack .wb-phone-main-row,
  .wb-phone-dock-stack .wb-phone-subrow-right,
  .wb-phone-dock-stack .wb-tool-pill {
    display: none !important;
  }
  .wb-phone-dock-stack .wb-phone-subrow {
    display: flex;
    flex-direction: column;
    align-items: center;
    padding: 0;
    min-height: 0;
    pointer-events: auto;
  }
  .wb-phone-dock-stack .wb-phone-subrow-left:empty {
    display: none;
  }
  .wb-phone-dock-stack .wb-phone-subrow-left {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    width: 44px;
    padding: 6px 5px;
    border-radius: 12px;
    border: 1px solid color-mix(in srgb, var(--line) 85%, transparent);
    background: color-mix(in srgb, var(--surface) 95%, transparent);
    backdrop-filter: blur(12px);
    -webkit-backdrop-filter: blur(12px);
    box-shadow: 0 8px 24px rgba(15, 23, 42, 0.10), 0 1px 3px rgba(15, 23, 42, 0.05);
    max-height: calc(100dvh - 150px);
    overflow-y: auto;
    scrollbar-width: none;
  }
  .wb-phone-dock-stack .wb-phone-subrow-left::-webkit-scrollbar {
    display: none;
  }
  .wb-phone-dock-stack .wb-phone-subrow-left:has(.wb-phone-chip) {
    width: auto;
    min-width: 44px;
    align-items: stretch;
  }
  .wb-phone-dock-stack .wb-phone-sub-btn {
    width: 34px;
    height: 34px;
    min-width: 34px;
    min-height: 34px;
    border-radius: 8px;
    border: 1px solid transparent;
    background: transparent;
    box-shadow: none;
  }
  .wb-phone-dock-stack .wb-phone-sub-btn:hover {
    background: color-mix(in srgb, var(--muted) 85%, transparent);
  }
  .wb-phone-dock-stack .wb-phone-sub-btn.active {
    background: color-mix(in srgb, var(--accent) 16%, var(--surface));
    border-color: color-mix(in srgb, var(--accent) 40%, transparent);
    color: var(--accent);
  }
  .wb-phone-dock-stack .wb-phone-sub-btn.danger {
    color: #ef4444;
  }
  .wb-phone-dock-stack .wb-phone-sub-btn.wb-tablet-rail-only {
    display: inline-flex;
  }
  .wb-phone-dock-stack .wb-phone-mini-range {
    writing-mode: vertical-lr;
    direction: rtl;
    width: 22px;
    height: 76px;
    margin: 2px 0;
  }
  .wb-phone-dock-stack .wb-phone-popover {
    position: absolute;
    left: calc(100% + 10px);
    top: 50%;
    transform: translateY(-50%);
    bottom: auto;
    right: auto;
    width: min(264px, calc(100vw - 84px));
    max-height: calc(100dvh - 140px);
    overflow-y: auto;
    pointer-events: auto;
    z-index: 66;
  }
  .wb-color-popover {
    top: calc(108px + env(safe-area-inset-top, 0px));
    bottom: auto;
    max-height: min(52dvh, calc(100dvh - 188px));
  }
  .wb-tool-toast {
    top: auto;
    bottom: calc(64px + env(safe-area-inset-bottom, 0px));
  }
  .wb-tool-toast.has-subbar {
    top: auto;
    bottom: calc(118px + env(safe-area-inset-bottom, 0px));
  }
}

@media (max-width: 560px), (max-width: 960px) and (max-height: 540px) and (orientation: landscape) {
  .wb-dock,
  .wb-props,
  .wb-eraser-bar,
  .wb-bottom-left .wb-undo-redo-group {
    display: none !important;
  }
  .wb-phone-only-item {
    display: flex;
  }
  .wb-menu-sep.wb-phone-only-item {
    display: block;
  }
  .wb-phone-dock-stack {
    position: fixed;
    left: 50%;
    transform: translateX(-50%);
    bottom: max(8px, env(safe-area-inset-bottom, 0px));
    width: min(368px, calc(100vw - 16px));
    z-index: 62;
    display: flex;
    flex-direction: column;
    gap: 6px;
    pointer-events: auto;
    user-select: none;
    -webkit-user-select: none;
  }
  .wb-phone-subrow {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 5px;
    min-height: 32px;
    padding: 0 2px;
  }
  .wb-phone-subrow-left,
  .wb-phone-subrow-right {
    display: flex;
    align-items: center;
    gap: 5px;
  }
  .wb-phone-sub-btn {
    width: 32px;
    height: 32px;
    min-width: 32px;
    min-height: 32px;
    border-radius: 8px;
    border: 1px solid color-mix(in srgb, var(--line) 80%, transparent);
    background: color-mix(in srgb, var(--surface) 96%, transparent);
    color: var(--ink);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    cursor: pointer;
    box-shadow: 0 1px 3px rgba(15, 23, 42, 0.06);
    transition: background 120ms ease, border-color 120ms ease, color 120ms ease;
  }
.wb-phone-sub-btn.wb-tablet-rail-only {
  display: none;
}
.wb-phone-sub-btn.active {
    background: color-mix(in srgb, var(--accent) 16%, var(--surface));
    border-color: color-mix(in srgb, var(--accent) 45%, transparent);
    color: var(--accent);
  }
  .wb-phone-sub-btn:disabled {
    opacity: 0.35;
    pointer-events: none;
  }
  .wb-phone-swatch {
    width: 18px;
    height: 18px;
    border-radius: 5px;
    border: 1px solid color-mix(in srgb, var(--ink) 22%, transparent);
    display: block;
  }
  .wb-phone-swatch.transparent {
    background-image:
      linear-gradient(45deg, #cbd5e1 25%, transparent 25%),
      linear-gradient(-45deg, #cbd5e1 25%, transparent 25%),
      linear-gradient(45deg, transparent 75%, #cbd5e1 75%),
      linear-gradient(-45deg, transparent 75%, #cbd5e1 75%);
    background-size: 8px 8px;
    background-position: 0 0, 0 4px, 4px -4px, -4px 0;
  }
  .wb-phone-txt-ic {
    font-size: 13px;
    font-weight: 600;
    line-height: 1;
  }
  .wb-phone-txt-ic.sm sub {
    font-size: 9px;
  }
  .wb-phone-chip {
    height: 30px;
    padding: 0 10px;
    border-radius: 8px;
    border: 1px solid color-mix(in srgb, var(--line) 85%, transparent);
    background: color-mix(in srgb, var(--surface) 96%, transparent);
    color: var(--ink);
    font-size: 12px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    cursor: pointer;
  }
  .wb-phone-chip.active {
    background: color-mix(in srgb, var(--accent) 16%, var(--surface));
    border-color: color-mix(in srgb, var(--accent) 45%, transparent);
    color: var(--accent);
  }
  .wb-phone-mini-range {
    width: 72px;
    accent-color: var(--accent);
  }
  .wb-phone-main-row {
    display: grid;
    grid-template-columns: repeat(8, 1fr);
    gap: 3px;
    padding: 4px;
    border-radius: 13px;
    border: 1px solid color-mix(in srgb, var(--line) 85%, transparent);
    background: color-mix(in srgb, var(--surface) 98%, transparent);
    box-shadow: 0 6px 20px rgba(15, 23, 42, 0.11), 0 1px 3px rgba(15, 23, 42, 0.06);
  }
  .wb-phone-tool-btn {
    width: 100%;
    height: 36px;
    min-height: 36px;
    border-radius: 9px;
    border: none;
    background: transparent;
    color: var(--ink);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    cursor: pointer;
    transition: background 120ms ease, color 120ms ease;
  }
  .wb-phone-tool-btn.active {
    background: color-mix(in srgb, var(--accent) 16%, transparent);
    color: var(--accent);
  }
  .wb-phone-popover {
    position: absolute;
    left: 0;
    bottom: calc(100% + 3px);
    width: min(232px, calc(100vw - 24px));
    max-height: min(52dvh, calc(100dvh - 140px));
    overflow-y: auto;
    padding: 12px;
    border-radius: 12px;
    border: 1px solid color-mix(in srgb, var(--line) 85%, transparent);
    background: var(--surface);
    box-shadow: 0 10px 28px rgba(15, 23, 42, 0.14), 0 2px 6px rgba(15, 23, 42, 0.06);
    display: flex;
    flex-direction: column;
    gap: 10px;
    z-index: 70;
    animation: wb-pop-in 120ms ease-out;
  }
  .wb-phone-pop-sec {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .wb-phone-pop-label {
    font-size: 11px;
    font-weight: 500;
    color: var(--ink-muted, #64748b);
    line-height: 1.2;
  }
  .wb-phone-opt-row {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .wb-phone-opt-row.wrap {
    flex-wrap: wrap;
  }
  .wb-phone-opt-btn {
    width: 34px;
    height: 32px;
    min-width: 34px;
    border-radius: 8px;
    border: 1px solid color-mix(in srgb, var(--line) 75%, transparent);
    background: color-mix(in srgb, var(--muted) 75%, transparent);
    color: var(--ink);
    font-size: 12px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    cursor: pointer;
  }
  .wb-phone-opt-btn.wide {
    width: auto;
    flex: 1;
    padding: 0 8px;
  }
  .wb-phone-opt-btn.active {
    background: color-mix(in srgb, var(--accent) 18%, var(--surface));
    border-color: color-mix(in srgb, var(--accent) 50%, transparent);
    color: var(--accent);
  }
  .wb-phone-opt-btn.danger {
    color: #ef4444;
  }
  .wb-phone-align-grid {
    display: grid;
    grid-template-columns: repeat(3, 34px);
    gap: 6px;
  }
  .wb-phone-range {
    width: 100%;
    accent-color: var(--accent);
  }
  .wb-phone-range-ends {
    display: flex;
    justify-content: space-between;
    font-size: 10.5px;
    color: var(--ink-muted, #64748b);
    margin-top: -2px;
  }
  .wb-tool-pill {
    position: absolute;
    bottom: 50px;
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 3px;
    border-radius: 10px;
    border: 1px solid color-mix(in srgb, var(--line) 85%, transparent);
    background: var(--surface);
    box-shadow: 0 8px 20px rgba(15, 23, 42, 0.13);
    z-index: 70;
    animation: wb-pop-in 120ms ease-out;
  }
  .wb-pill-pos-select { left: 10%; }
  .wb-pill-pos-ink { left: 22%; }
  .wb-pill-pos-shape { left: 46%; }
  .wb-pill-pos-line { left: 58%; }
  .wb-tool-pill-btn {
    width: 34px;
    height: 32px;
    border-radius: 7px;
    border: none;
    background: transparent;
    color: var(--ink);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }
  .wb-tool-pill-btn.active {
    background: color-mix(in srgb, var(--accent) 18%, transparent);
    color: var(--accent);
  }
  .wb-more-menu {
    bottom: calc(96px + env(safe-area-inset-bottom, 0px)) !important;
    right: 8px;
  }
  .wb-scroll-back-pill {
    bottom: calc(104px + env(safe-area-inset-bottom, 0px)) !important;
    padding: 5px 11px;
    font-size: 11.5px;
  }
}

@media (max-width: 390px) {
  .wb-phone-tool-btn {
    height: 33px;
    min-height: 33px;
  }
  .wb-tool-pill {
    bottom: 47px;
  }
  .wb-phone-sub-btn {
    width: 30px;
    height: 30px;
    min-width: 30px;
    min-height: 30px;
  }
}

/* ==========================================================================
   Lightweight Compositor-Only Panel Entrance Transitions (0% idle CPU/GPU)
   Uses opacity + individual `translate` property so `transform`-positioned
   popovers (zoom menu, color sheet) never shift; runs once on mount only.
   ========================================================================== */
@keyframes wb-pop-in {
  from {
    opacity: 0;
    translate: 0 -4px;
  }
  to {
    opacity: 1;
    translate: 0 0;
  }
}
@keyframes wb-pop-in-up {
  from {
    opacity: 0;
    translate: 0 5px;
  }
  to {
    opacity: 1;
    translate: 0 0;
  }
}
@keyframes wb-pop-in-left {
  from {
    opacity: 0;
    translate: 6px 0;
  }
  to {
    opacity: 1;
    translate: 0 0;
  }
}
.wb-menu:not(.wb-more-menu),
.wb-ctx-menu,
.wb-ctx-submenu,
.wb-pages-popover,
.wb-color-popover,
.wb-pen-dialog[open] {
  animation: wb-pop-in 130ms cubic-bezier(0.16, 1, 0.3, 1) both;
}
.wb-more-menu {
  animation: wb-pop-in-up 130ms cubic-bezier(0.16, 1, 0.3, 1) both;
}
.wb-menu-flyout {
  animation: wb-pop-in-left 130ms cubic-bezier(0.16, 1, 0.3, 1) both;
}
@media (prefers-reduced-motion: reduce) {
  .wb-menu,
  .wb-more-menu,
  .wb-menu-flyout,
  .wb-ctx-menu,
  .wb-ctx-submenu,
  .wb-pages-popover,
  .wb-color-popover,
  .wb-pen-dialog[open] {
    animation: none;
  }
}

/* Real-time Notebook Cloud Sync status row inside UserProfile modal */
@keyframes wb-sync-pulse {
  0%, 100% { opacity: 1; transform: scale(1); }
  50% { opacity: 0.45; transform: scale(0.85); }
}
.wb-profile-sync-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 8px 10px;
  border-radius: var(--r-sm);
  background: var(--surface);
  border: 1px solid var(--line);
}
.wb-profile-sync-left {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  flex: 1;
}
.wb-profile-sync-text {
  display: flex;
  flex-direction: column;
  gap: 1px;
  min-width: 0;
}
.wb-profile-sync-title {
  font-size: 12px;
  font-weight: 500;
  color: var(--ink);
  line-height: 1.25;
}
.wb-profile-sync-sub {
  font-size: 11px;
  color: var(--secondary);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.wb-profile-sync-dot {
  width: 8px;
  height: 8px;
  border-radius: 999px;
  flex-shrink: 0;
  background: var(--secondary);
}
.wb-profile-sync-dot.is-synced {
  background: var(--positive);
  box-shadow: 0 0 0 3px color-mix(in srgb, var(--positive) 18%, transparent);
}
.wb-profile-sync-dot.is-syncing {
  background: var(--accent);
  animation: wb-sync-pulse 1.1s ease-in-out infinite;
}
.wb-profile-sync-dot.is-error {
  background: var(--danger);
}
.wb-profile-sync-dot.is-offline {
  background: var(--warning);
}
.wb-profile-sync-badge {
  font-size: 11.5px;
  font-weight: 600;
  flex-shrink: 0;
  padding: 2px 8px;
  border-radius: 999px;
}
.wb-profile-sync-badge.is-synced,
.wb-profile-sync-badge.is-idle {
  color: var(--positive);
  background: var(--positive-soft);
}
.wb-profile-sync-badge.is-syncing {
  color: var(--accent);
  background: var(--accent-soft);
}
.wb-profile-sync-badge.is-error {
  color: var(--danger);
  background: var(--danger-soft);
}
.wb-profile-sync-badge.is-offline {
  color: var(--warning);
  background: var(--warning-soft);
}
"##;
