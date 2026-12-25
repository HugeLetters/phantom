#!/usr/bin/env python3
"""Makes `SPREAD` in src/foundation/star_field.rs: which brightness and which direction the star in
each cell of the lattice gets. Swaps cells of a 12 x 12 tile until no star has a neighbour of its own
brightness and neither value gathers anywhere. Prints the tile and how it compares with chance.

    python3 tools/star-spread.py
"""
import math
import random

N, LEVELS = 12, 4


def around(i, j):
    """The six cells touching (i, j), and the twelve past them. Every other row is half a step along."""
    a = 0 if j % 2 else -1
    near = [(i - 1, j), (i + 1, j)] + [(i + a + d, j + s) for s in (-1, 1) for d in (0, 1)]
    far = [(i - 2, j), (i + 2, j)] + [(i + a + d, j + s) for s in (-1, 1) for d in (-1, 2)]
    far += [(i + d, j + s) for s in (-2, 2) for d in (-1, 0, 1)]
    wrap = lambda cells: [(y % N) * N + x % N for x, y in cells]
    return wrap(near), wrap(far)


NEAR, FAR = zip(*[around(c % N, c // N) for c in range(N * N)])


def brightness_cost(v):
    cost = 0.0
    for c in range(N * N):
        cost += sum(40 for n in NEAR[c] if v[n] == v[c]) + sum(1.5 for n in FAR[c] if v[n] == v[c])
        cost += 0.4 * (v[c] + sum(v[n] for n in NEAR[c]) - 7 * (LEVELS - 1) / 2) ** 2
    return cost


def direction_cost(d):
    cost = 0.0
    for c in range(N * N):
        s = d[c] * 2 - 1
        same = [d[n] == d[c] for n in NEAR[c]]
        cost += sum(same) + 0.5 * (s + sum(d[n] * 2 - 1 for n in NEAR[c])) ** 2
        # Three in a row, along each of the lattice's lines.
        cost += 1.5 * sum(same[a] and same[b] for a, b in ((0, 1), (2, 5), (3, 4)))
    return cost


def settle(v, cost, may_swap, rng, steps=160000):
    now = cost(v)
    for k in range(steps):
        heat = 40.0 * (0.0005 ** (k / steps))
        a, b = rng.randrange(N * N), rng.randrange(N * N)
        if v[a] == v[b] or not may_swap(a, b):
            continue
        v[a], v[b] = v[b], v[a]
        new = cost(v)
        if new <= now or rng.random() < math.exp((now - new) / heat):
            now = new
        else:
            v[a], v[b] = v[b], v[a]
    return v


def share(v):
    return sum(v[n] == v[c] for c in range(N * N) for n in NEAR[c]) / (6 * N * N)


rng = random.Random(1012)
light = [k % LEVELS for k in range(N * N)]
rng.shuffle(light)
print(f"neighbours of the same brightness: {share(light):.0%} by chance", end="")
light = settle(light, brightness_cost, lambda a, b: True, rng)
print(f", {share(light):.0%} here")
# As many out as in at each brightness.
seen = [0] * LEVELS
way = []
for l in light:
    way.append(seen[l] % 2)
    seen[l] += 1
way = settle(way, direction_cost, lambda a, b: light[a] == light[b], rng)
print(f"neighbours of the same direction: 50% by chance, {share(way):.0%} here")
print("same direction as all six neighbours:", sum(all(way[n] == way[c] for n in NEAR[c]) for c in range(N * N)))
for j in range(N):
    print('    "' + "".join(str(light[j * N + i] * 2 + way[j * N + i]) for i in range(N)) + '",')