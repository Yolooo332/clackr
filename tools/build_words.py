#!/usr/bin/env python3
"""Build data/words/*.txt, frequency ranked, from a directory of book text.

Usage: python3 -I tools/build_words.py <books-dir> <out-dir>

Each subdirectory of <books-dir> is one book (.xhtml or .txt files). Sources used
for the checked-in lists are listed in data/SOURCES.md.
"""
import collections, html, pathlib, re, sys

BLOCK = set("""
thou thee thy thine hath doth ye shalt wilt sir mr mrs dr st de la upon whilst
nigger niggers negro negroes savage savages damn damned hell bloody bastard ass slut
whore kill killed dead death corpse murder murdered suicide blood jew jews gypsy
ejaculated intercourse queer breast breasts bosom naked prostitute rape hang hanged
says says ain isn didn wasn couldn wouldn shouldn hadn hasn aren haven weren doesn mustn
don won ll ve re em th etc ii iii iv vi vii viii ix xi xii le les du des et un une der von
master mistress slave slaves servant servants
""".split())

def main(books, out):
    total, docs, lower = collections.Counter(), collections.Counter(), collections.Counter()
    for book in sorted(p for p in pathlib.Path(books).iterdir() if p.is_dir()):
        seen = collections.Counter()
        for f in book.rglob("*"):
            if f.suffix not in (".xhtml", ".txt") or f.name in (
                "colophon.xhtml", "imprint.xhtml", "uncopyright.xhtml", "titlepage.xhtml"):
                continue
            t = html.unescape(re.sub(r"<[^>]+>", " ", f.read_text("utf-8", "replace")))
            t = t.replace("’", "'")
            # drop contractions and hyphenated compounds whole
            for w in re.findall(r"(?<![\w'\-])[A-Za-z]+(?![\w'\-])", t):
                seen[w.lower()] += 1
                if w.islower():
                    lower[w.lower()] += 1
        n = sum(seen.values()) or 1
        for w, c in seen.items():
            total[w] += c / n  # every book has equal weight
            docs[w] += 1
    def ok(w):
        return (w not in BLOCK and (len(w) > 1 or w in ("a", "i")) and len(w) <= 14
                and (lower[w] or w == "i") and docs[w] >= 5)
    ranked = [w for w, _ in total.most_common() if ok(w) and (w == "i" or lower[w] >= 8 or docs[w] >= 8)]
    ranked = [w for w in ranked if w == "i" or lower[w] >= 5]
    out = pathlib.Path(out); out.mkdir(parents=True, exist_ok=True)
    for name, n in (("english", 200), ("english_1k", 1000), ("english_5k", 5000)):
        words = [("I" if w == "i" else w) for w in ranked[:n]]
        (out / f"{name}.txt").write_text("\n".join(words) + "\n")
        print(name, len(words))

if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
