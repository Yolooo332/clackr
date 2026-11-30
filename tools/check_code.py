#!/usr/bin/env python3
"""Check every bundled snippet with a real compiler or parser.

Usage: python3 -I tools/check_code.py   (languages without a tool are reported, not skipped silently)
Nothing is executed except SQL, against an empty in-memory database.
"""
import ast, pathlib, shutil, subprocess, sys, tempfile

HERE = pathlib.Path(__file__).resolve().parent.parent / "data" / "code"
PRE = {
    "rust": "#![allow(dead_code, unused_imports)]\nuse std::{cmp::Ordering, collections::*, fmt, fs::File, io, io::{BufRead, BufReader}, path::Path, sync::{mpsc, Arc, Mutex}, thread};\n",
    "go": 'package p\nimport ("bufio"; "context"; "encoding/json"; "errors"; "fmt"; "log"; "net/http"; "os"; "sort"; "strings"; "sync"; "testing"; "time")\nvar _ = bufio.NewScanner\nvar _ context.Context\nvar _ = json.Marshal\nvar _ = errors.New\nvar _ = fmt.Sprint\nvar _ = log.Println\nvar _ http.Handler\nvar _ = os.Open\nvar _ = sort.Ints\nvar _ = strings.Fields\nvar _ sync.Mutex\nvar _ testing.T\nvar _ = time.Now\n',
    "c": "#include <ctype.h>\n#include <stdbool.h>\n#include <stdint.h>\n#include <stdio.h>\n#include <stdlib.h>\n#include <string.h>\n",
    "java": "import java.io.*; import java.nio.file.*; import java.util.*; import java.util.concurrent.*; import java.util.concurrent.atomic.*; import java.util.function.*; import java.util.stream.*;\nclass Main {\n",
}

def snippets(lang):
    name, body = None, []
    for line in (HERE / f"{lang}.txt").read_text().splitlines():
        if line.startswith("=== "):
            if name:
                yield name, "\n".join(body) + "\n"
            name, body = line[4:], []
        else:
            body.append(line)
    yield name, "\n".join(body) + "\n"

def run(cmd, **kw):
    r = subprocess.run(cmd, capture_output=True, text=True, **kw)
    return None if r.returncode == 0 else (r.stderr or r.stdout).strip()[:600]

def check(lang, code, d):
    src = PRE.get(lang, "") + code + ("}\n" if lang == "java" else "")
    ext = {"rust": "rs", "go": "go", "c": "c", "java": "java", "typescript": "ts", "bash": "sh"}.get(lang, "txt")
    f = d / f"Main.{ext}"
    f.write_text(src)
    if lang == "python":
        try:
            ast.parse(src)
            return None
        except SyntaxError as e:
            return str(e)
    if lang == "sql":
        import sqlite3
        db = sqlite3.connect(":memory:")
        schema = {n: s for n, s in snippets("sql") if n.startswith("create ")}
        if code not in schema.values():
            for s in schema.values():
                db.execute(s)
        try:
            db.executescript(code)
            return None
        except sqlite3.Error as e:
            return str(e)
    return run({
        "rust": ["rustc", "--edition", "2024", "--crate-type", "lib", "--emit", "metadata", "-o", str(d / "o"), str(f)],
        "go": ["go", "vet", str(f)],
        "c": ["cc", "-std=c11", "-Wall", "-Wno-unused-function", "-Werror", "-fsyntax-only", str(f)],
        "java": ["javac", "-d", str(d), str(f)],
        "typescript": ["tsc", "--noEmit", "--strict", "--target", "es2023", "--lib", "es2023,dom", "--module", "esnext", "--moduleDetection", "force", str(f)],
        "bash": ["bash", "-n", str(f)],
    }[lang], cwd=d)

def main():
    tools = {"rust": "rustc", "go": "go", "c": "cc", "java": "javac", "typescript": "tsc", "bash": "bash"}
    bad = 0
    for p in sorted(HERE.glob("*.txt")):
        lang = p.stem
        tool = tools.get(lang)
        # macOS has a javac that only says to install Java.
        if tool and (not shutil.which(tool) or (tool == "javac" and run(["javac", "-version"]))):
            print(f"{lang}: NOT CHECKED, no {tools[lang]}")
            continue
        n = 0
        for name, code in snippets(lang):
            with tempfile.TemporaryDirectory() as d:
                err = check(lang, code, pathlib.Path(d))
            n += 1
            if err:
                bad += 1
                print(f"{lang} / {name}: {err}")
        print(f"{lang}: {n} checked")
    sys.exit(bool(bad))

main()
