"""Write the model json back from the (edited) Blender file, for `pack.py`.

    blender -b cars/impreza/impreza_low.blend -P cars/impreza/export_blend.py -- <model.json>

Objects are read by name (`build_blend.py`); faces may have 3 or 4 corners, materials are
the texture names.
"""
import json
import sys

import bpy

out = sys.argv[sys.argv.index('--') + 1]
BLACK = 0x18C3
levels = [{}, {}, {}]
for ob in sorted(bpy.data.objects, key=lambda o: (o.get('slot', 99), o.name)):
    words = ob.name.split()
    if ob.type != 'MESH' or len(words) < 2 or words[0] not in ('L0', 'L1', 'L2'):
        print('left out:', ob.name)
        continue
    me = ob.data
    uv = me.uv_layers[0].data
    rot = ob.matrix_world.to_3x3()
    part = levels[int(words[0][1])].setdefault(words[1], {'name': words[1], 'place': list(ob.matrix_world.translation), 'polys': []})
    polys = []
    for p in me.polygons:
        if len(p.vertices) > 4:
            raise SystemExit('%s has a face of %d corners (4 at most)' % (ob.name, len(p.vertices)))
        tex = me.materials[p.material_index].name
        polys.append({
            'tex': tex,
            'pts': [list(rot @ me.vertices[v].co) for v in p.vertices],
            'uv': [[256 * uv[i].uv[0], 256 * (1 - uv[i].uv[1])] for i in p.loop_indices],
            'colour': BLACK if tex == 'flat' else 0,
        })
    # the mirrors go under the glass: first in the part
    part['polys'] = polys + part['polys'] if words[-1] == 'mirror' else part['polys'] + polys
json.dump({'levels': [list(l.values()) for l in levels]}, open(out, 'w'), indent=0)
print('written', out, [sum(len(p['polys']) for p in l.values()) for l in levels])
