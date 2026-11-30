#!/usr/bin/env python3
"""Pick verbatim paragraphs for data/quotes/english.tsv (author, title, text).

Usage: python3 -I tools/build_quotes.py <books-dir> <out-file>
Only authors who died more than 70 years ago are used.
"""
import html, pathlib, random, re, sys

BOOKS = {
    "h-g-wells_the-time-machine": ("H. G. Wells", "The Time Machine"),
    "h-g-wells_the-war-of-the-worlds": ("H. G. Wells", "The War of the Worlds"),
    "arthur-conan-doyle_the-adventures-of-sherlock-holmes": ("Arthur Conan Doyle", "The Adventures of Sherlock Holmes"),
    "jack-london_the-call-of-the-wild": ("Jack London", "The Call of the Wild"),
    "jane-austen_pride-and-prejudice": ("Jane Austen", "Pride and Prejudice"),
    "mary-shelley_frankenstein": ("Mary Shelley", "Frankenstein"),
    "lewis-carroll_alices-adventures-in-wonderland_john-tenniel": ("Lewis Carroll", "Alice's Adventures in Wonderland"),
    "robert-louis-stevenson_treasure-island": ("Robert Louis Stevenson", "Treasure Island"),
    "bram-stoker_dracula": ("Bram Stoker", "Dracula"),
    "f-scott-fitzgerald_the-great-gatsby": ("F. Scott Fitzgerald", "The Great Gatsby"),
    "g-k-chesterton_the-man-who-was-thursday": ("G. K. Chesterton", "The Man Who Was Thursday"),
    "edgar-rice-burroughs_a-princess-of-mars": ("Edgar Rice Burroughs", "A Princess of Mars"),
}
SKIP = re.compile(r"\b(nigg\w*|negro\w*|jew\w*|gyps\w*|savage\w*|slave\w*|whore\w*|kill\w*|murder\w*|"
                  r"suicid\w*|corpse\w*|rape\w*|hang(ed|ing)?|naked|breasts?|blood\w*|damn\w*|hell|"
                  r"ejaculat\w*|queer\w*|letter,|esq|etc|flesh|chapter|thou|thee|thy|hath|copyright|ebook|illustration)\b", re.I)
MAP = str.maketrans({"‘": "'", "’": "'", "“": '"', "”": '"', "–": "-",
                     " ": " ", " ": " ", " ": "", " ": " ", "⁠": "", "﻿": ""})
BUCKETS = [(50, 100, 5), (100, 250, 8), (250, 450, 5), (450, 800, 3)]

def clean(t):
    t = html.unescape(re.sub(r"<[^>]+>", "", t)).translate(MAP)
    t = re.sub(r"—", " - ", t).replace("…", "...")
    return re.sub(r"\s+", " ", t).strip()

def main(books, out):
    rows, rng = [], random.Random(1)
    for d, (author, title) in BOOKS.items():
        paras = []
        for f in sorted(pathlib.Path(books, d).rglob("*.xhtml")):
            if not re.match(r"(chapter|part|letter|book|\d|[a-z-]+$)", f.stem) or f.stem in (
                    "colophon", "imprint", "uncopyright", "titlepage", "endnotes", "dedication",
                    "epigraph", "halftitlepage", "loi", "introduction", "preface", "foreword"):
                continue
            body = re.sub(r"<a [^>]*noteref[^>]*>.*?</a>", "", f.read_text("utf-8"), flags=re.S)
            paras += [clean(p) for p in re.findall(r"<p>(.*?)</p>", body, re.S)]
        good = sorted({p for p in paras if p.isascii() and re.match(r"[A-Z]", p) and p[-1:] in ".!?"
                and '"' not in p and not SKIP.search(p) and "_" not in p and not re.search(r"\d{3}|\s-\s*$", p)})
        for lo, hi, n in BUCKETS:
            pool = [p for p in good if lo <= len(p) < hi]
            rows += [(author, title, p) for p in sorted(rng.sample(pool, min(n, len(pool))))]
    pathlib.Path(out).write_text("".join("\t".join(r) + "\n" for r in rows))
    for lo, hi, _ in BUCKETS:
        print(lo, hi, sum(lo <= len(r[2]) < hi for r in rows))

if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
