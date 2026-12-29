#!/usr/bin/env python3
"""GhostBox creator import tool.

Downloads a creator's uploads as MP3s into the library folder:

    <GHOSTBOX_LIB_DIR>/<Creator>/<Category>/<Title>.mp3

Accepts YouTube channels, playlists and single videos, plus any other site yt-dlp
can extract audio from (SoundCloud, Bandcamp, and most video sites).

Usage:
    add_creator.py <url> [--lib DIR] [--category NAME] [--folder-suffix SUF]

Env (all optional):
    GHOSTBOX_LIB_DIR        library root (default ./library)
    GHOSTBOX_YTDLP_COOKIES  path to a cookies.txt for age-restricted/private content
"""
import argparse
import html as html_mod
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.request

MAX_TITLE = 120


def log(msg):
    print(msg, flush=True)


def find_ytdlp():
    exe = shutil.which("yt-dlp")
    if exe:
        return [exe]
    local = pathlib.Path.home() / ".local/bin/yt-dlp"
    if local.exists():
        return [str(local)]
    return [sys.executable, "-m", "yt_dlp"]


YTDLP = find_ytdlp()


def ytdlp_base():
    base = ["--no-warnings", "--no-progress", "--ignore-config"]
    cookies = os.environ.get("GHOSTBOX_YTDLP_COOKIES") or os.environ.get("YT_DLP_COOKIES")
    if cookies and pathlib.Path(cookies).exists():
        base += ["--cookies", cookies]
    return base


def sanitize(name):
    name = re.sub(r"[<>:\"/\\|?*]", " ", name)
    name = re.sub(r"\s+", " ", name).strip().strip(".")
    return name[:80] or "Unknown"


def probe(url):
    """Return (info_json, is_single) for a channel / playlist / video URL."""
    cmd = YTDLP + ytdlp_base() + ["-J", "--flat-playlist", url]
    r = subprocess.run(cmd, capture_output=True, text=True, timeout=300)
    if r.returncode != 0 or not (r.stdout or "").strip():
        log(f"ERROR: could not read {url}: {(r.stderr or '').strip()[-300:]}")
        sys.exit(1)
    try:
        info = json.loads(r.stdout.strip().splitlines()[-1])
    except Exception as e:
        log(f"ERROR: bad yt-dlp output: {e}")
        sys.exit(1)
    is_single = not info.get("entries")
    return info, is_single


def creator_name(info):
    for k in ("channel", "uploader", "creator", "playlist_uploader", "uploader_id"):
        v = info.get(k)
        if v and str(v).strip():
            return sanitize(str(v))
    return sanitize(info.get("title") or "Unknown")


def category_for(url, arg_cat):
    if arg_cat:
        return sanitize(arg_cat)
    m = re.match(r"https?://([^/]+)/?", url)
    host = (m.group(1) if m else "").lower()
    if "youtube." in host or host == "youtu.be":
        return "YouTube"
    if "soundcloud." in host:
        return "SoundCloud"
    if "bandcamp." in host:
        return "Bandcamp"
    if "soundgasm." in host:
        return "Soundgasm"
    return "General"


def download(entry_url, out_dir, archive, category):
    cmd = YTDLP + ytdlp_base() + [
        "-x", "--audio-format", "mp3", "--audio-quality", "2",
        "--embed-metadata", "--embed-thumbnail", "--add-metadata",
        "--no-overwrites", "--no-playlist",
        "--download-archive", str(archive),
        "-o", str(out_dir / "%(title).120s.%(ext)s"),
        "--", entry_url,
    ]
    r = subprocess.run(cmd, capture_output=True, text=True, timeout=1800)
    if r.returncode != 0:
        err = (r.stderr or r.stdout or "").strip().splitlines()
        log(f"  skip: {err[-1][:160] if err else 'unknown error'}")
        return False
    return True



UA = ("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) "
      "Chrome/120 Safari/537.36")


def fetch_text(url, timeout=60):
    req = urllib.request.Request(url, headers={"User-Agent": UA})
    return urllib.request.urlopen(req, timeout=timeout).read().decode("utf-8", "ignore")


def is_soundgasm(url):
    m = re.match(r"https?://([^/]+)/", url)
    host = (m.group(1) if m else "").lower()
    return "soundgasm.net" in host


def _sound_to_mp3(media_bytes, ext, target, title, artist, source_url):
    """Transcode the downloaded sound to MP3 with ID3 tags (no cover art available)."""
    ffmpeg = shutil.which("ffmpeg") or "/usr/bin/ffmpeg"
    with tempfile.TemporaryDirectory() as td:
        src = pathlib.Path(td) / f"in.{ext}"
        src.write_bytes(media_bytes)
        cmd = [ffmpeg, "-y", "-hide_banner", "-loglevel", "error", "-i", str(src),
               "-metadata", f"title={title}", "-metadata", f"artist={artist}",
               "-metadata", f"comment={source_url}", "-id3v2_version", "3"]
        if ext == "mp3":
            cmd += ["-c:a", "copy"]
        else:
            cmd += ["-c:a", "libmp3lame", "-q:a", "2"]
        cmd += [str(target)]
        r = subprocess.run(cmd, capture_output=True, text=True, timeout=600)
        if r.returncode != 0 or not target.exists():
            return (r.stderr or "ffmpeg failed").strip().splitlines()[-1][:160]
    return None


def import_soundgasm(url, lib, folder_suffix, category):
    """Soundgasm profile / single audio import (custom scraper; yt-dlp has no extractor)."""
    m = re.match(r"https?://(?:www\.)?soundgasm\.net/u/([A-Za-z0-9_.-]+)(?:/([A-Za-z0-9_.-]+))?", url)
    if not m:
        log("ERROR: expected https://soundgasm.net/u/<user>[/<slug>]")
        sys.exit(1)
    user, slug = m.group(1), m.group(2)

    if slug:
        items = [(url, slug.replace("-", " "))]
    else:
        page = fetch_text(f"https://soundgasm.net/u/{user}")
        found = re.findall(
            r'<div class="sound-details"><a href="(https?://soundgasm\.net/u/[^"]+)"[^>]*>(.*?)</a>',
            page, re.S)
        items = [(href, html_mod.unescape(re.sub(r"<[^>]+>", "", title)).strip()) for href, title in found]
        # newest first on the page; keep the order as-is

    cat = sanitize(category) if category else "Soundgasm"
    out_dir = lib / (sanitize(user) + folder_suffix) / cat
    out_dir.mkdir(parents=True, exist_ok=True)
    log(f"creator: {user}  ({len(items)} sound{'s' if len(items) != 1 else ''} found)")
    log(f"folder:  {out_dir}")

    ok = skip = fail = 0
    for i, (link, title) in enumerate(items, 1):
        title = title or "Untitled"
        target = out_dir / (sanitize(title)[:120] + ".mp3")
        if target.exists():
            skip += 1
            continue
        log(f"[{i}/{len(items)}] {title[:70]}")
        try:
            audio_page = fetch_text(link)
            mm = re.search(r'https://media\.soundgasm\.net/sounds/[0-9a-f]+\.(m4a|mp3)', audio_page)
            if not mm:
                log("  skip: no media URL on page")
                fail += 1
                continue
            media_url = mm.group(0)
            req = urllib.request.Request(media_url, headers={"User-Agent": UA, "Referer": link})
            data = urllib.request.urlopen(req, timeout=600).read()
            if len(data) < 1024:
                log("  skip: empty media response")
                fail += 1
                continue
            err = _sound_to_mp3(data, mm.group(1), target, title, user, link)
            if err:
                log(f"  skip: {err}")
                fail += 1
            else:
                ok += 1
        except Exception as e:
            log(f"  skip: {str(e)[:120]}")
            fail += 1
        time.sleep(0.4)

    n_files = len(list(out_dir.glob("*.mp3")))
    log(f"DONE: {user} — {n_files} mp3 in {out_dir} (new {ok}, skipped {skip + fail})")
    sys.exit(0 if n_files > 0 else 1)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("url")
    ap.add_argument("--lib", default=os.environ.get("GHOSTBOX_LIB_DIR", "./library"))
    ap.add_argument("--category", default=None)
    ap.add_argument("--folder-suffix", default="")
    args = ap.parse_args()

    url = args.url.strip()
    if not re.match(r"https?://", url):
        log("ERROR: pass a full URL")
        sys.exit(1)

    info, is_single = probe(url)
    name = creator_name(info)
    folder_name = name + args.folder_suffix
    lib = pathlib.Path(args.lib).expanduser()
    if is_soundgasm(url):
        import_soundgasm(url, lib, args.folder_suffix, args.category)
        return
    category = category_for(url, args.category)
    out_dir = lib / folder_name / category
    out_dir.mkdir(parents=True, exist_ok=True)
    archive = lib / folder_name / ".ghostbox-downloads.txt"

    log(f"creator: {name}  ({'1 video' if is_single else str(len(info.get('entries') or [])) + ' entries'} found)")
    log(f"folder:  {out_dir}")

    entries = [info] if is_single else [e for e in (info.get("entries") or []) if e]
    ok = skip = fail = 0
    for i, e in enumerate(entries, 1):
        eurl = e.get("webpage_url") or e.get("url") or ""
        if not eurl:
            continue
        if not re.match(r"https?://", eurl):
            eurl = "https://www.youtube.com/watch?v=" + eurl
        title = (e.get("title") or eurl)[:70]
        log(f"[{i}/{len(entries)}] {title}")
        # .ghostbox-downloads.txt already has it? yt-dlp handles via --download-archive
        if download(eurl, out_dir, archive, category):
            ok += 1
        else:
            fail += 1
        time.sleep(0.5)

    n_files = len(list(out_dir.glob("*.mp3")))
    log(f"DONE: {name} — {n_files} mp3 in {out_dir} (new {ok}, failed {fail})")
    sys.exit(0 if n_files > 0 else 1)


if __name__ == "__main__":
    main()
