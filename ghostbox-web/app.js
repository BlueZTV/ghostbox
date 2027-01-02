"use strict";

let DATA = { items: [], state: {}, fetch: {} };
let fCreator = "", fCat = "", fTag = "", fFav = false, fUnplayed = false, fOffline = false, q = "";
let tagsMap = {};
let offlineIds = new Set();
let crossfadeSec = 0;
let chainActive = false, chainLoop = false, chainIdx = -1, chainEnd = 0;
let bookmarksMap = {}, loopsMap = {}, samplesList = [];
let selectMode = false, selectedIds = new Set(), batchPlMode = false, bulkAddIds = null;
let samplesOpen = false;
let sleepMode = "off"; // off | timer | eot
let favSet = new Set();
let keptSet = new Set(), hiddenSet = new Set();
let heatCache = new Map(), heatId = null, heatBins = null;
let ratings = new Map();
let cur = null;
// play navigation history (for the Back / previous-track button)
let navHist = [], navPos = -1, navSuppress = false;
let smartShuffle = localStorage.getItem("gbsmartshuffle") !== "0"; // weighted toward unplayed
let listenMark = 0, listenAcc = 0; // seconds actually played, flushed to /api/listen
let listenDays = {};
let coverFallback = localStorage.getItem("gbcoverfb") === "creator" ? "creator" : "gb"; // per-device: GB placeholder | creator icons
function artUrl(id, small) { return "/art?id=" + encodeURIComponent(id) + (coverFallback === "creator" ? "&fb=creator" : "") + (small ? "&s=1" : ""); }
function noArtFor(x) { return !!x && x.ha === 0 && coverFallback !== "creator"; } // creator icons: draw the <img> so /art?...&fb=creator can serve the pfp
let shown = 0;
const PAGE = 120;
let pls = {}, spls = [];
let plView = null, spView = null;
let queue = [];
const byId = new Map();
let cachedList = null;
let cachedListKey = "";
let renderedCount = 0;

let rep = "off"; // off | all | one
let shuf = false;
let rate = 1;
let sleepAt = 0;
let sleepTimer = null;
let fadeIv = null;
let lastSaved = 0;
let lastLocalProgSave = 0;
let pendingSeekId = null;
let pendingSeekPos = 0;
let scrubActive = false;
let endHoldArmed = false; // seek parked at the end: don't auto-advance
// Optional UI prefs (per device): fit the art inside its square, and show total time
let artFit = (() => { try { return localStorage.getItem("gbartfit") === "1"; } catch (e) { return false; } })();
let timeTotal = (() => { try { return localStorage.getItem("gbtotal") === "1"; } catch (e) { return false; } })();
function fmtRem(t, dur) {
  return timeTotal ? "/ " + fmt(dur) : "-" + fmt(Math.max(0, dur - t));
}
function applyArtFit() {
  const w = document.querySelector("#npSheet .np-artwrap");
  if (!w) return;
  w.classList.toggle("fit", artFit);
  w.title = artFit ? "Click art: fill the square" : "Click art: fit whole image";
}
function fitScale() {
  const w = document.querySelector("#npSheet .np-artwrap");
  const img = $("#npArt");
  if (!w || !img || !img.naturalWidth || !img.naturalHeight) return null;
  const bw = w.clientWidth, bh = w.clientHeight;
  if (!bw || !bh) return null;
  const sc = Math.min(bw / img.naturalWidth, bh / img.naturalHeight);
  const sv = Math.max(bw / img.naturalWidth, bh / img.naturalHeight);
  return sc > 0 ? (sv / sc) : 1;
}
function syncArtTransform() {
  const w = document.querySelector("#npSheet .np-artwrap");
  const img = $("#npArt");
  if (!w || !img) return;
  const k = fitScale();
  if (k === null) { img.style.transform = ""; return; }
  img.style.transform = artFit ? "scale(1)" : "scale(" + k.toFixed(4) + ")";
}

// Per-card playback progress map: id -> { pos, dur, done }
let progMap = (() => {
  try { return JSON.parse(localStorage.getItem("gbprog") || "{}") || {}; }
  catch (e) { return {}; }
})();

// Now Playing sheet state
let npOpen = false;

// Gapless-ish next-track preloader state
let preloadedId = null;

// Toast state
let toastTimer = null;
let toastUndoFn = null;

const $ = s => document.querySelector(s);
const ICON = {
  play: '<svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden="true"><path d="M8 5v14l11-7z"/></svg>',
  pause: '<svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden="true"><rect x="6" y="5" width="4" height="14"/><rect x="14" y="5" width="4" height="14"/></svg>',
  playLg: '<svg viewBox="0 0 24 24" width="22" height="22" fill="currentColor" aria-hidden="true"><path d="M8 5v14l11-7z"/></svg>',
  pauseLg: '<svg viewBox="0 0 24 24" width="22" height="22" fill="currentColor" aria-hidden="true"><rect x="6" y="5" width="4" height="14"/><rect x="14" y="5" width="4" height="14"/></svg>',
  prev: '<svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden="true"><rect x="5" y="5" width="2" height="14"/><path d="M19 5v14L8 12z"/></svg>',
  next: '<svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden="true"><rect x="17" y="5" width="2" height="14"/><path d="M5 5v14l11-7z"/></svg>',
  shuffle: '<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M3 7h3l11 10h4"/><path d="M3 17h3l11-10h4"/><path d="M18 4l3 3-3 3"/><path d="M18 14l3 3-3 3"/></svg>',
  repeat: '<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M17 2l4 4-4 4"/><path d="M3 11V9a4 4 0 0 1 4-4h14"/><path d="M7 22l-4-4 4-4"/><path d="M21 13v2a4 4 0 0 1-4 4H3"/></svg>',
  repeat1: '<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M17 2l4 4-4 4"/><path d="M3 11V9a4 4 0 0 1 4-4h14"/><path d="M7 22l-4-4 4-4"/><path d="M21 13v2a4 4 0 0 1-4 4H3"/><path d="M11 10h1.5v6" stroke-width="1.6"/></svg>',
  moon: '<svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden="true"><path d="M21 12.8A8.5 8.5 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z"/></svg>',
  star: '<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round" aria-hidden="true"><path d="M12 3.6l2.6 5.3 5.9.9-4.3 4.1 1 5.9-5.2-2.7-5.2 2.7 1-5.9L3.5 9.8l5.9-.9z"/></svg>',
  starOn: '<svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden="true"><path d="M12 3.6l2.6 5.3 5.9.9-4.3 4.1 1 5.9-5.2-2.7-5.2 2.7 1-5.9L3.5 9.8l5.9-.9z"/></svg>',
  thumbUp: '<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round" aria-hidden="true"><path d="M7 10.5v9.5H4.8A.8.8 0 0 1 4 19.2v-7.9a.8.8 0 0 1 .8-.8H7zm0 0l3.6-6A1.9 1.9 0 0 1 14 5.3V9h4.9a1.5 1.5 0 0 1 1.5 1.8l-1.1 6.6a2 2 0 0 1-2 1.6H7"/></svg>',
  thumbUpOn: '<svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden="true"><path d="M7 10.5v9.5H4.8A.8.8 0 0 1 4 19.2v-7.9a.8.8 0 0 1 .8-.8H7zm0 0l3.6-6A1.9 1.9 0 0 1 14 5.3V9h4.9a1.5 1.5 0 0 1 1.5 1.8l-1.1 6.6a2 2 0 0 1-2 1.6H7z"/></svg>',
  thumbDown: '<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round" aria-hidden="true"><path d="M17 13.5V4h2.2a.8.8 0 0 1 .8.8v7.9a.8.8 0 0 1-.8.8H17zm0 0l-3.6 6A1.9 1.9 0 0 1 10 18.7V15H5.1a1.5 1.5 0 0 1-1.5-1.8l1.1-6.6a2 2 0 0 1 2-1.6H17"/></svg>',
  thumbDownOn: '<svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden="true"><path d="M17 13.5V4h2.2a.8.8 0 0 1 .8.8v7.9a.8.8 0 0 1-.8.8H17zm0 0l-3.6 6A1.9 1.9 0 0 1 10 18.7V15H5.1a1.5 1.5 0 0 1-1.5-1.8l1.1-6.6a2 2 0 0 1 2-1.6H17z"/></svg>',
  list: '<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" aria-hidden="true"><path d="M4 6h16"/><path d="M4 12h16"/><path d="M4 18h10"/></svg>'
};

const ESC_MAP = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };
function esc(s) {
  return String(s ?? "").replace(/[&<>"']/g, c => ESC_MAP[c]);
}


// ---- Accent-aware canvas colours (read from the CSS tokens so custom accents apply) ----
function accRgb() {
  try {
    const v = getComputedStyle(document.documentElement).getPropertyValue("--acc-rgb").trim();
    if (/^\d+,\s*\d+,\s*\d+$/.test(v)) return v;
  } catch (e) {}
  return "168, 117, 255";
}
function accHex() {
  try {
    const v = getComputedStyle(document.documentElement).getPropertyValue("--acc").trim();
    if (/^#[0-9a-f]{6}$/i.test(v)) return v;
  } catch (e) {}
  return "#a875ff";
}
function accHiHex() {
  try {
    const v = getComputedStyle(document.documentElement).getPropertyValue("--acc-hi").trim();
    if (/^#[0-9a-f]{6}$/i.test(v) || /^rgb\(/i.test(v)) return v;
  } catch (e) {}
  return "#c49dff";
}

function monogram(creator) {
  const parts = String(creator || "GB").trim().split(/[\s_-]+/).filter(Boolean);
  if (parts.length >= 2) return (parts[0][0] + parts[1][0]).toUpperCase();
  return String(creator || "GB").slice(0, 2).toUpperCase();
}
function monoSvgUri(creator) {
  const t = monogram(creator);
  const svg = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96"><defs><radialGradient id="g" cx="30%" cy="25%" r="90%"><stop offset="0" stop-color="#1f1730"/><stop offset="1" stop-color="#0d0b14"/></radialGradient></defs><rect width="96" height="96" fill="url(#g)"/><text x="48" y="50" text-anchor="middle" dominant-baseline="middle" font-family="ui-monospace,SFMono-Regular,Menlo,Consolas,monospace" font-weight="700" font-size="34" letter-spacing="1" fill="' + accHex() + '">' + t + '</text></svg>';
  return "data:image/svg+xml;charset=utf-8," + encodeURIComponent(svg).replace(/'/g, "%27");
}


let clientId = (() => {
  let c = localStorage.getItem("gbclient");
  if (!c) {
    c = Math.random().toString(36).slice(2, 10).toUpperCase();
    localStorage.setItem("gbclient", c);
  }
  return c;
})();

function fmt(t) {
  if (!isFinite(t) || t < 0) t = 0;
  const m = Math.floor(t / 60), s = Math.floor(t % 60);
  return m + ":" + String(s).padStart(2, "0");
}

function invalidateList() {
  cachedList = null;
  cachedListKey = "";
}

// ---------------------------------------------------------------- slim toast with Undo
function showToast(msg, undoFn, durationMs = 3800) {
  const el = $("#toast");
  const msgEl = $("#toastMsg");
  const undoBtn = $("#toastUndo");
  msgEl.textContent = msg;
  toastUndoFn = typeof undoFn === "function" ? undoFn : null;
  undoBtn.hidden = !toastUndoFn;
  el.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => {
    el.hidden = true;
    toastUndoFn = null;
  }, durationMs);
}
$("#toastUndo").onclick = () => {
  const fn = toastUndoFn;
  toastUndoFn = null;
  clearTimeout(toastTimer);
  $("#toast").hidden = true;
  if (fn) fn();
};

// ---------------------------------------------------------------- per-card progress helpers
function saveProgMap() {
  try {
    // Keep at most 600 recent progress entries
    const keys = Object.keys(progMap);
    if (keys.length > 600) {
      for (let i = 0; i < keys.length - 600; i++) delete progMap[keys[i]];
    }
    localStorage.setItem("gbprog", JSON.stringify(progMap));
  } catch (e) {}
}

function setTrackProg(id, pos, dur, forceDone) {
  if (!id || !isFinite(pos)) return;
  const d = (dur && isFinite(dur) && dur > 0) ? dur : ((byId.get(id) || {}).dur || 0);
  const done = !!forceDone || (d > 0 && pos / d >= 0.95);
  progMap[id] = { pos: Math.max(0, pos), dur: d, done };
  if (npOpen) {
    // The card sits behind the Now Playing sheet; mutating it here repaints the
    // dimmed card every timeupdate and makes its thumbnail flicker on WebKit.
    // The bar catches up on the next updateProgressUI after the sheet closes.
    try { saveProgMap(); } catch (e) {}
    return;
  }
  // Update card progress bar in-place without re-rendering grid
  const cardEl = document.querySelector(`.card[data-id="${CSS.escape(id)}"]`);
  if (cardEl) {
    if (done) {
      patchCard(id);
    } else if (d > 0 && pos > 5) {
      const frac = Math.min(Math.max(pos / d, 0), 1);
      let fill = cardEl.querySelector(".card-prog-fill");
      if (!fill) {
        const bar = document.createElement("div");
        bar.className = "card-prog";
        fill = document.createElement("div");
        fill.className = "card-prog-fill";
        bar.appendChild(fill);
        cardEl.appendChild(bar);
      }
      fill.style.transform = `scaleX(${frac.toFixed(4)})`;
    }
  }
  const now = Date.now();
  if (forceDone || now - lastLocalProgSave > 1500) {
    lastLocalProgSave = now;
    saveProgMap();
  }
}

async function boot() {
  try {
    const r = await (window.__indexP || fetch("/api/index.json"));
    if (!r || !r.ok) throw new Error("HTTP " + (r ? r.status : "network"));
        DATA = await r.json();
    if (DATA.v === 2 && Array.isArray(DATA.n)) {
      const NT = DATA.n;
      DATA.items = DATA.items.map(r => {
        const o = { id: r[0], creator: NT[r[1]], cat: NT[r[2]], title: r[3], dur: r[4], m: r[5], ha: r[6] };
        if (r[7] >= 0) o.series = NT[r[7]];
        if (r[8] != null) o.rg_gain = r[8];
        if (r[9] != null) o.rg_peak = r[9];
        return o;
      });
    }
    try { localStorage.setItem(GB_LIB_CACHE, JSON.stringify({ items: DATA.items, state: DATA.state || {}, fetch: DATA.fetch || null })); } catch (e3) {}
  } catch (e) {
    let snap = null;
    try { snap = JSON.parse(localStorage.getItem(GB_LIB_CACHE) || "null"); } catch (e2) {}
    if (snap && Array.isArray(snap.items) && snap.items.length) {
      DATA = snap;
      DATA.state = DATA.state || {};
      serverReachable = false;
    } else {
      $("#grid").innerHTML = '<div class="empty-state">Failed to load library index — refresh to retry.</div>';
      return;
    }
  }

  DATA.state = DATA.state || {};
  const addOn = !!DATA.has_add_creator;
  if ($("#addbtn")) $("#addbtn").hidden = !addOn;
  if ($("#menuAddBtn")) $("#menuAddBtn").hidden = !addOn;
  DATA.state.plays = DATA.state.plays || {};
  byId.clear();
  const items = DATA.items || [];
  for (let i = 0; i < items.length; i++) {
    const x = items[i];
    x._s = (x.title + " " + x.cat + " " + x.creator).toLowerCase();
    byId.set(x.id, x);
  }

  favSet = new Set(DATA.state.favs || []);
  keptSet = new Set(DATA.state.kept || []);
  hiddenSet = new Set(DATA.state.hidden || []);
  ratings = new Map(Object.entries(DATA.state.ratings || {}));
  pls = DATA.state.playlists || {};
  spls = DATA.state.smartplaylists || [];
  bookmarksMap = DATA.state.bookmarks || {};
  loopsMap = DATA.state.loops || {};
  samplesList = DATA.state.samples || [];
  tagsMap = DATA.state.tags || {};
  rebuildSearchTags();
  try { crossfadeSec = parseInt(localStorage.getItem("gbxfade") || "0", 10) || 0; } catch (e) {}
  refreshOfflineSet();
  try {
    queue = JSON.parse(localStorage.getItem("gbqueue") || "[]").filter(i => byId.has(i));
  } catch (e) { queue = []; }
  try {
    rep = localStorage.getItem("gbrep") || "off";
    shuf = localStorage.getItem("gbshuf") === "1";
    rate = parseFloat(localStorage.getItem("gbrate") || "1") || 1;
  } catch (e) {}

  invalidateList();
  buildFilters();
  renderPlaylists();
  renderActiveFilters();
  render(true);
  renderContinueRail();
  renderSamples();
  renderQueue();
  syncBtns();
  checkNew();
  fetchProgress();
  refreshOfflineMode(true);
  if ("serviceWorker" in navigator) navigator.serviceWorker.register("/sw.js").catch(() => {});
}

// ---------------------------------------------------------------- filters
function buildFilters() {
  const items = DATA.items;
  const crSet = new Set();
  const catSet = new Set();

  for (let i = 0; i < items.length; i++) {
    const x = items[i];
    crSet.add(x.creator);
    if (!fCreator || x.creator === fCreator) {
      catSet.add(x.cat);
    }
  }

  const crs = [...crSet].sort();
  const cats = [...catSet].sort();
  if (fCat && !catSet.has(fCat)) fCat = "";

  const fill = (el, opts, val, allLabel) => {
    el.innerHTML = `<option value="">${allLabel}</option>` +
      opts.map(o => `<option value="${esc(o)}">${esc(o)}</option>`).join("");
    el.value = val;
  };
  fill($("#selCreator"), crs, fCreator, "All Creators");
  fill($("#selCat"), cats, fCat, "All Categories");

  const fc = $("#favchip");
  fc.textContent = "Favourites (" + favSet.size + ")";
  fc.classList.toggle("on", fFav);
  const uc = $("#unplayedChip");
  if (uc) uc.classList.toggle("on", fUnplayed);
  const oc = $("#offlineChip");
  if (oc) { oc.textContent = "Offline (" + offlineIds.size + ")"; oc.classList.toggle("on", fOffline); }
  if (typeof renderTagDropdown === "function") renderTagDropdown();
  renderActiveFilters();
}

function renderActiveFilters() {
  const bar = $("#activeFilters");
  const pills = [];
  if (fCreator) pills.push({ key: "creator", label: "Creator", val: fCreator });
  if (fCat) pills.push({ key: "cat", label: "Category", val: fCat });
  if (fFav) pills.push({ key: "fav", label: "Filter", val: "Favourites" });
  if (fUnplayed) pills.push({ key: "unplayed", label: "Filter", val: "Unplayed" });
  if (fOffline) pills.push({ key: "offline", label: "Filter", val: "Offline" });
  if (fTag) pills.push({ key: "tag", label: "Tag", val: "#" + fTag });
  if (q.trim()) pills.push({ key: "q", label: "Search", val: '"' + q.trim() + '"' });
  if (plView) pills.push({ key: "pl", label: "Playlist", val: plView });
  if (spView) pills.push({ key: "sp", label: "Smart", val: spView });

  if (!pills.length) {
    bar.hidden = true;
    bar.innerHTML = "";
    return;
  }
  bar.hidden = false;
  bar.innerHTML = pills.map(p =>
    `<span class="af-pill"><span class="af-k">${p.label}</span><span>${esc(p.val)}</span><button type="button" class="af-x" data-rm="${p.key}" aria-label="Remove ${p.label} filter">×</button></span>`
  ).join("") + (pills.length >= 2 ? '<button type="button" class="af-clear" data-rm="all">Clear all</button>' : "");
}

$("#activeFilters").addEventListener("click", e => {
  const btn = e.target.closest("[data-rm]");
  if (!btn) return;
  const k = btn.dataset.rm;
  if (k === "all") { clearAllFilters(); return; }
  if (k === "creator") { fCreator = ""; fCat = ""; }
  else if (k === "cat") { fCat = ""; }
  else if (k === "fav") { fFav = false; }
  else if (k === "unplayed") { fUnplayed = false; }
  else if (k === "offline") { fOffline = false; }
  else if (k === "tag") { fTag = ""; }
  else if (k === "q") { q = ""; $("#q").value = ""; syncQClear(); syncCapHits(""); }
  else if (k === "pl") { plView = null; }
  else if (k === "sp") { spView = null; }
  shown = 0;
  invalidateList();
  buildFilters();
  renderPlaylists();
  render(true);
});

$("#selCreator").onchange = e => {
  fCreator = e.target.value; fCat = "";
  shown = 0; invalidateList(); buildFilters(); render(true);
};
$("#selCat").onchange = e => {
  fCat = e.target.value;
  shown = 0; invalidateList(); buildFilters(); render(true);
};
$("#favchip").onclick = () => {
  fFav = !fFav;
  shown = 0; invalidateList(); buildFilters(); render(true);
};

// ---------------------------------------------------------------- lists (cached)
function smartList(name) {
  const sp = spls.find(s => s.name === name);
  if (!sp) return [];
  const rule = sp.rule || {};
  const plays = DATA.state.plays || {};
  let out = DATA.items.filter(x => {
    if (rule.creator && x.creator !== rule.creator) return false;
    if (rule.cat && x.cat !== rule.cat) return false;
    if (rule.fav && !favSet.has(x.id)) return false;
    if (rule.never && (plays[x.id] || 0) > 0) return false;
    if (rule.min && (x.dur || 0) < rule.min * 60) return false;
    if (rule.max && (x.dur || 0) > rule.max * 60) return false;
    if (rule.tag && !(tagsMap[x.id] || []).includes(rule.tag)) return false;
    if (rule.thumb && ((DATA.state.ratings || {})[x.id] || 0) !== rule.thumb) return false;
    if (rule.plays && (plays[x.id] || 0) < rule.plays) return false;
    if (rule.added && x.m && (Date.now() - x.m * 1000) > rule.added * 86400000) return false;
    if (!window.showHidden && hiddenSet.has(x.id)) return false;
    return true;
  });
  if (rule.auto) {
    const plays7 = (DATA.state && DATA.state.plays7d) || {};
    const recRank = new Map();
    ((DATA.state && DATA.state.recent) || []).forEach((id, i) => { if (!recRank.has(id)) recRank.set(id, i); });
    const rated = (DATA.state && DATA.state.ratings) || {};
    out = out.filter(x => (rated[x.id] || 0) !== -1);
    if (rule.auto === "replay") {
      out = out.filter(x => (plays[x.id] || 0) > 0).sort((a, b) => (plays[b.id] || 0) - (plays[a.id] || 0) || djScore(b.id) - djScore(a.id));
    } else if (rule.auto === "repeat") {
      out = out.filter(x => (plays7[x.id] || 0) > 0).sort((a, b) => (plays7[b.id] || 0) - (plays7[a.id] || 0) || (recRank.has(a.id) ? recRank.get(a.id) : 1e9) - (recRank.has(b.id) ? recRank.get(b.id) : 1e9));
    } else if (rule.auto === "discover") {
      if (!djModel && typeof ensureDjModel === "function") ensureDjModel();
      out = out.filter(x => !(plays[x.id] > 0)).sort((a, b) => djScore(b.id) - djScore(a.id));
    } else if (rule.auto === "fresh") {
      const cut = Date.now() - 30 * 86400000;
      out = out.filter(x => x.m && (x.m * 1000) >= cut).sort((a, b) => (b.m || 0) - (a.m || 0));
    } else if (rule.auto === "fav") {
      out = out.filter(x => favSet.has(x.id)).sort((a, b) => (plays[b.id] || 0) - (plays[a.id] || 0) || djScore(b.id) - djScore(a.id));
    } else if (rule.auto === "came") {
      const cm = (DATA.state && DATA.state.came) || {};
      out = out.filter(x => (cm[x.id] || 0) > 0).sort((a, b) => (cm[b.id] || 0) - (cm[a.id] || 0) || (plays[b.id] || 0) - (plays[a.id] || 0));
    }
  }
  if (rule.dj) {
    if (!djModel && typeof ensureDjModel === "function") ensureDjModel();
    out.sort((a, b) => djScore(b.id) - djScore(a.id));
  }
  if (rule.limit && rule.limit > 0) out = out.slice(0, rule.limit);
  return out;
}

function currentList() {
  const s = ($("#sort") && $("#sort").value) || "default";
  const key = `${plView||""}|${spView||""}|${fCreator}|${fCat}|${fTag}|${fFav?1:0}|${fUnplayed?1:0}|${fOffline?1:0}|${window.fInbox?1:0}|${window.showHidden?1:0}|${q}|${s}|${offlineMode?1:0}`;
  if (cachedList && cachedListKey === key) return cachedList;

  let list;
  if (plView) {
    const ids = pls[plView] || [];
    list = ids.map(i => byId.get(i)).filter(Boolean);
  } else if (spView) {
    list = smartList(spView);
  } else {
    const ql = q.trim().toLowerCase();
    const items = DATA.items;
    list = [];
    for (let i = 0; i < items.length; i++) {
      const x = items[i];
      if (fCreator && x.creator !== fCreator) continue;
      if (fCat && x.cat !== fCat) continue;
      if (fFav && !favSet.has(x.id)) continue;
      if (fUnplayed && (DATA.state.plays[x.id] || 0) > 0) continue;
      if (fOffline && !offlineIds.has(x.id)) continue;
      if (fTag && !(tagsMap[x.id] || []).includes(fTag)) continue;
      if (!window.showHidden && hiddenSet.has(x.id)) continue;
      if (window.fInbox && ((DATA.state.plays[x.id] || 0) > 0 || keptSet.has(x.id) || hiddenSet.has(x.id))) continue;
      if (ql && !x._s.includes(ql)) continue;
      list.push(x);
    }
    if (s === "title") list.sort((a, b) => a.title.localeCompare(b.title));
    else if (s === "long") list.sort((a, b) => (b.dur || 0) - (a.dur || 0));
    else if (s === "short") list.sort((a, b) => (a.dur || 0) - (b.dur || 0));
    else if (s === "new") list.sort((a, b) => (b.m || 0) - (a.m || 0));
    else if (s === "played") {
      const plays = DATA.state.plays || {};
      list.sort((a, b) => (Number(plays[b.id]) || 0) - (Number(plays[a.id]) || 0));
    } else if (s === "recent") {
      const hist = DATA.state.recent || [];
      const rank = new Map();
      for (let i = 0; i < hist.length; i++) if (!rank.has(hist[i])) rank.set(hist[i], i);
      list.sort((a, b) => (rank.has(a.id) ? rank.get(a.id) : 999999) - (rank.has(b.id) ? rank.get(b.id) : 999999));
    }
  }
  if (offlineMode) list = list.filter(x => offlineIds.has(x.id));
  cachedList = list;
  cachedListKey = key;
  return list;
}

function cardHTML(x) {
  const dur = x.dur ? fmt(x.dur) : "";
  const isFav = favSet.has(x.id);
  const pc = DATA.state.plays[x.id] || 0;
  const isPlaying = cur && cur.id === x.id;
  const noArt = noArtFor(x);
  const pr = progMap[x.id];
  const prDur = (pr && pr.dur) || x.dur || 0;
  const isDone = !!(pr && pr.done);
  const frac = (!isDone && pr && pr.pos > 5 && prDur > 0) ? Math.min(pr.pos / prDur, 0.99) : 0;

  const imgPart = noArt
    ? `<div class="thumbwrap no-img"><span class="thumb-mono">${esc(monogram(x.creator))}</span><span class="live-dot">LIVE</span></div>`
    : `<div class="thumbwrap"><img loading="lazy" decoding="async" width="56" height="56" src="${artUrl(x.id, true)}" alt="" onerror="this.parentNode.classList.add('no-img')"><span class="thumb-mono">${esc(monogram(x.creator))}</span><span class="live-dot">LIVE</span></div>`;

  const isSel = selectMode && selectedIds.has(x.id);
  return `<article class="card${isPlaying ? " playing" : ""}${isDone ? " played-done" : ""}${isSel ? " selected" : ""}" data-id="${x.id}"><span class="sel-box">${isSel ? "✓" : ""}</span>${imgPart}
    <div class="meta">
      <div class="card-top">
        <div class="t">${esc(x.title)}</div>
        ${isFav ? '<span class="fav-mark" title="Favourited">★</span>' : ""}
        ${isDone ? '<span class="done-mark" title="Played">✓</span>' : ""}
        ${offlineIds.has(x.id) ? '<span class="off-dot" title="Saved offline">OFF</span>' : ""}
        ${dur ? `<span class="dur-badge">${dur}</span>` : ""}
      </div>
      <div class="card-sub">
        <span class="cr tap-filt" data-filter-creator="${esc(x.creator)}" title="Filter by ${esc(x.creator)}">${esc(x.creator)}</span>
        ${x.cat ? `<span class="sep">·</span><span>${esc(x.cat)}</span>` : ""}
        ${pc ? `<span class="plays">${pc}▶</span>` : ""}
      </div>
      ${(tagsMap[x.id] && tagsMap[x.id].length) ? `<div class="card-tags">${tagsMap[x.id].slice(0, 3).map(tg => `<span class="ctag" data-filter-tag="${esc(tg)}">#${esc(tg)}</span>`).join("")}</div>` : ""}
      <div class="cardbtns">
        ${plView
          ? '<button class="mini plrm" type="button" title="Remove from playlist">✕ Remove</button>'
          : '<button class="mini qnext" type="button" title="Play next">Next</button><button class="mini qadd" type="button" title="Add to queue">+ Queue</button><button class="mini pladd" type="button" title="Add to playlist">+ Playlist</button>'}
        ${window.fInbox ? '<button class="mini inboxk" type="button" title="Keep (dismiss from inbox)">Keep</button><button class="mini inboxh" type="button" title="Hide from lists">Hide</button>' : ''}
        <button class="mini dl dlmenu${offlineIds.has(x.id) ? " off-ok" : ""}" type="button" data-dl-id="${x.id}" aria-haspopup="menu" aria-expanded="false" title="${offlineIds.has(x.id) ? "Download options — saved offline" : "Download options"}">↓</button>
      </div>
    </div>
    ${frac > 0 ? `<div class="card-prog"><div class="card-prog-fill" style="transform:scaleX(${frac.toFixed(4)})"></div></div>` : ""}
  </article>`;
}

function appendCards(g, list, from, to) {
  const tpl = document.createElement("template");
  let html = "";
  for (let i = from; i < to; i++) html += cardHTML(list[i]);
  tpl.innerHTML = html;
  g.appendChild(tpl.content);
}

function clearAllFilters() {
  fCreator = fCat = "";
  fFav = false;
  fUnplayed = false;
  fOffline = false;
  fTag = "";
  q = "";
  $("#q").value = "";
  syncQClear();
  syncCapHits("");
  plView = null;
  spView = null;
  shown = 0;
  invalidateList();
  buildFilters();
  renderPlaylists();
  render(true);
}

function render(reset) {
  setTimeout(() => { try { if (typeof updateInboxCount === "function") updateInboxCount(); } catch (e) {} }, 0);
  { const a = document.getElementById("addallpl"); if (a) a.hidden = !!(plView || spView); }
  const list = currentList();
  const g = $("#grid");
  $("#count").textContent = DATA.items.length.toLocaleString() + " Tracks";
  $("#showinfo").textContent = list.length.toLocaleString() + " Shown";

  const anyFilt = !!(fCreator || fCat || fTag || fFav || fUnplayed || fOffline || q || plView || spView);
  $("#filtclear").hidden = !anyFilt;
  renderActiveFilters();

  if (plView) {
    $("#plviewinfo").innerHTML = `— <b>${esc(plView)}</b> (${list.length}) <button id="plplay" class="mini" type="button">▶ Play All</button> <button id="ploffline" class="mini" type="button">↓ Offline All</button> <button id="pldelete" class="mini danger" type="button">Delete</button>`;
    $("#ploffline").onclick = () => saveTracksOffline(list.map(x => x.id));
    $("#plplay").onclick = () => playAll(list);
    $("#pldelete").onclick = async () => {
      const delName = plView;
      await plAction({ action: "delete", name: delName });
      plView = null;
      invalidateList();
      renderPlaylists();
      render(true);
      showToast(`Deleted playlist "${delName}"`);
    };
  } else if (spView) {
    $("#plviewinfo").innerHTML = `— <b>Smart: ${esc(spView)}</b> (${list.length}) <button id="spplay" class="mini" type="button">▶ Play All</button> <button id="spoffline" class="mini" type="button">↓ Offline All</button> <button id="spdelete" class="mini danger" type="button">Delete</button>`;
    $("#spplay").onclick = () => playAll(list);
    $("#spoffline").onclick = () => saveTracksOffline(list.map(x => x.id));
    $("#spdelete").onclick = async () => {
      const delName = spView;
      await smartAction({ action: "delete", name: delName });
      spView = null;
      invalidateList();
      renderPlaylists();
      render(true);
      showToast(`Deleted smart playlist "${delName}"`);
    };
  } else {
    $("#plviewinfo").textContent = "";
  }

  const limit = Math.min(list.length, Math.max(PAGE, shown));
  if (reset || renderedCount > limit) {
    g.innerHTML = "";
    renderedCount = 0;
  }

  const oldMore = g.querySelector(".morebtn");
  if (oldMore) oldMore.remove();

  if (!list.length) {
    g.innerHTML = '<div class="empty-state">No tracks match — <a id="emptyclear">Clear Filters</a></div>';
    return;
  }

  if (limit > renderedCount) {
    appendCards(g, list, renderedCount, limit);
    renderedCount = limit;
  }

  if (list.length > renderedCount) {
    const more = document.createElement("button");
    more.type = "button";
    more.className = "chip morebtn";
    more.textContent = `Show More (${list.length - renderedCount} remaining)`;
    g.appendChild(more);
  }
}

function patchCard(id) {
  const el = document.querySelector(`.card[data-id="${CSS.escape(id)}"]`);
  const x = byId.get(id);
  if (!el || !x) return;
  const tpl = document.createElement("template");
  tpl.innerHTML = cardHTML(x);
  el.replaceWith(tpl.content.firstElementChild);
}

function flashBtn(btn, label) {
  if (!btn) return;
  const orig = btn.textContent;
  btn.textContent = label;
  btn.classList.add("just-ok");
  setTimeout(() => {
    btn.textContent = orig;
    btn.classList.remove("just-ok");
  }, 1100);
}

// Single delegated click handler for the entire grid
$("#grid").addEventListener("click", async e => {
  if (e.target.id === "emptyclear") { clearAllFilters(); return; }
  if (e.target.classList.contains("morebtn")) {
    shown = Math.max(PAGE, renderedCount) + PAGE;
    render(false);
    return;
  }
  if (e.target.closest("a.dl")) return;

  // Tap-to-filter metadata
  const fcEl = e.target.closest("[data-filter-creator]");
  if (fcEl) {
    e.stopPropagation();
    fCreator = fcEl.dataset.filterCreator;
    fCat = ""; plView = null; spView = null;
    shown = 0; invalidateList(); buildFilters(); renderPlaylists(); render(true);
    showToast(`Filtered by creator: ${fCreator}`);
    return;
  }
  const ftEl = e.target.closest("[data-filter-tag]");
  if (ftEl) {
    e.stopPropagation();
    fTag = ftEl.dataset.filterTag;
    plView = null; spView = null;
    shown = 0; invalidateList(); buildFilters(); renderPlaylists(); render(true);
    showToast("Filtered by tag: #" + fTag);
    return;
  }
  const card = e.target.closest(".card");
  if (!card) return;
  const id = card.dataset.id;
  const x = byId.get(id);
  if (!x) return;
  if (selectMode) {
    e.stopPropagation();
    toggleSelectId(id);
    return;
  }

  const nxbtn = e.target.closest(".qnext");
  if (nxbtn) {
    e.stopPropagation();
    playNext(id);
    flashBtn(nxbtn, "✓ Next");
    showToast(`Playing next: "${x.title.slice(0, 40)}"`);
    return;
  }
  const qbtn = e.target.closest(".qadd");
  if (qbtn) {
    e.stopPropagation();
    addQueue(id);
    flashBtn(qbtn, "✓ Queued");
    showToast(`Queued "${x.title.slice(0, 42)}"`);
    return;
  }
  const offBtn = e.target.closest(".offadd");
  if (offBtn) {
    e.stopPropagation();
    toggleOfflineTrack(id, offBtn);
    return;
  }
  const kbtn = e.target.closest(".inboxk");
  if (kbtn) { e.stopPropagation(); markInbox(id, "kept", true); return; }
  const hbtn = e.target.closest(".inboxh");
  if (hbtn) { e.stopPropagation(); markInbox(id, "hidden", true); return; }
  const dlBtn = e.target.closest(".dlmenu");
  if (dlBtn) {
    e.stopPropagation();
    openDlMenu(dlBtn);
    return;
  }
  if (e.target.closest(".pladd")) {
    e.stopPropagation();
    addToPlaylist(id);
    return;
  }
  if (e.target.closest(".plrm")) {
    e.stopPropagation();
    const fromPl = plView;
    // Optimistic removal with Undo
    if (pls[fromPl]) pls[fromPl] = pls[fromPl].filter(i => i !== id);
    invalidateList();
    renderPlaylists();
    render(true);
    plAction({ action: "remove", name: fromPl, id }).catch(() => {});
    showToast(`Removed from "${fromPl}"`, () => {
      plAction({ action: "add", name: fromPl, id }).then(() => {
        invalidateList();
        render(true);
      });
    });
    return;
  }
  play(x);
});

// Swipe-right on track card to quick-queue (touch devices, never fights vertical scroll)
(() => {
  let swipeCard = null, sx = 0, sy = 0, locked = false, curDx = 0;
  const g = $("#grid");
  g.addEventListener("touchstart", e => {
    if (e.touches.length !== 1) return;
    const card = e.target.closest(".card");
    if (!card) return;
    swipeCard = card;
    sx = e.touches[0].clientX;
    sy = e.touches[0].clientY;
    locked = false;
    curDx = 0;
  }, { passive: true });

  g.addEventListener("touchmove", e => {
    if (!swipeCard || e.touches.length !== 1) return;
    const dx = e.touches[0].clientX - sx;
    const dy = e.touches[0].clientY - sy;
    if (!locked) {
      if (Math.abs(dy) > 12 && Math.abs(dy) > Math.abs(dx)) {
        swipeCard = null;
        return;
      }
      if (dx > 14 && dx > Math.abs(dy) * 1.6) {
        locked = true;
        swipeCard.classList.add("swiping");
      }
    }
    if (locked && dx > 0) {
      e.preventDefault();
      curDx = Math.min(dx, 92);
      swipeCard.style.transform = `translate3d(${curDx}px, 0, 0)`;
      swipeCard.classList.toggle("swipe-ready", curDx >= 72);
    }
  }, { passive: false });

  function finishSwipe() {
    if (!swipeCard) return;
    const card = swipeCard;
    const didTrigger = locked && curDx >= 72;
    swipeCard = null; locked = false; curDx = 0;
    card.classList.remove("swiping", "swipe-ready");
    card.style.transform = "";
    if (didTrigger) {
      const id = card.dataset.id;
      const x = byId.get(id);
      if (x) {
        addQueue(id);
        showToast(`Queued "${x.title.slice(0, 42)}"`);
      }
    }
  }
  g.addEventListener("touchend", finishSwipe, { passive: true });
  g.addEventListener("touchcancel", finishSwipe, { passive: true });
})();

$("#filtclear").onclick = clearAllFilters;

// ---------------------------------------------------------------- swipe-down sheet dismiss helper
function attachSwipeDismiss(sheetEl, scrollEl, onClose) {
  let sy = 0, dy = 0, tracking = false;
  sheetEl.addEventListener("touchstart", e => {
    if (e.touches.length !== 1) return;
    const sc = scrollEl ? scrollEl.scrollTop : 0;
    if (sc > 2) return;
    sy = e.touches[0].clientY;
    dy = 0;
    tracking = true;
  }, { passive: true });

  sheetEl.addEventListener("touchmove", e => {
    if (!tracking || e.touches.length !== 1) return;
    const sc = scrollEl ? scrollEl.scrollTop : 0;
    if (sc > 2) { tracking = false; sheetEl.style.transform = ""; return; }
    dy = e.touches[0].clientY - sy;
    if (dy > 8) {
      e.preventDefault();
      sheetEl.style.transition = "none";
      sheetEl.style.transform = `translate3d(0, ${dy}px, 0)`;
    }
  }, { passive: false });

  function end() {
    if (!tracking) return;
    tracking = false;
    sheetEl.style.transition = "";
    if (dy >= 90) {
      sheetEl.style.transform = "";
      onClose();
    } else {
      sheetEl.style.transform = "";
    }
    dy = 0;
  }
  sheetEl.addEventListener("touchend", end, { passive: true });
  sheetEl.addEventListener("touchcancel", end, { passive: true });
}

attachSwipeDismiss($("#queuesheet"), $("#queueList"), () => openSheet(false));
attachSwipeDismiss($("#npSheet"), $("#npSheet .np-body"), () => openNowPlaying(false));

// ---------------------------------------------------------------- player + Now Playing sheet + preloader
const audio = $("#audio");
const preloader = $("#preloader");

function clearPreloader() {
  preloadedId = null;
  preloader.removeAttribute("src");
}

function peekNextId() {
  if (queue.length) return queue[0];
  const nxt = pickNext();
  return nxt ? nxt.id : null;
}

function maybePreloadNext() {
  if (!cur || !audio.duration || !isFinite(audio.duration)) return;
  const rem = audio.duration - audio.currentTime;
  const frac = audio.currentTime / audio.duration;
  if (rem > 15 && frac < 0.85) return;
  const nextId = peekNextId();
  if (!nextId || nextId === cur.id || nextId === preloadedId) return;
  preloadedId = nextId;
  preloader.src = `/audio?id=${nextId}`;
  preloader.load();
}

function openNowPlaying(on) {
  if (on && !cur) return;
  npOpen = !!on;
  const sheet = $("#npSheet");
  const bg = $("#npBackdrop");
  sheet.style.transform = "";
  sheet.hidden = !npOpen;
  bg.hidden = !npOpen;
  if (npOpen) {
    syncNowPlayingMeta();
    updateProgressUI();
  }
  if (typeof syncGif === "function") syncGif();
}

const BASE_TITLE = document.title || "GhostBox";
let titleTrack = localStorage.getItem("gbtitletrack") !== "0"; // per-device: show now-playing in the tab title
let _titleFrame = null;
function applyTitle(t) {
  document.title = t;
  // iOS WebKit (Safari, Chrome, home-screen PWA) ignores plain document.title updates.
  // Mirror the title into a hidden iframe's document, which iOS does honour.
  const plat = navigator.platform || "";
  const iOS = /iP(hone|ad|od)/.test(plat) || (/Macintosh/.test(navigator.userAgent || "") && navigator.maxTouchPoints > 1);
  if (!iOS) return;
  try {
    if (!_titleFrame) {
      _titleFrame = document.createElement("iframe");
      _titleFrame.setAttribute("aria-hidden", "true");
      _titleFrame.tabIndex = -1;
      _titleFrame.style.cssText = "position:absolute;width:0;height:0;border:0;visibility:hidden";
      document.body.appendChild(_titleFrame);
    }
    _titleFrame.contentDocument.title = t;
  } catch (e) {}
}
function syncTitle() {
  const base = BASE_TITLE;
  applyTitle((titleTrack && cur) ? (audio.paused ? "⏸ " : "▶ ") + cur.title + " — " + base : base);
}
function syncTitleBtn() {
  const b = $("#titleBtn");
  if (!b) return;
  b.textContent = "Title Shows Track: " + (titleTrack ? "On" : "Off");
  b.setAttribute("aria-pressed", titleTrack ? "true" : "false");
}
if ($("#titleBtn")) $("#titleBtn").onclick = () => {
  titleTrack = !titleTrack;
  try { localStorage.setItem("gbtitletrack", titleTrack ? "1" : "0"); } catch (e) {}
  syncTitleBtn();
  syncTitle();
  showToast(titleTrack ? "Tab title shows the playing track" : "Tab title stays plain");
};
syncTitleBtn();

function syncNowPlayingMeta() {
  if (!cur) return;
  $("#npTitle").textContent = cur.title;
  const sub = $("#npSub");
  sub.innerHTML =
    `<span class="np-link" data-np-creator="${esc(cur.creator)}">${esc(cur.creator)}</span>` +
    (cur.cat ? `<span>·</span><span>${esc(cur.cat)}</span>` : "") +
    "";

  const wrap = $("#npArtWrap");
  const img = $("#npArt");
  $("#npArtMono").textContent = monogram(cur.creator);
  if (noArtFor(cur)) {
    wrap.classList.add("no-img");
  } else {
    wrap.classList.remove("no-img");
    setArtImmediate(img, cur.id, false, () => wrap.classList.add("no-img"));
  }
  syncBtns();
  if (typeof renderNpMarkers === "function") renderNpMarkers();
  if (typeof applyAudioFx === "function") applyAudioFx();
  if (typeof renderNpTags === "function") renderNpTags();
  if (typeof loadWaveformFor === "function") loadWaveformFor(cur.id);
  if (typeof syncOfflineBtn === "function") syncOfflineBtn();
}

$("#plExpandArea").onclick = () => openNowPlaying(true);
$("#plExpandArea").addEventListener("keydown", e => {
  if (e.key === "Enter" || e.code === "Space") { e.preventDefault(); openNowPlaying(true); }
});
$("#npClose").onclick = () => openNowPlaying(false);
$("#npBackdrop").onclick = () => openNowPlaying(false);
$("#npSub").addEventListener("click", e => {
  const cr = e.target.closest("[data-np-creator]");
  if (cr) {
    fCreator = cr.dataset.npCreator; fCat = ""; plView = null; spView = null;
    shown = 0; invalidateList(); buildFilters(); renderPlaylists(); render(true);
    openNowPlaying(false);
    showToast(`Filtered by creator: ${fCreator}`);
    return;
  }
});

function seekBy(deltaSec) {
  if (!audio.duration || !isFinite(audio.duration)) return;
  audio.currentTime = Math.min(Math.max(audio.currentTime + deltaSec, 0), audio.duration);
  updateProgressUI();
}
$("#npBack15").onclick = () => seekBy(-15);
$("#npFwd30").onclick = () => seekBy(30);
$("#npPrev").onclick = () => prevTrack();
$("#npPlay").onclick = () => togglePlay();
$("#npNext").onclick = () => $("#nextb").click();
$("#npShuf").onclick = () => $("#shufb").click();
$("#npRep").onclick = () => $("#repeatb").click();
$("#npSleep").onclick = () => $("#sleepb").click();
$("#npFav").onclick = () => $("#fav").click();
$("#npQueue").onclick = () => { openNowPlaying(false); openSheet(true); };

$("#npSpeeds").addEventListener("click", e => {
  const b = e.target.closest("[data-rate]");
  if (!b) return;
  rate = parseFloat(b.dataset.rate) || 1;
  localStorage.setItem("gbrate", String(rate));
  audio.playbackRate = rate;
  syncBtns();
});

function play(x, pos) {
  if (fadeIv) { clearInterval(fadeIv); fadeIv = null; audio.volume = 1; }
  const prevId = cur ? cur.id : null;
  if (prevId && x && prevId !== x.id) telFinalize(prevId, audio.currentTime);
  cur = x;
  endHoldArmed = false;
  if (typeof loadHeat === "function") loadHeat(x.id);
  if (!navSuppress) {
    navHist = navHist.slice(0, navPos + 1);
    if (navHist[navHist.length - 1] !== x.id) navHist.push(x.id);
    if (navHist.length > 100) navHist.shift();
    navPos = navHist.length - 1;
  }
  if (prevId && prevId !== x.id) { clearAB(false); patchCard(prevId); }
  patchCard(x.id);
  clearPreloader();

  pendingSeekId = (pos && pos > 0) ? x.id : null;
  pendingSeekPos = pos || 0;

  audio.src = `/audio?id=${x.id}`;
  audio.playbackRate = rate;
  if (noArtFor(x)) {
    const ma = $("#art");
    if (ma) { ma.dataset.artId = x.id; ma.style.opacity = ""; ma.src = monoSvgUri(x.creator); }
  } else {
    setArtImmediate($("#art"), x.id, false, () => { const a = $("#art"); if (a) a.src = monoSvgUri(x.creator); });
  }

  updateMediaSession(x);
  if (captionsOn) loadCaptions(x.id); else { capFor = null; capSegs = []; }

  $("#ptitle").textContent = x.title;
  $("#psub").textContent = `${x.creator} · ${x.cat}`;
  syncTitle();
  $("#player").classList.add("on");
  document.body.classList.add("has-player");
  if (npOpen) syncNowPlayingMeta();

  armPlayCount(x.id);
  audio.play().catch(() => {});
  fetch(`/api/history?id=${x.id}`).catch(() => {});
  DATA.state.recent = DATA.state.recent || [];
  DATA.state.recent.unshift(x.id);
  DATA.state.recent = DATA.state.recent.slice(0, 200);
  patchCard(x.id);
  if (pos && pos > 0) saveProgress(pos);
  if (typeof syncTrackHash === "function") syncTrackHash();
  renderPlaylists();
  syncBtns();
  setPlayBtn();
}

function togglePlay() {
  if (audio.paused) {
    endHoldArmed = false;
    if (audio.duration && isFinite(audio.duration) && audio.currentTime >= audio.duration - 0.2) audio.currentTime = 0;
    audio.play().catch(() => {});
  } else {
    audio.pause();
  }
}
function setPlayBtn() {
  $("#playb").innerHTML = audio.paused ? ICON.play : ICON.pause;
  $("#npPlay").innerHTML = audio.paused ? ICON.playLg : ICON.pauseLg;
}

function saveProgress(pos) {
  if (!cur) return;
  lastSaved = Date.now();
  const p = pos ?? audio.currentTime;
  fetch("/api/progress", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ client: clientId, id: cur.id, pos: p })
  }).catch(() => {});
}

// rAF-throttled progress bar updates (mini player + Now Playing sheet + per-card bar + preloader)
let progRaf = 0;
function updateProgressUI() {
  progRaf = 0;
  if (scrubActive) return; // the scrubbed bar is being previewed by the pointer handler
  if (!audio.duration || !isFinite(audio.duration)) return;
  const t = audio.currentTime;
  const dur = audio.duration;
  const frac = Math.min(Math.max(t / dur, 0), 1);

  $("#progfill").style.transform = `scaleX(${frac})`;
  const w = $("#progwrap").clientWidth || 0;
  const thm = $("#progthumb"); thm.style.transform = `translate3d(${(frac * w - (thm.offsetWidth || 12) / 2).toFixed(1)}px, -50%, 0)`;
  $("#tcur").textContent = fmt(t);

  if (npOpen) {
    $("#npProgFill").style.transform = `scaleX(${frac})`;
    const nw = $("#npProgWrap").clientWidth || 0;
    const nth = $("#npProgThumb"); nth.style.transform = `translate3d(${(frac * nw - (nth.offsetWidth || 3) / 2).toFixed(1)}px, -50%, 0)`;
    $("#npCur").textContent = fmt(t);
    $("#npRem").textContent = fmtRem(t, dur);
  }

  if (npOpen && typeof drawWaveform === "function") drawWaveform();
  if (chainActive && typeof checkSampleChain === "function") checkSampleChain();
  if (typeof maybeTriggerCrossfade === "function") maybeTriggerCrossfade();
  if (cur) setTrackProg(cur.id, t, dur, false);
  maybePreloadNext();
  if (Date.now() - lastSaved > 5000) saveProgress();
}

audio.addEventListener("timeupdate", () => {
  enforceAbLoop();
  if (!progRaf) progRaf = requestAnimationFrame(updateProgressUI);
});
audio.addEventListener("loadedmetadata", () => {
  $("#tdur").textContent = fmt(audio.duration);
  if (npOpen) $("#npRem").textContent = fmtRem(0, audio.duration);
  syncAB();
  if (pendingSeekId && cur && cur.id === pendingSeekId && pendingSeekPos > 0) {
    audio.currentTime = Math.min(pendingSeekPos, audio.duration || pendingSeekPos);
  }
  pendingSeekId = null;
  pendingSeekPos = 0;
  if (typeof syncTrackHash === "function") syncTrackHash();
});
audio.addEventListener("ended", () => {
  if (endHoldArmed) { endHoldArmed = false; audio.pause(); return; }
  if (abActive()) {
    audio.currentTime = loopA;
    audio.play().catch(() => {});
    startAbWatch();
    return;
  }
  if (cur) setTrackProg(cur.id, audio.duration || cur.dur || 1, audio.duration || cur.dur || 1, true);
  onEnded();
});
audio.addEventListener("play", () => startAbWatch());
audio.addEventListener("seeked", () => { enforceAbLoop(); startAbWatch(); });
audio.addEventListener("play", setPlayBtn);
audio.addEventListener("pause", () => { setPlayBtn(); saveProgress(); });

// Reusable pointer-drag scrubber binder
function bindScrubber(wrapEl) {
  let dragging = false, rect = null, pendingFrac = 0;
  const isNp = wrapEl.id === "npProgWrap";
  function preview(frac) {
    const dur = audio.duration || 0;
    const t = frac * dur;
    if (isNp) {
      $("#npProgFill").style.transform = `scaleX(${frac})`;
      const w = wrapEl.clientWidth || 0;
      const nth2 = $("#npProgThumb"); nth2.style.transform = `translate3d(${(frac * w - (nth2.offsetWidth || 3) / 2).toFixed(1)}px, -50%, 0)`;
      $("#npCur").textContent = fmt(t);
      $("#npRem").textContent = fmtRem(t, dur);
    } else {
      $("#progfill").style.transform = `scaleX(${frac})`;
      const w = $("#progwrap").clientWidth || 0;
      $("#progthumb").style.transform = `translate3d(${(frac * w - 6).toFixed(1)}px, -50%, 0)`;
      $("#tcur").textContent = fmt(t);
    }
  }
  function commit(frac) {
    if (!audio.duration || !isFinite(audio.duration)) return;
    const dur = audio.duration;
    const target = frac * dur;
    // Dragging into the final seconds used to jump straight to "ended" and skip to the
    // next track. Park just before the end on this track instead.
    if (target >= dur - 1.5) {
      audio.pause();
      audio.currentTime = Math.max(0, dur - 0.05);
      endHoldArmed = true;
      updateProgressUI();
      return;
    }
    endHoldArmed = false;
    audio.currentTime = target;
    updateProgressUI();
  }
  function fracAt(cx) {
    if (!rect || !rect.width) return 0;
    return Math.min(Math.max((cx - rect.left) / rect.width, 0), 1);
  }
  wrapEl.addEventListener("pointerdown", e => {
    if (!audio.duration || !isFinite(audio.duration)) return;
    dragging = true;
    scrubActive = true;
    rect = wrapEl.getBoundingClientRect();
    pendingFrac = fracAt(e.clientX);
    preview(pendingFrac);
    try { wrapEl.setPointerCapture(e.pointerId); } catch (err) {}
  });
  wrapEl.addEventListener("pointermove", e => {
    if (!dragging) return;
    pendingFrac = fracAt(e.clientX);
    preview(pendingFrac);
  });
  function end() {
    if (!dragging) return;
    dragging = false; scrubActive = false; rect = null;
    commit(pendingFrac);
  }
  wrapEl.addEventListener("pointerup", end);
  wrapEl.addEventListener("pointercancel", end);
}
bindScrubber($("#progwrap"));
bindScrubber($("#npProgWrap"));

// ---- queue / next / repeat / shuffle
function prevTrack() {
  // standard player rule: past 5 s -> restart the current track first,
  // within the first 5 s -> step back to the previous track
  if (audio.currentTime > 5) {
    audio.currentTime = 0;
    updateProgressUI();
    return;
  }
  for (let i = navPos - 1; i >= 0; i--) {
    const x = byId.get(navHist[i]);
    if (x && (!cur || x.id !== cur.id)) {
      navPos = i;
      navSuppress = true;
      if (typeof playVia !== "undefined") playVia = "back";
      try { play(x); } finally { navSuppress = false; }
      updateProgressUI();
      return;
    }
  }
  // no earlier track in this session: behave like before (restart)
  audio.currentTime = 0;
  updateProgressUI();
}

function nextUp() {
  if (!queue.length) return false;
  const id = queue.shift();
  saveQueue();
  renderQueue();
  const x = byId.get(id);
  if (x) { play(x); return true; }
  return nextUp();
}

function pickNext() {
  const list = currentList();
  if (!list.length) return null;
  if (shuf && list.length > 1) {
    const others = list.filter(x => !cur || x.id !== cur.id);
    if (!smartShuffle && !djMode) return others[Math.floor(Math.random() * others.length)];
    if (djMode && djModel) {
      // DJ: weight by score, gently favour unplayed, never pick hard dislikes
      const cand = others.filter(x => djScore(x.id) >= 0);
      if (!cand.length) return others[Math.floor(Math.random() * others.length)];
      // exploration: now and then try an unheard track
      if (Math.random() < 0.08) {
        const fresh = cand.filter(x => !(Number(((DATA.state && DATA.state.plays) || {})[x.id]) || 0));
        if (fresh.length) return fresh[Math.floor(Math.random() * fresh.length)];
      }
      // next-track Markov: if this track usually leads somewhere, follow it over half the time
      const mk = djModel.next && cur && djModel.next[cur.id];
      if (Array.isArray(mk) && mk.length && Math.random() < 0.55) {
        const inCand = new Map(cand.map(x => [x.id, x]));
        const opts = mk.filter(([nid]) => inCand.has(nid));
        if (opts.length) {
          let tot = 0;
          const ws = opts.map(([, c]) => { const v = Math.max(1, Number(c) || 1); tot += v; return v; });
          let r = Math.random() * tot;
          for (let i = 0; i < opts.length; i++) { r -= ws[i]; if (r <= 0) return inCand.get(opts[i][0]); }
          return inCand.get(opts[opts.length - 1][0]);
        }
      }
      const plays2 = (DATA.state && DATA.state.plays) || {};
      let total2 = 0;
      const w2 = cand.map(x => {
        const s = Math.max(0.02, djScore(x.id));
        const favB = favSet.has(x.id) ? 1.25 : 1; // favourites lift a pick a bit further
        const v = s * s * favB * (0.6 + 0.8 / (1 + (Number(plays2[x.id]) || 0)));
        total2 += v;
        return v;
      });
      let r2 = Math.random() * total2;
      for (let i = 0; i < cand.length; i++) { r2 -= w2[i]; if (r2 <= 0) return cand[i]; }
      return cand[cand.length - 1];
    }
    // smart shuffle: weight 1/(1+plays) so fresh tracks surface first
    const plays = (DATA.state && DATA.state.plays) || {};
    let total = 0;
    const w = others.map(x => { const v = 1 / (1 + (Number(plays[x.id]) || 0)); total += v; return v; });
    let r = Math.random() * total;
    for (let i = 0; i < others.length; i++) { r -= w[i]; if (r <= 0) return others[i]; }
    return others[others.length - 1];
  }
  const i = cur ? list.findIndex(e => e.id === cur.id) : -1;
  if (i >= 0) {
    if (i + 1 < list.length) return list[i + 1];
    if (rep === "all") return list[0];
    return null;
  }
  return list[0];
}

function onEnded() {
  if (typeof playVia !== "undefined") playVia = "auto";
  if (sleepMode === "eot") { sleepMode = "off"; syncBtns(); showToast("Sleep timer: paused at end of track"); return; }
  if (rep === "one") { if (cur) armPlayCount(cur.id); audio.currentTime = 0; audio.play(); return; }
  if (nextUp()) return;
  const nxt = pickNext();
  if (nxt) play(nxt);
}

$("#nextb").onclick = () => { if (cur) telPush({ event: "skip_next", id: cur.id, pos: Math.round(audio.currentTime * 10) / 10 }); if (typeof playVia !== "undefined") playVia = "next"; if (!nextUp()) { const n = pickNext(); if (n) play(n); } };
$("#prevb").onclick = () => prevTrack();
$("#playb").onclick = () => togglePlay();

function syncBtns() {
  $("#shufb").classList.toggle("on", shuf);
  $("#npShuf").classList.toggle("on", shuf);

  const repIcon = rep === "one" ? ICON.repeat1 : ICON.repeat;
  $("#repeatb").innerHTML = repIcon;
  $("#repeatb").classList.toggle("on", rep !== "off");
  $("#npRep").innerHTML = repIcon;
  $("#npRep").classList.toggle("on", rep !== "off");

  $("#speedb").textContent = (rate === 1 ? "1×" : rate + "×");
  $("#speedb").classList.toggle("on", rate !== 1);
  document.querySelectorAll("#npSpeeds .spd-btn").forEach(b => {
    b.classList.toggle("on", parseFloat(b.dataset.rate) === rate);
  });

  $("#sleepb").classList.toggle("on", !!sleepAt);
  $("#npSleep").classList.toggle("on", !!sleepAt);
  if (!sleepAt) {
    $("#sleepb").innerHTML = ICON.moon;
    $("#npSleep").innerHTML = ICON.moon;
  }

  const isFav = !!(cur && favSet.has(cur.id));
  $("#fav").classList.toggle("on", isFav);
  $("#fav").innerHTML = isFav ? ICON.starOn : ICON.star;
  $("#npFav").classList.toggle("on", isFav);
  $("#npFav").innerHTML = isFav ? ICON.starOn : ICON.star;

  if ($("#npThumbUp")) {
    const rv = cur ? (ratings.get(cur.id) || 0) : 0;
    $("#npThumbUp").classList.toggle("on", rv === 1);
    $("#npThumbUp").innerHTML = rv === 1 ? ICON.thumbUpOn : ICON.thumbUp;
    $("#npThumbDown").classList.toggle("on", rv === -1);
    $("#npThumbDown").innerHTML = rv === -1 ? ICON.thumbDownOn : ICON.thumbDown;
  }
}

$("#shufb").onclick = () => { shuf = !shuf; localStorage.setItem("gbshuf", shuf ? "1" : "0"); syncBtns(); };
$("#repeatb").onclick = () => {
  rep = rep === "off" ? "all" : rep === "all" ? "one" : "off";
  localStorage.setItem("gbrep", rep);
  syncBtns();
};
$("#speedb").onclick = () => {
  const rates = [1, 1.25, 1.5, 2, 0.75];
  rate = rates[(rates.indexOf(rate) + 1) % rates.length];
  localStorage.setItem("gbrate", String(rate));
  audio.playbackRate = rate;
  syncBtns();
};
$("#sleepb").onclick = () => {
  const mins = [0, 15, 30, 45, 60, 90];
  const curMin = sleepAt ? Math.round((sleepAt - Date.now()) / 60000) : 0;
  let nextMin = mins.find(m => m > curMin);
  if (nextMin === undefined) nextMin = 0;
  sleepAt = nextMin ? Date.now() + nextMin * 60000 : 0;
  if (sleepTimer) { clearInterval(sleepTimer); sleepTimer = null; }
  if (sleepAt) sleepTimer = setInterval(sleepTick, 1000);
  sleepTick();
  showToast(nextMin ? `Sleep timer: ${nextMin} min` : "Sleep timer off");
};
function sleepTick() {
  if (!sleepAt) { syncBtns(); return; }
  const left = sleepAt - Date.now();
  if (left <= 0) {
    clearInterval(sleepTimer); sleepTimer = null; sleepAt = 0;
    fadeOutAndPause();
    return;
  }
  const m = Math.floor(left / 60000), s = Math.floor((left % 60000) / 1000);
  const label = m ? m + "m" : s + "s";
  for (const sel of ["#sleepb", "#npSleep"]) {
    const el = $(sel);
    const sp = el.querySelector("span");
    if (sp) { if (sp.textContent !== label) sp.textContent = label; }
    else el.innerHTML = ICON.moon + `<span>${label}</span>`;
    el.classList.add("on");
  }
}
function fadeOutAndPause() {
  const startVol = audio.volume;
  const targetId = cur ? cur.id : null;
  let step = 0;
  fadeIv = setInterval(() => {
    if (!cur || cur.id !== targetId) { clearInterval(fadeIv); fadeIv = null; audio.volume = 1; return; }
    step++;
    audio.volume = Math.max(0, startVol * (1 - step / 40));
    if (step >= 40) {
      clearInterval(fadeIv); fadeIv = null;
      audio.pause();
      audio.volume = startVol;
      syncBtns();
    }
  }, 250);
}

// ---------------------------------------------------------------- queue sheet
function addQueue(id) {
  if (!queue.includes(id)) queue.push(id);
  saveQueue();
  clearPreloader();
  renderQueue();
}
// Insert as the very next track (front of the FIFO queue); if nothing is playing, just play it.
function playNext(id) {
  const x = byId.get(id);
  if (!x) return;
  if (!cur) { play(x); return; }
  const at = queue.indexOf(id);
  if (at !== -1) queue.splice(at, 1);
  queue.unshift(id);
  saveQueue();
  clearPreloader();
  renderQueue();
}
function saveQueue() { localStorage.setItem("gbqueue", JSON.stringify(queue)); }
function renderQSum() {
  const total = queue.reduce((a, id) => a + ((byId.get(id) || {}).dur || 0), 0);
  $("#qsum").textContent = total ? "· " + fmt(total) : "";
}
function renderQueue() {
  $("#qcount").textContent = queue.length;
  renderQSum();
  const el = $("#queueList");
  el.innerHTML = queue.map((id, i) => {
    const x = byId.get(id); if (!x) return "";
    return `<div class="qitem" draggable="true" data-i="${i}">
      <span class="qgrip">⋮⋮</span>
      <img loading="lazy" decoding="async" width="28" height="28" src="${noArtFor(x) ? monoSvgUri(x.creator) : artUrl(x.id, true)}" onerror="this.onerror=null;this.src='${monoSvgUri(x.creator)}'" alt="">
      <span class="qtitle">${esc(x.title)}</span>
      <span class="qmeta">${esc(x.creator)}</span>
      <button class="mini qplay" type="button" data-i="${i}">▶</button>
      <button class="mini qrm" type="button" data-i="${i}">✕</button></div>`;
  }).join("") || '<div style="color:var(--mut);font-size:12px;padding:8px">Empty — use + Queue or swipe right on any card</div>';
}

let qDragFrom = -1;
$("#queueList").addEventListener("click", e => {
  const qp = e.target.closest(".qplay");
  if (qp) {
    const i = +qp.dataset.i;
    const id = queue[i];
    queue.splice(i, 1); saveQueue(); clearPreloader(); renderQueue();
    const x = byId.get(id); if (x) play(x);
    return;
  }
  const qr = e.target.closest(".qrm");
  if (qr) {
    const idx = +qr.dataset.i;
    const removed = queue.splice(idx, 1)[0];
    saveQueue(); clearPreloader(); renderQueue();
    const x = byId.get(removed);
    showToast(`Removed "${(x ? x.title : "track").slice(0, 36)}" from queue`, () => {
      queue.splice(idx, 0, removed);
      saveQueue(); clearPreloader(); renderQueue();
    });
  }
});
$("#queueList").addEventListener("dragstart", e => {
  const item = e.target.closest(".qitem"); if (!item) return;
  qDragFrom = +item.dataset.i;
  e.dataTransfer.effectAllowed = "move";
  item.classList.add("dragging");
});
$("#queueList").addEventListener("dragend", e => {
  const item = e.target.closest(".qitem"); if (item) item.classList.remove("dragging");
  qDragFrom = -1;
});
$("#queueList").addEventListener("dragover", e => {
  if (e.target.closest(".qitem")) e.preventDefault();
});
$("#queueList").addEventListener("drop", e => {
  const item = e.target.closest(".qitem"); if (!item) return;
  e.preventDefault();
  const to = +item.dataset.i;
  if (qDragFrom < 0 || qDragFrom === to) return;
  const [m] = queue.splice(qDragFrom, 1);
  queue.splice(to, 0, m);
  saveQueue(); clearPreloader(); renderQueue();
});

function openSheet(on) {
  $("#queuesheet").style.transform = "";
  $("#queuesheet").classList.toggle("open", on);
  $("#sheetbackdrop").classList.toggle("on", on);
}
$("#qbtn").onclick = () => openSheet(true);
$("#qclose").onclick = () => openSheet(false);
$("#sheetbackdrop").onclick = () => openSheet(false);
$("#qclear").onclick = () => {
  if (!queue.length) return;
  const snapshot = [...queue];
  queue = [];
  saveQueue(); clearPreloader(); renderQueue();
  showToast(`Queue cleared (${snapshot.length} tracks)`, () => {
    queue = snapshot;
    saveQueue(); clearPreloader(); renderQueue();
  });
};
$("#qshuffle").onclick = () => {
  for (let i = queue.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    [queue[i], queue[j]] = [queue[j], queue[i]];
  }
  saveQueue(); clearPreloader(); renderQueue();
  showToast("Queue shuffled");
};

function playAll(list) {
  if (typeof playVia !== "undefined") playVia = "playall";
  if (!list.length) return;
  const l = [...list];
  if (shuf) {
    for (let i = l.length - 1; i > 0; i--) {
      const j = Math.floor(Math.random() * (i + 1));
      [l[i], l[j]] = [l[j], l[i]];
    }
  }
  queue = l.slice(1).map(x => x.id);
  saveQueue(); clearPreloader(); renderQueue();
  play(l[0]);
}

function rouletteFrom(pool) {
  if (typeof playVia !== "undefined") playVia = "roulette";
  if (!pool.length) return;
  const hist = new Set((DATA.state.recent || []).slice(0, 40));
  const fresh = pool.filter(x => !hist.has(x.id));
  const pickPool = fresh.length ? fresh : pool;
  play(pickPool[Math.floor(Math.random() * pickPool.length)]);
}
$("#roulette").onclick = () => rouletteFrom(currentList());
$("#rouletteall").onclick = () => rouletteFrom(DATA.items);
$("#playall").onclick = () => playAll(currentList());

// ---------------------------------------------------------------- optimistic favs
$("#fav").onclick = async () => {
  if (!cur) return;
  const target = cur;
  const on = !favSet.has(target.id);
  // Instant optimistic UI update
  on ? favSet.add(target.id) : favSet.delete(target.id);
  syncBtns();
  buildFilters();
  if (fFav) { invalidateList(); render(true); }
  else patchCard(target.id);
  showToast(on ? "Added to Favourites" : "Removed from Favourites");

  telPush({ event: "fav", id: target.id, on: on ? 1 : 0 });
  if (on && autoOfflineFav && !offlineIds.has(target.id)) saveTracksOffline([target.id], true);
  try {
    const fr = await fetch(`/api/fav?id=${target.id}&on=${on ? 1 : 0}`);
    if (!fr.ok) throw new Error("HTTP " + fr.status);
  } catch (e) {
    if ((e instanceof TypeError) || !serverReachable || offlineMode) {
      // network-level failure: queued for replay, keep the optimistic UI
      showToast((on ? "Added to Favourites" : "Removed from Favourites") + " — will sync offline");
      return;
    }
    // Revert cleanly on a real server error
    on ? favSet.delete(target.id) : favSet.add(target.id);
    syncBtns();
    buildFilters();
    patchCard(target.id);
    showToast("Failed to update favourite");
  }
};

// Debounced search
let qTimer = null;
$("#q").addEventListener("input", e => {
  syncQClear();
  clearTimeout(qTimer);
  qTimer = setTimeout(() => {
    q = e.target.value;
    shown = 0;
    invalidateList();
    render(true);
    syncCapHits(e.target.value);
  }, 110);
});

function syncQClear() {
  const b = $("#qclear");
  if (b) b.hidden = !($("#q") && $("#q").value.length);
}
syncQClear();
if ($("#qclear")) {
  $("#qclear").addEventListener("click", () => {
    clearTimeout(qTimer);
    const inp = $("#q");
    inp.value = "";
    q = "";
    shown = 0;
    invalidateList();
    render(true);
    syncQClear();
    inp.focus();
  });
}

// ---------------------------------------------------------------- playlists + smart
async function plAction(body) {
  const r = await fetch("/api/playlist", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body)
  });
  const d = await r.json();
  if (d.playlists) pls = d.playlists;
  renderPlaylists();
  return d;
}
async function smartAction(body) {
  const r = await fetch("/api/smartplaylist", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body)
  });
  const d = await r.json();
  if (d.smartplaylists) spls = d.smartplaylists;
  renderPlaylists();
  return d;
}

function renderPlaylists() {
  const el = $("#plchips");
  const names = Object.keys(pls);
  const offIcon = ids => (ids.length && ids.every(i => offlineIds.has(i)))
    ? '<span class="pl-off offok" title="All saved offline">✓</span>'
    : '<span class="pl-off" title="Save playlist offline">↓</span>';
  let html = names.map(n =>
    `<button type="button" class="chip plchip ${plView === n ? "on" : ""}" data-pl="${esc(n)}">${esc(n)} (${(pls[n] || []).length})${offIcon(pls[n] || [])}</button>`
  ).join("");
  html += spls.map(s => {
    const ids = smartList(s.name).map(x => x.id);
    return `<button type="button" class="chip plchip spchip${s.rule && s.rule.auto ? " autochip" : ""} ${spView === s.name ? "on" : ""}" data-sp="${esc(s.name)}">${s.rule && s.rule.auto ? '<span class="auto-badge">AUTO</span>' : "Smart: "}${esc(s.name)} (${smartList(s.name).length})${offIcon(ids)}</button>`;
  }).join("");
  el.innerHTML = html || '<span style="color:var(--mut);font-size:12px">None yet</span>';
  { const pc = document.getElementById("plCount"); if (pc) pc.textContent = "(" + (names.length + spls.length) + ")"; }
}

$("#plchips").addEventListener("click", e => {
  const offBtn = e.target.closest(".pl-off");
  if (offBtn) {
    const chip = offBtn.closest("[data-pl], [data-sp]");
    if (chip) {
      const n = chip.dataset.pl || chip.dataset.sp;
      const ids = chip.dataset.pl !== undefined ? (pls[n] || []).slice() : smartList(n).map(x => x.id);
      if (!ids.length) { showToast(`"${n}" is empty`); return; }
      saveTracksOffline(ids);
    }
    return;
  }
  const pdl = e.target.closest("[data-pldl]");
  if (pdl) {
    const n = pdl.dataset.pldl;
    const ids = (pls[n] || []).slice();
    if (!ids.length) { showToast(`"${n}" is empty`); return; }
    saveTracksOffline(ids);
    return;
  }
  const spdl = e.target.closest("[data-spldl]");
  if (spdl) {
    const n = spdl.dataset.spldl;
    const ids = smartList(n).map(x => x.id);
    if (!ids.length) { showToast(`"${n}" is empty`); return; }
    saveTracksOffline(ids);
    return;
  }
  const pl = e.target.closest("[data-pl]");
  if (pl) {
    plView = (plView === pl.dataset.pl) ? null : pl.dataset.pl;
    spView = null; shown = 0; invalidateList(); renderPlaylists(); render(true);
    return;
  }
  const sp = e.target.closest("[data-sp]");
  if (sp) {
    spView = (spView === sp.dataset.sp) ? null : sp.dataset.sp;
    plView = null; shown = 0; invalidateList(); renderPlaylists(); render(true);
  }
});

function addToPlaylist(id, ids) {
  const dlg = $("#pldlg");
  bulkAddIds = (ids && ids.length) ? ids : null;
  dlg.dataset.id = id || "";
  const bulkN = bulkAddIds ? bulkAddIds.length : 0;
  $("#pldlgTitle").textContent = bulkN ? `Add ${bulkN} to Playlist` : (id ? "Add To Playlist" : "New Playlist");
  const names = Object.keys(pls);
  const el = $("#pldlgList");
  el.innerHTML = (id || bulkN)
    ? (names.map(n => `<button type="button" class="chip plpick" data-name="${esc(n)}">${esc(n)} (${(pls[n] || []).length})</button>`).join("")
       || '<span style="font-size:12px;color:var(--mut)">No playlists yet — type a name below</span>')
    : "";
  $("#pldlgName").value = "";
  if (typeof dlg.showModal === "function") dlg.showModal(); else dlg.setAttribute("open", "");
  setTimeout(() => $("#pldlgName").focus(), 30);
}
$("#pldlgList").addEventListener("click", async e => {
  const b = e.target.closest(".plpick"); if (!b) return;
  const dlg = $("#pldlg");
  const name = b.dataset.name;
  if (bulkAddIds && bulkAddIds.length) {
    const ids = bulkAddIds; bulkAddIds = null;
    await plAction({ action: "addmany", name, ids });
    dlg.close();
    showToast(`Added ${ids.length} tracks to "${name}"`);
  } else if (batchPlMode && selectedIds.size) {
    const ids = [...selectedIds];
    await plAction({ action: "addmany", name, ids });
    const n = ids.length;
    batchPlMode = false;
    dlg.close();
    showToast(`Added ${n} tracks to "${name}"`);
  } else {
    await plAction({ action: "add", name, id: dlg.dataset.id });
    dlg.close();
    showToast(`Added to "${name}"`);
  }
});
$("#pldlgCancel").onclick = () => $("#pldlg").close();
$("#pldlgOk").onclick = async () => {
  const name = $("#pldlgName").value.trim();
  if (!name) return;
  const dlg = $("#pldlg");
  const id = dlg.dataset.id;
  if (bulkAddIds && bulkAddIds.length) {
    const ids = bulkAddIds; bulkAddIds = null;
    await plAction({ action: "addmany", name, ids });
    dlg.close();
    showToast(`Added ${ids.length} tracks to "${name}"`);
  } else if (batchPlMode && selectedIds.size) {
    const ids = [...selectedIds];
    await plAction({ action: "addmany", name, ids });
    const n = ids.length;
    batchPlMode = false;
    dlg.close();
    showToast(`Added ${n} tracks to "${name}"`);
  } else {
    await plAction(id ? { action: "add", name, id } : { action: "create", name });
    dlg.close();
    showToast(id ? `Added to "${name}"` : `Created playlist "${name}"`);
  }
};
$("#pldlgName").addEventListener("keydown", e => { if (e.key === "Enter") { e.preventDefault(); $("#pldlgOk").click(); } });
$("#newpl").onclick = () => addToPlaylist("");

$("#newsmart").onclick = () => {
  const sc = $("#smcreator"), sk = $("#smcat");
  const crs = [...new Set(DATA.items.map(x => x.creator))].sort();
  const cats = [...new Set(DATA.items.map(x => x.cat))].sort();
  const fill = (el, opts, label) => {
    el.innerHTML = `<option value="">${label}</option>` + opts.map(o => `<option value="${esc(o)}">${esc(o)}</option>`).join("");
  };
  fill(sc, crs, "Any Creator"); fill(sk, cats, "Any Category");
  ["smname", "smmin", "smmax", "smlimit", "smtag", "smplays", "smadded"].forEach(i => { const el = $("#" + i); if (el) el.value = ""; });
  $("#smthumb").value = "";
  $("#smnever").checked = false; $("#smfav").checked = false; $("#smdj").checked = false;
  const d = $("#smartdlg");
  if (typeof d.showModal === "function") d.showModal(); else d.setAttribute("open", "");
};
$("#newdjmix").onclick = async () => {
  const nm = "DJ Mix " + new Date().toLocaleDateString();
  await smartAction({ action: "create", name: nm, rule: { dj: true, limit: 25 } });
  showToast(`Saved dynamic DJ mix "${nm}"`);
};
$("#smcancel").onclick = () => $("#smartdlg").close();
$("#smok").onclick = async () => {
  const name = $("#smname").value.trim();
  if (!name) return;
  const rule = {
    creator: $("#smcreator").value || undefined,
    cat: $("#smcat").value || undefined,
    min: parseFloat($("#smmin").value) || undefined,
    max: parseFloat($("#smmax").value) || undefined,
    limit: parseInt($("#smlimit").value) || undefined,
    never: $("#smnever").checked || undefined,
    fav: $("#smfav").checked || undefined,
    tag: $("#smtag").value.trim() || undefined,
    thumb: parseInt($("#smthumb").value) || undefined,
    plays: parseInt($("#smplays").value) || undefined,
    added: parseInt($("#smadded").value) || undefined,
    dj: $("#smdj").checked || undefined
  };
  await smartAction({ action: "create", name, rule });
  $("#smartdlg").close();
  showToast(`Saved smart playlist "${name}"`);
};

// ---------------------------------------------------------------- new + resume + scroll
async function checkNew() {
  const since = localStorage.getItem("lastvisit") || 0;
  if (!since) {
    // First visit: nothing to compare against; skip the request entirely.
    localStorage.setItem("lastvisit", Math.floor(Date.now() / 1000));
    return;
  }
  try {
    const r = await fetch(`/api/new?since=${since}`);
    if (!r.ok) return;
    const d = await r.json();
    if (d.items && d.items.length) {
      const bar = $("#newbar");
      bar.innerHTML = `<div class="strip new-strip"><span class="strip-badge">NEW</span><span class="strip-meta">${d.items.length} since your last visit</span><span class="strip-links">` +
        d.items.slice(0, 3).map(x => `<a class="new-link" data-play="${esc(x.id)}" title="${esc(x.title)}">${esc(x.title)}</a>`).join("") +
        (d.items.length > 3 ? `<span class="strip-more">+${d.items.length - 3} more</span>` : "") + "</span></div>";
    }
    localStorage.setItem("lastvisit", Math.floor(Date.now() / 1000));
  } catch (e) {}
}
$("#newbar").addEventListener("click", e => {
  const a = e.target.closest("[data-play]");
  if (a) { const x = byId.get(a.dataset.play); if (x) play(x); }
});

async function fetchProgress() {
  try {
    const r = await fetch(`/api/progress?client=${encodeURIComponent(clientId)}`);
    if (!r.ok) return;
    const d = await r.json();
    const p = d.progress;
    if (p && p.id && byId.has(p.id) && p.pos > 5) {
      const x = byId.get(p.id);
      setTrackProg(x.id, p.pos, x.dur || 0, false);
      const bar = $("#resumebar");
      bar.innerHTML = `<div class="strip resume"><b>RESUME</b> <span>${esc(x.title.slice(0, 60))}</span> at ${fmt(p.pos)} <button id="resumego" class="mini" type="button">▶ Resume</button> <button id="resumex" class="mini" type="button">✕</button></div>`;
      $("#resumego").onclick = () => { play(x, p.pos); bar.innerHTML = ""; };
      $("#resumex").onclick = () => { bar.innerHTML = ""; };
    }
  } catch (e) {}
}

let scrollRaf = 0;
window.addEventListener("scroll", () => {
  if (scrollRaf) return;
  scrollRaf = requestAnimationFrame(() => {
    scrollRaf = 0;
    if (window.innerHeight + window.scrollY >= document.body.offsetHeight - 500) {
      const list = currentList();
      if (renderedCount < list.length) {
        shown = renderedCount + PAGE;
        render(false);
      }
    }
  });
}, { passive: true });

// ---------------------------------------------------------------- add creator
function setAddStat(state, text) {
  const el = $("#addstat");
  if (!el) return;
  el.textContent = text || "";
  el.className = "add-stat" + (state ? " is-" + state : "");
}
$("#addbtn").onclick = () => {
  const d = $("#adddlg");
  setAddStat("", "");
  if (typeof d.showModal === "function") d.showModal(); else d.setAttribute("open", "");
  setTimeout(() => $("#addurl").focus(), 40);
};
if ($("#addpaste")) {
  $("#addpaste").onclick = async () => {
    try {
      const txt = await navigator.clipboard.readText();
      if (txt) {
        $("#addurl").value = txt.trim();
        $("#addurl").focus();
      }
    } catch (_) {
      $("#addurl").focus();
      setAddStat("running", "Press Ctrl+V (or Cmd+V) to paste the URL");
    }
  };
}
$("#addcancel").onclick = () => $("#adddlg").close();
$("#addgo").onclick = async () => {
  const url = $("#addurl").value.trim();
  if (!url) {
    setAddStat("error", "Please paste a creator URL first.");
    $("#addurl").focus();
    return;
  }
  const goBtn = $("#addgo");
  goBtn.disabled = true;
  setAddStat("running", "Starting import…");
  try {
    await fetch("/api/addcreator", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ url })
    });
    pollAdd();
  } catch (_) {
    setAddStat("error", "Failed to contact server.");
    goBtn.disabled = false;
  }
};
$("#addurl").addEventListener("keydown", e => { if (e.key === "Enter") { e.preventDefault(); $("#addgo").click(); } });
async function pollAdd() {
  try {
    const r = await fetch("/api/addcreator/status");
    const d = await r.json();
    const a = d.add || {};
    if (a.status === "running") {
      setAddStat("running", "Adding… " + (a.detail || ""));
      setTimeout(pollAdd, 4000);
    } else if (a.status === "done") {
      setAddStat("done", "Added — Refreshing library");
      $("#addgo").disabled = false;
      $("#adddlg").close();
      boot();
    } else if (a.status === "error") {
      setAddStat("error", "Error: " + (a.log || "").slice(-120));
      $("#addgo").disabled = false;
    } else {
      setAddStat("", "");
      $("#addgo").disabled = false;
    }
  } catch (e) {
    setTimeout(pollAdd, 5000);
  }
}

$("#sort").onchange = () => { shown = 0; invalidateList(); render(true); };

// Keyboard shortcuts
document.addEventListener("keydown", e => {
  // Never steal keys from a text field (bookmark / sample / tag / search inputs):
  // typing "l" in a label used to trigger the A-B loop shortcut instead.
  const tag = (e.target.tagName || "").toUpperCase();
  if (tag === "INPUT" || tag === "SELECT" || tag === "TEXTAREA" || (e.target && e.target.isContentEditable)) {
    if (e.key === "Escape") { e.stopPropagation(); e.target.blur(); }
    return;
  }
});
document.addEventListener("keydown", e => {
  if (npOpen) {
    if (e.key === "Escape") openNowPlaying(false);
    else if (e.key === "l" || e.key === "L") { e.preventDefault(); cycleAB(); }
    return;
  }
  const tag = (e.target.tagName || "").toUpperCase();
  if (tag === "INPUT" || tag === "SELECT" || tag === "TEXTAREA") {
    if (e.key === "Escape") e.target.blur();
    return;
  }
  if (e.key === "/") { e.preventDefault(); $("#q").focus(); }
  else if (e.code === "Space" && cur) { e.preventDefault(); audio.paused ? audio.play() : audio.pause(); }
  else if (e.key === "n") { $("#nextb").click(); }
  else if (e.key === "l" || e.key === "L") { e.preventDefault(); cycleAB(); }
});

window.addEventListener("beforeunload", () => { if (cur) saveProgress(); saveProgMap(); });

// ---------------------------------------------------------------- sync code
$("#syncbtn").onclick = () => {
  $("#syncode").textContent = clientId;
  $("#syncinput").value = "";
  $("#syncstat").textContent = "";
  const d = $("#syncdlg");
  if (typeof d.showModal === "function") d.showModal(); else d.setAttribute("open", "");
};
$("#synccopy").onclick = async () => {
  try {
    await navigator.clipboard.writeText(clientId);
    $("#synccopy").textContent = "Copied";
    setTimeout(() => $("#synccopy").textContent = "Copy", 1200);
  } catch (e) {}
};
$("#synccancel").onclick = () => $("#syncdlg").close();
$("#synclink").onclick = () => {
  const v = $("#syncinput").value.trim().toUpperCase();
  if (v.length < 4) { $("#syncstat").textContent = "Code too short"; return; }
  clientId = v;
  localStorage.setItem("gbclient", v);
  $("#syncstat").textContent = "✓ Linked — reloading…";
  setTimeout(() => location.reload(), 400);
};

// Initial icon hydration
$("#fav").innerHTML = ICON.star;
$("#npFav").innerHTML = ICON.star;
$("#qbtn").innerHTML = ICON.list;
$("#npQueue").innerHTML = ICON.list;
$("#shufb").innerHTML = ICON.shuffle;
$("#npShuf").innerHTML = ICON.shuffle;
$("#prevb").innerHTML = ICON.prev;
$("#npPrev").innerHTML = ICON.prev;
$("#nextb").innerHTML = ICON.next;
$("#npNext").innerHTML = ICON.next;
$("#playb").innerHTML = ICON.play;
$("#npPlay").innerHTML = ICON.playLg;
$("#repeatb").innerHTML = ICON.repeat;
$("#npRep").innerHTML = ICON.repeat;
$("#sleepb").innerHTML = ICON.moon;
$("#npSleep").innerHTML = ICON.moon;

setupMediaSessionHandlers();


// ---------------------------------------------------------------- A-B time loop
let loopA = null;
let loopB = null;
let loopTrackId = null;
let abWatch = 0;

function abSameTrack() {
  return !!(cur && loopTrackId && loopTrackId === cur.id);
}
function abActive() {
  return abSameTrack() && loopA != null && loopB != null && loopB > loopA;
}
function abPending() {
  return abSameTrack() && loopA != null && loopB == null;
}

function stopAbWatch() {
  if (abWatch) { cancelAnimationFrame(abWatch); abWatch = 0; }
}

function enforceAbLoop() {
  if (!abActive()) return false;
  if (audio.currentTime >= loopB - 0.015) {
    try { audio.currentTime = loopA; } catch (e) {}
    return true;
  }
  return false;
}

function abWatchTick() {
  abWatch = 0;
  if (!abActive()) return;
  enforceAbLoop();
  if (!audio.paused) abWatch = requestAnimationFrame(abWatchTick);
}

function startAbWatch() {
  if (!abActive() || audio.paused || abWatch) return;
  abWatch = requestAnimationFrame(abWatchTick);
}

function placeAbMarks(dur) {
  const pairs = [
    ["#abRangeMini", "#abMarkAMini", "#abMarkBMini"],
    ["#abRangeNp", "#abMarkANp", "#abMarkBNp"]
  ];
  const showA = abSameTrack() && loopA != null && dur > 0;
  const showB = abActive() && dur > 0;
  for (const [rangeSel, aSel, bSel] of pairs) {
    const range = $(rangeSel), aEl = $(aSel), bEl = $(bSel);
    if (!range || !aEl || !bEl) continue;
    if (!showA) {
      range.hidden = true; aEl.hidden = true; bEl.hidden = true;
      continue;
    }
    const aFrac = Math.min(Math.max(loopA / dur, 0), 1);
    aEl.hidden = false;
    aEl.style.left = (aFrac * 100).toFixed(3) + "%";
    aEl.classList.toggle("pending", !showB);
    if (showB) {
      const bFrac = Math.min(Math.max(loopB / dur, 0), 1);
      bEl.hidden = false;
      bEl.style.left = (bFrac * 100).toFixed(3) + "%";
      range.hidden = false;
      range.style.left = (aFrac * 100).toFixed(3) + "%";
      range.style.width = (Math.max(0, bFrac - aFrac) * 100).toFixed(3) + "%";
    } else {
      bEl.hidden = true;
      range.hidden = true;
    }
  }
}

function syncAB() {
  const pending = abPending();
  const active = abActive();
  const label = active ? "A-B ON" : pending ? "A > B?" : "A-B";
  for (const sel of ["#abBtn", "#npAbBtn"]) {
    const el = $(sel);
    if (!el) continue;
    el.textContent = active ? "A\u2013B ON" : pending ? "A \u2192 B?" : "A\u2013B";
    el.classList.toggle("pending", pending);
    el.classList.toggle("on", active);
    el.setAttribute("aria-pressed", active ? "true" : "false");
  }
  const strip = $("#npAbStrip");
  if (strip) strip.hidden = !(pending || active);
  if (pending || active) {
    $("#npAbA").textContent = "A " + fmt(loopA);
    $("#npAbB").textContent = active ? "B " + fmt(loopB) : "B --:--";
    $("#npAbB").disabled = !active;
    document.querySelectorAll('.ab-nudge[data-ab="B"]').forEach(b => { b.disabled = !active; });
  }
  const dur = (audio.duration && isFinite(audio.duration)) ? audio.duration : ((cur && cur.dur) || 0);
  placeAbMarks(dur);
  if (active) startAbWatch();
  else stopAbWatch();
}

function clearAB(announce) {
  const had = loopA != null || loopB != null;
  loopA = null;
  loopB = null;
  loopTrackId = null;
  stopAbWatch();
  syncAB();
  if (announce && had) showToast("A\u2013B loop cleared");
}

function setLoopA(t) {
  if (!cur) { showToast("Play a track first"); return; }
  const time = Math.max(0, t || 0);
  if (loopB != null && abSameTrack() && time >= loopB - 0.5) {
    showToast("Move A before B");
    return;
  }
  loopA = time;
  loopTrackId = cur.id;
  syncAB();
  showToast("Loop start set at " + fmt(loopA));
}

function setLoopB(t) {
  if (!cur) { showToast("Play a track first"); return; }
  if (loopA == null || !abSameTrack()) {
    showToast("Set A first");
    return;
  }
  let b = Math.max(0, t || 0);
  let a = loopA;
  if (Math.abs(b - a) < 0.5) {
    showToast("Move further ahead to set B");
    return;
  }
  if (b < a) { const tmp = a; a = b; b = tmp; }
  loopA = a;
  loopB = b;
  loopTrackId = cur.id;
  syncAB();
  if (audio.currentTime >= loopB) audio.currentTime = loopA;
  if (audio.paused) audio.play().catch(() => {});
  startAbWatch();
  showToast("A\u2013B loop " + fmt(loopA) + " \u2192 " + fmt(loopB));
}

function cycleAB() {
  if (!cur) { showToast("Play a track first"); return; }
  if (loopTrackId && loopTrackId !== cur.id) clearAB(false);
  if (loopA == null) { setLoopA(audio.currentTime || 0); return; }
  if (loopB == null) { setLoopB(audio.currentTime || 0); return; }
  clearAB(true);
}

function nudgeAB(which, delta) {
  const dur = (audio.duration && isFinite(audio.duration)) ? audio.duration : Infinity;
  if (which === "A" && loopA != null && abSameTrack()) {
    let v = Math.min(Math.max(loopA + delta, 0), dur);
    if (loopB != null) v = Math.min(v, loopB - 0.5);
    if (v < 0) v = 0;
    loopA = v;
    syncAB();
  } else if (which === "B" && loopB != null && abSameTrack()) {
    let v = Math.min(Math.max(loopB + delta, 0), dur);
    if (loopA != null) v = Math.max(v, loopA + 0.5);
    loopB = v;
    syncAB();
    enforceAbLoop();
  }
}

$("#abBtn").onclick = e => { e.stopPropagation(); cycleAB(); };
$("#npAbBtn").onclick = e => { e.stopPropagation(); cycleAB(); };
$("#npSetA").onclick = () => setLoopA(audio.currentTime || 0);
$("#npSetB").onclick = () => setLoopB(audio.currentTime || 0);
$("#npAbClear").onclick = () => clearAB(true);
$("#npAbA").onclick = () => {
  if (loopA == null || !abSameTrack()) return;
  audio.currentTime = loopA;
  updateProgressUI();
};
$("#npAbB").onclick = () => {
  if (loopB == null || !abActive()) return;
  audio.currentTime = Math.max(loopA, loopB - 0.05);
  updateProgressUI();
};
$("#npAbStrip").addEventListener("click", e => {
  const n = e.target.closest(".ab-nudge");
  if (!n || n.disabled) return;
  nudgeAB(n.dataset.ab, parseFloat(n.dataset.d) || 0);
});


// ---------------------------------------------------------------- v0.4.0 Feature Drop

// ---- Unplayed filter chip
$("#unplayedChip").onclick = () => {
  fUnplayed = !fUnplayed;
  shown = 0;
  invalidateList();
  buildFilters();
  render(true);
};

// ---- Continue Listening horizontal rail
function renderContinueRail() {
  const rail = $("#continueRail");
  const listEl = $("#contList");
  if (!rail || !listEl) return;
  const entries = [];
  for (const [id, pr] of Object.entries(progMap)) {
    const x = byId.get(id);
    if (!x || !pr || pr.done) continue;
    const dur = pr.dur || x.dur || 0;
    if (pr.pos > 5 && dur > 0 && pr.pos / dur < 0.95) {
      entries.push({ x, pos: pr.pos, dur, frac: pr.pos / dur });
    }
  }
  if (!entries.length) {
    rail.hidden = true;
    listEl.innerHTML = "";
    return;
  }
  entries.reverse();
  const top = entries.slice(0, 8);
  rail.hidden = false;
  $("#contCount").textContent = top.length + " IN PROGRESS";
  listEl.innerHTML = top.map(({ x, pos, dur, frac }) => {
    const rem = Math.max(0, dur - pos);
    const thumb = noArtFor(x)
      ? `<div class="cont-thumb no-img"><span class="thumb-mono">${esc(monogram(x.creator))}</span></div>`
      : `<div class="cont-thumb"><img loading="lazy" width="40" height="40" src="${artUrl(x.id, true)}" alt="" onerror="this.parentNode.classList.add('no-img')"><span class="thumb-mono">${esc(monogram(x.creator))}</span></div>`;
    return `<div class="cont-card" data-cid="${x.id}" data-cpos="${pos.toFixed(1)}">${thumb}
      <div class="cont-meta">
        <div class="cont-t">${esc(x.title)}</div>
        <div class="cont-sub">${fmt(rem)} left</div>
      </div>
      <div class="card-prog"><div class="card-prog-fill" style="transform:scaleX(${frac.toFixed(4)})"></div></div>
    </div>`;
  }).join("");
}

$("#contList").addEventListener("click", e => {
  const c = e.target.closest(".cont-card");
  if (!c) return;
  const x = byId.get(c.dataset.cid);
  if (x) play(x, parseFloat(c.dataset.cpos) || 0);
});

// ---- Bookmarks, Saved Loops, and Global Samples Bank
let npActiveTab = null; // null | "markers" | "fx"
function setNpTab(tab) {
  npActiveTab = (npActiveTab === tab) ? null : tab;
  $("#tabMarkers").classList.toggle("on", npActiveTab === "markers");
  $("#tabFx").classList.toggle("on", npActiveTab === "fx");
  $("#tabMarkers").setAttribute("aria-selected", npActiveTab === "markers" ? "true" : "false");
  $("#tabFx").setAttribute("aria-selected", npActiveTab === "fx" ? "true" : "false");
  $("#paneMarkers").hidden = npActiveTab !== "markers";
  $("#paneFx").hidden = npActiveTab !== "fx";
  if (npActiveTab === "markers") renderNpMarkers();
  if (npActiveTab === "fx") syncFxUi();
}
$("#tabMarkers").onclick = () => setNpTab("markers");
$("#tabFx").onclick = () => setNpTab("fx");

function renderNpMarkers() {
  const ticksEl = $("#npBmTicks");
  const bmEl = $("#bmList");
  const lpEl = $("#loopList");
  if (!cur) {
    if (ticksEl) ticksEl.innerHTML = "";
    if (bmEl) bmEl.innerHTML = "";
    if (lpEl) lpEl.innerHTML = "";
    return;
  }
  const dur = (audio.duration && isFinite(audio.duration)) ? audio.duration : (cur.dur || 0);
  const bms = bookmarksMap[cur.id] || [];
  if (ticksEl) {
    ticksEl.innerHTML = dur > 0 ? bms.map(b => {
      const pct = Math.min(Math.max((b.pos / dur) * 100, 0), 100).toFixed(2);
      return `<span class="bm-tick" style="left:${pct}%" title="${fmt(b.pos)} ${esc(b.label || "")}"></span>`;
    }).join("") : "";
  }
  if (bmEl) {
    bmEl.innerHTML = bms.length
      ? bms.map(b => `<span class="mk-chip"><button type="button" class="mk-go" data-bm-pos="${b.pos}">${fmt(b.pos)}${b.label ? " · " + esc(b.label) : ""}</button><button type="button" class="mk-x" data-bm-del="${esc(b.bid)}" aria-label="Delete bookmark">×</button></span>`).join("")
      : '<span class="mono-stat">No bookmarks yet</span>';
  }
  const lps = loopsMap[cur.id] || [];
  if (lpEl) {
    lpEl.innerHTML = lps.length
      ? lps.map(l => `<span class="mk-chip"><button type="button" class="mk-go" data-lp-a="${l.a}" data-lp-b="${l.b}">${fmt(l.a)}–${fmt(l.b)}${l.label ? " · " + esc(l.label) : ""}</button><button type="button" class="mk-x" data-lp-del="${esc(l.lid)}" aria-label="Delete saved loop">×</button></span>`).join("")
      : '<span class="mono-stat">Set A–B loop &amp; click Save</span>';
  }
}

async function addBookmark(customLabel) {
  if (!cur) { showToast("Play a track first"); return; }
  const pos = Math.max(0, audio.currentTime || 0);
  const label = (customLabel !== undefined ? customLabel : ($("#bmLabel").value || "")).trim();
  $("#bmLabel").value = "";
  try {
    const r = await fetch("/api/bookmarks", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ action: "add", id: cur.id, pos, label })
    });
    const d = await r.json();
    if (d.bookmarks) bookmarksMap = d.bookmarks;
  } catch (e) {
    const list = bookmarksMap[cur.id] || [];
    list.push({ bid: "local_" + Date.now(), pos, label });
    bookmarksMap[cur.id] = list;
  }
  renderNpMarkers();
  showToast(`Bookmarked ${fmt(pos)}${label ? " · " + label : ""}`);
}

$("#bmAddBtn").onclick = () => addBookmark();
$("#bmLabel").addEventListener("keydown", e => { if (e.key === "Enter") { e.preventDefault(); addBookmark(); } });

$("#bmList").addEventListener("click", async e => {
  const go = e.target.closest("[data-bm-pos]");
  if (go) {
    audio.currentTime = parseFloat(go.dataset.bmPos) || 0;
    updateProgressUI();
    return;
  }
  const del = e.target.closest("[data-bm-del]");
  if (del && cur) {
    const bid = del.dataset.bmDel;
    const r = await fetch("/api/bookmarks", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ action: "delete", id: cur.id, bid })
    }).catch(() => null);
    if (r && r.ok) { const d = await r.json(); if (d.bookmarks) bookmarksMap = d.bookmarks; }
    renderNpMarkers();
    showToast("Bookmark removed");
  }
});

$("#npLoopSave").onclick = async () => {
  if (!cur || !abActive()) { showToast("Set an A–B loop first"); return; }
  const label = ($("#bmLabel").value || "").trim();
  const r = await fetch("/api/loops", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ action: "add", id: cur.id, a: loopA, b: loopB, label })
  }).catch(() => null);
  if (r && r.ok) { const d = await r.json(); if (d.loops) loopsMap = d.loops; }
  renderNpMarkers();
  showToast(`Saved loop ${fmt(loopA)}–${fmt(loopB)}`);
};

$("#loopList").addEventListener("click", async e => {
  const go = e.target.closest("[data-lp-a]");
  if (go && cur) {
    loopA = parseFloat(go.dataset.lpA);
    loopB = parseFloat(go.dataset.lpB);
    loopTrackId = cur.id;
    syncAB();
    audio.currentTime = loopA;
    audio.play().catch(() => {});
    startAbWatch();
    showToast(`Looping ${fmt(loopA)} → ${fmt(loopB)}`);
    return;
  }
  const del = e.target.closest("[data-lp-del]");
  if (del && cur) {
    const r = await fetch("/api/loops", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ action: "delete", id: cur.id, lid: del.dataset.lpDel })
    }).catch(() => null);
    if (r && r.ok) { const d = await r.json(); if (d.loops) loopsMap = d.loops; }
    renderNpMarkers();
    showToast("Saved loop removed");
  }
});

function currentSampleWindow() {
  if (!cur) return null;
  const dur = (audio.duration && isFinite(audio.duration)) ? audio.duration : (cur.dur || 30);
  if (abActive()) return { a: loopA, b: loopB };
  const t = Math.max(0, audio.currentTime || 0);
  const a = Math.max(0, t - 2);
  const b = Math.min(dur, a + 10);
  return { a, b: b > a + 0.5 ? b : Math.min(dur, a + 2) };
}

async function saveCurrentSample() {
  if (!cur) { showToast("Play a track first"); return; }
  const win = currentSampleWindow();
  if (!win || win.b <= win.a + 0.4) { showToast("Clip too short to sample"); return; }
  const label = ($("#bmLabel").value || "").trim() || (cur.title.slice(0, 32) + " (" + fmt(win.a) + ")");
  $("#bmLabel").value = "";
  const r = await fetch("/api/samples", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ action: "add", id: cur.id, a: win.a, b: win.b, label, loop_mode: true })
  }).catch(() => null);
  if (r && r.ok) {
    const d = await r.json();
    if (d.samples) samplesList = d.samples;
  }
  renderSamples();
  showToast(`Saved sample "${label.slice(0, 32)}"`);
}

function downloadSampleClip(trackId, a, b, name) {
  const url = `/api/sample-export?id=${encodeURIComponent(trackId)}&a=${a.toFixed(2)}&b=${b.toFixed(2)}&name=${encodeURIComponent(name || "sample")}`;
  const link = document.createElement("a");
  link.href = url;
  link.download = "";
  document.body.appendChild(link);
  link.click();
  link.remove();
}

$("#npSampleSave").onclick = saveCurrentSample;
$("#mkSampleBtn").onclick = saveCurrentSample;
$("#npSampleDl").onclick = () => {
  const win = currentSampleWindow();
  if (cur && win) downloadSampleClip(cur.id, win.a, win.b, cur.title.slice(0, 36));
};
$("#mkSampleDl").onclick = () => {
  const win = currentSampleWindow();
  if (cur && win) downloadSampleClip(cur.id, win.a, win.b, cur.title.slice(0, 36));
};

function renderSamples() {
  const cnt = $("#samplesCount");
  if (cnt) cnt.textContent = String(samplesList.length);
  const grid = $("#samplesGrid");
  if (!grid) return;
  if (!samplesList.length) {
    grid.innerHTML = '<div class="empty-state">No samples saved yet — open Now Playing, mark an A–B range (or any moment), and tap <b>+ Sample</b>.</div>';
    return;
  }
  grid.innerHTML = samplesList.map(s => {
    const x = byId.get(s.id);
    const title = x ? x.title : "Unknown track";
    const creator = x ? x.creator : "GB";
    const noArt = !x || noArtFor(x);
    const thumb = noArt
      ? `<div class="cont-thumb no-img"><span class="thumb-mono">${esc(monogram(creator))}</span></div>`
      : `<div class="cont-thumb"><img loading="lazy" width="40" height="40" src="${artUrl(s.id, true)}" alt="" onerror="this.parentNode.classList.add('no-img')"><span class="thumb-mono">${esc(monogram(creator))}</span></div>`;
    const expUrl = `/api/sample-export?id=${encodeURIComponent(s.id)}&a=${s.a}&b=${s.b}&name=${encodeURIComponent(s.label || title)}`;
    return `<article class="sample-pad" data-sid="${esc(s.sid)}">
      <div class="sample-top">
        ${thumb}
        <div class="sample-info">
          <div class="sample-name">${esc(s.label || title)}</div>
          <div class="sample-src">${esc(creator)} · ${esc(title)}</div>
        </div>
        <span class="sample-range">${fmt(s.a)}–${fmt(s.b)}</span>
      </div>
      <div class="sample-acts">
        <button type="button" class="mini acc sm-play" data-sid="${esc(s.sid)}">▶ Play / Loop</button>
        <a class="mini" href="${expUrl}" download>↓ MP3</a>
        <button type="button" class="mini sm-del" data-sid="${esc(s.sid)}" aria-label="Delete sample">✕</button>
      </div>
    </article>`;
  }).join("");
}

function toggleSamplesView(force) {
  samplesOpen = force !== undefined ? !!force : !samplesOpen;
  $("#samplesBtn").classList.toggle("on", samplesOpen);
  $("#samplesPanel").hidden = !samplesOpen;
  $("#grid").hidden = samplesOpen;
  $("#roulettebar").hidden = samplesOpen;
  if (samplesOpen) renderSamples();
}
$("#samplesBtn").onclick = () => toggleSamplesView();
$("#samplesClose").onclick = () => toggleSamplesView(false);

$("#samplesGrid").addEventListener("click", async e => {
  const playBtn = e.target.closest(".sm-play");
  if (playBtn) {
    const s = samplesList.find(it => it.sid === playBtn.dataset.sid);
    if (!s) return;
    const x = byId.get(s.id);
    if (!x) { showToast("Source track not found"); return; }
    if (!cur || cur.id !== x.id) play(x, s.a);
    else { audio.currentTime = s.a; audio.play().catch(() => {}); }
    loopA = s.a;
    loopB = s.b;
    loopTrackId = x.id;
    syncAB();
    startAbWatch();
    showToast(`Looping sample "${(s.label || x.title).slice(0, 32)}"`);
    return;
  }
  const delBtn = e.target.closest(".sm-del");
  if (delBtn) {
    const sid = delBtn.dataset.sid;
    const r = await fetch("/api/samples", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ action: "delete", sid })
    }).catch(() => null);
    if (r && r.ok) { const d = await r.json(); if (d.samples) samplesList = d.samples; }
    renderSamples();
    showToast("Sample deleted");
  }
});

// ---- Web Audio 3-Band EQ, Volume Boost, ReplayGain, and Live Spectrum Pulse (lazy-init!)
const EQ_PRESETS = {
  flat:  { bass: 0, mid: 0, treble: 0, bands: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0] },
  bass:  { bass: 6, mid: -1, treble: 1, bands: [6, 5, 3, 1, -1, -1, -0.5, 0, 0.5, 1] },
  voice: { bass: -3, mid: 4.5, treble: 2, bands: [-3, -2, 0, 3, 4.5, 4.5, 3, 2, 2, 1] },
  night: { bass: -4, mid: 1.5, treble: -2.5, bands: [-4, -3, -2, 0, 1.5, 1.5, 0.5, -1, -2.5, -3] },
  crisp: { bass: 1.5, mid: 0, treble: 5, bands: [1.5, 1, 0.5, 0, 0, 0, 0, 1, 3, 5] }
};
let fxState = (() => {
  try {
    const parsed = Object.assign({ enabled: false, rg: false, viz: false, preset: "flat", bass: 0, mid: 0, treble: 0, boost: 0, user: { bass: 0, mid: 0, treble: 0 } }, JSON.parse(localStorage.getItem("gbfx") || "{}"));
    // User EQ: always an object of numbers (old saved "custom" sliders become the user preset)
    const u = parsed.user && typeof parsed.user === "object" ? parsed.user : {};
    const uBands = (Array.isArray(u.bands) && u.bands.length === 10 && u.bands.every(Number.isFinite))
      ? u.bands.map(v => Math.min(12, Math.max(-12, v)))
      : [0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    parsed.user = {
      bass: Number.isFinite(u.bass) ? u.bass : 0,
      mid: Number.isFinite(u.mid) ? u.mid : 0,
      treble: Number.isFinite(u.treble) ? u.treble : 0,
      bands: uBands
    };
    if (parsed.preset === "custom" || parsed.preset === "user") {
      parsed.user = {
        bass: parsed.bass || 0, mid: parsed.mid || 0, treble: parsed.treble || 0,
        bands: (Array.isArray(parsed.bands) && parsed.bands.length === 10) ? parsed.bands.map(v => Math.min(12, Math.max(-12, v))) : uBands
      };
      parsed.preset = "user";
    }
    // Migrate legacy percentage boost (100..150) to dB (0..18)
    if (typeof parsed.boost === "number" && parsed.boost > 18) {
      const db = parsed.boost <= 100 ? 0 : 20 * Math.log10(parsed.boost / 100);
      parsed.boost = Math.min(18, Math.max(0, Math.round(db * 2) / 2));
    }
    if (typeof parsed.boost !== "number" || !isFinite(parsed.boost)) parsed.boost = 0;
    parsed.boost = Math.min(18, Math.max(0, parsed.boost));
    parsed.spiral = !!parsed.spiral;
    parsed.gif = !!parsed.gif;
    parsed.bands = (Array.isArray(parsed.bands) && parsed.bands.length === 10 && parsed.bands.every(Number.isFinite))
      ? parsed.bands.map(v => Math.min(12, Math.max(-12, v)))
      : [0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    return parsed;
  } catch (e) {
    return { enabled: false, rg: false, viz: false, preset: "flat", bass: 0, mid: 0, treble: 0, boost: 0, user: { bass: 0, mid: 0, treble: 0 }, bands: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0], spiral: false, gif: false };
  }
})();

let actx = null, srcNode = null, lowNode = null, midNode = null, highNode = null, gainNode = null, limiterNode = null, analyser = null;
let vizRaf = 0;

function saveFxState() {
  try { localStorage.setItem("gbfx", JSON.stringify(fxState)); } catch (e) {}
}

function ensureAudioGraph() {
  if (actx) {
    if (actx.state === "suspended") actx.resume().catch(() => {});
    return true;
  }
  const Ctx = window.AudioContext || window.webkitAudioContext;
  if (!Ctx) return false;
  try {
    actx = new Ctx();
    srcNode = actx.createMediaElementSource(audio);
    lowNode = actx.createBiquadFilter();
    lowNode.type = "lowshelf"; lowNode.frequency.value = 120;
    midNode = actx.createBiquadFilter();
    midNode.type = "peaking"; midNode.frequency.value = 1000; midNode.Q.value = 1.0;
    highNode = actx.createBiquadFilter();
    highNode.type = "highshelf"; highNode.frequency.value = 8000;
    bandNodes = EQ_BAND_HZ.map(hz => {
      const n = actx.createBiquadFilter();
      n.type = "peaking"; n.frequency.value = hz; n.Q.value = 1.4; n.gain.value = 0;
      return n;
    });
    gainNode = actx.createGain();
    limiterNode = actx.createDynamicsCompressor();
    limiterNode.threshold.value = 0;
    limiterNode.knee.value = 0;
    limiterNode.ratio.value = 1;
    limiterNode.attack.value = 0.003;
    limiterNode.release.value = 0.15;
    analyser = actx.createAnalyser();
    analyser.fftSize = 64;
    analyser.smoothingTimeConstant = 0.78;
    srcNode.connect(lowNode);
    lowNode.connect(midNode);
    midNode.connect(highNode);
highNode.connect(bandNodes[0]);
bandNodes[0].connect(bandNodes[1]);
bandNodes[1].connect(bandNodes[2]);
bandNodes[2].connect(bandNodes[3]);
bandNodes[3].connect(bandNodes[4]);
bandNodes[4].connect(bandNodes[5]);
bandNodes[5].connect(bandNodes[6]);
bandNodes[6].connect(bandNodes[7]);
bandNodes[7].connect(bandNodes[8]);
bandNodes[8].connect(bandNodes[9]);
bandNodes[9].connect(gainNode);
    gainNode.connect(limiterNode);
    limiterNode.connect(analyser);
    analyser.connect(actx.destination);
    actx.onstatechange = () => {
      if (actx && actx.state !== "running" && audio && !audio.paused) {
        try { actx.resume().catch(() => {}); } catch (e) {}
      }
    };
    return true;
  } catch (e) {
    return false;
  }
}

// Mobile browsers suspend/interrupt an AudioContext when the screen locks or the
// app goes to the background. If the player is routed through the graph (FX /
// ReplayGain / spectrum on), try to bring it back on every wake opportunity.
function resumeAudioGraph() {
  if (actx && audio && !audio.paused && actx.state !== "running") {
    try { actx.resume().catch(() => {}); } catch (e) {}
  }
}
function resumeAudioGraphSoon() {
  if (!actx || (audio && audio.paused)) return;
  [0, 150, 600, 1500].forEach(ms => setTimeout(resumeAudioGraph, ms));
}
document.addEventListener("visibilitychange", resumeAudioGraphSoon);
window.addEventListener("pageshow", resumeAudioGraphSoon);
window.addEventListener("focus", resumeAudioGraphSoon);
document.addEventListener("pointerdown", resumeAudioGraph, true);
document.addEventListener("keydown", resumeAudioGraph, true);
audio.addEventListener("playing", resumeAudioGraph);
audio.addEventListener("play", resumeAudioGraphSoon);

function applyAudioFx() {
  const rgInfo = $("#fxRgInfo");
  if (rgInfo) {
    rgInfo.textContent = (cur && typeof cur.rg_gain === "number")
      ? `(${cur.rg_gain > 0 ? "+" : ""}${cur.rg_gain.toFixed(1)} dB)`
      : "";
  }
  // Background-safe: only build the WebAudio graph when audio actually needs it
  // (EQ/boost, ReplayGain or live spectrum). Spiral/GIF art does not, and routing
  // plain playback through an AudioContext gets muted when mobile browsers suspend
  // it on screen lock.
  const needsGraph = fxState.enabled || fxState.rg || fxState.viz;
  if (!needsGraph) {
    stopViz();
    return;
  }
  if (!ensureAudioGraph()) return;

  lowNode.gain.value = fxState.enabled ? fxState.bass : 0;
  midNode.gain.value = fxState.enabled ? fxState.mid : 0;
  highNode.gain.value = fxState.enabled ? fxState.treble : 0;
  // Nerd mode: the 3-band stage flattens and the 10 peaking bands take over
  if (bandNodes) bandNodes.forEach((n, i) => { n.gain.value = (fxState.enabled && nerdEq) ? (fxState.bands[i] || 0) : 0; });
  if (fxState.enabled && nerdEq) { lowNode.gain.value = 0; midNode.gain.value = 0; highNode.gain.value = 0; }

  const boostDb = fxState.enabled ? Math.min(18, Math.max(0, fxState.boost || 0)) : 0;
  let linGain = Math.pow(10, boostDb / 20); // 0 dB -> 1.0x, +18 dB -> ~7.94x (~800%)
  if (fxState.rg && cur && typeof cur.rg_gain === "number") {
    let rgLin = Math.pow(10, cur.rg_gain / 20);
    if (typeof cur.rg_peak === "number" && cur.rg_peak > 0 && rgLin * cur.rg_peak > 0.99) {
      rgLin = 0.99 / cur.rg_peak;
    }
    linGain *= Math.min(Math.max(rgLin, 0.2), 2.5);
  }
  gainNode.gain.value = linGain;

  // Automatic soft limiter above +6 dB so quiet tracks stay clean without harsh clipping
  if (limiterNode) {
    if (boostDb > 6) {
      limiterNode.threshold.value = -3;
      limiterNode.knee.value = 12;
      limiterNode.ratio.value = 12;
      limiterNode.attack.value = 0.003;
      limiterNode.release.value = 0.15;
    } else {
      limiterNode.threshold.value = 0;
      limiterNode.knee.value = 0;
      limiterNode.ratio.value = 1;
    }
  }

  if ((fxState.viz || fxState.spiral) && !audio.paused) startViz();
  else stopViz();
  syncGif();
}

function syncGif() {
  const g = $("#npGif");
  if (!g) return;
  const on = !!(fxState.gif && npOpen);
  if (on) {
    if (g.hidden || g.dataset.on !== "1") {
      g.src = "/loop.gif?t=" + Date.now();
      g.dataset.on = "1";
      g.hidden = false;
    }
  } else if (g.dataset.on === "1" || !g.hidden) {
    g.hidden = true;
    g.dataset.on = "0";
    g.removeAttribute("src");
  }
}

function stopViz() {
  if (vizRaf) { cancelAnimationFrame(vizRaf); vizRaf = 0; }
  const cv = $("#npViz");
  if (cv) cv.hidden = !(fxState.viz && npOpen);
  const mini = $("#miniSpec");
  if (mini) mini.hidden = true;
}

function drawSpecBars(cv, bins, count) {
  if (!cv || cv.hidden) return;
  const ctx = cv.getContext("2d");
  const w = cv.width, h = cv.height;
  ctx.clearRect(0, 0, w, h);
  const gap = count > 12 ? 2 : 1;
  const bw = (w - gap * (count + 1)) / count;
  for (let i = 0; i < count; i++) {
    const v = bins[Math.min(i, bins.length - 1)] / 255;
    const bh = Math.max(2, v * (h - 3));
    const _rgb = accRgb();
    ctx.fillStyle = i % 2 === 0 ? "rgba(" + _rgb + ",0.92)" : "rgba(" + _rgb + ",0.60)";
    ctx.fillRect(gap + i * (bw + gap), h - bh - 1, Math.max(1, bw), bh);
  }
}

function startViz() {
  const cv = $("#npViz");
  const mini = $("#miniSpec");
  if (!analyser || !(fxState.viz || fxState.spiral) || audio.paused) { stopViz(); return; }
  if (cv) cv.hidden = !npOpen;
  if (mini) mini.hidden = false;
  if (vizRaf) return;
  const bins = new Uint8Array(analyser.frequencyBinCount);
  const draw = () => {
    vizRaf = 0;
    if (!(fxState.viz || fxState.spiral) || audio.paused) { stopViz(); return; }
    analyser.getByteFrequencyData(bins);
    if (cv) cv.hidden = !npOpen;
    if (mini) mini.hidden = !fxState.viz;
    if (npOpen && fxState.viz) drawSpecBars(cv, bins, 20);
    drawSpecBars(mini, bins, 10);
    vizRaf = requestAnimationFrame(draw);
  };
  vizRaf = requestAnimationFrame(draw);
}

function syncFxUi() {
  $("#fxEnable").checked = !!fxState.enabled;
  $("#fxRg").checked = !!fxState.rg;
  $("#fxViz").checked = !!fxState.viz;
  const fsp = $("#fxSpiral");
  if (fsp) fsp.checked = !!fxState.spiral;
  const fgi = $("#fxGif");
  if (fgi) fgi.checked = !!fxState.gif;
  $("#eqBass").value = String(fxState.bass);
  $("#eqMid").value = String(fxState.mid);
  $("#eqTreble").value = String(fxState.treble);
  $("#eqBoost").value = String(fxState.boost);
  $("#eqBassVal").textContent = (fxState.bass > 0 ? "+" : "") + fxState.bass + " dB";
  $("#eqMidVal").textContent = (fxState.mid > 0 ? "+" : "") + fxState.mid + " dB";
  $("#eqTrebleVal").textContent = (fxState.treble > 0 ? "+" : "") + fxState.treble + " dB";
  const bDb = Math.min(18, Math.max(0, fxState.boost || 0));
  $("#eqBoostVal").textContent = (bDb > 0 ? "+" : "") + bDb.toFixed(1) + " dB";
  const limBadge = $("#fxLimBadge");
  if (limBadge) limBadge.hidden = !(fxState.enabled && bDb > 6);
  for (const id of ["#eqBass", "#eqMid", "#eqTreble", "#eqBoost"]) {
    const inp = $(id);
    if (!inp) continue;
    const mn = parseFloat(inp.min), mx = parseFloat(inp.max), val = parseFloat(inp.value);
    const pct = mx > mn ? ((val - mn) / (mx - mn)) * 100 : 0;
    inp.style.setProperty("--pct", pct.toFixed(1) + "%");
  }
  document.querySelectorAll("#fxPresets [data-preset]").forEach(b => {
    b.classList.toggle("on", b.dataset.preset === fxState.preset);
  });
  const nerdSec = $("#nerdEqSec");
  if (nerdSec) nerdSec.hidden = !nerdEq;
  const hint = $("#nerdHint");
  if (hint) hint.hidden = fxState.enabled;
  const sl3 = document.querySelector(".fx-sliders");
  if (sl3) sl3.hidden = nerdEq;
  renderNerdEq();
  document.querySelectorAll("#eqBands input").forEach(inp => {
    const i = +inp.dataset.band;
    const v = fxState.bands[i] || 0;
    inp.value = String(v);
    const out = inp.parentElement && inp.parentElement.querySelector("output");
    if (out) out.textContent = (v > 0 ? "+" : "") + v;
  });
  drawEqCurve();
  applyAudioFx();
}

$("#fxEnable").onchange = e => { fxState.enabled = e.target.checked; saveFxState(); syncFxUi(); };
$("#fxRg").onchange = e => { fxState.rg = e.target.checked; saveFxState(); syncFxUi(); };
$("#fxViz").onchange = e => { fxState.viz = e.target.checked; saveFxState(); syncFxUi(); };
if ($("#fxGif")) $("#fxGif").onchange = e => { fxState.gif = e.target.checked; saveFxState(); syncFxUi(); syncGif(); };
$("#fxPresets").addEventListener("click", e => {
  const b = e.target.closest("[data-preset]");
  if (!b) return;
  const p = b.dataset.preset === "user" ? fxState.user : EQ_PRESETS[b.dataset.preset];
  if (!p) return;
  fxState.enabled = true;
  fxState.preset = b.dataset.preset;
  fxState.bass = p.bass; fxState.mid = p.mid; fxState.treble = p.treble;
  if (Array.isArray(p.bands) && p.bands.length === 10) fxState.bands = p.bands.slice();
  saveFxState();
  syncFxUi();
});
for (const [id, key] of [["#eqBass", "bass"], ["#eqMid", "mid"], ["#eqTreble", "treble"], ["#eqBoost", "boost"]]) {
  $(id).addEventListener("input", e => {
    fxState.enabled = true;
    fxState[key] = parseFloat(e.target.value);
    if (key === "boost") {
      // Boost is a gain stage, not part of the EQ curve — keep the selected preset.
    } else {
      // Whatever the sliders are set to IS the User EQ; auto-saved on every move.
      fxState.preset = "user";
      fxState.user = {
        bass: fxState.bass, mid: fxState.mid, treble: fxState.treble,
        bands: (fxState.user && Array.isArray(fxState.user.bands)) ? fxState.user.bands.slice() : fxState.bands.slice()
      };
    }
    saveFxState();
    syncFxUi();
  });
}

// ---- Nerd EQ: 10-band graphic EQ + live response curve (per-device toggle)
const EQ_BAND_HZ = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
const EQ_BAND_LBL = ["32", "64", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];
let bandNodes = null;
let nerdEq = (() => { try { return localStorage.getItem("gbnerd") === "1"; } catch (e) { return false; } })();

function syncNerdBtn() {
  const b = $("#nerdBtn");
  if (!b) return;
  b.textContent = "Nerd EQ: " + (nerdEq ? "On" : "Off");
  b.setAttribute("aria-pressed", nerdEq ? "true" : "false");
}
if ($("#nerdBtn")) $("#nerdBtn").onclick = () => {
  nerdEq = !nerdEq;
  try { localStorage.setItem("gbnerd", nerdEq ? "1" : "0"); } catch (e) {}
  syncNerdBtn();
  const sec = $("#nerdEqSec");
  if (sec) sec.hidden = !nerdEq;
  const sl3 = document.querySelector(".fx-sliders");
  if (sl3) sl3.hidden = nerdEq;
  if (nerdEq) { renderNerdEq(); drawEqCurve(); }
  applyAudioFx();
  showToast(nerdEq ? "Nerd EQ: 10-band (FX pane)" : "Nerd EQ: off");
};
syncNerdBtn();

function setUserBand(i, val) {
  fxState.enabled = true;
  fxState.bands[i] = val;
  fxState.preset = "user";
  fxState.user = Object.assign({}, fxState.user, { bands: fxState.bands.slice() });
  saveFxState();
  syncFxUi();
}

function renderNerdEq() {
  const host = $("#eqBands");
  if (!host || host.children.length) return;
  EQ_BAND_LBL.forEach((lbl, i) => {
    const l = document.createElement("label");
    l.className = "fx-band";
    const hd = document.createElement("span");
    hd.className = "bl";
    const span = document.createElement("span");
    span.textContent = lbl;
    const out = document.createElement("output");
    const v = fxState.bands[i] || 0;
    out.textContent = (v > 0 ? "+" : "") + v;
    hd.append(span, out);
    const inp = document.createElement("input");
    inp.type = "range"; inp.min = "-12"; inp.max = "12"; inp.step = "0.5";
    inp.dataset.band = String(i);
    inp.value = String(v);
    inp.addEventListener("input", () => {
      setUserBand(i, parseFloat(inp.value));
    });
    l.append(hd, inp);
    host.append(l);
  });
}

// Pure-JS biquad magnitude (RBJ cookbook) so the curve draws without an AudioContext.
const EQ_FS = 48000;
function biquadDbAt(type, f0, q, gainDb, f) {
  const A = Math.pow(10, gainDb / 40);
  const w0 = 2 * Math.PI * f0 / EQ_FS, cw0 = Math.cos(w0), sw0 = Math.sin(w0);
  let b0 = 1, b1 = 0, b2 = 0, a0 = 1, a1 = 0, a2 = 0;
  if (type === "peaking") {
    const al = sw0 / (2 * q);
    b0 = 1 + al * A; b1 = -2 * cw0; b2 = 1 - al * A;
    a0 = 1 + al / A; a1 = -2 * cw0; a2 = 1 - al / A;
  } else if (type === "lowshelf") {
    const S = 1, al = sw0 / 2 * Math.sqrt((A + 1 / A) * (1 / S - 1) + 2);
    const tsa = 2 * Math.sqrt(A) * al;
    b0 = A * ((A + 1) - (A - 1) * cw0 + tsa);
    b1 = 2 * A * ((A - 1) - (A + 1) * cw0);
    b2 = A * ((A + 1) - (A - 1) * cw0 - tsa);
    a0 = (A + 1) + (A - 1) * cw0 + tsa;
    a1 = -2 * ((A - 1) + (A + 1) * cw0);
    a2 = (A + 1) + (A - 1) * cw0 - tsa;
  } else { // highshelf
    const S = 1, al = sw0 / 2 * Math.sqrt((A + 1 / A) * (1 / S - 1) + 2);
    const tsa = 2 * Math.sqrt(A) * al;
    b0 = A * ((A + 1) + (A - 1) * cw0 + tsa);
    b1 = -2 * A * ((A - 1) + (A + 1) * cw0);
    b2 = A * ((A + 1) + (A - 1) * cw0 - tsa);
    a0 = (A + 1) - (A - 1) * cw0 + tsa;
    a1 = 2 * ((A - 1) - (A + 1) * cw0);
    a2 = (A + 1) - (A - 1) * cw0 - tsa;
  }
  const w = 2 * Math.PI * f / EQ_FS, c = Math.cos(w), s = Math.sin(w), c2 = Math.cos(2 * w), s2 = Math.sin(2 * w);
  const num = Math.sqrt(Math.pow(b0 + b1 * c + b2 * c2, 2) + Math.pow(b1 * s + b2 * s2, 2));
  const den = Math.sqrt(Math.pow(a0 + a1 * c + a2 * c2, 2) + Math.pow(a1 * s + a2 * s2, 2));
  return den > 0 ? 20 * Math.log10(num / den) : 0;
}

function activeEqFilters() {
  if (!fxState.enabled) return [];
  if (nerdEq) {
    return EQ_BAND_HZ.map((hz, i) => ({ type: "peaking", f0: hz, q: 1.4, g: fxState.bands[i] || 0 }));
  }
  return [
    { type: "lowshelf", f0: 120, q: 1, g: fxState.bass || 0 },
    { type: "peaking", f0: 1000, q: 1, g: fxState.mid || 0 },
    { type: "highshelf", f0: 8000, q: 1, g: fxState.treble || 0 },
  ];
}

function drawEqCurve() {
  const cv = $("#eqCurve");
  if (!cv) return;
  const ctx = cv.getContext("2d");
  const W = cv.width, H = cv.height;
  ctx.clearRect(0, 0, W, H);
  ctx.fillStyle = "#07060b";
  ctx.fillRect(0, 0, W, H);
  const pad = 8, midY = H / 2, ampY = (H / 2) - 14;
  const lo = Math.log10(20), hi = Math.log10(20000);
  const xOf = f => pad + (Math.log10(Math.max(f, 20)) - lo) / (hi - lo) * (W - 2 * pad);
  const yOf = db => midY - (db / 18) * ampY;
  // grid
  ctx.strokeStyle = "rgba(160,107,255,0.16)";
  ctx.lineWidth = 1;
  for (const db of [-12, -6, 6, 12]) {
    ctx.beginPath(); ctx.moveTo(pad, yOf(db)); ctx.lineTo(W - pad, yOf(db)); ctx.stroke();
  }
  ctx.strokeStyle = "rgba(160,107,255,0.34)";
  ctx.beginPath(); ctx.moveTo(pad, midY); ctx.lineTo(W - pad, midY); ctx.stroke();
  ctx.fillStyle = "rgba(216,180,254,0.55)";
  ctx.font = "10px monospace";
  for (const f of [100, 1000, 10000]) {
    const x = xOf(f);
    ctx.fillText(f >= 1000 ? (f / 1000) + "k" : String(f), x - 6, H - 2);
  }
  // curve = sum of active filters (+ boost as flat offset)
  const filters = activeEqFilters();
  // Boost is a separate gain stage — NOT part of the EQ curve, so 0 dB stays centred
  // and the flat line sits exactly on the band points.
  ctx.strokeStyle = accHex();
  ctx.lineWidth = 2;
  ctx.shadowColor = "rgba(" + accRgb() + ",0.5)";
  ctx.shadowBlur = 6;
  ctx.beginPath();
  const steps = 140;
  for (let i = 0; i <= steps; i++) {
    const f = Math.pow(10, lo + (hi - lo) * (i / steps));
    let db = 0;
    for (const fl of filters) db += biquadDbAt(fl.type, fl.f0, fl.q, fl.g, f);
    const x = xOf(f), y = yOf(Math.max(-18, Math.min(18, db)));
    if (i === 0) ctx.moveTo(x, y); else ctx.lineTo(x, y);
  }
  ctx.stroke();
  ctx.shadowBlur = 0;
  // band markers in nerd mode
  if (nerdEq && fxState.enabled) {
    for (let i = 0; i < EQ_BAND_HZ.length; i++) {
      const x = xOf(EQ_BAND_HZ[i]);
      ctx.fillStyle = (fxState.bands[i] || 0) !== 0 ? "#d8b4fe" : "rgba(216,180,254,0.4)";
      ctx.beginPath(); ctx.arc(x, yOf(fxState.bands[i] || 0), 3, 0, 7); ctx.fill();
    }
  }
// Drag the band points directly on the EQ graph
(function initEqCurveDrag() {
  const cv = $("#eqCurve");
  if (!cv) return;
  let dragIdx = -1;
  const pad = 8, lo = Math.log10(20), hi = Math.log10(20000);
  const xOf = f => pad + (Math.log10(f) - lo) / (hi - lo) * (cv.width - 2 * pad);
  const yOf = db => cv.height / 2 - (db / 18) * (cv.height / 2 - 14);
  const yToDb = y => {
    const ampY = cv.height / 2 - 14;
    const db = -((y - cv.height / 2) / ampY) * 18;
    return Math.max(-12, Math.min(12, Math.round(db * 2) / 2));
  };
  const pt = e => {
    const r = cv.getBoundingClientRect();
    return { x: (e.clientX - r.left) * (cv.width / r.width), y: (e.clientY - r.top) * (cv.height / r.height) };
  };
  cv.addEventListener("pointerdown", e => {
    if (!nerdEq) return;
    const p = pt(e);
    let best = -1, bd = 1e9;
    for (let i = 0; i < EQ_BAND_HZ.length; i++) {
      const dx = Math.abs(p.x - xOf(EQ_BAND_HZ[i]));
      const dy = Math.abs(p.y - yOf(fxState.bands[i] || 0));
      const d = dx + dy * 0.5;
      if (dx < 40 && d < bd) { bd = d; best = i; }
    }
    if (best < 0) return;
    dragIdx = best;
    setUserBand(dragIdx, yToDb(p.y));
    try { cv.setPointerCapture(e.pointerId); } catch (err) {}
    e.preventDefault();
  });
  cv.addEventListener("pointermove", e => {
    if (dragIdx < 0) return;
    setUserBand(dragIdx, yToDb(pt(e).y));
  });
  const end = () => { dragIdx = -1; };
  cv.addEventListener("pointerup", end);
  cv.addEventListener("pointercancel", end);
})();
}

audio.addEventListener("play", () => { if (fxState.enabled || fxState.rg || fxState.viz) applyAudioFx(); });
audio.addEventListener("pause", () => stopViz());

// ---- Upgraded Sleep Timer Menu (with End of Track & 10s fade-out)
function openSleepMenu(anchorEl) {
  const menu = $("#sleepMenu");
  const isOpen = !menu.hidden;
  if (isOpen) { menu.hidden = true; return; }
  const rect = anchorEl.getBoundingClientRect();
  menu.hidden = false;
  const mw = 156, mh = 228;
  const left = Math.min(Math.max(8, rect.left + rect.width / 2 - mw / 2), window.innerWidth - mw - 8);
  const top = Math.max(8, rect.top - mh - 8);
  menu.style.left = left + "px";
  menu.style.top = top + "px";
  menu.querySelectorAll("[data-sleep]").forEach(b => {
    const val = b.dataset.sleep;
    const on = (val === "eot" && sleepMode === "eot") || (val === "0" && sleepMode === "off" && !sleepAt);
    b.classList.toggle("on", on);
  });
}
$("#sleepb").onclick = e => { e.stopPropagation(); openSleepMenu(e.currentTarget); };
$("#npSleep").onclick = e => { e.stopPropagation(); openSleepMenu(e.currentTarget); };
document.addEventListener("click", e => {
  const m = $("#sleepMenu");
  if (!m.hidden && !e.target.closest("#sleepMenu")) m.hidden = true;
});
$("#sleepMenu").addEventListener("click", e => {
  const b = e.target.closest("[data-sleep]");
  if (!b) return;
  const v = b.dataset.sleep;
  $("#sleepMenu").hidden = true;
  if (sleepTimer) { clearInterval(sleepTimer); sleepTimer = null; }
  sleepAt = 0;
  if (v === "0") {
    sleepMode = "off";
    syncBtns();
    showToast("Sleep timer off");
  } else if (v === "eot") {
    sleepMode = "eot";
    for (const sel of ["#sleepb", "#npSleep"]) {
      $(sel).innerHTML = ICON.moon + "<span>EoT</span>";
      $(sel).classList.add("on");
    }
    showToast("Sleep timer: End of track");
  } else {
    const mins = parseInt(v, 10) || 15;
    sleepMode = "timer";
    sleepAt = Date.now() + mins * 60000;
    sleepTimer = setInterval(sleepTick, 1000);
    sleepTick();
    showToast(`Sleep timer: ${mins} min (10s fade-out)`);
  }
});

// ---- Tag Manager
function tagCounts() {
  const counts = new Map();
  for (const id of Object.keys(tagsMap)) {
    for (const tg of tagsMap[id] || []) counts.set(tg, (counts.get(tg) || 0) + 1);
  }
  return [...counts.entries()].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
}

function renderTagMgr() {
  const rows = tagCounts();
  const selN = selectedIds.size;
  const hint = $("#tagBulkHint");
  if (hint) hint.textContent = selN ? selN + " selected" : "Select tracks to bulk-tag";
  $("#tagMgrBody").innerHTML = rows.length
    ? `<div class="tagmgr-head">${rows.length} tag${rows.length === 1 ? "" : "s"}</div>` +
      rows.map(([tg, n]) => `<div class="tagrow">
        <span class="tr-name">#${esc(tg)}</span>
        <span class="sr-val">${n}</span>
        <button type="button" class="mini" data-tg-rename="${esc(tg)}">Rename</button>
        <button type="button" class="mini danger" data-tg-del="${esc(tg)}">Delete</button>
      </div>`).join("")
    : '<div class="mono-stat">No tags yet — add some from Now Playing or by selecting tracks.</div>';
}

async function postTags(payload) {
  const r = await fetch("/api/tags", {
    method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(payload)
  });
  const d = await r.json().catch(() => ({}));
  if (d && d.tags) { tagsMap = d.tags; DATA.state.tags = d.tags; }
  return d;
}

if ($("#tagsBtn")) $("#tagsBtn").onclick = async () => {
  try {
    const r = await fetch("/api/tags");
    if (r.ok) { const d = await r.json(); if (d && d.tags) { tagsMap = d.tags; DATA.state.tags = d.tags; } }
  } catch (e) {}
  renderTagMgr();
  const dlg = $("#tagDlg");
  if (typeof dlg.showModal === "function") dlg.showModal(); else dlg.setAttribute("open", "");
};
if ($("#tagClose")) $("#tagClose").onclick = () => $("#tagDlg").close();

if ($("#tagMgrBody")) $("#tagMgrBody").addEventListener("click", async (e) => {
  const rn = e.target.closest("[data-tg-rename]");
  const dl = e.target.closest("[data-tg-del]");
  if (rn) {
    const from = rn.dataset.tgRename;
    const to = window.prompt("Rename tag #" + from + " to:", from);
    if (!to || to.trim().toLowerCase() === from) return;
    await postTags({ action: "rename", from: from, to: to.trim().toLowerCase() });
    if (fTag === from) fTag = to.trim().toLowerCase();
    renderTagMgr(); render(true); showToast("Renamed to #" + to.trim().toLowerCase());
  } else if (dl) {
    const from = dl.dataset.tgDel;
    if (!window.confirm("Delete #" + from + " from all tracks?")) return;
    await postTags({ action: "delete", from: from });
    if (fTag === from) fTag = "";
    renderTagMgr(); render(true); buildFilters(); showToast("Deleted #" + from);
  }
});

async function bulkTag(action) {
  const tag = ($("#tagBulkName").value || "").trim().toLowerCase();
  const ids = [...selectedIds];
  if (!tag) { showToast("Type a tag name first"); return; }
  if (!ids.length) { showToast("Select tracks first"); return; }
  for (const id of ids) await postTags({ action: action, id: id, tag: tag });
  $("#tagBulkName").value = "";
  renderTagMgr(); render(true);
  showToast((action === "add" ? "Tagged " : "Untagged ") + ids.length + " with #" + tag);
}
if ($("#tagBulkApply")) $("#tagBulkApply").onclick = () => bulkTag("add");
if ($("#tagBulkRemove")) $("#tagBulkRemove").onclick = () => bulkTag("remove");

// ---- Listening Stats Modal
function openStatsModal() {
  const items = DATA.items || [];
  const plays = DATA.state.plays || {};
  let totalDur = 0, totalPlays = 0, playedCount = 0;
  const byCreator = new Map();
  for (let i = 0; i < items.length; i++) {
    const x = items[i];
    totalDur += (x.dur || 0);
    const pc = plays[x.id] || 0;
    totalPlays += pc;
    if (pc > 0 || (progMap[x.id] && progMap[x.id].done)) playedCount++;
    byCreator.set(x.creator, (byCreator.get(x.creator) || 0) + (pc || 0));
  }
  const hrs = Math.floor(totalDur / 3600);
  const mins = Math.floor((totalDur % 3600) / 60);
  const pct = items.length ? Math.round((playedCount / items.length) * 100) : 0;

  const topCreators = [...byCreator.entries()]
    .sort((a, b) => b[1] - a[1])
    .slice(0, 5);
  const topTracks = [...items]
    .filter(x => (plays[x.id] || 0) > 0)
    .sort((a, b) => (Number(plays[b.id]) || 0) - (Number(plays[a.id]) || 0))
    .slice(0, 5);

  $("#statsBody").innerHTML = `
    <div class="stats-kpis">
      <div class="kpi"><div class="kpi-v">${items.length.toLocaleString()}</div><div class="kpi-k">Total Tracks</div></div>
      <div class="kpi"><div class="kpi-v">${hrs}h ${mins}m</div><div class="kpi-k">Library Duration</div></div>
      <div class="kpi"><div class="kpi-v">${totalPlays.toLocaleString()}</div><div class="kpi-k">Total Plays</div></div>
      <div class="kpi"><div class="kpi-v">${pct}%</div><div class="kpi-k">Played (${playedCount}/${items.length})</div></div>
    </div>
    <div class="stats-sec">
      <h4>Listening Heatmap <span class="mono-stat">last 16 weeks</span></h4>
      <div id="heatGrid" class="heat-grid"><div class="mono-stat">Loading…</div></div>
    </div>
    <div class="stats-sec">
      <h4>Top Creators</h4>
      ${topCreators.map(([cr, c]) => `<button type="button" class="stats-row" data-st-creator="${esc(cr)}"><span class="sr-name">${esc(cr)}</span><span class="sr-val">${c} plays</span></button>`).join("") || '<div class="mono-stat">No plays yet</div>'}
    </div>
    <div class="stats-sec">
      <h4>Most Played Tracks</h4>
      ${topTracks.map(x => `<button type="button" class="stats-row" data-st-track="${x.id}"><span class="sr-name">${esc(x.title)}</span><span class="sr-val">${plays[x.id]}▶</span></button>`).join("") || '<div class="mono-stat">Play some tracks to populate rankings</div>'}
    </div>`;
  renderHeatmap(listenDays);
  fetch("/api/listen").then(r => r.ok ? r.json() : null).then(d => { if (d && d.days) { listenDays = d.days; renderHeatmap(listenDays); } }).catch(() => {});
  const dlg = $("#statsDlg");
  if (typeof dlg.showModal === "function") dlg.showModal(); else dlg.setAttribute("open", "");
}
$("#statsBtn").onclick = openStatsModal;
if ($("#rescanBtn")) $("#rescanBtn").onclick = async () => {
  try {
    const r = await fetch("/api/rescan", { method: "POST" });
    showToast(r.ok ? "Rescan started" : "Rescan failed");
  } catch (e) { showToast("Rescan failed"); }
};
function syncPfpBtn() {
  const b = $("#pfpBtn");
  if (!b) return;
  b.textContent = coverFallback === "creator" ? "Creator Icons: On" : "Creator Icons: Off";
  b.setAttribute("aria-pressed", coverFallback === "creator" ? "true" : "false");
}

// ---- listen heartbeat (per-day listening minutes for the stats heatmap)
function flushListen(force) {
  if (!listenMark) { if (!listenAcc) return; }
  else { listenAcc += (Date.now() - listenMark) / 1000; listenMark = Date.now(); }
  if (!force && listenAcc < 30) return;
  const secs = Math.round(listenAcc);
  listenAcc = 0;
  if (secs <= 0) return;
  fetch("/api/listen", {
    method: "POST", headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ secs: secs }), keepalive: !!force
  }).catch(() => {});
}
audio.addEventListener("playing", () => { listenMark = Date.now(); });
audio.addEventListener("pause", () => { flushListen(false); listenMark = 0; });
setInterval(() => { if (!audio.paused) flushListen(false); }, 20000);

if ($("#smartBtn")) {
  syncSmartBtn();
  $("#smartBtn").onclick = () => {
    smartShuffle = !smartShuffle;
    try { localStorage.setItem("gbsmartshuffle", smartShuffle ? "1" : "0"); } catch (e) {}
    syncSmartBtn();
    showToast(smartShuffle ? "Shuffle: smart (unplayed first)" : "Shuffle: random");
  };
}
function syncSmartBtn() {
  const b = $("#smartBtn");
  if (!b) return;
  b.textContent = "Smart Shuffle: " + (smartShuffle ? "On" : "Off");
  b.setAttribute("aria-pressed", smartShuffle ? "true" : "false");
}
if ($("#pfpBtn")) $("#pfpBtn").onclick = () => {
  coverFallback = coverFallback === "creator" ? "gb" : "creator";
  try { localStorage.setItem("gbcoverfb", coverFallback); } catch (e) {}
  syncPfpBtn();
  render(true);
  if (typeof renderContinueRail === "function") renderContinueRail();
  if (cur) { const a = $("#art"); if (a) { a.dataset.artId = cur.id; a.src = noArtFor(cur) ? monoSvgUri(cur.creator) : artUrl(cur.id); } if (typeof syncNowPlayingMeta === "function") syncNowPlayingMeta(); }
  showToast(coverFallback === "creator" ? "Missing covers: creator icons (this device)" : "Missing covers: GB placeholder (this device)");
};
syncPfpBtn();
$("#statsClose").onclick = () => $("#statsDlg").close();
$("#statsBody").addEventListener("click", e => {
  const cr = e.target.closest("[data-st-creator]");
  if (cr) {
    fCreator = cr.dataset.stCreator; fCat = ""; plView = null; spView = null;
    shown = 0; invalidateList(); buildFilters(); renderPlaylists(); render(true);
    $("#statsDlg").close();
    return;
  }
  const tr = e.target.closest("[data-st-track]");
  if (tr) {
    const x = byId.get(tr.dataset.stTrack);
    if (x) play(x);
    $("#statsDlg").close();
  }
});

// ---- Multi-select Batch Mode
function setSelectMode(on) {
  selectMode = !!on;
  if (!selectMode) selectedIds.clear();
  document.body.classList.toggle("select-mode", selectMode);
  $("#selectBtn").classList.toggle("on", selectMode);
  syncBatchBar();
  render(true);
}
function toggleSelectId(id) {
  if (selectedIds.has(id)) selectedIds.delete(id);
  else selectedIds.add(id);
  patchCard(id);
  syncBatchBar();
}
function syncBatchBar() {
  const bar = $("#batchBar");
  if (!bar) return;
  bar.hidden = !(selectMode && selectedIds.size > 0);
  $("#batchCount").textContent = selectedIds.size + " selected";
}
$("#selectBtn").onclick = () => setSelectMode(!selectMode);
$("#batchClear").onclick = () => { selectedIds.clear(); syncBatchBar(); render(true); };
$("#batchDone").onclick = () => setSelectMode(false);
$("#batchQueue").onclick = () => {
  let n = 0;
  for (const id of selectedIds) { addQueue(id); n++; }
  showToast(`Queued ${n} selected tracks`);
  setSelectMode(false);
};
$("#batchPl").onclick = () => {
  if (!selectedIds.size) return;
  batchPlMode = true;
  addToPlaylist([...selectedIds][0]);
};

// ---- Command Palette (Ctrl+K / Cmd+K) & Keyboard Shortcuts (?)
let cmdItems = [], cmdHi = 0;
function openCmdPalette() {
  const dlg = $("#cmdDlg");
  $("#cmdInput").value = "";
  renderCmdList("");
  if (typeof dlg.showModal === "function") dlg.showModal(); else dlg.setAttribute("open", "");
  setTimeout(() => $("#cmdInput").focus(), 20);
}
function renderCmdList(query) {
  const ql = (query || "").trim().toLowerCase();
  const actions = [
    { kind: "Action", label: "Open Listening Stats", run: openStatsModal },
    { kind: "Action", label: "Listening History", run: () => openHistoryPanel() },
    { kind: "Action", label: "Toggle Samples Bank", run: () => toggleSamplesView() },
    { kind: "Action", label: "Cycle A–B Loop", run: cycleAB },
    { kind: "Action", label: "Add Bookmark at Current Time", run: () => addBookmark("") },
    { kind: "Action", label: "Toggle Shuffle", run: () => $("#shufb").click() },
    { kind: "Action", label: "Clear All Filters", run: clearAllFilters },
    { kind: "Action", label: "Keyboard Shortcuts (?)", run: openKeysDlg },
    { kind: "Action", label: "Copy Timestamp Link", run: () => copyTimestampLink() }
  ];
  const out = [];
  for (const a of actions) {
    if (!ql || a.label.toLowerCase().includes(ql)) out.push(a);
  }
  for (const s of samplesList) {
    const lbl = s.label || "Sample";
    if (!ql || lbl.toLowerCase().includes(ql)) {
      out.push({ kind: "Sample", label: `${lbl} (${fmt(s.a)}–${fmt(s.b)})`, run: () => {
        const x = byId.get(s.id); if (!x) return;
        play(x, s.a); loopA = s.a; loopB = s.b; loopTrackId = x.id; syncAB(); startAbWatch();
      }});
    }
  }
  if (ql) {
    const crs = [...new Set(DATA.items.map(x => x.creator))].filter(c => c.toLowerCase().includes(ql)).slice(0, 4);
    for (const cr of crs) out.push({ kind: "Creator", label: cr, run: () => { fCreator = cr; fCat = ""; invalidateList(); buildFilters(); render(true); } });
    const trks = DATA.items.filter(x => x._s.includes(ql)).slice(0, 8);
    for (const x of trks) out.push({ kind: "Track", label: `${x.title} — ${x.creator}`, run: () => play(x) });
  }
  cmdItems = out.slice(0, 14);
  cmdHi = 0;
  $("#cmdList").innerHTML = cmdItems.map((it, idx) =>
    `<button type="button" class="cmd-item${idx === 0 ? " hi" : ""}" data-ci="${idx}"><span>${esc(it.label)}</span><span class="cmd-tag">${it.kind}</span></button>`
  ).join("") || '<div class="mono-stat" style="padding:8px">No matches</div>';
}
$("#cmdInput").addEventListener("input", e => renderCmdList(e.target.value));
$("#cmdInput").addEventListener("keydown", e => {
  if (e.key === "ArrowDown") { e.preventDefault(); cmdHi = (cmdHi + 1) % Math.max(1, cmdItems.length); }
  else if (e.key === "ArrowUp") { e.preventDefault(); cmdHi = cmdHi <= 0 ? Math.max(0, cmdItems.length - 1) : cmdHi - 1; }
  else if (e.key === "Enter" && cmdItems[cmdHi]) {
    e.preventDefault();
    const fn = cmdItems[cmdHi].run;
    $("#cmdDlg").close();
    fn();
    return;
  } else return;
  $("#cmdList").querySelectorAll(".cmd-item").forEach((el, i) => el.classList.toggle("hi", i === cmdHi));
});
$("#cmdList").addEventListener("click", e => {
  const b = e.target.closest("[data-ci]");
  if (!b) return;
  const it = cmdItems[+b.dataset.ci];
  $("#cmdDlg").close();
  if (it) it.run();
});

function openKeysDlg() {
  const dlg = $("#keysDlg");
  if (typeof dlg.showModal === "function") dlg.showModal(); else dlg.setAttribute("open", "");
}
$("#keysClose").onclick = () => $("#keysDlg").close();

// Extended global keyboard shortcuts (Ctrl+K, ?, B, F, M, ArrowLeft/Right)
document.addEventListener("keydown", e => {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
    e.preventDefault();
    openCmdPalette();
    return;
  }
  const tag = (e.target.tagName || "").toUpperCase();
  if (tag === "INPUT" || tag === "SELECT" || tag === "TEXTAREA") return;
  if (e.key === "?") { e.preventDefault(); openKeysDlg(); }
  else if ((e.key === "b" || e.key === "B") && cur) { e.preventDefault(); addBookmark(""); }
  else if ((e.key === "f" || e.key === "F") && cur) { e.preventDefault(); $("#fav").click(); }
  else if ((e.key === "m" || e.key === "M") && cur) { e.preventDefault(); audio.muted = !audio.muted; showToast(audio.muted ? "Muted" : "Unmuted"); }
  else if (e.key === "ArrowLeft" && cur) { e.preventDefault(); seekBy(-15); }
  else if (e.key === "ArrowRight" && cur) { e.preventDefault(); seekBy(15); }
});


// ---------------------------------------------------------------- v0.4.1 Upgrades

// ---- 1. Waveform Scrubber (#npWave)
const waveCache = new Map();
let waveLoadingId = null;

async function loadWaveformFor(id) {
  if (!id) return;
  if (waveCache.has(id)) {
    drawWaveform();
    return;
  }
  if (waveLoadingId === id) return;
  waveLoadingId = id;
  try {
    const r = await fetch(`/api/waveform?id=${encodeURIComponent(id)}&bins=100`);
    if (r.ok) {
      const d = await r.json();
      if (d && Array.isArray(d.bins) && d.bins.length) {
        waveCache.set(id, d.bins);
        if (cur && cur.id === id) drawWaveform();
      }
    }
  } catch (e) {}
  if (waveLoadingId === id) waveLoadingId = null;
}

function drawWaveform() {
  const cv = $("#npWave");
  if (!cv || !cur) return;
  const bins = waveCache.get(cur.id);
  const ctx = cv.getContext("2d");
  const W = cv.width, H = cv.height;
  ctx.clearRect(0, 0, W, H);
  if (!bins || !bins.length) return;

  const dur = (audio.duration && isFinite(audio.duration)) ? audio.duration : (cur.dur || 0);
  const playFrac = dur > 0 ? Math.min(Math.max(audio.currentTime / dur, 0), 1) : 0;
  const hasLoop = abActive() && dur > 0;
  const aFrac = hasLoop ? Math.min(Math.max(loopA / dur, 0), 1) : -1;
  const bFrac = hasLoop ? Math.min(Math.max(loopB / dur, 0), 1) : -1;

  const n = bins.length;
  const gap = 1;
  const bw = Math.max(1, (W - gap * (n - 1)) / n);
  const heat = (cur && heatId === cur.id && heatBins && heatBins.length) ? heatBins : null;
  for (let i = 0; i < n; i++) {
    const f = (i + 0.5) / n;
    const amp = Math.min(Math.max(bins[i], 0.08), 1);
    const barH = Math.max(3, amp * (H - 4));
    const y = (H - barH) / 2;
    const inLoop = hasLoop && f >= aFrac && f <= bFrac;
    const barStart = i / n, barEnd = (i + 1) / n;
    const x = i * (bw + gap);
    if (heat) {
      const hi = Math.min(99, Math.floor(f * 100));
      const h = heat[hi] || 0;
      if (h > 0.12) {
        ctx.fillStyle = "rgba(255,105,180," + (0.10 + 0.34 * h).toFixed(3) + ")";
        ctx.fillRect(x - 0.5, y - 2, bw + 1, barH + 4);
      }
    }
    const playedFrac = Math.min(Math.max((playFrac - barStart) / (barEnd - barStart), 0), 1);
    if (inLoop) {
      ctx.fillStyle = "rgba(" + accRgb() + ", 0.58)";
      ctx.fillRect(x, y, bw, barH);
      if (playedFrac > 0) {
        ctx.fillStyle = accHiHex();
        ctx.fillRect(x, y, bw * playedFrac, barH);
      }
    } else {
      ctx.fillStyle = "#2d2b3c";
      ctx.fillRect(x, y, bw, barH);
      if (playedFrac > 0) {
        ctx.fillStyle = accHex();
        ctx.fillRect(x, y, bw * playedFrac, barH);
      }
    }
  }
}

// ---- 2. Offline PWA Downloads (ghostbox-offline-v1)

// ---- Data Saver: block offline downloads while on mobile data ----
let dataSaver = (() => { try { return localStorage.getItem("gbdatasaver") === "1"; } catch (e) { return false; } })();
function onMobileData() {
  try {
    const c = navigator.connection || navigator.mozConnection || navigator.webkitConnection;
    if (c && c.type === "cellular") return true;
  } catch (e) {}
  return false;
}
function canDownloadNow() {
  if (!dataSaver) return true;
  if (onMobileData()) { showToast("Data saver: downloads blocked on mobile data"); return false; }
  return true;
}

const OFFLINE_CACHE_NAME = "ghostbox-offline-v1";

async function refreshOfflineSet() {
  try {
    const stored = JSON.parse(localStorage.getItem("gboffline") || "[]");
    if (Array.isArray(stored)) offlineIds = new Set(stored);
  } catch (e) {}
  if ("caches" in window) {
    try {
      const c = await caches.open(OFFLINE_CACHE_NAME);
      const keys = await c.keys();
      const found = new Set();
      for (const req of keys) {
        const u = new URL(req.url);
        const id = u.searchParams.get("id");
        if (id) found.add(id);
      }
      offlineIds = found;
      localStorage.setItem("gboffline", JSON.stringify([...offlineIds]));
    } catch (e) {}
  }
  buildFilters();
  syncOfflineBtn();
}

function syncOfflineBtn() {
  const b = $("#npOffline");
  if (!b || !cur) return;
  const isOff = offlineIds.has(cur.id);
  b.textContent = isOff ? "✓" : "↓";
  b.classList.toggle("off-ok", isOff);
  b.title = isOff ? "Saved offline (tap to remove)" : "Save for offline playback";
}

async function toggleOfflineTrack(id, btnEl) {
  if (!id) return;
  const key = "/audio?id=" + encodeURIComponent(id);
  if (offlineIds.has(id)) {
    if ("caches" in window) {
      try {
        const c = await caches.open(OFFLINE_CACHE_NAME);
        await c.delete(key);
      } catch (e) {}
    }
    offlineIds.delete(id);
    localStorage.setItem("gboffline", JSON.stringify([...offlineIds]));
    patchCard(id);
    buildFilters();
    renderPlaylists();
    syncOfflineBtn();
    if (fOffline) { invalidateList(); render(true); }
    showToast("Removed offline copy");
    return;
  }
  if (btnEl) btnEl.textContent = "Saving…";
  if (!canDownloadNow()) { if (btnEl) btnEl.textContent = "↓"; return; }
  try {
    const resp = await fetch(key);
    if (!resp.ok) throw new Error("HTTP " + resp.status);
    if ("caches" in window) {
      const c = await caches.open(OFFLINE_CACHE_NAME);
      await c.put(key, resp.clone());
    }
    offlineIds.add(id);
    localStorage.setItem("gboffline", JSON.stringify([...offlineIds]));
    patchCard(id);
    buildFilters();
    syncOfflineBtn();
    showToast("Saved for offline playback");
  } catch (e) {
    if (btnEl) btnEl.textContent = "↓ Offline";
    showToast("Offline save failed");
  }
}


// ---- Download menu: one ↓ button per card -> "Download MP3" / "Save offline"
let dlMenuEl = null, dlMenuId = null, dlMenuBtn = null;
function ensureDlMenu() {
  if (dlMenuEl) return dlMenuEl;
  const m = document.createElement("div");
  m.id = "dlMenu"; m.className = "dl-menu"; m.setAttribute("role", "menu"); m.hidden = true;
  m.innerHTML = '<button type="button" role="menuitem" data-dl="mp3">Download MP3</button><button type="button" role="menuitem" data-dl="offline">Save offline</button>';
  document.body.append(m);
  m.addEventListener("click", ev => {
    const b = ev.target.closest("[data-dl]");
    if (!b || !dlMenuId) return;
    const id = dlMenuId;
    if (b.dataset.dl === "mp3") {
      const a = document.createElement("a");
      a.href = "/audio?id=" + encodeURIComponent(id) + "&dl=1";
      a.download = "";
      document.body.append(a); a.click(); a.remove();
      showToast("Downloading MP3…");
    } else {
      toggleOfflineTrack(id, null);
    }
    closeDlMenu();
  });
  document.addEventListener("pointerdown", ev => {
    if (dlMenuEl && !dlMenuEl.hidden && !ev.target.closest("#dlMenu") && !ev.target.closest(".dlmenu")) closeDlMenu();
  }, true);
  document.addEventListener("keydown", ev => { if (ev.key === "Escape") closeDlMenu(); });
  dlMenuEl = m;
  return m;
}
function openDlMenu(btn) {
  const m = ensureDlMenu();
  const id = btn.dataset.dlId;
  dlMenuId = id; dlMenuBtn = btn;
  const off = offlineIds.has(id);
  const ob = m.querySelector('[data-dl="offline"]');
  if (ob) ob.textContent = off ? "Remove offline copy" : "Save offline";
  m.hidden = false;
  const r = btn.getBoundingClientRect();
  const mw = 180, mh = m.offsetHeight || 84;
  const left = Math.min(Math.max(8, r.right - mw), window.innerWidth - mw - 8);
  let top = r.top - mh - 6;
  if (top < 8) top = r.bottom + 6;
  m.style.left = left + "px";
  m.style.top = top + "px";
  document.querySelectorAll(".dlmenu[aria-expanded=true]").forEach(b => b.setAttribute("aria-expanded", "false"));
  btn.setAttribute("aria-expanded", "true");
  const first = m.querySelector("button");
  if (first) first.focus({ preventScroll: true });
}
function closeDlMenu() {
  if (dlMenuEl) dlMenuEl.hidden = true;
  if (dlMenuBtn) dlMenuBtn.setAttribute("aria-expanded", "false");
  dlMenuId = null; dlMenuBtn = null;
}

async function saveTracksOffline(ids, quiet) {
  const todo = ids.filter(id => !offlineIds.has(id));
  if (!todo.length) { if (!quiet) showToast("All tracks already saved offline"); return; }
  if (!canDownloadNow()) return;
  if (!quiet) showToast(`Saving ${todo.length} track(s) offline…`);
  let ok = 0;
  for (const id of todo) {
    if (dataSaver && onMobileData()) { showToast(`Data saver: paused after ${ok} track(s)`); break; }
    const key = "/audio?id=" + encodeURIComponent(id);
    try {
      const resp = await fetch(key);
      if (resp.ok && "caches" in window) {
        const c = await caches.open(OFFLINE_CACHE_NAME);
        await c.put(key, resp.clone());
        offlineIds.add(id);
        try { offSizes[id] = (await resp.clone().blob()).size; } catch (e) {}
        ok++;
      }
    } catch (e) {}
  }
  offSizeSave();
  localStorage.setItem("gboffline", JSON.stringify([...offlineIds]));
  buildFilters();
  render(true);
  syncOfflineBtn();
  renderPlaylists();
  if (ok || !quiet) showToast(quiet ? `Auto-saved ${ok} favourite(s) offline` : `Saved ${ok} track(s) offline`);
}

async function clearAllOffline() {
  if ("caches" in window) {
    try { await caches.delete(OFFLINE_CACHE_NAME); } catch (e) {}
  }
  offlineIds.clear();
  localStorage.setItem("gboffline", "[]");
  if (fOffline) fOffline = false;
  invalidateList();
  buildFilters();
  render(true);
  syncOfflineBtn();
  showToast("Cleared offline cache");
}

$("#offlineChip").onclick = () => {
  fOffline = !fOffline;
  shown = 0; invalidateList(); buildFilters(); render(true);
};
$("#npOffline").onclick = () => { if (cur) toggleOfflineTrack(cur.id, $("#npOffline")); };
$("#batchOffline").onclick = async () => {
  const ids = [...selectedIds];
  setSelectMode(false);
  await saveTracksOffline(ids);
};

// Inject offline storage summary into Stats modal when opened
const _origOpenStats = openStatsModal;
openStatsModal = async function() {
  _origOpenStats();
  let mb = "0.0 MB";
  if ("caches" in window && offlineIds.size) {
    try {
      const c = await caches.open(OFFLINE_CACHE_NAME);
      const keys = await c.keys();
      let bytes = 0;
      for (const req of keys) {
        const r = await c.match(req);
        if (r) {
          const cl = parseInt(r.headers.get("content-length") || "0", 10);
          bytes += cl || (await r.clone().arrayBuffer()).byteLength;
        }
      }
      mb = (bytes / (1024 * 1024)).toFixed(1) + " MB";
    } catch (e) {}
  }
  const sec = document.createElement("div");
  sec.className = "stats-sec";
  sec.innerHTML = `<h4>Offline Storage</h4><div class="stats-row"><span class="sr-name">${offlineIds.size} track(s) cached (${mb})</span><button type="button" id="clearOfflineBtn" class="mini">Clear Offline</button></div>`;
  $("#statsBody").appendChild(sec);
  $("#clearOfflineBtn").onclick = async () => { await clearAllOffline(); $("#statsDlg").close(); };
};
$("#statsBtn").onclick = openStatsModal;

// ---- 3. Custom Tags
function allUniqueTags() {
  const set = new Set();
  for (const arr of Object.values(tagsMap)) {
    if (Array.isArray(arr)) arr.forEach(t => set.add(t));
  }
  return [...set].sort();
}

function rebuildSearchTags() {
  const items = DATA.items || [];
  for (let i = 0; i < items.length; i++) {
    const x = items[i];
    const tgs = tagsMap[x.id] || [];
    x._s = (x.title + " " + x.cat + " " + x.creator + " " + tgs.join(" ")).toLowerCase();
  }
}

function renderTagDropdown() {
  const tags = allUniqueTags();
  const wrap = $("#tagFilterWrap");
  const sel = $("#selTag");
  const dl = $("#allTagsDatalist");
  if (dl) dl.innerHTML = tags.map(t => `<option value="${esc(t)}">`).join("");
  if (!wrap || !sel) return;
  wrap.hidden = tags.length === 0;
  if (fTag && !tags.includes(fTag)) fTag = "";
  sel.innerHTML = '<option value="">All Tags</option>' + tags.map(t => `<option value="${esc(t)}">#${esc(t)}</option>`).join("");
  sel.value = fTag;
}
$("#selTag").onchange = e => {
  fTag = e.target.value;
  shown = 0; invalidateList(); buildFilters(); render(true);
};

function renderNpTags() {
  const box = $("#npTags");
  if (!box || !cur) return;
  const list = tagsMap[cur.id] || [];
  box.innerHTML = list.map(t =>
    `<span class="tag-pill"><span data-nptag-go="${esc(t)}" style="cursor:pointer">#${esc(t)}</span><button type="button" data-nptag-rm="${esc(t)}" aria-label="Remove tag">×</button></span>`
  ).join("");
}

async function addCustomTag(raw) {
  if (!cur) return;
  const tag = String(raw || "").trim().toLowerCase().slice(0, 32);
  if (!tag) return;
  $("#npTagInput").value = "";
  const r = await fetch("/api/tags", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ action: "add", id: cur.id, tag })
  }).catch(() => null);
  if (r && r.ok) { const d = await r.json(); if (d.tags) tagsMap = d.tags; }
  rebuildSearchTags();
  renderNpTags();
  buildFilters();
  patchCard(cur.id);
  showToast("Tagged #" + tag);
}

$("#npTagBtn").onclick = () => addCustomTag($("#npTagInput").value);
$("#npTagInput").addEventListener("keydown", e => {
  if (e.key === "Enter") { e.preventDefault(); addCustomTag($("#npTagInput").value); }
});
$("#npTags").addEventListener("click", async e => {
  const rm = e.target.closest("[data-nptag-rm]");
  if (rm && cur) {
    const tag = rm.dataset.nptagRm;
    const r = await fetch("/api/tags", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ action: "remove", id: cur.id, tag })
    }).catch(() => null);
    if (r && r.ok) { const d = await r.json(); if (d.tags) tagsMap = d.tags; }
    rebuildSearchTags();
    renderNpTags();
    buildFilters();
    patchCard(cur.id);
    showToast("Removed #" + tag);
    return;
  }
  const go = e.target.closest("[data-nptag-go]");
  if (go) {
    fTag = go.dataset.nptagGo;
    openNowPlaying(false);
    shown = 0; invalidateList(); buildFilters(); render(true);
    showToast("Filtered by #" + fTag);
  }
});

// Include tags in Ctrl+K Command Palette
const _origRenderCmd = renderCmdList;
renderCmdList = function(query) {
  _origRenderCmd(query);
  const ql = (query || "").trim().toLowerCase().replace(/^#/, "");
  if (!ql) return;
  const matchingTags = allUniqueTags().filter(t => t.includes(ql)).slice(0, 3);
  if (!matchingTags.length) return;
  for (const t of matchingTags) {
    cmdItems.unshift({
      kind: "Tag",
      label: "#" + t,
      run: () => { fTag = t; shown = 0; invalidateList(); buildFilters(); render(true); }
    });
  }
  cmdItems = cmdItems.slice(0, 14);
  $("#cmdList").innerHTML = cmdItems.map((it, idx) =>
    `<button type="button" class="cmd-item${idx === 0 ? " hi" : ""}" data-ci="${idx}"><span>${esc(it.label)}</span><span class="cmd-tag">${it.kind}</span></button>`
  ).join("");
};

// ---- 4. Optional Crossfade (Off / 2s / 4s / 6s)
const audioB = $("#audioB");
let xfadeActive = false, xfadeRaf = 0, xfadeTarget = null;
audio.addEventListener("volumechange", () => { if (xfadeActive && audio.muted) cancelCrossfade(); });

function syncXfadeUi() {
  document.querySelectorAll("#xfadeBtns [data-xf]").forEach(b => {
    b.classList.toggle("on", parseInt(b.dataset.xf, 10) === crossfadeSec);
  });
}
syncXfadeUi();
$("#xfadeBtns").addEventListener("click", e => {
  const b = e.target.closest("[data-xf]");
  if (!b) return;
  crossfadeSec = parseInt(b.dataset.xf, 10) || 0;
  localStorage.setItem("gbxfade", String(crossfadeSec));
  syncXfadeUi();
  showToast(crossfadeSec ? `Crossfade: ${crossfadeSec}s` : "Crossfade off");
});

function cancelCrossfade() {
  if (xfadeRaf) { cancelAnimationFrame(xfadeRaf); xfadeRaf = 0; }
  xfadeActive = false;
  xfadeTarget = null;
  audioB.pause();
  audioB.removeAttribute("src");
  audio.volume = 1;
}

function maybeTriggerCrossfade() {
  if (!crossfadeSec || xfadeActive || !cur || audio.paused || audio.muted || abActive() || rep === "one" || chainActive || sleepMode === "eot") return;
  if (!audio.duration || !isFinite(audio.duration) || audio.duration < crossfadeSec + 2) return;
  const rem = audio.duration - audio.currentTime;
  if (rem > crossfadeSec || rem <= 0.15) return;

  const nextId = queue.length ? queue[0] : (pickNext() || {}).id;
  if (!nextId || nextId === cur.id) return;
  const nextTrack = byId.get(nextId);
  if (!nextTrack) return;

  xfadeActive = true;
  xfadeTarget = nextTrack;
  audioB.src = "/audio?id=" + nextTrack.id;
  audioB.playbackRate = rate;
  audioB.volume = 0;
  const startMs = performance.now();
  const durMs = Math.max(500, rem * 1000);
  audioB.play().catch(() => { cancelCrossfade(); });

  const step = () => {
    if (!xfadeActive) return;
    const p = Math.min(1, (performance.now() - startMs) / durMs);
    audio.volume = Math.max(0, 1 - p);
    audioB.volume = audio.muted ? 0 : Math.min(1, p);
    if (p < 1) {
      xfadeRaf = requestAnimationFrame(step);
    } else {
      const posB = audioB.currentTime || 0;
      const target = xfadeTarget;
      cancelCrossfade();
      if (queue.length && queue[0] === target.id) { queue.shift(); saveQueue(); renderQueue(); }
      play(target, posB);
    }
  };
  xfadeRaf = requestAnimationFrame(step);
}

// ---- 5. Lightweight Sample Chain Playback
function syncChainUi() {
  $("#chainPlayBtn").hidden = chainActive;
  $("#chainStopBtn").hidden = !chainActive;
  $("#chainLoopBtn").classList.toggle("on", chainLoop);
  document.querySelectorAll("#samplesGrid .sample-pad").forEach((el, i) => {
    el.classList.toggle("chain-on", chainActive && i === chainIdx);
  });
}

function playChainAt(idx) {
  if (!samplesList.length) { stopSampleChain(); return; }
  if (idx >= samplesList.length) {
    if (chainLoop) idx = 0;
    else { stopSampleChain(); showToast("Sample chain finished"); return; }
  }
  chainActive = true;
  chainIdx = idx;
  const s = samplesList[idx];
  const x = byId.get(s.id);
  if (!x) { playChainAt(idx + 1); return; }
  chainEnd = s.b;
  clearAB(false);
  if (!cur || cur.id !== x.id) play(x, s.a);
  else { audio.currentTime = s.a; audio.play().catch(() => {}); }
  syncChainUi();
}

function checkSampleChain() {
  if (!chainActive || chainIdx < 0) return;
  if (audio.currentTime >= chainEnd - 0.05) {
    playChainAt(chainIdx + 1);
  }
}

function stopSampleChain() {
  chainActive = false;
  chainIdx = -1;
  chainEnd = 0;
  syncChainUi();
}

$("#chainPlayBtn").onclick = () => {
  if (!samplesList.length) { showToast("Save some samples first"); return; }
  playChainAt(0);
  showToast(`Playing sample chain (${samplesList.length} clips)`);
};
$("#chainStopBtn").onclick = () => { stopSampleChain(); audio.pause(); showToast("Sample chain stopped"); };
$("#chainLoopBtn").onclick = () => { chainLoop = !chainLoop; syncChainUi(); showToast(chainLoop ? "Loop Chain: ON" : "Loop Chain: OFF"); };


// ---------------------------------------------------------------- v0.4.1 Mobile Declutter & Blood Drawer Wiring
(() => {
  // 1. Mobile Filters drawer toggle + active filter count badge
  const fToggle = $("#mobFilterToggle");
  const tb = $("#toolbar");
  if (fToggle && tb) {
    fToggle.onclick = () => {
      const open = !tb.classList.contains("open");
      tb.classList.toggle("open", open);
      fToggle.classList.toggle("on", open);
      fToggle.setAttribute("aria-expanded", open ? "true" : "false");
    };
  }

  // Mirror filter badge count & samples count in mobile bar
  const _origRAF = renderActiveFilters;
  renderActiveFilters = function() {
    _origRAF();
    const badge = $("#mobFilterBadge");
    if (!badge) return;
    let cnt = 0;
    if (fCreator) cnt++;
    if (fCat) cnt++;
    if (fTag) cnt++;
    if (fFav) cnt++;
    if (fUnplayed) cnt++;
    if (fOffline) cnt++;
    badge.textContent = String(cnt);
    badge.hidden = cnt === 0;
  };

  const _origRS = renderSamples;
  renderSamples = function() {
    _origRS();
    const mc = $("#mobSamplesCnt");
    if (mc) mc.textContent = String(samplesList.length);
  };

  const mobSam = $("#mobSamplesToggle");
  if (mobSam) {
    mobSam.onclick = () => {
      toggleSamplesView();
      mobSam.classList.toggle("on", samplesOpen);
    };
  }
  const _origTSV = toggleSamplesView;
  toggleSamplesView = function(force) {
    _origTSV(force);
    if (mobSam) mobSam.classList.toggle("on", samplesOpen);
  };

  // 2. Shared Tools dropdown (mobile ••• + desktop ••• Tools)
  const toolsMenu = $("#toolsMenu");
  function openToolsMenu(anchor) {
    if (!toolsMenu) return;
    const isOpen = !toolsMenu.hidden;
    if (isOpen) { toolsMenu.hidden = true; return; }
    const rect = anchor.getBoundingClientRect();
    toolsMenu.hidden = false;
    const mw = 184;
    if (window.matchMedia("(max-width: 768px)").matches) {
      // Mobile: the menu is part of the page flow so it scrolls with the page
      toolsMenu.classList.add("mob-flow");
      const left = Math.max(8, Math.min(window.innerWidth - mw - 8, rect.right - mw));
      toolsMenu.style.left = (left + window.scrollX) + "px";
      toolsMenu.style.top = (rect.bottom + 6 + window.scrollY) + "px";
      return;
    }
    toolsMenu.classList.remove("mob-flow");
    const left = Math.min(Math.max(8, rect.right - mw), window.innerWidth - mw - 8);
    const top = Math.min(rect.bottom + 6, window.innerHeight - 210);
    toolsMenu.style.left = left + "px";
    toolsMenu.style.top = top + "px";
  }
  if ($("#mobToolsBtn")) $("#mobToolsBtn").onclick = e => { e.stopPropagation(); openToolsMenu(e.currentTarget); };
  if ($("#deskToolsBtn")) $("#deskToolsBtn").onclick = e => { e.stopPropagation(); openToolsMenu(e.currentTarget); };
  document.addEventListener("click", e => {
    if (toolsMenu && !toolsMenu.hidden && !e.target.closest("#toolsMenu")) toolsMenu.hidden = true;
  });
  if (toolsMenu) {
    toolsMenu.addEventListener("click", () => { toolsMenu.hidden = true; });
  }
  if ($("#menuKeysBtn")) $("#menuKeysBtn").onclick = () => openKeysDlg();
  if ($("#menuAddBtn")) $("#menuAddBtn").onclick = () => $("#addbtn").click();

  // 3. Now Playing quick speed button + collapsed More Controls drawer (3 tabs: Clips & Loops | Audio FX | Track)
  const spdQuick = $("#npSpeedQuick");
  if (spdQuick) {
    spdQuick.onclick = () => $("#speedb").click();
  }
  const _origSyncBtns = syncBtns;
  syncBtns = function() {
    _origSyncBtns();
    if (spdQuick) {
      spdQuick.textContent = (rate === 1 ? "1×" : rate + "×");
      spdQuick.classList.toggle("on", rate !== 1);
    }
  };

  let npMoreOpen = false;
  const moreBtn = $("#npMoreBtn");
  const moreBody = $("#npMoreBody");
  const moreChev = $("#npMoreChev");

  function setNpMore(open) {
    npMoreOpen = !!open;
    if (moreBody) moreBody.hidden = !npMoreOpen;
    if (moreBtn) {
      moreBtn.classList.toggle("open", npMoreOpen);
      moreBtn.setAttribute("aria-expanded", npMoreOpen ? "true" : "false");
    }
    if (moreChev) moreChev.textContent = npMoreOpen ? "▴" : "▾";
    const sheet = $("#npSheet");
    if (sheet) sheet.classList.toggle("more-open", npMoreOpen);
  }
  if (moreBtn) moreBtn.onclick = () => setNpMore(!npMoreOpen);

  function selectNpTab3(which) {
    setNpMore(true);
    for (const [id, key] of [["#tabMarkers", "markers"], ["#tabFx", "fx"], ["#tabTrack", "track"], ["#tabCaps", "caps"]]) {
      const el = $(id);
      if (!el) continue;
      el.classList.toggle("on", which === key);
      el.setAttribute("aria-selected", which === key ? "true" : "false");
    }
    $("#paneMarkers").hidden = which !== "markers";
    $("#paneFx").hidden = which !== "fx";
    $("#paneTrack").hidden = which !== "track";
    if ($("#paneCaps")) $("#paneCaps").hidden = which !== "caps";
    if (which === "markers") renderNpMarkers();
    if (which === "fx") syncFxUi();
    if (which === "track") { renderNpTags(); syncOfflineBtn(); syncBtns(); }
    captionsOn = (which === "caps");
    if (captionsOn) loadCaptions(cur && cur.id);
  }
  $("#tabMarkers").onclick = () => selectNpTab3("markers");
  $("#tabFx").onclick = () => selectNpTab3("fx");
  if ($("#tabTrack")) $("#tabTrack").onclick = () => selectNpTab3("track");
  if ($("#tabCaps")) $("#tabCaps").onclick = () => selectNpTab3("caps");

  // Always open Now Playing in clean collapsed primary stage!
  const _origOpenNP = openNowPlaying;
  openNowPlaying = function(on) {
    if (on) setNpMore(false);
    if (!on) captionsOn = false; // sheet closed: captions go with the Captions tab
    _origOpenNP(on);
  };
})();


// ---- v0.4.2 Listening History, play-count sessions, mini spectrum ----
let playSessionSeq = 0;
let countedPlaySession = -1;
let playSessionTrack = null;

function armPlayCount(id) {
  playSessionSeq += 1;
  playSessionTrack = id;
}

function commitPlayCount() {
  if (!cur || audio.paused) return;
  if (playSessionTrack !== cur.id) return;
  if (countedPlaySession === playSessionSeq) return;
  countedPlaySession = playSessionSeq;
  // Telemetry start only for plays that actually began (not blocked/failed play())
  if (typeof telStart === "function" && (!telCur || telCur.id !== cur.id)) {
    if (telCur) telFinalize(telCur.id, 0);
    telStart(cur);
  }
  DATA.state.plays = DATA.state.plays || {};
  DATA.state.plays[cur.id] = (Number(DATA.state.plays[cur.id]) || 0) + 1;
  fetch("/api/play?id=" + encodeURIComponent(cur.id)).then(r => r.json()).then(d => {
    if (d && typeof d.plays === "number" && cur) {
      DATA.state.plays[cur.id] = d.plays;
      patchCard(cur.id);
    }
  }).catch(() => {});
  patchCard(cur.id);
  const sort = ($("#sort") && $("#sort").value) || "";
  if (sort === "played" || fUnplayed) {
    invalidateList();
    render(true);
  }
  recordListenHistory(cur);
}

audio.addEventListener("play", commitPlayCount);
audio.addEventListener("play", syncTitle);
audio.addEventListener("pause", syncTitle);
audio.addEventListener("ended", syncTitle);
audio.addEventListener("loadedmetadata", syncTitle);
audio.addEventListener("emptied", syncTitle);
document.addEventListener("visibilitychange", () => { if (!document.hidden) syncTitle(); });

function recordListenHistory(x) {
  if (!x) return;
  const entry = {
    hid: "local-" + Date.now() + "-" + Math.random().toString(16).slice(2, 8),
    id: x.id,
    ts: Date.now(),
    pos: audio.currentTime || 0,
    dur: audio.duration || x.dur || 0
  };
  DATA.state.history = Array.isArray(DATA.state.history) ? DATA.state.history : [];
  const top = DATA.state.history[0];
  if (top && top.id === x.id && entry.ts - (top.ts || 0) <= 60000) {
    top.ts = entry.ts;
    top.pos = entry.pos;
    top.dur = entry.dur;
  } else {
    DATA.state.history.unshift(entry);
    if (DATA.state.history.length > 200) DATA.state.history.length = 200;
  }
  fetch("/api/history", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ action: "record", id: x.id, pos: entry.pos, dur: entry.dur })
  }).then(r => r.json()).then(d => {
    if (d && Array.isArray(d.history)) DATA.state.history = d.history;
    if ($("#historyDlg") && $("#historyDlg").open) renderHistoryPanel();
  }).catch(() => {});
}

function historyGroupLabel(ts) {
  const d = new Date(ts);
  const now = new Date();
  const startToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  const startThat = new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const day = 86400000;
  if (startThat === startToday) return "TODAY";
  if (startThat === startToday - day) return "YESTERDAY";
  return d.toLocaleDateString("en-GB", { day: "2-digit", month: "short" }).toUpperCase();
}

function historyAgo(ts) {
  const sec = Math.max(0, Math.round((Date.now() - ts) / 1000));
  if (sec < 60) return "just now";
  if (sec < 3600) return Math.floor(sec / 60) + "m ago";
  if (sec < 86400) return Math.floor(sec / 3600) + "h ago";
  const d = new Date(ts);
  return String(d.getHours()).padStart(2, "0") + ":" + String(d.getMinutes()).padStart(2, "0");
}

function renderHistoryPanel() {
  const body = $("#historyBody");
  if (!body) return;
  const hist = Array.isArray(DATA.state.history) ? DATA.state.history.filter(e => e && typeof e === "object" && e.id) : [];
  if (!hist.length) {
    body.innerHTML = '<div class="hist-empty">No listening history yet</div>';
    return;
  }
  let html = "";
  let last = "";
  for (const e of hist) {
    const label = historyGroupLabel(e.ts || 0);
    if (label !== last) {
      html += '<div class="hist-group">' + esc(label) + '</div>';
      last = label;
    }
    const x = byId.get(e.id);
    const title = x ? x.title : "Unavailable track";
    const creator = x ? x.creator : "";
    const mono = monogram(creator);
    html += '<article class="hist-row" data-hid="' + esc(e.hid || "") + '" data-hid-track="' + esc(e.id) + '">'
      + '<span class="hist-art">' + (x && !noArtFor(x) ? '<img loading="lazy" src="' + artUrl(e.id, true) + '" alt="" onerror="this.remove()">' : '') + '<span>' + esc(mono) + '</span></span>'
      + '<span class="hist-meta"><b>' + esc(title) + '</b><small>' + esc(creator) + '</small></span>'
      + '<span class="hist-time">' + esc(historyAgo(e.ts || 0)) + '</span>'
      + '<button type="button" class="mini hist-play" data-hist-play="' + esc(e.id) + '">Play</button>'
      + '<button type="button" class="mini hist-del" data-hist-del="' + esc(e.hid || "") + '" aria-label="Remove history entry">×</button>'
      + '</article>';
  }
  body.innerHTML = html;
}

function openHistoryPanel() {
  renderHistoryPanel();
  const dlg = $("#historyDlg");
  if (!dlg) return;
  if (typeof dlg.showModal === "function") dlg.showModal();
  else dlg.setAttribute("open", "");
}

if ($("#historyBtn")) $("#historyBtn").onclick = openHistoryPanel;
if ($("#deskHistoryBtn")) $("#deskHistoryBtn").onclick = openHistoryPanel;
if ($("#historyClose")) $("#historyClose").onclick = () => $("#historyDlg").close();
if ($("#historyClear")) $("#historyClear").onclick = () => {
  DATA.state.history = [];
  renderHistoryPanel();
  fetch("/api/history", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ action: "clear" })
  }).catch(() => {});
};
if ($("#historyBody")) $("#historyBody").addEventListener("click", e => {
  const del = e.target.closest("[data-hist-del]");
  if (del) {
    const hid = del.dataset.histDel;
    DATA.state.history = (DATA.state.history || []).filter(x => x.hid !== hid);
    renderHistoryPanel();
    fetch("/api/history", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ action: "delete", hid })
    }).catch(() => {});
    return;
  }
  const playBtn = e.target.closest("[data-hist-play]");
  if (playBtn) {
    const x = byId.get(playBtn.dataset.histPlay);
    if (x) play(x);
  }
});



function updateMediaSession(x) {
  if (!("mediaSession" in navigator) || !x) return;
  try {
    const art = noArtFor(x)
      ? new URL("/icon-192.png", location.origin).href
      : new URL(artUrl(x.id), location.origin).href;
    navigator.mediaSession.metadata = new MediaMetadata({
      title: x.title,
      artist: x.creator || "",
      album: x.cat || "GhostBox",
      artwork: [{ src: art, sizes: "512x512", type: noArtFor(x) ? "image/png" : "image/jpeg" }]
    });
  } catch (e) {}
  updateMediaPosition();
}

function updateMediaPosition() {
  if (!("mediaSession" in navigator) || typeof navigator.mediaSession.setPositionState !== "function") return;
  try {
    const duration = audio.duration;
    if (!duration || !isFinite(duration) || duration <= 0) return;
    const position = Math.min(Math.max(audio.currentTime || 0, 0), duration);
    navigator.mediaSession.setPositionState({
      duration,
      playbackRate: audio.playbackRate || rate || 1,
      position
    });
  } catch (e) {}
}

function setupMediaSessionHandlers() {
  if (!("mediaSession" in navigator)) return;
  const set = (name, fn) => {
    try { navigator.mediaSession.setActionHandler(name, fn); } catch (e) {}
  };
  set("play", () => audio.play());
  set("pause", () => audio.pause());
  set("previoustrack", () => { prevTrack(); updateMediaPosition(); });
  set("nexttrack", () => $("#nextb").click());
  // no seekbackward/seekforward handlers: iOS/Android lock-screen then show
  // previous/next track buttons instead of the ±10s skip buttons.
  set("seekto", d => {
    if (!d || typeof d.seekTime !== "number" || !isFinite(d.seekTime)) return;
    const duration = audio.duration;
    const max = duration && isFinite(duration) ? duration : d.seekTime;
    audio.currentTime = Math.min(Math.max(d.seekTime, 0), max);
    updateMediaPosition();
  });
}

audio.addEventListener("play", () => { if (cur) updateMediaSession(cur); });
audio.addEventListener("pause", updateMediaPosition);
audio.addEventListener("seeked", updateMediaPosition);
audio.addEventListener("ratechange", updateMediaPosition);
audio.addEventListener("loadedmetadata", () => { if (cur) updateMediaSession(cur); });
audio.addEventListener("timeupdate", () => {
  if (!audio.paused) updateMediaPosition();
});

function openBackupDlg() {
  const dlg = $("#backupDlg");
  if (!dlg) return;
  if (typeof dlg.showModal === "function") dlg.showModal();
  else dlg.setAttribute("open", "");
}
if ($("#backupBtn")) $("#backupBtn").onclick = openBackupDlg;
if ($("#backupClose")) $("#backupClose").onclick = () => $("#backupDlg").close();
if ($("#backupExport")) $("#backupExport").onclick = () => {
  const a = document.createElement("a");
  a.href = "/api/backup";
  a.download = "ghostbox-backup.json";
  document.body.appendChild(a);
  a.click();
  a.remove();
  showToast("Backup exported");
};
if ($("#backupRestore")) $("#backupRestore").onclick = () => $("#backupFile").click();
if ($("#backupFile")) $("#backupFile").onchange = async e => {
  const file = e.target.files && e.target.files[0];
  e.target.value = "";
  if (!file) return;
  try {
    const payload = JSON.parse(await file.text());
    if (!payload || typeof payload !== "object" || !payload.state || typeof payload.state !== "object") {
      showToast("That file is not a GhostBox backup");
      return;
    }
    const r = await fetch("/api/backup", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload)
    });
    const d = await r.json().catch(() => ({}));
    if (!r.ok || !d.ok) {
      showToast("Restore failed");
      return;
    }
    showToast("Backup restored");
    if ($("#backupDlg")) $("#backupDlg").close();
    await boot();
  } catch (err) {
    showToast("Restore failed");
  }
};

boot().then(() => { if (typeof applyDeepLink === "function") applyDeepLink(); });


// ---------------------------------------------------------------- QoL: progress flush, mini-player swipe, deep links, wake lock
function flushProgressNow() {
  if (!cur) return;
  const p = audio.currentTime || 0;
  lastSaved = Date.now();
  const payload = JSON.stringify({ client: clientId, id: cur.id, pos: p });
  let sent = false;
  try {
    fetch("/api/progress", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: payload,
      keepalive: true
    }).catch(() => {});
    sent = true;
  } catch (e) {}
  if (!sent && navigator.sendBeacon) {
    try { navigator.sendBeacon("/api/progress", new Blob([payload], { type: "application/json" })); } catch (e) {}
  }
  try { setTrackProg(cur.id, p, audio.duration, false); saveProgMap(); } catch (e) {}
}
window.addEventListener("pagehide", () => { flushListen(true); flushProgressNow();; telFlush(true); });
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "hidden") flushProgressNow();
  else syncWakeLock();
});

function timestampLink() {
  const u = new URL(location.href);
  if (!cur) return u.toString();
  const t = Math.max(0, Math.floor(audio.currentTime || 0));
  u.hash = "track=" + encodeURIComponent(cur.id) + "&t=" + t;
  return u.toString();
}
async function copyTimestampLink() {
  if (!cur) { showToast("Nothing playing"); return; }
  const link = timestampLink();
  try {
    await navigator.clipboard.writeText(link);
    showToast("Timestamp link copied");
  } catch (e) {
    try {
      const ta = document.createElement("textarea");
      ta.value = link;
      document.body.appendChild(ta);
      ta.select();
      document.execCommand("copy");
      ta.remove();
      showToast("Timestamp link copied");
    } catch (err) {
      showToast("Could not copy link");
    }
  }
}
if ($("#copyLinkBtn")) $("#copyLinkBtn").onclick = () => copyTimestampLink();
if ($("#npCopyLink")) $("#npCopyLink").onclick = () => copyTimestampLink();

function syncTrackHash() {
  if (!cur) return;
  const t = Math.max(0, Math.floor(audio.currentTime || 0));
  const hash = "#track=" + encodeURIComponent(cur.id) + "&t=" + t;
  if (location.hash === hash) return;
  try { history.replaceState(null, "", hash); } catch (e) {}
}

function applyDeepLink() {
  const raw = (location.hash || "").replace(/^#/, "");
  if (!raw) return;
  const params = new URLSearchParams(raw);
  const id = params.get("track");
  if (!id) return;
  const x = byId.get(id);
  if (!x) return;
  const t = parseFloat(params.get("t") || "0");
  play(x, isFinite(t) && t > 0 ? t : 0);
}

(function setupMiniSwipe() {
  const bar = $("#player");
  if (!bar) return;
  let sx = 0, sy = 0, tracking = false, swiped = false;
  bar.addEventListener("touchstart", e => {
    if (e.touches.length !== 1) return;
    const t = e.touches[0];
    if (e.target.closest("button, a, input, select, textarea, #progwrap, [role=slider]")) { tracking = false; return; }
    sx = t.clientX; sy = t.clientY; tracking = true; swiped = false;
  }, { passive: true });
  bar.addEventListener("touchend", e => {
    if (!tracking) return;
    tracking = false;
    const t = e.changedTouches[0];
    const dx = t.clientX - sx;
    const dy = t.clientY - sy;
    if (Math.abs(dx) > 56 && Math.abs(dx) > Math.abs(dy) * 1.5) {
      swiped = true;
      if (dx < 0) $("#nextb").click();
      else {
        const list = typeof currentList === "function" ? currentList() : [];
        const i = cur ? list.findIndex(item => item.id === cur.id) : -1;
        if (i > 0) play(list[i - 1]);
        else { audio.currentTime = 0; updateProgressUI(); }
      }
    }
  }, { passive: true });
  bar.addEventListener("click", e => {
    if (!swiped) return;
    swiped = false;
    e.preventDefault();
    e.stopPropagation();
  }, true);
})();

let wakeLockWanted = false;
let wakeLockSentinel = null;
try { wakeLockWanted = localStorage.getItem("gbWakeLock") === "1"; } catch (e) {}
function syncWakeLockButton() {
  const btn = $("#wakeLockBtn");
  if (!btn) return;
  btn.textContent = wakeLockWanted ? "Keep Screen Awake: On" : "Keep Screen Awake: Off";
  btn.setAttribute("aria-pressed", wakeLockWanted ? "true" : "false");
}
async function syncWakeLock() {
  const shouldHold = wakeLockWanted && "wakeLock" in navigator && cur && !audio.paused && document.visibilityState === "visible";
  if (!shouldHold) {
    if (wakeLockSentinel) {
      try { await wakeLockSentinel.release(); } catch (e) {}
      wakeLockSentinel = null;
    }
    return;
  }
  if (wakeLockSentinel) return;
  try {
    wakeLockSentinel = await navigator.wakeLock.request("screen");
    wakeLockSentinel.addEventListener("release", () => { wakeLockSentinel = null; });
  } catch (e) {
    wakeLockSentinel = null;
  }
}
if ($("#wakeLockBtn")) {
  $("#wakeLockBtn").onclick = () => {
    wakeLockWanted = !wakeLockWanted;
    try { localStorage.setItem("gbWakeLock", wakeLockWanted ? "1" : "0"); } catch (e) {}
    syncWakeLockButton();
    syncWakeLock();
  };
}
syncWakeLockButton();
audio.addEventListener("play", () => syncWakeLock());
audio.addEventListener("pause", () => syncWakeLock());
audio.addEventListener("ended", () => syncWakeLock());

function renderHeatmap(days) {
  const el = $("#heatGrid");
  if (!el) return;
  const now = new Date();
  const cells = [];
  const vals = [];
  for (let i = 16 * 7 - 1; i >= 0; i--) {
    const d = new Date(now.getTime() - i * 86400000);
    const key = d.getFullYear() + "-" + String(d.getMonth() + 1).padStart(2, "0") + "-" + String(d.getDate()).padStart(2, "0");
    const m = Math.round((days[key] || 0) / 60);
    vals.push(m);
    cells.push({ key, m });
  }
  const max = Math.max(1, ...vals);
  let html = "";
  for (let w = 0; w < 16; w++) {
    html += '<div class="heat-week">';
    for (let d = 0; d < 7; d++) {
      const c = cells[w * 7 + d];
      const lv = c.m <= 0 ? 0 : Math.min(4, 1 + Math.floor((c.m / max) * 3.99));
      html += `<span class="heat-cell lv${lv}" title="${c.key}: ${c.m} min"></span>`;
    }
    html += "</div>";
  }
  const tot = vals.reduce((a, b) => a + b, 0);
  html += `<div class="heat-legend mono-stat">${tot.toLocaleString()} min · peak ${max} min/day</div>`;
  el.innerHTML = html;
}

(async () => {
  try {
    const r = await fetch("/api/listen");
    if (r.ok) { const d = await r.json(); listenDays = (d && d.days) || {}; }
  } catch (e) {}
})();

// ---- All <dialog> popups close when clicking the backdrop outside the card ----
// (same feel as the Now Playing sheet, which closes on its #npBackdrop click)
document.querySelectorAll("dialog").forEach(dlg => {
  dlg.addEventListener("click", e => {
    if (e.target !== dlg) return;
    const r = dlg.getBoundingClientRect();
    if (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom) dlg.close();
  });
});

// ================= Offline mode, outbox + playback telemetry =================
let serverReachable = true;
// The offline notice appears once per disconnect, never on every queued request;
// it re-arms only after a real reconnect actually flushed the outbox.
let offlineNoticeShown = false;
let offlineForced = (() => { try { return localStorage.getItem("gbofflinemode") === "1"; } catch (e) { return false; } })();
let offlineMode = offlineForced;
const GB_OUTBOX_KEY = "gboutbox";
const GB_LIB_CACHE = "gblibcache";

function outboxLoad() { try { const v = JSON.parse(localStorage.getItem(GB_OUTBOX_KEY) || "[]"); return Array.isArray(v) ? v : []; } catch (e) { return []; } }
function outboxSave(q) { try { localStorage.setItem(GB_OUTBOX_KEY, JSON.stringify(q.slice(-500))); } catch (e) {} }
function outboxPush(url, method, body, ct) {
  const q = outboxLoad();
  const entry = { url, method: method || "GET", body: body || null, ct: ct || null, ts: Date.now() };
  const last = q[q.length - 1];
  if (last && last.url === url && url === "/api/progress") q[q.length - 1] = entry;
  else q.push(entry);
  outboxSave(q);
}
async function outboxFlush() {
  const q = outboxLoad();
  if (!q.length) return;
  const rest = [];
  let done = 0;
  for (const it of q) {
    try {
      const r = await fetch(it.url, { method: it.method, headers: it.ct ? { "Content-Type": it.ct } : undefined, body: it.body || undefined });
      if (!r.ok && r.status >= 500) rest.push(it); else done++;
    } catch (e) { rest.push(it); }
  }
  outboxSave(rest);
  if (done > 0) {
    offlineNoticeShown = false; // genuinely reconnected: arm the notice again
    showToast(`Synced ${done} offline change(s)`);
  }
}
function refreshOfflineMode(silent) {
  const next = offlineForced || !serverReachable;
  const changed = next !== offlineMode;
  offlineMode = next;
  document.body.classList.toggle("offline-mode", offlineMode);
  const badge = $("#offlineBadge");
  if (badge) {
    badge.hidden = !offlineMode;
    badge.textContent = offlineForced ? "Offline view — downloaded tracks only" : "Offline — downloaded tracks only; changes will sync";
  }
  const btn = $("#offlineModeBtn");
  if (btn) { btn.textContent = "Offline Mode: " + (offlineForced ? "On" : "Off"); btn.setAttribute("aria-pressed", offlineForced ? "true" : "false"); }
  if (changed) {
    invalidateList();
    try { buildFilters(); } catch (e) {}
    render(true);
    if (!silent) showToast(offlineMode ? "Offline mode — showing downloaded tracks only" : "Online — showing full library");
  }
}
function setOfflineState() { refreshOfflineMode(true); showToast("Server unreachable — offline mode"); }
function pingServer() {
  if (document.hidden || !navigator.onLine) return;
  fetch("/healthz", { cache: "no-store" }).then(r => {
    if (r && r.ok) {
      if (!serverReachable) {
        const wasOffline = offlineMode;
        serverReachable = true;
        refreshOfflineMode(true);
        outboxFlush();
        if (wasOffline && !offlineForced) showToast("Back online — syncing offline changes");
      }
    } else throw new Error("bad");
  }).catch(() => {
    if (serverReachable) { serverReachable = false; setOfflineState(); }
  });
}
window.addEventListener("offline", () => { serverReachable = false; refreshOfflineMode(true); showToast("Offline — downloaded tracks only"); });
window.addEventListener("online", () => { pingServer(); });
setInterval(pingServer, 20000);
if ($("#offlineModeBtn")) $("#offlineModeBtn").onclick = () => {
  offlineForced = !offlineForced;
  try { localStorage.setItem("gbofflinemode", offlineForced ? "1" : "0"); } catch (e) {}
  refreshOfflineMode(false);
};

// Any mutating request that fails at the network level is kept in the outbox
(() => {
  if (window.__gbFetchWrapped) return;
  window.__gbFetchWrapped = true;
  const orig = window.fetch.bind(window);
  window.fetch = function (input, init) {
    const url = typeof input === "string" ? input : (input && input.url) || "";
    const method = ((init && init.method) || (typeof input === "object" && input && input.method) || "GET").toUpperCase();
    const p = orig(input, init);
    const mutating = method !== "GET" || /^\/api\/(fav\?|play\?|history\?id=|rate\?)/.test(url);
    if (!mutating || url.startsWith("/api/telemetry")) return p;
    return p.catch(err => {
      const body = (init && typeof init.body === "string") ? init.body : null;
      let ct = null;
      if (init && init.headers && typeof init.headers === "object" && !(init.headers instanceof Headers)) ct = init.headers["Content-Type"] || null;
      outboxPush(url, method, body, ct);
      if (serverReachable) { serverReachable = false; refreshOfflineMode(true); }
      if (!offlineNoticeShown) {
        offlineNoticeShown = true;
        showToast("Offline — changes will sync when reconnected");
      }
      throw err;
    });
  };
})();
if (serverReachable) outboxFlush();

// ---- Playback telemetry (for offline recommendations / agent analysis)
function gbClientId() {
  try {
    let c = localStorage.getItem("gbclientid");
    if (!c) {
      c = (window.crypto && crypto.randomUUID) ? crypto.randomUUID().slice(0, 12) : String(Math.random()).slice(2, 12);
      localStorage.setItem("gbclientid", c);
    }
    return c;
  } catch (e) { return "nocid"; }
}
const telCid = gbClientId();
let telBuf = [];
let telCur = null;
let telSid = null, telIdx = 0, telLastStart = 0, telPrevId = null;
let playVia = "manual";
let telBucketT = 0, telLastPos = 0;
function telPush(ev) {
  ev.ts = Date.now();
  ev.cid = telCid;
  telBuf.push(ev);
  if (telBuf.length >= 20) telFlush(false);
}
function telStart(x) {
  if (!x) return;
  const ctx = {
    q: ($("#q") && $("#q").value) ? String($("#q").value).slice(0, 80) : "",
    creator: (typeof fCreator !== "undefined" ? fCreator : "") || "",
    cat: (typeof fCat !== "undefined" ? fCat : "") || "",
    series: (typeof fSeries !== "undefined" ? fSeries : "") || "",
    fav: (typeof fFav !== "undefined" && fFav) ? 1 : 0,
    unplayed: (typeof fUnplayed !== "undefined" && fUnplayed) ? 1 : 0,
    offlineView: (typeof fOffline !== "undefined" && fOffline) ? 1 : 0,
    shuf: (typeof shuf !== "undefined" && shuf) ? 1 : 0,
    smart: (typeof smartShuffle !== "undefined" && smartShuffle) ? 1 : 0,
    rep: (typeof rep !== "undefined" ? rep : ""),
    rate: (typeof rate !== "undefined" ? rate : 1),
    pl: (typeof plView !== "undefined" && plView) || "",
    sp: (typeof spView !== "undefined" && spView) || "",
    offlineMode: offlineMode ? 1 : 0,
    dj: (typeof djMode !== "undefined" && djMode) ? 1 : 0,
    via: (typeof playVia !== "undefined" ? playVia : "manual"),
    prev: telPrevId || "",
    sid: telSid || "",
    idx: telIdx + 1,
    gap: telLastStart ? Math.min(65535, Math.round((Date.now() - telLastStart) / 1000)) : 0,
    vis: (typeof document !== "undefined" && document.visibilityState === "visible") ? 1 : 0
  };
  const nowMs = Date.now();
  if (!telSid || nowMs - telLastStart > 1800000) { telSid = Math.random().toString(36).slice(2, 10); telIdx = 0; }
  telIdx++;
  telLastStart = nowMs;
  telPrevId = x.id;
  if (typeof playVia !== "undefined") playVia = "manual";
  telCur = { id: x.id, dur: x.dur || 0, startedAt: nowMs, listened: 0, lastTick: nowMs, ended: false, buckets: {} };
  telPush({ event: "start", id: x.id, dur: x.dur || 0, pos: Math.round((audio.currentTime || 0) * 10) / 10, listened: 0, ctx });
}
function telTick() {
  if (!telCur) return;
  const now = Date.now();
  if (!audio.paused) telCur.listened += (now - telCur.lastTick) / 1000;
  telCur.lastTick = now;
}
function telFinalize(id, pos) {
  telTick();
  if (!telCur || telCur.id !== id) { telCur = null; return; }
  const dur = (audio.duration && isFinite(audio.duration)) ? audio.duration : (telCur.dur || 0);
  const endedNow = !!(telCur.ended || audio.ended);
  const listened = Math.round(telCur.listened * 10) / 10;
  const skipped = !endedNow && dur > 0 && listened < dur * 0.3;
  let buckets = null;
  if (telCur.buckets) {
    const out = {};
    for (const k in telCur.buckets) { const v = telCur.buckets[k]; if (v >= 0.5) out[k] = Math.round(v * 10) / 10; }
    if (Object.keys(out).length) buckets = out;
  }
  const stopEv = { event: "stop", id, pos: Math.round((pos || 0) * 10) / 10, dur: Math.round(dur), listened, completed: endedNow ? 1 : 0, skipped: skipped ? 1 : 0 };
  if (buckets) stopEv.buckets = buckets;
  telPush(stopEv);
  if (endedNow) telPush({ event: "ended", id, listened });
  telCur = null;
}
function telFlush(keepalive) {
  telTick();
  if (!telBuf.length) return;
  const events = telBuf.splice(0, telBuf.length);
  const payload = JSON.stringify({ events });
  try {
    fetch("/api/telemetry", { method: "POST", headers: { "Content-Type": "application/json" }, body: payload, keepalive: !!keepalive }).catch(() => {
      outboxPush("/api/telemetry", "POST", payload, "application/json");
    });
  } catch (e) { outboxPush("/api/telemetry", "POST", payload, "application/json"); }
}
setInterval(() => { telTick(); telFlush(false); }, 10000);
audio.addEventListener("ended", () => { if (telCur) { telTick(); telCur.ended = true; } });
audio.addEventListener("seeking", () => {
  const to = audio.currentTime || 0;
  if (telCur) {
    const from = telLastPos || 0;
    telPush({ event: "seek", id: telCur.id, pos: Math.round(to * 10) / 10, from: Math.round(from * 10) / 10, dir: to >= from ? 1 : -1, dur: Math.round(audio.duration || telCur.dur || 0) });
    telBucketT = to;
  }
});
// position heatmap: accumulate listened seconds per 10 s bucket for this play
audio.addEventListener("timeupdate", () => {
  const ct = audio.currentTime || 0;
  if (telCur && !audio.paused) {
    const dt = ct - telBucketT;
    if (dt > 0 && dt < 2) {
      const b = Math.floor(ct / 10);
      telCur.buckets[b] = (telCur.buckets[b] || 0) + dt;
    }
  }
  telBucketT = ct;
  telLastPos = ct;
});

// ---- Immediate artwork swap (never show the previous track's cover)
function setArtImmediate(imgEl, id, small, onFail) {
  if (!imgEl) return;
  if (imgEl.dataset.artId === id) return;
  imgEl.dataset.artId = id;
  const url = artUrl(id, small);
  imgEl.style.opacity = "0";
  const pre = new Image();
  const done = ok => {
    if (!cur || cur.id !== id) return;
    imgEl.src = ok ? url : monoSvgUri((byId.get(id) || {}).creator);
    imgEl.style.opacity = "";
    if (!ok && onFail) onFail();
  };
  pre.onload = () => done(true);
  pre.onerror = () => done(false);
  pre.src = url;
}
self.refreshOfflineMode = refreshOfflineMode;

// ---- Auto-offline favourites + playlist offline chips -----------------------
let autoOfflineFav = (() => { try { return localStorage.getItem("gbautofav") === "1"; } catch (e) { return false; } })();
function syncAutoFavBtn() {
  const b = $("#autoFavBtn");
  if (!b) return;
  b.textContent = "Auto-Offline Favourites: " + (autoOfflineFav ? "On" : "Off");
  b.setAttribute("aria-pressed", autoOfflineFav ? "true" : "false");
}
async function autoOfflineFavourites(quiet) {
  if (!autoOfflineFav || !favSet.size) return;
  const missing = [...favSet].filter(id => !offlineIds.has(id));
  if (missing.length) await saveTracksOffline(missing, quiet);
}
if ($("#autoFavBtn")) {
  syncAutoFavBtn();
  $("#autoFavBtn").onclick = () => {
    autoOfflineFav = !autoOfflineFav;
    try { localStorage.setItem("gbautofav", autoOfflineFav ? "1" : "0"); } catch (e) {}
    syncAutoFavBtn();
    showToast(autoOfflineFav ? "Auto-offline favourites: on" : "Auto-offline favourites: off");
    if (autoOfflineFav) autoOfflineFavourites(false);
  };
}

// ============ Ratings, DJ mode, downloads manager, crypto ============

async function rateTrack(id, v) {
  if (v) ratings.set(id, v); else ratings.delete(id);
  syncBtns();
  telPush({ event: "rate", id, v: v || 0, pos: (cur && cur.id === id) ? Math.round((audio.currentTime || 0) * 10) / 10 : null, dur: (cur && cur.id === id && audio.duration && isFinite(audio.duration)) ? Math.round(audio.duration) : null });
  try {
    const r = await fetch(`/api/rate?id=${encodeURIComponent(id)}&v=${v}`);
    if (!r.ok) throw new Error("http");
  } catch (e) {
    outboxPush(`/api/rate?id=${encodeURIComponent(id)}&v=${v}`, "GET", null, null);
  }
}
if ($("#npThumbUp")) $("#npThumbUp").onclick = () => { if (cur) rateTrack(cur.id, (ratings.get(cur.id) || 0) === 1 ? 0 : 1); };
if ($("#npThumbDown")) $("#npThumbDown").onclick = () => { if (cur) rateTrack(cur.id, (ratings.get(cur.id) || 0) === -1 ? 0 : -1); };

// ---- DJ mode ----
let djMode = (() => { try { return localStorage.getItem("gbdj") === "1"; } catch (e) { return false; } })();
let djModel = (() => { try { return JSON.parse(localStorage.getItem("gbdjmodel") || "null"); } catch (e) { return null; } })();
async function ensureDjModel() {
  if (djModel && Date.now() - (djModel.fetched || 0) < 21600000) return djModel;
  try {
    const r = await fetch("/api/dj", { cache: "no-store" });
    if (r.ok) {
      const d = await r.json();
      if (d.ok && d.model) {
        d.model.fetched = Date.now();
        djModel = d.model;
        try { localStorage.setItem("gbdjmodel", JSON.stringify(d.model)); } catch (e) {}
      }
    }
  } catch (e) {}
  return djModel;
}
function djScore(id) {
  if (!djModel || !djModel.tracks) return 0.5;
  const t = djModel.tracks[id];
  if (!t) return 0.5;
  if (Array.isArray(t)) {
    // v2 models carry a score per 6-hour bucket: late-night picks differ from daytime
    if (t.length >= 5) return t[Math.floor(new Date().getHours() / 6)];
    return t[0];
  }
  return 0.5;
}
function syncDjBtn() {
  const b = $("#djBtn");
  if (!b) return;
  b.textContent = "DJ: " + (djMode ? "On" : "Off");
  b.setAttribute("aria-pressed", djMode ? "true" : "false");
}
if ($("#djBtn")) {
  syncDjBtn();
  $("#djBtn").onclick = async () => {
    djMode = !djMode;
    try { localStorage.setItem("gbdj", djMode ? "1" : "0"); } catch (e) {}
    syncDjBtn();
    if (djMode) {
      await ensureDjModel();
      // DJ is a shuffle policy: switch shuffle on so picks actually use the model.
      if (!shuf) {
        shuf = true;
        try { localStorage.setItem("gbshuf", "1"); } catch (e) {}
        syncBtns();
      }
      showToast("DJ: on — shuffle picks weighted by your listening");
      runSmartDL();
      if (!cur) {
        const n = pickNext();
        if (n) play(n);
      }
    } else showToast("DJ: off");
  };
}

// ---- Offline downloads manager + smart downloads ----
let offSizes = (() => { try { return JSON.parse(localStorage.getItem("gboffsizes") || "{}"); } catch (e) { return {}; } })();
function offSizeSave() { try { localStorage.setItem("gboffsizes", JSON.stringify(offSizes)); } catch (e) {} }
function fmtSize(n) {
  if (!n || n < 0) return "0 KB";
  if (n < 1024 * 1024) return Math.round(n / 1024) + " KB";
  return (n / (1024 * 1024)).toFixed(1) + " MB";
}
function estTrackSize(x) { return offSizes[x.id] || Math.round((x.dur || 180) * 24 * 1024); }
function openDlMgr() {
  const d = $("#dlmgrDlg");
  if (!d) return;
  renderDlMgr();
  if (typeof d.showModal === "function") d.showModal(); else d.setAttribute("open", "");
}
function updateDlSummary() {
  const items = DATA.items.filter(x => offlineIds.has(x.id));
  let total = 0;
  for (const x of items) total += offSizes[x.id] || estTrackSize(x);
  const sum = $("#dlmgrSummary");
  if (sum) sum.textContent = `${items.length} track(s) offline · ~${fmtSize(total)}`;
}
async function renderDlMgr() {
  const list = $("#dlmgrList");
  if (!list) return;
  const items = DATA.items.filter(x => offlineIds.has(x.id));
  updateDlSummary();
  list.innerHTML = items.map(x =>
    `<div class="dlmgr-row" data-id="${x.id}"><span class="t">${esc(x.title)}</span><span class="c">${esc(x.creator || "")}</span><span class="c" data-sz>${offSizes[x.id] ? fmtSize(offSizes[x.id]) : "~" + fmtSize(estTrackSize(x))}</span><button class="mini danger" data-rm type="button" aria-label="Remove offline copy">✕</button></div>`
  ).join("") || '<span style="color:var(--mut);font-size:12px">Nothing saved offline yet</span>';
  const missing = items.filter(x => !offSizes[x.id]).slice(0, 400);
  if (missing.length && "caches" in window) {
    try {
      const c = await caches.open(OFFLINE_CACHE_NAME);
      for (const x of missing) {
        try {
          const resp = await c.match("/audio?id=" + x.id);
          if (resp) {
            const b = await resp.clone().blob();
            offSizes[x.id] = b.size;
            const cell = list.querySelector(`.dlmgr-row[data-id="${CSS.escape(x.id)}"] [data-sz]`);
            if (cell) cell.textContent = fmtSize(b.size);
          }
        } catch (e) {}
      }
      offSizeSave();
      updateDlSummary();
    } catch (e) {}
  }
}
async function removeOfflineTrack(id) {
  if ("caches" in window) {
    try {
      const c = await caches.open(OFFLINE_CACHE_NAME);
      await c.delete("/audio?id=" + id);
    } catch (e) {}
  }
  offlineIds.delete(id);
  delete offSizes[id];
  offSizeSave();
  localStorage.setItem("gboffline", JSON.stringify([...offlineIds]));
  buildFilters();
  render(true);
  syncOfflineBtn();
  showToast("Removed offline copy");
  renderDlMgr();
}
if ($("#dlmgrBtn")) $("#dlmgrBtn").onclick = () => openDlMgr();
if ($("#dlmgrClose")) $("#dlmgrClose").onclick = () => $("#dlmgrDlg").close();
if ($("#dlmgrClear")) $("#dlmgrClear").onclick = () => { clearAllOffline(); renderDlMgr(); };
if ($("#dsToggle")) {
  $("#dsToggle").checked = dataSaver;
  $("#dsToggle").onchange = () => {
    dataSaver = $("#dsToggle").checked;
    try { localStorage.setItem("gbdatasaver", dataSaver ? "1" : "0"); } catch (e) {}
    showToast(dataSaver ? "Data saver on — downloads blocked on mobile data" : "Data saver off");
  };
}
if ($("#dlmgrList")) $("#dlmgrList").addEventListener("click", e => {
  const rm = e.target.closest("[data-rm]");
  if (!rm) return;
  const row = rm.closest(".dlmgr-row");
  if (row && row.dataset.id) removeOfflineTrack(row.dataset.id);
});

let smartDL = (() => { try { return JSON.parse(localStorage.getItem("gbsmartdl") || "null"); } catch (e) { return null; } })() || { mode: "off", limit: 0 };
let smartDLRunning = false;
function syncSmartDLUI() {
  if (!$("#smartMode")) return;
  $("#smartMode").value = smartDL.mode;
  $("#smartLimit").value = smartDL.limit || "";
}
if ($("#smartApply")) $("#smartApply").onclick = () => {
  const mode = $("#smartMode").value;
  const limit = Math.max(1, parseInt($("#smartLimit").value, 10) || 0);
  smartDL = { mode, limit: mode === "off" ? 0 : limit };
  try { localStorage.setItem("gbsmartdl", JSON.stringify(smartDL)); } catch (e) {}
  showToast(mode === "off" ? "Smart downloads: off"
    : mode === "count" ? `Smart downloads: keep ${limit} tracks` : `Smart downloads: ${limit} MB cap`);
  if (mode !== "off") runSmartDL();
};
async function runSmartDL() {
  if (smartDLRunning || !smartDL || smartDL.mode === "off" || !serverReachable || !DATA || !DATA.items || !DATA.items.length) return;
  smartDLRunning = true;
  try {
    await ensureDjModel();
    const items = DATA.items
      .filter(x => !offlineIds.has(x.id) && djScore(x.id) >= 0 && (ratings.get(x.id) || 0) !== -1)
      .sort((a, b) => djScore(b.id) - djScore(a.id));
    let room = 0, budget = 0;
    if (smartDL.mode === "count") room = smartDL.limit - offlineIds.size;
    else {
      let used = 0;
      for (const x of DATA.items) if (offlineIds.has(x.id)) used += offSizes[x.id] || estTrackSize(x);
      budget = smartDL.limit * 1024 * 1024 - used;
    }
    const picks = [];
    for (const x of items) {
      if (smartDL.mode === "count" && picks.length >= room) break;
      if (smartDL.mode === "size") {
        const sz = estTrackSize(x);
        if (budget - sz < 0) continue;
        budget -= sz;
      }
      picks.push(x.id);
      if (picks.length >= 20) break; // batch cap per run
    }
    if (picks.length) {
      const before = offlineIds.size;
      await saveTracksOffline(picks, true);
      const n = offlineIds.size - before;
      if (n > 0) showToast(`Smart DL: saved ${n} track(s) offline`);
    }
  } catch (e) {} finally { smartDLRunning = false; }
}

// ---- Backup encryption + playlist portability ----
async function gbAesKey(pass, salt, iter) {
  const base = await crypto.subtle.importKey("raw", new TextEncoder().encode(pass), "PBKDF2", false, ["deriveKey"]);
  return crypto.subtle.deriveKey({ name: "PBKDF2", salt, iterations: iter, hash: "SHA-256" }, base, { name: "AES-GCM", length: 256 }, false, ["encrypt", "decrypt"]);
}
function gbB64(buf) {
  let s = "";
  const b = new Uint8Array(buf);
  for (let i = 0; i < b.length; i += 0x8000) s += String.fromCharCode.apply(null, b.subarray(i, i + 0x8000));
  return btoa(s);
}
function gbUnB64(s) {
  const raw = atob(s);
  const b = new Uint8Array(raw.length);
  for (let i = 0; i < raw.length; i++) b[i] = raw.charCodeAt(i);
  return b;
}
async function gbEncryptBackup(obj, pass) {
  const salt = crypto.getRandomValues(new Uint8Array(16));
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const key = await gbAesKey(pass, salt, 210000);
  const ct = await crypto.subtle.encrypt({ name: "AES-GCM", iv }, key, new TextEncoder().encode(JSON.stringify(obj)));
  return { gbenc: 1, alg: "AES-GCM", kdf: "PBKDF2-SHA256", iter: 210000, salt: gbB64(salt), iv: gbB64(iv), ct: gbB64(ct) };
}
async function gbDecryptBackup(payload, pass) {
  const key = await gbAesKey(pass, gbUnB64(payload.salt), payload.iter || 210000);
  const pt = await crypto.subtle.decrypt({ name: "AES-GCM", iv: gbUnB64(payload.iv) }, key, gbUnB64(payload.ct));
  return JSON.parse(new TextDecoder().decode(pt));
}
function gbDownloadJSON(obj, name) {
  const blob = new Blob([JSON.stringify(obj)], { type: "application/json" });
  const a = document.createElement("a");
  a.href = URL.createObjectURL(blob);
  a.download = name;
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(a.href), 4000);
}
if ($("#plExportBtn")) $("#plExportBtn").onclick = () => {
  gbDownloadJSON({ gbplaylists: 1, playlists: pls, smartplaylists: spls }, "playlists.json");
  showToast("Playlists exported");
};
if ($("#plImportBtn")) $("#plImportBtn").onclick = () => $("#plFile").click();
if ($("#plFile")) $("#plFile").onchange = async e => {
  const file = e.target.files && e.target.files[0];
  e.target.value = "";
  if (!file) return;
  try {
    const data = JSON.parse(await file.text());
    const plsIn = data && typeof data === "object" ? (data.playlists || (data.gbplaylists ? {} : data)) : {};
    const splIn = data && Array.isArray(data.smartplaylists) ? data.smartplaylists : [];
    if (!Object.keys(plsIn).length && !splIn.length) { showToast("That file has no playlists"); return; }
    if (Object.keys(plsIn).length) await plAction({ action: "import", playlists: plsIn });
    if (splIn.length) await smartAction({ action: "import", smartplaylists: splIn });
    invalidateList();
    renderPlaylists();
    render(true);
    showToast(`Imported ${Object.keys(plsIn).length} playlist(s), ${splIn.length} smart`);
  } catch (err) { showToast("Playlist import failed"); }
};

// arm boot extras after the script has fully evaluated (avoids TDZ ordering)
setTimeout(() => { if (djMode) ensureDjModel(); syncSmartDLUI(); }, 0);
setTimeout(runSmartDL, 45000);
setInterval(runSmartDL, 1800000);
setInterval(() => { if (djMode) ensureDjModel(); }, 21600000);

// ============ Captions viewer + transcript search ============
// Captions are on exactly while the Captions tab of More Controls is open —
// opening the tab is the "yes, captions" signal, so there is no separate toggle.
let captionsOn = false;
let capSegs = [], capFor = null, capIdx = -1;
async function loadCaptions(id) {
  capFor = id || null;
  capSegs = [];
  capIdx = -1;
  renderCaps();
  if (!id) return;
  try {
    const r = await fetch("/api/captions?id=" + encodeURIComponent(id));
    if (!r.ok) { renderCaps(); return; }
    const d = await r.json();
    if (capFor !== id) return;
    if (d && d.ok && Array.isArray(d.segs)) capSegs = d.segs;
    renderCaps();
  } catch (e) { renderCaps(); }
}
function renderCaps() {
  const box = $("#capBox");
  if (!box || box.hidden) return;
  const curEl = $("#capCur"), prevEl = $("#capPrev"), nextEl = $("#capNext");
  if (!capSegs.length) {
    prevEl.textContent = ""; nextEl.textContent = "";
    curEl.textContent = capFor ? "No captions yet for this track" : "";
    box.dataset.idx = "-1";
    return;
  }
  const t = audio.currentTime || 0;
  let idx = capIdx;
  if (idx < 0 || idx >= capSegs.length) idx = 0;
  while (idx > 0 && t < capSegs[idx].s - 0.15) idx--;
  while (idx < capSegs.length - 1 && t > capSegs[idx].e + 0.4) idx++;
  capIdx = idx;
  const cur = capSegs[idx];
  prevEl.textContent = idx > 0 ? capSegs[idx - 1].t : "";
  nextEl.textContent = idx + 1 < capSegs.length ? capSegs[idx + 1].t : "";
  curEl.textContent = cur ? cur.t : "";
  box.dataset.idx = String(idx);
}
function capSeek(off) {
  const i = parseInt(($("#capBox") || {}).dataset ? $("#capBox").dataset.idx : "-1", 10);
  const j = i + off;
  if (!capSegs.length) return;
  const seg = capSegs[Math.max(0, Math.min(capSegs.length - 1, j))];
  if (seg) audio.currentTime = seg.s + 0.05;
}
if ($("#capBox")) {
  $("#capBox").addEventListener("click", e => {
    const t = e.target;
    if (t && t.id === "capPrev") capSeek(-1);
    else if (t && t.id === "capNext") capSeek(1);
    else if (capSegs[capIdx]) audio.currentTime = capSegs[capIdx].s + 0.05;
  });
}
audio.addEventListener("timeupdate", () => { if (captionsOn) renderCaps(); });

// transcript hits under the search bar
let capHitTimer = 0, capHitSeq = 0;
function syncCapHits(query) {
  const box = $("#caphits");
  if (!box) return;
  clearTimeout(capHitTimer);
  const qv = (query || "").trim();
  if (qv.length < 2) {
    capHitSeq++;
    box.hidden = true;
    box.innerHTML = "";
    return;
  }
  const seq = ++capHitSeq;
  capHitTimer = setTimeout(async () => {
    try {
      const r = await fetch("/api/capsearch?q=" + encodeURIComponent(qv) + "&limit=12");
      if (!r.ok) throw new Error("http");
      const d = await r.json();
      if (seq !== capHitSeq) return;
      const hits = (d && d.hits) || [];
      if (!hits.length) { box.hidden = true; box.innerHTML = ""; return; }
      box.hidden = false;
      box.innerHTML = `<div class="caphits-head">In captions · ${hits.length}</div>` + hits.map(h => {
        const x = byId.get(h.id);
        if (!x) return "";
        return `<button type="button" class="chip caphit" data-capid="${h.id}" data-caps="${h.s}"><span class="cap-t">${fmt(h.s)}</span>${esc(x.title)} <span class="cap-snip">— ${esc(h.t)}</span></button>`;
      }).join("");
    } catch (e) {
      if (seq === capHitSeq) { box.hidden = true; box.innerHTML = ""; }
    }
  }, 260);
}
if ($("#caphits")) {
  $("#caphits").addEventListener("click", e => {
    const b = e.target.closest(".caphit");
    if (!b) return;
    const x = byId.get(b.dataset.capid);
    if (x) { if (typeof playVia !== "undefined") playVia = "captions"; play(x, parseFloat(b.dataset.caps) || 0); }
  });
}
setTimeout(() => { if (cur && captionsOn) loadCaptions(cur.id); }, 0);
// close the captions tab state when the Now Playing sheet closes

// Optional Loop GIF: show the Audio FX toggle only when /loop.gif is actually served
// (a gif placed in the data directory or the web directory).
fetch("/loop.gif", { method: "HEAD" }).then(r => {
  const row = $("#fxGifRow");
  if (row) row.hidden = !r.ok;
}).catch(() => {});

// Click the Now Playing art: smooth toggle between fill (crop) and fit (whole image)
document.addEventListener("click", e => {
  const w = e.target && e.target.closest ? e.target.closest("#npSheet .np-artwrap") : null;
  if (w && !e.target.closest(".np-viz, #npSpiral, #npGif")) {
    artFit = !artFit;
    try { localStorage.setItem("gbartfit", artFit ? "1" : "0"); } catch (err) {}
    applyArtFit();
    syncArtTransform();
    return;
  }
  const times = e.target && e.target.closest ? e.target.closest(".np-times") : null;
  if (times) {
    timeTotal = !timeTotal;
    try { localStorage.setItem("gbtotal", timeTotal ? "1" : "0"); } catch (err) {}
    if (audio.duration && isFinite(audio.duration)) {
      const cur = audio.currentTime || 0;
      $("#npRem").textContent = fmtRem(cur, audio.duration);
    }
  }
}, true);
// keep the fit scale right when art loads / layout changes
if ($("#npArt")) $("#npArt").addEventListener("load", () => { applyArtFit(); syncArtTransform(); });
window.addEventListener("resize", () => { if (npOpen) { applyArtFit(); syncArtTransform(); } }, { passive: true });
const _origSyncNpMeta = syncNowPlayingMeta;
syncNowPlayingMeta = function() { _origSyncNpMeta.apply(this, arguments); applyArtFit(); syncArtTransform(); };
setTimeout(() => { applyArtFit(); syncArtTransform(); }, 0);
// ======================= accent colour, heatmap, inbox, loudness, cleanup, captions export =======================
(function () {
  // ---- Accent colour (per device) ----
  const ACC_VARS = ["--acc", "--acc-hi", "--acc-dim", "--acc-ring", "--acc-rgb"];
  function hexToRgb(h) {
    const m = /^#([0-9a-f]{6})$/i.exec(h || "");
    if (!m) return null;
    const n = parseInt(m[1], 16);
    return [n >> 16, (n >> 8) & 255, n & 255];
  }
  function setAccent(hex) {
    const rgb = hexToRgb(hex);
    if (!rgb) return false;
    const [r, g, b] = rgb;
    const s = document.documentElement.style;
    s.setProperty("--acc", hex.toLowerCase());
    s.setProperty("--acc-rgb", r + "," + g + "," + b);
    if (cur && noArtFor(cur)) {
      const ma = $("#art");
      if (ma && ma.dataset.artId === cur.id) ma.src = monoSvgUri(cur.creator);
      const na = $("#npArt");
      if (na) na.src = monoSvgUri(cur.creator);
    }
    s.setProperty("--acc-hi", "rgb(" + Math.min(255, r + 52) + "," + Math.min(255, g + 52) + "," + Math.min(255, b + 52) + ")");
    s.setProperty("--acc-dim", "rgba(" + r + "," + g + "," + b + ",0.14)");
    s.setProperty("--acc-ring", "rgba(" + r + "," + g + "," + b + ",0.42)");
    return true;
  }
  function clearAccent() { ACC_VARS.forEach(v => document.documentElement.style.removeProperty(v)); }
  function rgbToHex(r, g, b) {
    return "#" + [r, g, b].map(v => Math.max(0, Math.min(255, Math.round(v))).toString(16).padStart(2, "0")).join("");
  }
  function syncAccentUi(hex) {
    const rgb = hexToRgb(hex) || [168, 107, 255];
    const c = $("#accColor");
    if (c) c.value = rgbToHex(rgb[0], rgb[1], rgb[2]);
    ["accR", "accG", "accB"].forEach((id, i) => { const el = $("#" + id); if (el) el.value = rgb[i]; });
  }
  function accentLive(hex) {
    if (!setAccent(hex)) return;
    syncAccentUi(hex);
    try { localStorage.setItem("gbaccent", hex.toLowerCase()); } catch (e) {}
  }
  const PRESETS = ["#a86bff", "#ff4fd8", "#ff5c6c", "#ff8c42", "#ffd166", "#4fffb0", "#4fb7ff", "#f5f5f7"];
  window.openAccentTools = () => {
    const ps = $("#accPresets");
    if (ps && !ps.childElementCount) {
      ps.innerHTML = PRESETS.map(h => `<button type="button" data-hex="${h}" title="${h}" style="background:${h}"></button>`).join("");
      ps.onclick = e => { const b = e.target.closest("[data-hex]"); if (b) accentLive(b.dataset.hex); };
    }
    let curHex = "#a86bff";
    try { const v = localStorage.getItem("gbaccent"); if (v && hexToRgb(v)) curHex = v; } catch (e) {}
    syncAccentUi(curHex);
    const d = $("#accentdlg");
    if (d) d.showModal();
  };
  const dlg = $("#accentdlg");
  if (dlg) {
    $("#accColor").addEventListener("input", e => accentLive(e.target.value));
    ["accR", "accG", "accB"].forEach(id => {
      const el = $("#" + id);
      if (el) el.addEventListener("input", () => accentLive(rgbToHex(+$("#accR").value, +$("#accG").value, +$("#accB").value)));
    });
    $("#accReset").onclick = () => {
      clearAccent();
      try { localStorage.removeItem("gbaccent"); } catch (e) {}
      showToast("Accent colour reset");
      dlg.close();
    };
    $("#accOk").onclick = () => dlg.close();
  }
  const ab = $("#accentBtn");
  if (ab) ab.onclick = () => { if (typeof closeToolsMenu === "function") closeToolsMenu(); window.openAccentTools(); };

  // ---- Replay heatmap ----
  window.loadHeat = async function (id) {
    heatId = id;
    const cached = heatCache.get(id);
    if (cached) { heatBins = cached; drawWaveform(); return; }
    heatBins = null;
    try {
      const r = await fetch("/api/heatmap?id=" + encodeURIComponent(id));
      if (!r.ok) return;
      const d = await r.json();
      if (d && d.ok && Array.isArray(d.bins)) {
        heatCache.set(id, d.bins);
        if (heatId === id) { heatBins = d.bins; drawWaveform(); }
      }
    } catch (e) {}
  };

  // ---- Triage inbox ----
  const ic = $("#inboxChip");
  if (ic) ic.onclick = () => { window.fInbox = !window.fInbox; if (typeof invalidateList === "function") invalidateList(); render(true); };
  window.updateInboxCount = function () {
    const el = $("#inboxChip");
    if (!el) return;
    const plays = (DATA.state && DATA.state.plays) || {};
    let n = 0;
    for (const x of DATA.items) if (!(plays[x.id] > 0) && !keptSet.has(x.id) && !hiddenSet.has(x.id)) n++;
    el.textContent = "Inbox (" + n + ")";
    el.classList.toggle("on", !!window.fInbox);
  };
  window.markInbox = async function (id, kind, on) {
    const set = kind === "hidden" ? hiddenSet : keptSet;
    if (on) set.add(id); else set.delete(id);
    try {
      await fetch("/api/mark?kind=" + kind + "&id=" + encodeURIComponent(id) + "&on=" + (on ? 1 : 0));
    } catch (e) {}
    if (typeof invalidateList === "function") invalidateList();
    render(true);
    showToast(kind === "hidden" ? (on ? "Hidden from lists" : "Unhidden") : (on ? "Kept (left inbox)" : "Back in inbox"));
  };
  const hb = $("#hiddenBtn");
  if (hb) {
    const syncHiddenBtn = () => {
      hb.textContent = "Show Hidden: " + (window.showHidden ? "On" : "Off");
      hb.setAttribute("aria-pressed", window.showHidden ? "true" : "false");
    };
    syncHiddenBtn();
    hb.onclick = () => { window.showHidden = !window.showHidden; syncHiddenBtn(); if (typeof invalidateList === "function") invalidateList(); render(true); };
  }

  // ---- Loudness scan ----
  // ---- Background loudness scan (auto-runs; status + pause inside Library Cleanup) ----
  const rgToggle = $("#rgToggle");
  window.syncRgStatus = async function () {
    try {
      const d = await (await fetch("/api/rgscan")).json();
      const st = $("#rgStatus");
      if (st) st.textContent = d.left > 0
        ? `Background loudness scan: ${d.total - d.left}/${d.total} done, ${d.left} left`
        : "Background loudness scan: complete";
      if (rgToggle) rgToggle.textContent = d.running ? "Pause" : "Resume";
    } catch (e) {}
  };
  if (rgToggle) rgToggle.onclick = async () => {
    try {
      const d0 = await (await fetch("/api/rgscan")).json();
      await fetch("/api/rgscan", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ action: d0.running ? "stop" : "start" }) });
      window.syncRgStatus();
    } catch (e) {}
  };

  // ---- Library cleanup dialog ----
  const cd = $("#cleanupdlg");
  if (cd) {
    const fillCreators = () => {
      const sel = $("#clCreator");
      if (!sel || sel.dataset.filled === "1") return;
      const crs = [...new Set(DATA.items.map(x => x.creator))].sort();
      sel.innerHTML = '<option value="">All Creators</option>' + crs.map(c => `<option value="${esc(c)}">${esc(c)}</option>`).join("");
      sel.dataset.filled = "1";
    };
    const selVal = () => {
      const v = $("#clCreator").value;
      const f = (($("#clTitle") && $("#clTitle").value) || "").trim();
      return (v ? "&creator=" + encodeURIComponent(v) : "") + (f ? "&find=" + encodeURIComponent(f) : "");
    };
    window.openCleanupTools = () => { fillCreators(); $("#clResults").innerHTML = ""; cd.showModal(); if (window.syncRgStatus) window.syncRgStatus(); };
    async function loadDupes() {
      const box = $("#clResults");
      box.innerHTML = '<div class="cl-row">Scanning…</div>';
      const d = await (await fetch("/api/cleanup/dupes?limit=200" + selVal())).json();
      const gs = d.groups || [];
      if (!gs.length) { box.innerHTML = '<div class="cl-row">No duplicates found in this scope.</div>'; return; }
      box.innerHTML = gs.map(g => `<div class="cl-grp"><h4>${esc(g.items[0].title)} <span style="color:var(--mut)">(${g.items.length})</span></h4>` +
        g.items.map(it => `<div class="cl-row"><span class="cl-title" title="${esc(it.title)}">${esc(it.creator)} · ${fmt(it.dur || 0)}</span><button class="mini clplay" type="button" data-id="${it.id}">▶</button><button class="mini danger cldel" type="button" data-id="${it.id}">Delete</button></div>`).join("") + "</div>").join("");
    }
    async function loadNoArt() {
      const box = $("#clResults");
      box.innerHTML = '<div class="cl-row">Scanning…</div>';
      const d = await (await fetch("/api/cleanup/missingart?limit=200" + selVal())).json();
      const its = d.items || [];
      box.innerHTML = `<div class="cl-row">${d.total || 0} files without art${d.total > its.length ? " (showing first " + its.length + ")" : ""}</div>` +
        its.map(it => `<div class="cl-row"><span class="cl-title" title="${esc(it.title)}">${esc(it.creator)} · ${esc(it.title)}</span><button class="mini clplay" type="button" data-id="${it.id}">▶</button></div>`).join("");
    }
    $("#clDupes").onclick = loadDupes;
    $("#clNoart").onclick = loadNoArt;
    $("#clClose").onclick = () => cd.close();
    $("#clResults").addEventListener("click", async e => {
      const pl = e.target.closest(".clplay");
      if (pl) { const x = byId.get(pl.dataset.id); if (x) play(x); return; }
      const del = e.target.closest(".cldel");
      if (del) {
        const x = byId.get(del.dataset.id);
        if (!x) return;
        if (!confirm(`Move this file to trash?\n\n${x.title}`)) return;
        del.disabled = true;
        try {
          const r = await fetch("/api/deletefile", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ id: x.id }) });
          const d = await r.json();
          showToast(d.trashed ? "Moved to trash" : "Trashed row (file was already missing)");
          await new Promise(r2 => setTimeout(r2, 700));
          loadDupes();
        } catch (err) { showToast("Delete failed"); del.disabled = false; }
      }
    });
  }
  const cb2 = $("#cleanupBtn");
  if (cb2) cb2.onclick = () => { if (typeof closeToolsMenu === "function") closeToolsMenu(); window.openCleanupTools(); };

  // ---- Captions export (.srt / .vtt) ----
  function capTime(sec, vtt) {
    const t = Math.max(0, sec || 0);
    const h = Math.floor(t / 3600), m = Math.floor((t % 3600) / 60), s = Math.floor(t % 60), ms = Math.round((t - Math.floor(t)) * 1000);
    const hh = String(h).padStart(2, "0"), mm = String(m).padStart(2, "0"), ss = String(s).padStart(2, "0"), mmm = String(ms).padStart(3, "0");
    return hh + ":" + mm + ":" + ss + (vtt ? "." : ",") + mmm;
  }
  function downloadText(name, text, mime) {
    const blob = new Blob([text], { type: mime || "text/plain" });
    const a = document.createElement("a");
    a.href = URL.createObjectURL(blob);
    a.download = name;
    document.body.appendChild(a);
    a.click();
    setTimeout(() => { URL.revokeObjectURL(a.href); a.remove(); }, 1500);
  }
  function exportCaps(kind) {
    if (!capSegs || !capSegs.length) { showToast("No captions loaded for this track"); return; }
    const base = ((cur && cur.title) || "track").replace(/[^\w\- ]+/g, "").trim().slice(0, 60) || "track";
    let out = "";
    if (kind === "srt") {
      out = capSegs.map((s, i) => `${i + 1}\n${capTime(s.s, false)} --> ${capTime(s.e, false)}\n${s.t}\n`).join("\n");
      downloadText(base + ".srt", out, "application/x-subrip");
    } else {
      out = "WEBVTT\n\n" + capSegs.map(s => `${capTime(s.s, true)} --> ${capTime(s.e, true)}\n${s.t}\n`).join("\n");
      downloadText(base + ".vtt", out, "text/vtt");
    }
  }
  const cs = $("#capSrt"), cv2 = $("#capVtt");
  if (cs) cs.onclick = () => exportCaps("srt");
  if (cv2) cv2.onclick = () => exportCaps("vtt");
})();

  // ---- Auto playlists (computed live, like YT Music mixes) ----
  const AUTO_TYPES = [
    { id: "replay", name: "Replay Mix", desc: "Most-played tracks overall" },
    { id: "repeat", name: "On Repeat", desc: "Most-played in the last 7 days" },
    { id: "discover", name: "Discover Mix", desc: "Unplayed picks from your DJ model" },
    { id: "fav", name: "Favourites Mix", desc: "Your favourites, most-played first" },
    { id: "fresh", name: "Fresh Mix", desc: "Added in the last 30 days" }
  ];
  window.AUTO_TYPES = AUTO_TYPES;
  const ad = $("#autodlg");
  const openAuto = () => {
      const box = $("#autoList");
      box.innerHTML = AUTO_TYPES.map(t => {
        const ex = spls.find(s => s.rule && s.rule.auto === t.id);
        const n = ex ? smartList(ex.name).length : 0;
        return `<label class="auto-row"><input type="checkbox" class="gb-switch" data-auto="${t.id}" ${ex ? "checked" : ""}><span>${t.name}${ex ? ` <span style="color:var(--mut, #8a84a0)">(${n})</span>` : ""}<small>${t.desc}</small></span></label>`;
      }).join("");
      const anyLim = (AUTO_TYPES.map(t => spls.find(s => s.rule && s.rule.auto === t.id)).find(s => s && s.rule.limit) || {}).rule;
      const sz = anyLim && anyLim.limit ? String(anyLim.limit) : "50";
      if (["25", "50", "75", "100"].includes(sz)) $("#autoSize").value = sz;
      if (ad) ad.showModal();
    };
    if (ad) {
    $("#autoCancel").onclick = () => ad.close();
    $("#autoOk").onclick = async () => {
      const size = parseInt($("#autoSize").value) || 50;
      const boxes = [...document.querySelectorAll("#autoList [data-auto]")];
      for (const b of boxes) {
        const t = AUTO_TYPES.find(x => x.id === b.dataset.auto);
        const ex = spls.find(s => s.rule && s.rule.auto === t.id);
        if (b.checked) {
          await smartAction({ action: ex ? "update" : "create", name: t.name, rule: { auto: t.id, limit: size } });
        } else if (ex) {
          await smartAction({ action: "delete", name: ex.name });
        }
      }
      ad.close();
      invalidateList();
      render(true);
      showToast("Auto playlists updated");
    };
  }
  if ($("#autoBtn")) $("#autoBtn").onclick = openAuto;

// ---- Collapsible playlists row + bulk "Add all shown to playlist" ----
(function () {
  const pl = $("#playlists"), tg = $("#plToggle");
  if (pl && tg) {
    let c = false;
    try { c = localStorage.getItem("gbplcollapse") === "1"; } catch (e) {}
    const apply = () => {
      pl.classList.toggle("collapsed", c);
      tg.setAttribute("aria-expanded", c ? "false" : "true");
      const cs = $("#plCaret"); if (cs) cs.textContent = c ? "▸" : "▾";
    };
    apply();
    tg.onclick = () => { c = !c; try { localStorage.setItem("gbplcollapse", c ? "1" : "0"); } catch (e) {} apply(); };
  }
  const aap = $("#addallpl");
  if (aap) aap.onclick = () => {
    const list = currentList();
    if (!list.length) { showToast("Nothing shown to add"); return; }
    addToPlaylist("", list.map(x => x.id));
  };
})();

// ======================= Fullscreen visualiser (Artwork / Spirals / GIF) =======================
(function () {
  const V = document.getElementById("fsViz");
  if (!V) return;
  const $id = id => document.getElementById(id);
  const DEF = {
    twists: 12, curve: 2.8, width: 0.5, speed: 1.5, direction: "ccw", opacity: 1,
    start: "#a875ff", end: "#a875ff", pulse: true,
    words: "", wInt: 2.5, wDur: 1.2, wSize: 1, wOp: 0.75, wCol: "#ffffff", wOrder: "random",
    wordsOn: true,
    floatWords: "", floatOn: false, fInt: 3, fDur: 1.4, fOp: 0.55, fSize: 1, fCol: "#ffffff"
  };
  let fs = (() => {
    try { const v = JSON.parse(localStorage.getItem("gbfsset") || "null"); if (v && typeof v === "object") return Object.assign({}, DEF, v); } catch (e) {}
    return Object.assign({}, DEF);
  })();
  const saveSet = () => { try { localStorage.setItem("gbfsset", JSON.stringify(fs)); } catch (e) {} };
  if (!fs.start || !/^#[0-9a-f]{6}$/i.test(fs.start) || !fs.end || !/^#[0-9a-f]{6}$/i.test(fs.end)) {
    try {
      const a = (getComputedStyle(document.documentElement).getPropertyValue("--acc") || "").trim();
      if (/^#[0-9a-f]{6}$/i.test(a)) { fs.start = a; fs.end = a; } else { fs.start = "#a875ff"; fs.end = "#a875ff"; }
    } catch (e) { fs.start = "#a875ff"; fs.end = "#a875ff"; }
    saveSet();
  }
  let mode = "art", open = false;
  let spinRaf = 0, spinAngle = 0, spinLast = 0, spinBmp = null, spinRebuildT = null;
  let wordTimer = null, wordHide = null, lastWord = -1;
  let progTimer = null, hudTimer = null;
  let artRaf = 0;
  const stage = $id("fsStage"), wrap = $id("fsSpiralWrap"), cv = $id("fsSpiralCv"), artEl = $id("fsArt"), gifEl = $id("fsGif"), wordsEl = $id("fsWords");

  function hexRgb01(h) {
    const m = /^#([0-9a-f]{6})$/i.exec(h || "");
    if (!m) return "168,117,255";
    const n = parseInt(m[1], 16);
    return (n >> 16) + "," + ((n >> 8) & 255) + "," + (n & 255);
  }
  function wordPool() {
    const lines = String(fs.words || "").split(/\r?\n/).map(s => s.trim()).filter(Boolean).slice(0, 50);
    
    return lines;
  }
  function wordsStop() { if (wordTimer) { clearTimeout(wordTimer); wordTimer = null; } if (wordHide) { clearTimeout(wordHide); wordHide = null; } wordsEl.classList.remove("show"); }
  function wordsStart() {
    wordsStop();
    if (fs.wordsOn === false || !wordPool().length) return;
    const show = () => {
      const list = wordPool();
      if (!list.length) return;
      let i = fs.wOrder === "ordered" ? (lastWord + 1) % list.length : Math.floor(Math.random() * list.length);
      if (i === lastWord && list.length > 1) i = (i + 1) % list.length;
      lastWord = i;
      wordsEl.textContent = list[i];
      wordsEl.classList.add("show");
      wordHide = setTimeout(() => { wordsEl.classList.remove("show"); }, Math.max(100, fs.wDur * 1000));
      const gap = Math.max(60, fs.wInt * 1000 * (0.7 + Math.random() * 0.6));
      wordTimer = setTimeout(show, gap + Math.max(100, fs.wDur * 1000));
    };
    wordTimer = setTimeout(show, 400);
  }

  let floatTimer = null;
  function floatPool() {
    return String(fs.floatWords || "").split(/\r?\n/).map(s => s.trim()).filter(Boolean).slice(0, 60);
  }
  function floatStop() {
    if (floatTimer) { clearTimeout(floatTimer); floatTimer = null; }
    const box = $id("fsFloaters");
    if (box) box.innerHTML = "";
  }
  function floatStart() {
    floatStop();
    const box = $id("fsFloaters");
    if (!box || fs.floatOn === false || !floatPool().length) return;
    let lastF = -1;
    const spawn = () => {
      floatTimer = null;
      if (!open || fs.floatOn === false) return;
      const list = floatPool();
      if (!list.length) return;
      let i = Math.floor(Math.random() * list.length);
      if (i === lastF && list.length > 1) i = (i + 1) % list.length;
      lastF = i;
      const el = document.createElement("span");
      el.className = "fs-floater";
      el.textContent = list[i];
      el.style.left = (8 + Math.random() * 84).toFixed(1) + "%";
      el.style.top = (10 + Math.random() * 80).toFixed(1) + "%";
      el.style.setProperty("--frot", (Math.random() * 24 - 12).toFixed(1) + "deg");
      el.style.setProperty("--fop", String(fs.fOp));
      el.style.setProperty("--fcol", fs.fCol);
      el.style.fontSize = "calc(clamp(0.95rem, 2.6vmin, 1.7rem) * " + fs.fSize + ")";
      box.appendChild(el);
      requestAnimationFrame(() => requestAnimationFrame(() => el.classList.add("show")));
      const dur = Math.max(200, fs.fDur * 1000);
      setTimeout(() => { el.classList.remove("show"); setTimeout(() => el.remove(), 600); }, dur);
      const gap = Math.max(80, fs.fInt * 1000 * (0.7 + Math.random() * 0.6));
      floatTimer = setTimeout(spawn, gap);
    };
    floatTimer = setTimeout(spawn, 500);
  }
  // ---- spiral: our own renderer. A gradient band wound between a curve and a copy of
  // itself turned back by `width` of a revolution, prerendered once to an offscreen
  // bitmap, then spun continuously in canvas (dt-based, never resets, pulse folded in).
  function buildSpiralBitmap() {
    const w = window.innerWidth, h = window.innerHeight;
    const diag = Math.ceil(Math.hypot(w, h) * 1.03);
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    const px = Math.min(2600, Math.round(diag * dpr));
    const b = document.createElement("canvas");
    b.width = px; b.height = px;
    const g = b.getContext("2d");
    const R = px / 2;
    const TAU = Math.PI * 2;
    const twists = Math.max(1, fs.twists), curve = fs.curve, width = Math.min(0.95, Math.max(0.05, fs.width));
    const segs = Math.min(3600, Math.max(540, Math.round(twists * 150)));
    const pt = (theta, radius) => [R + radius * Math.cos(theta), R + radius * Math.sin(theta)];
    g.beginPath();
    // outer edge: radius grows from centre to rim across `twists` turns
    for (let i = 0; i <= segs; i++) {
      const k = i / segs;
      const p = pt(k * twists * TAU, R * Math.pow(k, curve));
      if (i === 0) g.moveTo(p[0], p[1]); else g.lineTo(p[0], p[1]);
    }
    // inner edge: same curve shifted back by `width` revolutions (arm thickness)
    const inner = 1 + width / twists;
    for (let i = segs; i >= 0; i--) {
      const k = (i / segs) * inner;
      const p = pt(k * twists * TAU - width * TAU, R * Math.pow(Math.min(1, k), curve) * (k > 1 ? Math.pow(k / 1, curve) : 1));
      g.lineTo(p[0], p[1]);
    }
    g.closePath();
    const grad = g.createRadialGradient(R, R, 0, R, R, R);
    const a = hexRgb01(fs.start), z = hexRgb01(fs.end);
    grad.addColorStop(0, "rgba(" + a + ",0.06)");
    grad.addColorStop(0.35, "rgba(" + a + ",0.55)");
    grad.addColorStop(1, "rgba(" + z + ",1)");
    g.fillStyle = grad;
    g.fill();
    // soft dark vignette at the rim for depth
    const vg = g.createRadialGradient(R, R, R * 0.62, R, R, R);
    vg.addColorStop(0, "rgba(0,0,0,0)");
    vg.addColorStop(1, "rgba(0,0,0,0.55)");
    g.globalCompositeOperation = "source-atop";
    g.fillStyle = vg;
    g.fillRect(0, 0, px, px);
    g.globalCompositeOperation = "source-over";
    spinBmp = b;
  }
  function scheduleBitmap() {
    if (spinRebuildT) clearTimeout(spinRebuildT);
    spinRebuildT = setTimeout(() => { spinRebuildT = null; buildSpiralBitmap(); }, 70);
  }
  function fitSpinCanvas() {
    const w = window.innerWidth, h = window.innerHeight;
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    const pw = Math.round(w * dpr), ph = Math.round(h * dpr);
    if (cv.width !== pw || cv.height !== ph) { cv.width = pw; cv.height = ph; }
    cv.style.width = w + "px"; cv.style.height = h + "px"; cv.style.left = "0px"; cv.style.top = "0px";
  }
  function envRms() {
    try {
      if (fs.pulse && typeof analyser !== "undefined" && analyser && !audio.paused) {
        const buf = new Uint8Array(analyser.fftSize || 1024);
        analyser.getByteTimeDomainData(buf);
        let s = 0;
        for (let i = 0; i < buf.length; i += 4) { const d = (buf[i] - 128) / 128; s += d * d; }
        return Math.min(1, Math.sqrt(s / (buf.length / 4)) * 3);
      }
    } catch (e) {}
    return 0;
  }
  function drawSpin(now) {
    fitSpinCanvas();
    const ctx = cv.getContext("2d");
    ctx.clearRect(0, 0, cv.width, cv.height);
    if (!spinBmp) return;
    const e = envRms();
    const k = (Math.hypot(cv.width, cv.height) / spinBmp.height) * (1 + e * 0.06);
    ctx.save();
    ctx.translate(cv.width / 2, cv.height / 2);
    ctx.rotate(spinAngle);
    ctx.scale(k, k);
    ctx.globalAlpha = Math.min(1, Math.max(0.05, fs.opacity));
    ctx.imageSmoothingEnabled = true;
    ctx.imageSmoothingQuality = "high";
    ctx.drawImage(spinBmp, -spinBmp.width / 2, -spinBmp.height / 2);
    ctx.restore();
  }
  function spinFrame(now) {
    spinRaf = 0;
    if (!open || mode !== "spiral") return;
    if (!spinLast) spinLast = now;
    const dt = Math.min(0.05, Math.max(0, (now - spinLast) / 1000));
    spinLast = now;
    const dir = fs.direction === "cw" ? 1 : -1;
    spinAngle += dir * (Math.PI * 2 / Math.max(0.15, fs.speed)) * dt;
    if (spinAngle > Math.PI * 2 || spinAngle < -Math.PI * 2) spinAngle %= Math.PI * 2;
    drawSpin(now);
    spinRaf = requestAnimationFrame(spinFrame);
  }
  function spinStart() {
    if (!spinBmp) buildSpiralBitmap();
    if (!spinRaf) { spinLast = 0; spinRaf = requestAnimationFrame(spinFrame); }
  }
  function spinStop() { if (spinRaf) { cancelAnimationFrame(spinRaf); spinRaf = 0; } spinLast = 0; }
  // pulse for artwork / gif modes
  function artFrame() {
    artRaf = 0;
    if (!open || mode === "spiral") return;
    const e = envRms();
    const sc = 1 + e * 0.05;
    if (mode === "art") artEl.style.transform = "scale(" + sc.toFixed(4) + ")";
    else if (mode === "gif") gifEl.style.transform = "scale(" + sc.toFixed(4) + ")";
    artRaf = requestAnimationFrame(artFrame);
  }
  function artPulseStart() {
    if (!artRaf && (mode === "art" || mode === "gif")) artRaf = requestAnimationFrame(artFrame);
  }
  function artPulseStop() { if (artRaf) { cancelAnimationFrame(artRaf); artRaf = 0; } artEl.style.transform = ""; gifEl.style.transform = ""; }
  function syncArtSrc() {
    if (!cur) return;
    const src = noArtFor(cur) ? monoSvgUri(cur.creator) : artUrl(cur.id);
    if (artEl.getAttribute("src") !== src) artEl.src = src;
  }
  function applyWordsStyle() {
    wordsEl.style.setProperty("--fs-w-scale", String(fs.wSize));
    wordsEl.style.setProperty("--fs-w-op", String(fs.wOp));
    wordsEl.style.color = fs.wCol;
  }
  function setMode(m) {
    mode = m;
    spinStop(); artPulseStop();
    $id("fsTabArt").classList.toggle("on", m === "art");
    $id("fsTabSpiral").classList.toggle("on", m === "spiral");
    $id("fsTabGif").classList.toggle("on", m === "gif");
    artEl.hidden = m !== "art";
    wrap.hidden = m !== "spiral";
    gifEl.hidden = m !== "gif";
    if (m === "spiral") { applyWordsStyle(); buildSpiralBitmap(); spinStart(); }
    if (m === "art") { syncArtSrc(); artPulseStart(); }
    if (m === "gif") { gifEl.src = "/loop.gif?t=" + Date.now(); artPulseStart(); }
  }
  function syncUi() {
    const dur = (audio.duration && isFinite(audio.duration)) ? audio.duration : (cur ? cur.dur || 0 : 0);
    $id("fsCur").textContent = fmt(audio.currentTime || 0);
    $id("fsDur").textContent = fmt(dur);
    $id("fsFill").style.width = dur ? Math.min(100, (audio.currentTime / dur) * 100) + "%" : "0%";
    $id("fsPlay").textContent = audio.paused ? "▶" : "⏸";
    const rb = $id("fsRep");
    rb.textContent = rep === "one" ? "↻1" : "↻";
    rb.classList.toggle("on", rep !== "off");
  }
  // Bottom bar (progress + transport) appears on mouse move / tap and fades when idle
  function pokeUi(ms) {
    V.classList.add("ui");
    if (hudTimer) clearTimeout(hudTimer);
    hudTimer = setTimeout(() => V.classList.remove("ui"), ms || 2600);
  }
  function openFs(m) {
    open = true;
    V.hidden = false;
    document.body.classList.add("fs-viz-open");
    setMode(m || "art");
    applyWordsStyle(); wordsStart(); floatStart();
    syncUi();
    if (progTimer) clearInterval(progTimer);
    progTimer = setInterval(syncUi, 300);
    pokeUi(3800);
  }
  function closeFs() {
    open = false;
    V.hidden = true;
    document.body.classList.remove("fs-viz-open", "ui");
    wordsStop(); floatStop(); spinStop(); artPulseStop();
    if (progTimer) { clearInterval(progTimer); progTimer = null; }
    if (hudTimer) { clearTimeout(hudTimer); hudTimer = null; }
    try { if (document.fullscreenElement) document.exitFullscreen(); } catch (e) {}
  }
  // ---- live settings: every control applies immediately as you drag/type ----
  const fld = id => $id(id);
  function readFields() {
    fs.twists = Math.min(40, Math.max(1, parseFloat(fld("fsTwists").value) || 12));
    fs.curve = Math.min(6, Math.max(0.5, parseFloat(fld("fsCurve").value) || 2.8));
    fs.width = Math.min(0.95, Math.max(0.05, parseFloat(fld("fsWidth").value) || 0.5));
    fs.speed = Math.min(20, Math.max(0.5, parseFloat(fld("fsSpeed").value) || 1.5));
    fs.direction = fld("fsDir").value === "cw" ? "cw" : "ccw";
    fs.opacity = Math.min(1, Math.max(0.1, parseFloat(fld("fsOpacity").value) || 1));
    fs.start = fld("fsColA").value || fs.start;
    fs.end = fld("fsColB").value || fs.end;
    fs.pulse = fld("fsPulse").checked;
    fs.words = String(fld("fsWordsText").value || "").slice(0, 2000);
    fs.wInt = Math.min(10, Math.max(0.2, parseFloat(fld("fsWInt").value) || 2.5));
    fs.wDur = Math.min(5, Math.max(0.1, parseFloat(fld("fsWDur").value) || 1.2));
    fs.wSize = Math.min(3, Math.max(0.5, parseFloat(fld("fsWSize").value) || 1));
    fs.wOp = Math.min(1, Math.max(0.1, parseFloat(fld("fsWOp").value) || 0.75));
    fs.wCol = fld("fsWCol").value || fs.wCol;
    fs.wOrder = fld("fsWOrder").value === "ordered" ? "ordered" : "random";
    fs.wordsOn = fld("fsWordsOn").checked;
    fs.floatWords = String(fld("fsFloatText").value || "").slice(0, 2000);
    fs.floatOn = fld("fsFloatOn").checked;
    fs.fInt = Math.min(15, Math.max(0.2, parseFloat(fld("fsFInt").value) || 3));
    fs.fDur = Math.min(8, Math.max(0.2, parseFloat(fld("fsFDur").value) || 1.4));
    fs.fOp = Math.min(1, Math.max(0.05, parseFloat(fld("fsFOp").value) || 0.55));
    fs.fSize = Math.min(3, Math.max(0.5, parseFloat(fld("fsFSize").value) || 1));
    fs.fCol = fld("fsFCol").value || fs.fCol;
  }
  let wordsChangedT = null;
  function applyLive(kind) {
    readFields(); saveSet();
    if (mode === "spiral") {
      if (kind === "words") { applyWordsStyle(); if (wordsChangedT) clearTimeout(wordsChangedT); wordsChangedT = setTimeout(() => { wordsStart(); floatStart(); }, 300); }
      else if (kind === "style") { drawSpin(performance.now()); }
      else scheduleBitmap();
    }
  }
  function fillFields() {
    fld("fsTwists").value = fs.twists; fld("fsCurve").value = fs.curve; fld("fsWidth").value = fs.width;
    fld("fsSpeed").value = fs.speed; fld("fsDir").value = fs.direction; fld("fsOpacity").value = fs.opacity;
    fld("fsColA").value = fs.start; fld("fsColB").value = fs.end; fld("fsPulse").checked = !!fs.pulse;
    fld("fsWordsText").value = fs.words; fld("fsWInt").value = fs.wInt; fld("fsWDur").value = fs.wDur;
    fld("fsWSize").value = fs.wSize; fld("fsWOp").value = fs.wOp; fld("fsWCol").value = fs.wCol; fld("fsWOrder").value = fs.wOrder;
    fld("fsWordsOn").checked = fs.wordsOn !== false;
    fld("fsFloatText").value = fs.floatWords || ""; fld("fsFloatOn").checked = fs.floatOn !== false && !!String(fs.floatWords || "").trim();
    fld("fsFInt").value = fs.fInt; fld("fsFDur").value = fs.fDur; fld("fsFOp").value = fs.fOp; fld("fsFSize").value = fs.fSize; fld("fsFCol").value = fs.fCol;
  }
  // wire
  $id("npFsBtn").onclick = () => openFs("art");
  $id("fsClose").onclick = closeFs;
  $id("fsTabArt").onclick = () => setMode("art");
  $id("fsTabSpiral").onclick = () => setMode("spiral");
  $id("fsTabGif").onclick = () => setMode("gif");
  $id("fsPlay").onclick = () => togglePlay();
  $id("fsRep").onclick = () => { rep = rep === "off" ? "all" : (rep === "all" ? "one" : "off"); syncBtns(); syncUi(); };
  $id("fsBack").onclick = () => { audio.currentTime = Math.max(0, audio.currentTime - 10); };
  $id("fsFwd").onclick = () => { if (audio.duration) audio.currentTime = Math.min(audio.duration - 0.5, audio.currentTime + 30); };
  $id("fsVol").value = String(audio.volume == null ? 1 : audio.volume);
  $id("fsVol").oninput = e => { audio.volume = parseFloat(e.target.value); };
  $id("fsFull").onclick = () => {
    try {
      if (document.fullscreenElement) document.exitFullscreen();
      else if (V.requestFullscreen) V.requestFullscreen();
    } catch (e) {}
  };
  const bar = $id("fsBar");
  const seekTo = e => {
    const r = bar.getBoundingClientRect();
    const f = Math.min(1, Math.max(0, (e.clientX - r.left) / r.width));
    if (audio.duration && isFinite(audio.duration)) audio.currentTime = f * audio.duration;
  };
  bar.addEventListener("pointerdown", e => { bar.setPointerCapture(e.pointerId); seekTo(e); });
  bar.addEventListener("pointermove", e => { if (e.buttons & 1) seekTo(e); });
  V.addEventListener("mousemove", () => pokeUi());
  V.addEventListener("pointerdown", () => pokeUi());
  V.addEventListener("touchstart", () => pokeUi(3200), { passive: true });
  document.addEventListener("keydown", e => { if (!open) return; pokeUi(); if (e.key === "Escape" && !document.fullscreenElement) closeFs(); });
  window.addEventListener("resize", () => { if (open && mode === "spiral") { scheduleBitmap(); } }, { passive: true });
  // settings panel
  $id("fsSetBtn").onclick = () => {
    const f = $id("fsSet");
    if (f.hidden) fillFields();
    f.hidden = !f.hidden;
  };
  $id("fsSetClose").onclick = () => { readFields(); saveSet(); $id("fsSet").hidden = true; };
  $id("fsSetReset").onclick = () => {
    fs = Object.assign({}, DEF, { start: accHex(), end: accHiHex() });
    saveSet(); fillFields();
    applyWordsStyle();
    if (mode === "spiral") buildSpiralBitmap();
    wordsStart(); floatStart();
  };
  // live input listeners
  ["fsTwists", "fsCurve", "fsWidth", "fsColA", "fsColB"].forEach(id => fld(id).addEventListener("input", () => applyLive("geom")));
  ["fsSpeed", "fsDir", "fsOpacity", "fsPulse"].forEach(id => fld(id).addEventListener("input", () => applyLive("style")));
  ["fsWordsOn", "fsWordsText", "fsWInt", "fsWDur", "fsWSize", "fsWOp", "fsWCol", "fsWOrder", "fsFloatOn", "fsFloatText", "fsFInt", "fsFDur", "fsFOp", "fsFSize", "fsFCol"].forEach(id => fld(id).addEventListener("input", () => applyLive("words")));
  fld("fsDir").addEventListener("change", () => applyLive("style"));
  fld("fsWOrder").addEventListener("change", () => applyLive("words"));
  fetch("/loop.gif", { method: "HEAD" }).then(r => { $id("fsTabGif").hidden = !r.ok; }).catch(() => {});
  document.addEventListener("gbtrackchange", () => { if (open && mode === "art") syncArtSrc(); });
})();
