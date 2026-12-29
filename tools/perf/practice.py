"""Practice for the computer's drivers on a track: every car drives pieces of the lap over and over
with the game's own physics, without a picture and far faster than a race, and keeps what is faster
(crates/sr-runtime/src/drivers/practice.rs). The result is the file the game reads its opponents' laps from.

  python tools/perf/practice.py learn <ScreamerRally.exe> <data folder> <work folder> <laps file>
         [--track japan] [--seconds 180] [--drivers 14] [--teams 2] [--cars 0,1,2,3,4,5,6] [--set-ups 0,1] [--from CAR:SET-UP | --from plan]
  python tools/perf/practice.py check <ScreamerRally.exe> <data folder> <work folder> <laps file>

`learn`: --drivers programs run at a time, in --teams teams of one car each; a team practises for --seconds
and what it learned goes into the laps file if it is faster than what is there. Run it again to go on
from there; also after the road was changed (only the changed part has to be learned anew: the laps
elsewhere still hold). --from: a car without a lap begins with
this one's, or as planned.
`check`: the lap times of every car in the file, each with a steady hand and three restless ones.
Lap times are as the game shows them (its physics runs 1.1 x as fast as its clock; the logs have the
physics' seconds). The data folder is only copied from: the track last raced in it has to be Rally
Japan. `--track`: another one (its laps file is tracks/<track>.laps; it holds nothing of the game's road)."""
import argparse, os, re, shutil, subprocess, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
# the arcade race's menus; in the list of tracks the last one raced is lit: from Rally Japan up or down
ROWS = ['china', 'canada', 'italy', 'arizona', 'sweden', 'wales', 'japan', 'stadium']
def keys(track):
    d = ROWS.index(track) - ROWS.index('japan'); way = 'DOWN' if d > 0 else 'UP'
    moves = ['%g:%s' % (13 + 0.75 * i, way) for i in range(abs(d))]; at = 14 + abs(d)
    return ','.join(['4:ENTER', '7:ENTER', '10:ENTER'] + moves + ['%g:ENTER' % (at + 3 * i) for i in range(4)])
CARS = 7
FASTER = 1.1        # `[1469c4]` against `[1469c8]`: the race's physics against its clock

def read(path):
    laps, places = {}, []
    if not os.path.exists(path): return laps, places
    for line in open(path):
        w, *v = line.split()
        if w in ('place', 'way'): places.append(line.strip())
        elif w == 'car': now = laps.setdefault((int(v[0]), int(v[1])), {})
        elif w in ('style', 'aside', 'speed'): now[w] = v
    return laps, places

def write(path, laps, places):
    with open(path + '.new', 'w', newline='\n') as f:
        f.write('laps 1\n' + ''.join(p + '\n' for p in places))
        for (car, up), l in sorted(laps.items()):
            f.write('car %d %d\nstyle %s\naside %s\nspeed %s\n' % (car, up, ' '.join(l['style']), ' '.join(l['aside']), ' '.join(l['speed'])))
    os.replace(path + '.new', path)

def from_result(path):
    lines = open(path).read().split('\n'); lap = dict(style=lines[0].split()[2:], aside=[], speed=[])
    for l in lines[1:]:
        if l: a, v = l.split(); lap['aside'].append('%d' % round(float(a) * 100)); lap['speed'].append('%d' % round(float(v) * 100))
    return lap

class Team:
    """one car's practice: `size` programs at the lowest priority"""
    def __init__(self, a, car, up, size, seconds, start, seed=0):
        self.car, self.up, self.name = car, up, os.path.join(a.work, 'car%d_%d' % (car, up)); self.start = start
        others = [c for c in range(CARS) if c != car][:5]; self.ps = []
        for f in os.listdir(a.work):
            if f.startswith(os.path.basename(self.name) + '.'): os.remove(os.path.join(a.work, f))
        for i in range(size):
            d = '%s_%d' % (self.name, i); os.makedirs(os.path.join(d, 'tracks'), exist_ok=True); exe = os.path.join(d, 'ScreamerRally.exe'); shutil.copy(a.exe, exe)
            for f in ('rally_japan.srts', 'rally_japan.opus'): shutil.copy(os.path.join(HERE, '..', '..', 'tracks', f), os.path.join(d, 'tracks', f))
            if not os.path.isdir(os.path.join(d, 'data')): shutil.copytree(a.data, os.path.join(d, 'data'))
            out = '%s.%d.way' % (self.name, i)
            e = dict(SR_NO_SOUND='1', SR_NO_PAD='1', SR_DETAIL='0', SR_PRECISE='0', SR_RACE_LOG='', SR_TRACK_PORT=str(40000 + (os.getpid() * 97 + i * 13 + car * 401 + up * 199) % 9000), SR_PRACTICE=out, SR_PRACTICE_SECS=str(seconds),
                     SR_PRACTICE_CAR=str(up), SR_RACE_CARS=','.join(map(str, others[:up] + [car] + others[up:])), SR_PRACTICE_SEED=str(seed * 100 + i + 1), SR_PRACTICE_TEAM='%d/%d/%s.team' % (i, size, self.name), SR_PRACTICE_TERM=str(a.term))
            if up: e['SR_RACE_SET_UP'] = '1'          # (for the computer's cars only: it is the second one then)
            if start: e.update(SR_PRACTICE_IN=a.laps, SR_PRACTICE_FROM_CAR=str(start[0]), SR_PRACTICE_FROM_SET_UP=str(start[1]))
            self.ps.append(subprocess.Popen([sys.executable, os.path.join(HERE, 'race.py'), 'run', exe, os.path.join(d, 'data'), os.path.join(d, 'none.csv'), str(seconds + 90), keys(a.track)] + ['%s=%s' % x for x in e.items()],
                                            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, creationflags=0x40))          # (idle priority)

    def wait(self):
        for p in self.ps: p.wait()
        try: log = open(self.name + '.0.way.log').read()
        except OSError: return None
        begun = re.search(r'\nlaps \[(.*?)\]', log); rounds = re.findall(r'round \d+, .*?laps \[(.*?)\].*?(\d+) walls', log)
        times = lambda t: [round(float(x) / FASTER, 2) for x in t.split(',')]
        return times(begun[1]) if begun else None, times(rounds[-1][0]) if rounds else None, int(rounds[-1][1]) if rounds else None

def learn(a):
    todo = [(c, u) for u in a.set_ups for c in a.cars]; size = max(1, a.drivers // a.teams)
    while todo:
        now, todo = todo[:a.teams], todo[a.teams:]
        laps, _ = read(a.laps); teams = [Team(a, c, u, size, a.seconds, next((k for k in ((c, u), (c, 0), a.first) if k in laps), None), int(time.time()) % 1000) for c, u in now]
        for t in teams:
            r = t.wait()
            if not r or not r[1]: print('car %d, set-up %d: nothing learned (%s)' % (t.car, t.up, r), flush=True); continue
            before, after, walls = r; laps, places = read(a.laps); mapped, now = read(t.name + '.0.way.laps')
            if places != now: laps, places = mapped, now         # (the road was changed: all laps as they fit it now)
            new = (t.car, t.up) not in laps
            better = new or sum(after) < sum(before or [1e9])
            print('car %d, set-up %d: %s -> %s, %d walls%s' % (t.car, t.up, before and '%.2f' % (sum(before) / len(before)), '%.2f' % (sum(after) / len(after)), walls, '' if better else ' (not kept)'), flush=True)
            if better: laps[t.car, t.up] = from_result(t.name + '.team'); write(a.laps, laps, places)

def check(a):
    laps, _ = read(a.laps); todo = sorted(laps)
    while todo:
        now, todo = todo[:a.drivers], todo[a.drivers:]
        for t in [Team(a, c, u, 1, 1, (c, u)) for c, u in now]:
            r = t.wait(); print('car %d, set-up %d: laps %s' % (t.car, t.up, r and r[0]), flush=True)

if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter); p.add_argument('what', choices=['learn', 'check'])
    for n in ('exe', 'data', 'work', 'laps'): p.add_argument(n)
    ints = lambda s: [int(x) for x in s.split(',')]
    p.add_argument('--track', choices=ROWS, default='japan'); p.add_argument('--seconds', type=int, default=180); p.add_argument('--drivers', type=int, default=14); p.add_argument('--teams', type=int, default=2); p.add_argument('--term', type=int, default=25)
    p.add_argument('--cars', type=ints, default=list(range(CARS))); p.add_argument('--set-ups', type=ints, default=[0, 1]); p.add_argument('--from', dest='first', type=lambda s: s if s == 'plan' else tuple(int(x) for x in s.split(':')), default=(4, 0))
    a = p.parse_args(); a.work = os.path.abspath(a.work).replace('\\', '/'); a.exe, a.laps = os.path.abspath(a.exe), os.path.abspath(a.laps); os.makedirs(a.work, exist_ok=True)
    {'learn': learn, 'check': check}[a.what](a)
