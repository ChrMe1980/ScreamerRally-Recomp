"""How fast the game draws round a whole lap of a track, on the real graphics card, without a window
on the screen: the game runs on a hidden Windows desktop, drives itself (autopilot) and writes one
line per shown frame (SR_FRAME_LOG).

  python tools/perf/lap.py run  <ScreamerRally.exe> <data folder> <out.csv> <seconds> "<keys>" [K=V ...]
  python tools/perf/lap.py show <out.csv> [<other.csv> ...] [--limit 130] [--each 50]

The program and the data folder are used as they are: give it copies, never the player's own folder.
`show`: per lap and per stretch of road what a frame costs (processor, graphics card), and where a frame
took longer than 1/limit seconds."""
import sys, os, math

def run(exe, data, out, secs, keys, env):
    import ctypes as C, ctypes.wintypes as W, time
    e = dict(os.environ); e.update(env); e['SR_FRAME_LOG'] = os.path.abspath(out); e.setdefault('SR_TRACK_PORT', '47998')
    u = C.WinDLL('user32', use_last_error=True); k = C.WinDLL('kernel32', use_last_error=True)
    u.CreateDesktopW.restype = W.HANDLE; u.CreateDesktopW.argtypes = [W.LPCWSTR, C.c_void_p, C.c_void_p, W.DWORD, W.DWORD, C.c_void_p]
    name = 'sr_perf_%d' % os.getpid(); desk = u.CreateDesktopW(name, None, None, 0, 0x10000000, None); assert desk, C.get_last_error()
    class SI(C.Structure): _fields_ = [('cb', W.DWORD), ('r', W.LPWSTR), ('desktop', W.LPWSTR), ('title', W.LPWSTR), ('x', W.DWORD), ('y', W.DWORD), ('xs', W.DWORD), ('ys', W.DWORD), ('xc', W.DWORD), ('yc', W.DWORD), ('fill', W.DWORD), ('flags', W.DWORD), ('show', W.WORD), ('cb2', W.WORD), ('r2', C.c_void_p), ('i', W.HANDLE), ('o', W.HANDLE), ('er', W.HANDLE)]
    class PI(C.Structure): _fields_ = [('p', W.HANDLE), ('t', W.HANDLE), ('pid', W.DWORD), ('tid', W.DWORD)]
    class BL(C.Structure): _fields_ = [('a', C.c_int64), ('b', C.c_int64), ('flags', W.DWORD), ('c', C.c_size_t), ('d', C.c_size_t), ('n', W.DWORD), ('af', C.c_size_t), ('pc', W.DWORD), ('sc', W.DWORD)]
    class EL(C.Structure): _fields_ = [('b', BL), ('io', C.c_uint64 * 6), ('m', C.c_size_t * 4)]
    k.CreateJobObjectW.restype = W.HANDLE; job = k.CreateJobObjectW(None, None); el = EL(); el.b.flags = 0x2000         # it ends with this script
    k.SetInformationJobObject.argtypes = [W.HANDLE, C.c_int, C.c_void_p, W.DWORD]; assert k.SetInformationJobObject(job, 9, C.byref(el), C.sizeof(el))
    si = SI(); si.cb = C.sizeof(si); si.desktop = 'winsta0\\' + name; pi = PI()
    cmd = '"%s" --data "%s" --log debug --seconds %d --keys "%s"' % (exe, data, secs, keys)                             # (it then writes its own summary)
    block = C.create_unicode_buffer('\0'.join('%s=%s' % i for i in e.items()) + '\0\0')
    k.CreateProcessW.argtypes = [W.LPCWSTR, W.LPWSTR, C.c_void_p, C.c_void_p, W.BOOL, W.DWORD, C.c_void_p, W.LPCWSTR, C.c_void_p, C.c_void_p]
    assert k.CreateProcessW(exe, C.create_unicode_buffer(cmd), None, None, False, 0x400 | 0x4, block, os.path.dirname(exe), C.byref(si), C.byref(pi)), C.get_last_error()
    k.AssignProcessToJobObject.argtypes = [W.HANDLE, W.HANDLE]; assert k.AssignProcessToJobObject(job, pi.p)
    busy = lambda: [C.c_uint64(0) for _ in range(3)]
    s0, s1, own = busy(), busy(), (C.c_uint64 * 6)()                                                                    # (user, kernel, ...: of the job, the game starts itself again)
    k.QueryInformationJobObject.argtypes = [W.HANDLE, C.c_int, C.c_void_p, W.DWORD, C.c_void_p]
    k.GetSystemTimes(*map(C.byref, s0)); k.ResumeThread(pi.t); t = time.time(); r = k.WaitForSingleObject(pi.p, int(secs * 1000) + 15000); code = W.DWORD(); k.GetExitCodeProcess(pi.p, C.byref(code))
    print('ended by itself with %d after %.1f s' % (code.value, time.time() - t) if r == 0 else 'stopped after %.0f s' % (secs + 15))
    k.GetSystemTimes(*map(C.byref, s1)); ok = k.QueryInformationJobObject(job, 1, own, C.sizeof(own), None); assert ok, C.get_last_error()
    d = [b.value - a.value for a, b in zip(s0, s1)]
    used, mine = (d[1] + d[2] - d[0]) / 1e7 / (time.time() - t), (own[0] + own[1]) / 1e7 / (time.time() - t)      # (kernel time has the idle time in it)
    print('processor threads in use: the game %.1f, other programs %.1f of %d' % (mine, used - mine, os.cpu_count()))
    k.CloseHandle.argtypes = [W.HANDLE]; k.CloseHandle(job); u.CloseDesktop.argtypes = [W.HANDLE]; u.CloseDesktop(desk)

def load(path):
    p, g, d = [], {}, {}
    for l in open(path):
        v = l.rstrip('\n').split(',')
        if v[0] == 'p' and len(v) == 14: p.append([int(v[1]), float(v[2]), float(v[3]), int(v[4]), int(v[5]), (float(v[6]) / 300, float(v[7]) / 300, float(v[8]) / 300), int(v[9]), float(v[10]), float(v[11]), int(v[12]), int(v[13])])
        elif v[0] == 'g' and len(v) == 3: g[int(v[1])] = float(v[2])
        elif v[0] == 'd' and len(v) == 4: d[int(v[1])] = (int(v[2]), int(v[3]))
    return p, g, d

def screen(part, d):
    """what the display showed meanwhile: its refreshes, those of them without a new picture, and the most of these in a row"""
    s = [d[x[0]] for x in part if x[0] in d]; pairs = [(b[0] - a[0], b[1] - a[1]) for a, b in zip(s, s[1:]) if b[0] > a[0]]
    pairs = [(f, max(r, f)) for f, r in pairs if r < 1000]
    return sum(r for f, r in pairs), sum(r - f for f, r in pairs), max((r - f for f, r in pairs), default=0)

def q(v, x):
    v = sorted(v); return v[min(len(v) - 1, int(len(v) * x))] if v else float('nan')

def laps(p):
    """the race's frames: from where the car starts moving to the last; (metres since then, frame) and where each lap ends"""
    path = [0.0]; moving = None
    for a, b in zip(p, p[1:]):
        d = math.dist(a[5], b[5]); path.append(path[-1] + (d if d < 8 else 0))
    # the start of the drive: the first place from which 100 m are driven within 12 s
    j = 0
    for i in range(len(p)):
        while j < len(p) - 1 and p[j][1] - p[i][1] < 12: j += 1
        if path[j] - path[i] > 100: moving = i; break
    if moving is None: return None
    # 60 m on, where the cars are on their way: a lap ends where the car is there again, driving the same way
    s = next((i for i in range(moving, len(p)) if path[i] - path[moving] > 60), moving); o = p[s][5]; ends = []; last = path[s]
    way = lambda i: next((tuple(b - a for a, b in zip(p[i][5], p[j][5])) for j in range(i, len(p)) if path[j] - path[i] > 3), (0, 0, 0))
    near = None; w = way(s); moving = s
    for i in range(moving, len(p)):
        if path[i] - last > 1500:
            d = math.dist(p[i][5], o); v = way(i) if d < 25 else w
            if sum(a * b for a, b in zip(v, w)) <= .7 * math.hypot(*v) * math.hypot(*w): d = 1e9
            if d < 25 and (near is None or d < near[0]): near = (d, i)
            elif near and (d > near[0] + 5): ends.append(near[1]); last = path[near[1]]; near = None
    return moving, path, ends

def show(files, limit, each):
    for f in files:
        p, g, d = load(f); r = laps(p)
        if not r: print(f, 'no drive found in', len(p), 'frames'); continue
        m, path, ends = r; a, b = m, (ends[0] if ends else len(p) - 1); part = p[a:b + 1]
        gap = [x[2] for x in part]; cpu = [x[7] + x[8] for x in part]; gpu = [g[x[0]] for x in part if x[0] in g]; T = part[-1][1] - part[0][1]
        print('\n%s: %s, %.0f m in %.1f s, %d frames = %.0f fps on average' % (os.path.basename(f), 'one lap' if ends else 'NO whole lap', path[b] - path[a], T, len(part), len(part) / T))
        one = lambda n, v: print('  %-22s half under %6.2f   95%% under %6.2f   99%% under %6.2f   longest %6.2f ms' % (n, q(v, .5), q(v, .95), q(v, .99), max(v)))
        one('between frames', gap); one('processor, drawing', cpu); one('graphics card', gpu); print('  draws %d / %d, triangles %d / %d (half under / 99%% under)' % (q([x[9] for x in part], .5), q([x[9] for x in part], .99), q([x[10] for x in part], .5), q([x[10] for x in part], .99)))
        late = [x for x in part if x[2] > 1000 / limit]; print('  frames later than 1/%d s: %d of %d (%.1f %%)' % (limit, len(late), len(part), 100 * len(late) / len(part)))
        if d: print('  the display: %d refreshes, %d without a new picture (%.1f %%), at most %d in a row' % ((lambda r, m, w: (r, m, 100 * m / max(r, 1), w))(*screen(part, d))))
        rows = {}
        for i in range(a, b + 1): rows.setdefault(int((path[i] - path[a]) / each), []).append(p[i])
        out = []
        for k, v in sorted(rows.items()):
            t = v[-1][1] - v[0][1]; gp = [g[x[0]] for x in v if x[0] in g]
            if t > 0 and len(v) > 5: out.append((k * each, (len(v) - 1) / t, q([x[2] for x in v], .99), q([x[7] + x[8] for x in v], .5), q(gp, .5) if gp else 0, q([x[10] for x in v], .5), v[len(v) // 2][5]))
        print('  slowest stretches (of %d m):' % each)
        for o in sorted(out, key=lambda o: o[1])[:8]: print('    %5d m  %4.0f fps  99%% of gaps under %5.1f ms  processor %.2f  card %.2f ms  %6d triangles  at x %.0f z %.0f' % (o[0], *o[1:6], -o[6][0], o[6][2]))
        print('  stretches under %d fps: %d of %d; slowest stretch %.0f fps' % (limit, sum(o[1] < limit for o in out), len(out), min(o[1] for o in out)))

if __name__ == '__main__':
    a = sys.argv[1:]
    if a[:1] == ['run'] and len(a) >= 6: run(a[1], a[2], a[3], float(a[4]), a[5], dict(x.split('=', 1) for x in a[6:]))
    elif a[:1] == ['show'] and len(a) > 1:
        o = {'--limit': 130, '--each': 50}; files = []; i = 1
        while i < len(a):
            if a[i] in o: o[a[i]] = float(a[i + 1]); i += 2
            else: files.append(a[i]); i += 1
        show(files, int(o['--limit']), int(o['--each']))
    else: print(__doc__)
