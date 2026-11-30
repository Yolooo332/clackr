#!/usr/bin/env python3
"""Notices for every crate that ends up in the binary, as Markdown on stdout.

Usage: python3 -I tools/licenses.py TARGET
Fails if a crate has no license we know to be fine.
"""
import json, pathlib, re, subprocess, sys

OK = {"MIT", "Apache-2.0", "ISC", "Zlib", "0BSD", "BSD-2-Clause", "BSD-3-Clause", "BSL-1.0",
      "Unlicense", "Unicode-3.0", "CDLA-Permissive-2.0"}
ROOT = pathlib.Path(__file__).resolve().parent.parent

def allowed(expr):
    """Any one choice of OR, all parts of AND. Enough for what crates use."""
    expr = expr.replace("/", " OR ").replace("(", " ( ").replace(")", " ) ")
    py = []
    for t in re.sub(r"\s+WITH\s+\S+", "", expr).split():
        py.append({"OR": "or", "AND": "and", "(": "(", ")": ")"}.get(t) or str(t in OK))
    return eval(" ".join(py), {"__builtins__": {}})  # only True/False/and/or/parens

def main():
    sys.stdout.reconfigure(encoding="utf-8", newline="\n")
    target = sys.argv[1]
    cargo = lambda *a: subprocess.run(["cargo", *a], cwd=ROOT, check=True, capture_output=True, encoding="utf-8").stdout
    tree = cargo("tree", "--locked", "-e", "normal", "--target", target, "--prefix", "none", "-f", "{p}")
    used = {tuple(l.split()[:2]) for l in tree.splitlines() if l.strip()}
    meta = json.loads(cargo("metadata", "--locked", "--format-version", "1"))
    pkgs = sorted((p for p in meta["packages"] if (p["name"], "v" + p["version"]) in used and p["name"] != "clackr"),
                  key=lambda p: p["name"])
    bad = [f'{p["name"]}: {p["license"]}' for p in pkgs if not p["license"] or not allowed(p["license"])]
    if bad:
        sys.exit("license not allowed: " + ", ".join(bad))
    texts, order = {}, []
    print("# Third-party software in clackr\n")
    for p in pkgs:
        print(f'- {p["name"]} {p["version"]}: {p["license"]}. {", ".join(p["authors"])} {p["repository"] or ""}'.rstrip())
        d = pathlib.Path(p["manifest_path"]).parent
        for f in sorted(d.iterdir()):
            if f.is_file() and re.match(r"(?i)(licen[cs]e|copying|notice|unlicense)", f.name):
                t = f.read_text(encoding="utf-8", errors="replace").strip()
                if t not in texts:
                    order.append(t)
                texts.setdefault(t, []).append(p["name"])
    print("\nThe Rust standard library is used under the MIT license, copyright The Rust Project Contributors.")
    for t in order:
        print(f'\n## {", ".join(texts[t])}\n\n```text\n{t}\n```')

main()
