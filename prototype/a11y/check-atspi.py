"""Step 5 on Linux (prototype.md D): the screen reader tree of P7 or P4 as AT-SPI shows it.
Usage: check-atspi.py [p7|p4]. Expects a running `shell --piece p7 ...` (passes when all 200 bubbles are there) or
`shell --piece p4 --pose hold` (passes when the field `Test` is there with the value the run typed).
Run with the system python3 (python3-gi, gir1.2-atspi-2.0)."""
import sys
import time

PIECE = sys.argv[1] if len(sys.argv) > 1 else "p7"
WANT = "Grüße, 日本語, مرحبا بالعالم"

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi  # noqa: E402


def walk(node, out):
    out.append(node)
    for i in range(node.get_child_count()):
        child = node.get_child_at_index(i)
        if child is not None:
            walk(child, out)


def find_window():
    desktop = Atspi.get_desktop(0)
    for a in range(desktop.get_child_count()):
        app = desktop.get_child_at_index(a)
        for w in range(app.get_child_count() if app else 0):
            win = app.get_child_at_index(w)
            if win is not None and win.get_name() == "Holm prototype " + PIECE.upper():
                return win
    return None


win = None
for _ in range(20):
    win = find_window()
    if win:
        break
    time.sleep(0.5)
if not win:
    print("screen reader (AT-SPI): FAILED, no window")
    sys.exit(1)
nodes = []
walk(win, nodes)
roles = {}
for n in nodes:
    roles[n.get_role_name()] = roles.get(n.get_role_name(), 0) + 1
field = [n for n in nodes if n.get_role() in (Atspi.Role.ENTRY, Atspi.Role.TEXT) and n.get_name() == "Test"]
items = sum(1 for n in nodes if n.get_role() == Atspi.Role.LIST_ITEM)
value = ""
if field:
    try:
        value = Atspi.Text.get_text(field[0], 0, -1)
    except Exception as e:  # noqa: BLE001 - written down, the check then fails
        value = "(no text: %s)" % e
print("screen reader (AT-SPI): %d nodes; field Test: %s value %r; list items: %d" % (len(nodes), bool(field), value, items))
for r, c in sorted(roles.items()):
    print("  %s: %d" % (r, c))
ok = (bool(field) and value == WANT) if PIECE == "p4" else items == 200
print("screen reader (AT-SPI): " + ("passed" if ok else "FAILED"))
sys.exit(0 if ok else 1)
