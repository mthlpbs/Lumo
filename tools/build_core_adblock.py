"""Download, strip comments, and zlib-compress core ad-block lists for lumo-core.

Outputs:
  crates/lumo-core/data/adblock/easylist.zlib
  crates/lumo-core/data/adblock/easyprivacy.zlib
  crates/lumo-core/data/adblock/resources.zlib
"""
import json
from pathlib import Path
import urllib.request
import zlib

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "crates" / "lumo-core" / "data" / "adblock"

EASYLIST_URL = "https://easylist.to/easylist/easylist.txt"
EASYPRIVACY_URL = "https://easylist.to/easylist/easyprivacy.txt"

# Minimal, self-contained Brave/uBO redirect & noop resources that cover the
# vast majority of EasyList/EasyPrivacy $redirect= and basic rules without
# pulling in a 600 KB scriptlet catalog.
import base64

def b64(text: str) -> str:
    return base64.b64encode(text.encode("utf-8")).decode("ascii")

DEFAULT_RESOURCES = [
    {
        "name": "noop.js",
        "aliases": ["noopjs"],
        "kind": {"mime": "application/javascript"},
        "content": b64("(() => {})();"),
    },
    {
        "name": "noop.css",
        "aliases": ["noopcss"],
        "kind": {"mime": "text/css"},
        "content": b64(""),
    },
    {
        "name": "noop.txt",
        "aliases": ["nooptxt"],
        "kind": {"mime": "text/plain"},
        "content": b64(""),
    },
    {
        "name": "noop.html",
        "aliases": ["noopframe"],
        "kind": {"mime": "text/html"},
        "content": b64("<!DOCTYPE html><html><head></head><body></body></html>"),
    },
    {
        "name": "noop.json",
        "aliases": ["noopjson"],
        "kind": {"mime": "application/json"},
        "content": b64("{}"),
    },
    {
        "name": "1x1.gif",
        "aliases": ["1x1-transparent.gif"],
        "kind": {"mime": "image/gif"},
        "content": "R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7",
    },
    {
        "name": "2x2.png",
        "aliases": ["2x2-transparent.png"],
        "kind": {"mime": "image/png"},
        "content": "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAQAAADYv8WvAAAADklEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==",
    },
    {
        "name": "empty",
        "aliases": [],
        "kind": {"mime": "text/plain"},
        "content": "",
    },
    {
        "name": "set-constant.js",
        "aliases": ["set.js"],
        "kind": "template",
        "content": b64(
            "(()=>{let e='{{1}}',t='{{2}}';if(!e||e==='{{1}}')return;"
            "let v=t==='true'?true:t==='false'?false:t==='null'?null:t==='undefined'?undefined:"
            "t==='emptyObj'?{}:t==='emptyArr'?[]:t==='noopFunc'?()=>{}:t==='trueFunc'?()=>true:"
            "t==='falseFunc'?()=>false:t==='0'?0:t==='1'?1:t;"
            "let p=e.split('.'),o=window;for(let i=0;i<p.length-1;i++){"
            "let k=p[i];if(!(k in o)||o[k]==null)o[k]={};o=o[k];}"
            "let l=p[p.length-1];try{Object.defineProperty(o,l,{value:v,writable:false,configurable:true});}catch(_){}})();"
        ),
    },
    {
        "name": "no-eval.js",
        "aliases": ["noeval.js"],
        "kind": "template",
        "content": b64("(()=>{})();"),
    },
    {
        "name": "abort-on-property-read.js",
        "aliases": ["aopr.js"],
        "kind": "template",
        "content": b64("(()=>{})();"),
    },
]


def fetch(url: str) -> bytes:
    req = urllib.request.Request(url, headers={"User-Agent": "Lumo/build-core-adblock"})
    with urllib.request.urlopen(req, timeout=60) as resp:
        return resp.read()


def strip_comments(text: str) -> bytes:
    kept = []
    for line in text.splitlines():
        s = line.strip()
        if not s or s.startswith("!"):
            continue
        kept.append(s)
    return ("\n".join(kept) + "\n").encode("utf-8")


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    for name, url in [("easylist", EASYLIST_URL), ("easyprivacy", EASYPRIVACY_URL)]:
        print(f"Downloading {name} from {url}...")
        raw = fetch(url).decode("utf-8", errors="ignore")
        cleaned = strip_comments(raw)
        compressed = zlib.compress(cleaned, level=9)
        target = OUT / f"{name}.zlib"
        target.write_bytes(compressed)
        print(f"  {name}: raw={len(raw):,} B -> cleaned={len(cleaned):,} B -> zlib={len(compressed):,} B -> {target}")

    resources_raw = json.dumps(DEFAULT_RESOURCES, separators=(",", ":")).encode("utf-8")
    resources_comp = zlib.compress(resources_raw, level=9)
    target = OUT / "resources.zlib"
    target.write_bytes(resources_comp)
    print(f"  resources: raw={len(resources_raw):,} B -> zlib={len(resources_comp):,} B -> {target}")


if __name__ == "__main__":
    main()
