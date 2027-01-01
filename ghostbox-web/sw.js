// GhostBox service worker v11: network-first shell + offline audio cache (ghostbox-offline-v1) with HTTP 206 Range support.
const CACHE = "ghostbox-shell-v49";
const OFFLINE_CACHE = "ghostbox-offline-v1";
const SHELL = ["/", "/app.js?v=48", "/app.css?v=48", "/placeholder.svg", "/manifest.webmanifest", "/icon-192.png?v=2"];

self.addEventListener("install", e => {
  e.waitUntil(caches.open(CACHE).then(c => c.addAll(SHELL)).then(() => self.skipWaiting()));
});

self.addEventListener("activate", e => {
  e.waitUntil(
    caches.keys()
      .then(ks => Promise.all(ks.filter(k => k !== CACHE && k !== OFFLINE_CACHE).map(k => caches.delete(k))))
      .then(() => self.clients.claim())
  );
});

async function serveOfflineAudio(req, url) {
  const cache = await caches.open(OFFLINE_CACHE);
  const key = "/audio?id=" + encodeURIComponent(url.searchParams.get("id") || "");
  const cached = await cache.match(key);
  if (!cached) return null;

  const range = req.headers.get("range");
  if (!range) return cached;

  const buf = await cached.arrayBuffer();
  const total = buf.byteLength;
  const m = /bytes=(\d*)-(\d*)/.exec(range);
  if (!m) return cached;
  let start = m[1] ? parseInt(m[1], 10) : 0;
  let end = m[2] ? parseInt(m[2], 10) : total - 1;
  if (!isFinite(start) || start < 0) start = 0;
  if (!isFinite(end) || end >= total) end = total - 1;
  if (start > end || start >= total) {
    return new Response(null, { status: 416, headers: { "Content-Range": "bytes */" + total } });
  }
  const chunk = buf.slice(start, end + 1);
  return new Response(chunk, {
    status: 206,
    statusText: "Partial Content",
    headers: {
      "Content-Type": cached.headers.get("Content-Type") || "audio/mpeg",
      "Content-Range": "bytes " + start + "-" + end + "/" + total,
      "Content-Length": String(chunk.byteLength),
      "Accept-Ranges": "bytes"
    }
  });
}

self.addEventListener("fetch", e => {
  const u = new URL(e.request.url);
  // PWA share target (background): shared links are imported straight to the server.
  if (e.request.method === "POST" && u.pathname === "/share") {
    e.respondWith((async () => {
      try {
        const form = await e.request.formData();
        const pick = [form.get("url"), form.get("text"), form.get("title")]
          .find(v => v && /^https?:\/\//i.test(String(v)));
        if (pick) {
          await fetch("/api/fetch", {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({ url: String(pick) })
          });
        }
      } catch (err) {}
      return Response.redirect("/?shared=1", 303);
    })());
    return;
  }
  if (e.request.method !== "GET") return;
  if (u.pathname === "/audio" && u.searchParams.get("id") && !u.searchParams.get("dl")) {
    e.respondWith(
      serveOfflineAudio(e.request, u).then(hit => hit || fetch(e.request))
    );
    return;
  }
  if (u.pathname.startsWith("/api/") || u.pathname === "/audio" || u.pathname === "/art" || u.pathname === "/health" || u.pathname === "/healthz") {
    return;
  }
  e.respondWith(
    fetch(e.request).then(r => {
      if (r.ok && u.origin === self.location.origin) {
        const cp = r.clone();
        caches.open(CACHE).then(c => c.put(e.request, cp)).catch(() => {});
      }
      return r;
    }).catch(() => caches.match(e.request))
  );
});
