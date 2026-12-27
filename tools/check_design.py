"""Checks docs/design/ (text only). Usage: python tools/check_design.py [--list]

Always: every feature of docs/features.md has exactly one owner in docs/design/README.md.
For documents that exist: headings, every owned feature named, no placeholders, no old source paths.
--list prints the documents that are not written yet. Exit code 1 if a hard check fails.
"""
import glob, io, os, re, sys

DOCS = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "docs")
HEADINGS = ["Purpose", "Features", "State", "Inputs and outputs", "Steps", "When something goes wrong",
            "Limits", "Windows and Linux", "Tests", "Not in this document"]
BAD = [(r"\b(TBD|TODO|FIXME|XXX)\b", "placeholder"), (r"\b\w+\.cs\b|Holm\.(App|Core|Platform|Tests)\b", "old source file"),
       (r"docs/analysis|\bshould\b|\betc\.|as appropriate", "word the rules forbid")]
read = lambda *p: io.open(os.path.join(DOCS, *p), encoding="utf-8").read()


def expand(cell):
    """'OVL-003..006, HUB-012' -> ['OVL-003', …, 'OVL-006', 'HUB-012']"""
    out = []
    for prefix, a, b in re.findall(r"\b([A-Z]{2,3})-(\d{3})(?:\.\.(\d{3}))?", cell):
        out += [f"{prefix}-{n:03d}" for n in range(int(a), int(b or a) + 1)]
    return out


def main():
    assert expand("OVL-003..005, AI-001") == ["OVL-003", "OVL-004", "OVL-005", "AI-001"]
    known = set(re.findall(r"^\| ([A-Z]{2,3}-\d{3}) \|", read("features.md"), re.M))
    hard, owner, docs = [], {}, {}
    for line in read("design", "README.md").split("\n"):
        m = re.match(r"\| `([\w-]+\.md)` \|", line)
        if not m:
            continue
        cells = [c.strip() for c in line.split("|")[1:-1]]
        docs[m[1]] = [] if m[1].startswith("formats-") else expand(cells[3])
        for i in docs[m[1]]:
            if i in owner:
                hard.append(f"{i}: owned by {owner[i]} and {m[1]}")
            owner[i] = m[1]
    hard += [f"{i}: no owner" for i in sorted(known - set(owner))]
    hard += [f"{i}: owned by {owner[i]}, but not a feature" for i in sorted(set(owner) - known)]
    written = {os.path.basename(p) for p in glob.glob(os.path.join(DOCS, "design", "*.md"))} - {"README.md"}
    hard += [f"{d}: not listed in docs/design/README.md" for d in sorted(written - set(docs))]
    for d in sorted(written & set(docs)):
        text = read("design", d)
        if not d.startswith("formats-"):
            have = re.findall(r"^## (.*?)\s*$", text, re.M)
            if have != HEADINGS:
                hard.append(f"{d}: headings differ from the rules: {have}")
            hard += [f"{d}: does not name {i}" for i in docs[d] if i not in expand(text)]
        for n, line in enumerate(text.split("\n"), 1):
            hard += [f"{d}:{n}: {why}: {m[0]}" for rx, why in BAD for m in [re.search(rx, line)] if m]
    print(f"HARD ({len(hard)})", *("  " + h for h in hard), sep="\n")
    print(f"{len(owner)} of {len(known)} features owned; {len(written)} of {len(docs)} documents written")
    if "--list" in sys.argv:
        print(*sorted(set(docs) - written), sep="\n")
    return bool(hard)


if __name__ == "__main__":
    sys.exit(main())
