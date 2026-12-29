"""How the computer's cars drive on a track: whole races without a picture (no graphics card, nothing on
the screen, faster than real time), and what went wrong in them.

  python tools/perf/race.py run  <ScreamerRally.exe> <data folder> <out.csv> <race seconds> "<keys>" [K=V ...]
  python tools/perf/race.py show <out.csv> [<other.csv> ...] 

The race is recorded by SR_RACE_LOG (crates/sr-runtime/src/racelog.rs) in virtual time, so that the same
program and track give the same race. The program and the data folder are used as they are: give copies.
`show`, per car: laps, contacts with a wall and with other cars, how hard, how long it scraped along or
stood still, how far from the line it drove; then where on the way it touched the walls."""
import sys, os, math
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

UNIT = 300.0        # units per metre

def run(exe, data, out, secs, keys, env):
    import lap
    e = dict(SR_DETERMINISTIC='1', SR_NO_PICTURE='1', SR_AUTOPILOT='1', SR_NATIVE='0', SR_INTERP='0', SR_RACE_LOG=os.path.abspath(out)); e.update(env)
    e = {k: v for k, v in e.items() if v != ''}     # K= leaves it out: SR_AUTOPILOT= has the player's car stand at the start
    lap.run(exe, data, out + '.frames', secs, keys, e); os.remove(out + '.frames')

def load(path):
    import numpy as np
    f = open(path); names = f.readline().strip().split(','); hexed = names.index('mode')
    a = np.genfromtxt((l for l in f if l.count(',') == len(names) - 1), delimiter=',', converters={hexed: lambda s: float(int(s, 16))}, dtype=float, invalid_raise=False, encoding='utf-8')
    return {n: a[:, i] for i, n in enumerate(names)}

def races(d):
    """the steps of the last race in the file (the clock starts again with each)"""
    import numpy as np
    t = d['time']; s = np.flatnonzero(np.diff(t) < -1); a = s[-1] + 1 if len(s) else 0
    return {k: v[a:] for k, v in d.items()}

def car(d, n):
    """one car's race: {what: number}, and the events [(kind, metres along the line, strength, seconds)]"""
    import numpy as np
    k = d['car'] == n; c = {x: v[k] for x, v in d.items()}; t, dt = c['time'], c['step']; go = t > 3
    P = np.stack([c['x'], c['z']], 1); way = c['way'] / UNIT; v = np.hypot(c['vx'], c['vz']) / UNIT
    ev = []
    wall = c['wall'] != 0; new = np.flatnonzero(wall[1:] & ~wall[:-1]) + 1
    V = np.stack([c['vx'], c['vz']], 1) / UNIT; jump = np.r_[0, np.hypot(*np.diff(V, axis=0).T)]
    last = -9
    for i in new:
        j = i
        while j < len(t) - 1 and wall[j:j + 8].any(): j += 1
        if t[i] < 3: continue
        hard = float(jump[max(i - 1, 0):j + 1].max())
        if t[i] - last < 1.0 and ev: ev[-1] = ('wall', ev[-1][1], max(ev[-1][2], hard), ev[-1][3] + float(wall[i:j].sum() * .033))
        else: ev.append(('wall', float(way[i]), hard, float(wall[i:j].sum() * .033)))
        last = t[j]
    touch = (c['flags'].astype(int) & 8) != 0; new = np.flatnonzero(touch[1:] & ~touch[:-1]) + 1; last = -9
    for i in new:
        if t[i] > 3 and t[i] - last > 1: ev.append(('car', float(way[i]), float(jump[max(i - 1, 0):i + 2].max()), 0.0))
        last = t[i]
    slow = (v < 5) & (t > 8); k = 0
    while k < len(t):
        if slow[k]:
            j = k
            while j < len(t) and slow[j]: j += 1
            if t[min(j, len(t) - 1)] - t[k] > 1: ev.append(('still', float(way[k]), 0.0, float(t[min(j, len(t) - 1)] - t[k])))
            k = j
        k += 1
    dist = float(way[-1] - way[np.argmax(go)]); secs = float(t[-1] - 3); off = np.abs(c['off'][go]) / UNIT
    return dict(km=dist / 1000, speed=dist / secs, wall=sum(e[0] == 'wall' for e in ev), hard=sum(e[0] == 'wall' and e[2] > 6 for e in ev), scrape=sum(e[3] for e in ev if e[0] == 'wall'), cars=sum(e[0] == 'car' for e in ev),
                still=sum(e[3] for e in ev if e[0] == 'still'), off=float(np.percentile(off, 95))), ev

def lap_length(d):
    """the lap in metres: the way behind the first car that begins its second lap"""
    import numpy as np
    i = np.flatnonzero(d['laps'] == 1); return float(d['way'][i[0]] / UNIT) if len(i) else 1e9

def show(files):
    for f in files:
        d = races(load(f)); print('\n%s: mode %x, difficulty %d, %.0f s' % (os.path.basename(f), int(d['mode'][-1]), d['difficulty'][-1], d['time'][-1])); tot = {}; allev = []; lap = lap_length(d)
        print('  car   km   m/s  walls  hard  scraping  cars  standing  off line (95%)')
        for n in sorted(set(d['car'])):
            r, ev = car(d, n); allev += [(e, int(n)) for e in ev]
            print('  %3d %5.1f %5.1f %6d %5d %7.1f s %5d %7.1f s %7.1f m' % (n, r['km'], r['speed'], r['wall'], r['hard'], r['scrape'], r['cars'], r['still'], r['off']))
            for k, v in r.items():
                if v is not None: tot[k] = tot.get(k, 0) + v
        print('  per km: %.2f wall contacts, %.2f hard, %.2f s scraping, %.2f car contacts' % tuple(tot[k] / max(tot['km'], .1) for k in ('wall', 'hard', 'scrape', 'cars')))
        where = {}
        for (kind, at, _, _), n in allev:
            if kind == 'wall': where.setdefault(int(at % lap // 50) * 50, []).append(n)
        print('  walls by metre of the lap: ' + (', '.join('%d (%s)' % (m, ' '.join('car %d' % n for n in who)) for m, who in sorted(where.items())) or 'none'))

if __name__ == '__main__':
    a = sys.argv[1:]
    if a[:1] == ['run'] and len(a) >= 6: run(a[1], a[2], a[3], float(a[4]), a[5], dict(x.split('=', 1) for x in a[6:]))
    elif a[:1] == ['show'] and len(a) > 1: show(a[1:])
    else: print(__doc__)
