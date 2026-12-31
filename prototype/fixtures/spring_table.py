"""The spring table of prototype.md P2: motion.md M2 written a second time, outside Rust.
Run: python spring_table.py > spring-table.txt. Lines: <phase> <ms> width height radius ear scale."""
from math import cos, exp, pi, sin, sqrt

TOL = [(.25, 3.0), (.25, 3.0), (.15, 2.0), (.1, 1.5), (.0008, .015)]  # motion.md Limits
GROW = [(.34, .63), (.38, .60), (.36, .64), (.34, .68), (.36, .63)]  # motion.md M4 table
SHRINK = [(.30, .73), (.33, .75), (.30, .75), (.28, .85), (.30, .74)]


def step(y0, v0, resp, d, dt):
    w = 2 * pi / resp
    if d < 0.9999:
        k = sqrt(1 - d * d); wd = w * k; c = (v0 + d * w * y0) / wd; e = exp(-d * w * dt)
        return e * (y0 * cos(wd * dt) + c * sin(wd * dt)), e * ((c * wd - y0 * d * w) * cos(wd * dt) - (y0 * wd + c * d * w) * sin(wd * dt))
    if d <= 1.0001:
        c = v0 + w * y0; e = exp(-w * dt)
        return e * (y0 + c * dt), e * (c - w * (y0 + c * dt))
    s = sqrt(d * d - 1); r1 = -w * (d - s); r2 = -w * (d + s); a = (v0 - r2 * y0) / (r1 - r2); b = y0 - a
    return a * exp(r1 * dt) + b * exp(r2 * dt), a * r1 * exp(r1 * dt) + b * r2 * exp(r2 * dt)


def run(name, start, end, table):
    val, vel, rest = list(start), [0.0] * 5, [s == e for s, e in zip(start, end)]
    ms = 0
    while True:
        print(name, ms, *(f"{v:.6f}" for v in val))
        if all(rest):
            return
        ms += 16
        for i in range(5):
            if rest[i]:
                continue
            y, v = step(val[i] - end[i], vel[i], max(table[i][0], .05), min(max(table[i][1], 0), 1.5), .016)
            if abs(y) <= TOL[i][0] and abs(v) <= TOL[i][1]:
                val[i], vel[i], rest[i] = end[i], 0.0, True
            else:
                val[i], vel[i] = end[i] + y, v


CLOSED, OPEN = (150, 30, 15, 10, 1), (520, 300, 32, 10, 1)
run("p2-open", CLOSED, OPEN, GROW)
run("p2-close", OPEN, CLOSED, SHRINK)
run("all-open", (150, 30, 15, 10, .7), (520, 300, 32, 6, 1), GROW)
run("all-close", (520, 300, 32, 6, 1), (150, 30, 15, 10, .7), SHRINK)
