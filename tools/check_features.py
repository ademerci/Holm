"""Checks docs/features/*.md against docs/analysis/ (text only, runs nothing of Holm).

Usage: python tools/check_features.py [--index]
  --index  also (re)writes docs/features.md, the index of all features.
Exit code 1 if a hard check fails. Rules: docs/features/README.md.
"""
import io, os, re, sys

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "docs")
AREAS = [  # file stem, prefix, title
    ("overlay", "OVL", "Overlay shell, motion, home layout, start page"),
    ("designs", "DSN", "Designs and look"),
    ("media", "MED", "Media, audio, devices"),
    ("notifications", "NTF", "Notifications and status indicators"),
    ("tools-a", "TLA", "Tools A: timer, calculator, clipboard, reminders, shelf, notes"),
    ("tools-b", "TLB", "Tools B: weather, screenshots, dictation, 2FA codes, Focumon"),
    ("ai-usage", "AI", "AI usage"),
    ("settings", "SET", "Settings and data on disk"),
    ("hub", "HUB", "Hub window, settings pages, achievements"),
    ("crypto", "CRY", "Cryptography, identity, invites"),
    ("friends", "FRD", "Friends, presence, own devices"),
    ("chat", "CHT", "Chat, groups, reactions, GIFs"),
    ("beam", "BEA", "Beam: files, nearby, phone"),
    ("calls", "CAL", "Screen streaming and calls"),
    ("account", "ACC", "Account and sync"),
    ("updates", "UPD", "Updates, release, autostart, footprint"),
    ("platform-windows", "WIN", "Windows backend"),
    ("platform-linux", "LNX", "Linux backend"),
    ("servers", "SRV", "Services the app depends on"),
]
FIELDS = ["Behaviour", "Edge cases", "Platform", "Acceptance", "Status", "Source"]
BLOCKS = {"DLT": 13, "P2C": 28, "P2S": 19, "P2T": 4, "P2X": 1, "P2F": 10}
OLD_PATH = re.compile(r"Holm\.(App|Core|Platform[.\w]*|Tests)/|\w+\.cs:\d")


def read(*parts):
    p = os.path.join(ROOT, *parts)
    return io.open(p, encoding="utf-8").read() if os.path.exists(p) else None


def features(text, prefix):
    """{id: (title, body)} for every '### PREFIX-NNN title' heading."""
    out = {}
    parts = re.split(r"^### (%s-\d{3})\b[ \t]*(.*)$" % prefix, text, flags=re.M)
    for i in range(1, len(parts), 3):
        body = re.split(r"^##? ", parts[i + 2], flags=re.M)[0]
        out[parts[i]] = (parts[i + 1].strip(), body)
    return out


def section(text, name):
    m = re.search(r"^## %s\s*$(.*?)(?=^## |\Z)" % re.escape(name), text, flags=re.M | re.S)
    return m.group(1) if m else None


def main():
    hard, soft, index, alltext = [], [], [], ""
    merged = read("open-decisions.md") or ""  # the owner sees only this list: a row missing there is never decided
    asked, known = set(re.findall(r"\b[A-Z]{2,3}-\d{3}\b", merged)), set()
    for stem, prefix, title in AREAS:
        chapter = read("features", stem + ".md")
        if chapter is None:
            hard.append("%s: chapter missing" % stem)
            continue
        alltext += chapter
        feats = features(chapter, prefix)
        analysis = read("analysis", stem + ".md") or ""
        for fid in sorted(set(re.findall(r"^### (%s-\d{3})\b" % prefix, analysis, flags=re.M)) - set(feats)):
            hard.append("%s: %s is in the analysis but not in the chapter" % (stem, fid))
        decisions = section(chapter, "Owner decisions")
        for name in ("Cross-area behaviour", "Owner decisions", "Not carried over"):
            if section(chapter, name) is None:
                hard.append("%s: section '%s' missing" % (stem, name))
        decided = set(re.findall(r"^\| *(%s-\d{3})" % prefix, decisions or "", flags=re.M))
        known |= set(feats)
        for fid in sorted(decided - asked):
            hard.append("%s: %s has an Owner decisions row but is not in docs/open-decisions.md" % (stem, fid))
        rows = []
        for fid, (name, body) in sorted(feats.items()):
            for f in FIELDS:
                if not re.search(r"^- \*\*%s:?\*\*" % f, body, flags=re.M):
                    hard.append("%s: %s has no '%s'" % (stem, fid, f))
            m = re.search(r"^- \*\*Status:?\*\*:?\s*`?(keep, fix|keep|restore\?|unnecessary\?|decide)", body, flags=re.M)
            status = m.group(1).strip() if m else "?"
            if status != "keep" and fid not in decided:
                hard.append("%s: %s is '%s' but has no Owner decisions row" % (stem, fid, status))
            if status == "keep" and fid in decided:
                soft.append("%s: %s is 'keep' but appears under Owner decisions" % (stem, fid))
            for f in ("Behaviour", "Acceptance"):
                m2 = re.search(r"^- \*\*%s:?\*\*(.*?)(?=^- \*\*|\Z)" % f, body, flags=re.M | re.S)
                if m2 and OLD_PATH.search(m2.group(1)):
                    soft.append("%s: %s names old source files in %s" % (stem, fid, f))
            rows.append("| %s | %s | %s |" % (fid, name, status))
        index.append((stem, prefix, title, rows))

    for fid in sorted(asked - known):
        hard.append("docs/open-decisions.md names %s, which is no feature" % fid)

    for pre, n in BLOCKS.items():
        for i in range(1, n + 1):
            bid = "%s-%03d" % (pre, i)
            if bid not in alltext:
                hard.append("second pass / delta block %s is named in no chapter" % bid)
    tests = re.sub(r"(?m)^- `→.*$", "", read("analysis", "second-pass-tests.md") or "")  # without its legend
    for fid in sorted(set(re.findall(r"(?:PARTLY|CONTRADICTS)\s+`?([A-Z]{2,3}-\d{3})", tests))):
        stem = next((s for s, p, _ in AREAS if fid.startswith(p + "-")), None)
        chapter = read("features", stem + ".md") if stem else None
        if chapter is None:
            continue
        body = features(chapter, fid.split("-")[0]).get(fid, ("", ""))[1]
        if not re.search(r"P2X|second-pass-tests", body):
            soft.append("%s: tests pass has PARTLY/CONTRADICTS for it, Source does not name P2X" % fid)

    print("HARD (%d)" % len(hard)); [print("  " + x) for x in hard]
    print("SOFT (%d)" % len(soft)); [print("  " + x) for x in soft]
    total = sum(len(r) for _, _, _, r in index)
    print("features: %d in %d chapters" % (total, len(index)))

    if "--index" in sys.argv:
        out = ["# Holm feature catalogue", "",
               "Everything the Rust Holm must do: %d features in %d areas. The full text of each feature"
               % (total, len(index)),
               "(behaviour, edge cases, platform, acceptance criteria, source) is in the area chapter.",
               "Rules and format: `docs/features/README.md`. Decisions for the owner: `docs/open-decisions.md`.",
               "This file is generated by `tools/check_features.py --index`; do not edit it by hand.", "",
               "Status: `keep` = as in old Holm; `keep, fix` = an old defect is corrected; `restore?` = promised",
               "or formerly present, missing in 2.10.1; `unnecessary?` = candidate to drop; `decide` = owner",
               "decision. Nothing is dropped without the owner's yes.", ""]
        for stem, prefix, title, rows in index:
            out += ["## %s (%s): %d features" % (title, prefix, len(rows)), "",
                    "Chapter: [features/%s.md](features/%s.md)" % (stem, stem), "",
                    "| ID | Feature | Status |", "| --- | --- | --- |"] + rows + [""]
        io.open(os.path.join(ROOT, "features.md"), "w", encoding="utf-8", newline="\n").write("\n".join(out))
        print("wrote docs/features.md")
    sys.exit(1 if hard else 0)


if __name__ == "__main__":
    main()
