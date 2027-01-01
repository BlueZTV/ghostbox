#!/usr/bin/env python3
"""GhostBox / Goonbox bulk captions runner (macOS / Linux).

Pulls files that still need captions from the server, downloads each one, runs
tinyasr-helper on it locally and posts the segments back.

    python3 tools/captions-bulk.py --server http://192.168.1.140:10112 \
        --helper ./tools/tinyasr-helper/target/release/tinyasr-helper \
        --models ~/.config/ghostbox/models
"""
import argparse
import json
import os
import subprocess
import tempfile
import urllib.request


def get_json(url):
    with urllib.request.urlopen(url, timeout=60) as r:
        return json.loads(r.read())


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--server", default="http://192.168.1.140:10112")
    ap.add_argument("--helper", required=True)
    ap.add_argument("--models", required=True)
    ap.add_argument("--threads", type=int, default=4)
    ap.add_argument("--batch", type=int, default=10)
    a = ap.parse_args()
    base = a.server.rstrip("/")
    env = dict(os.environ, CAPTIONS_MODELS_DIR=os.path.abspath(a.models), CAPTIONS_THREADS=str(a.threads))
    done = 0
    while True:
        pend = get_json(base + "/api/captions/pending?limit=%d" % a.batch)
        items = pend.get("items") or []
        if not items:
            print("Nothing left to transcribe (%s pending)." % pend.get("left"))
            break
        print("Pending:", pend.get("left"))
        for it in items:
            print("->", it.get("creator"), "-", it.get("title"))
            with tempfile.NamedTemporaryFile(suffix=".audio", delete=False) as tf:
                tmp = tf.name
            try:
                urllib.request.urlretrieve(base + "/audio?id=" + urllib.request.quote(it["id"]), tmp)
                e = dict(env, CAPTIONS_TITLE=str(it.get("title") or ""),
                         CAPTIONS_CREATOR=str(it.get("creator") or ""),
                         CAPTIONS_SERIES=str(it.get("series") or ""))
                out = subprocess.run([a.helper, tmp], capture_output=True, timeout=3600).stdout.decode("utf-8", "replace").strip()
                if not out:
                    print("   helper produced nothing, skipping")
                    continue
                body = ('{"id":"%s","mtime":%d,"segments":%s}' % (it["id"], int(it["mtime"]), out)).encode("utf-8")
                req = urllib.request.Request(base + "/api/captions", data=body,
                                             headers={"Content-Type": "application/json; charset=utf-8"})
                with urllib.request.urlopen(req, timeout=120) as r:
                    resp = json.loads(r.read())
                if resp.get("ok"):
                    done += 1
                    print("   stored", resp.get("stored"), "segments (%s left)" % resp.get("left"))
                else:
                    print("   server said:", resp.get("error"))
            except Exception as ex:
                print("   failed:", ex)
            finally:
                try:
                    os.unlink(tmp)
                except OSError:
                    pass
    print("Done. Transcribed %d file(s) this run." % done)


if __name__ == "__main__":
    main()
