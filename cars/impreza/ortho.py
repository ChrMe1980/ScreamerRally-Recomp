"""Straight-on pictures of the high-polygon Impreza, the raw material of the game textures, and
height maps of its surface, on which the low-polygon car's corners lie.

    blender -b "<Subaru>/SubaruImprezaWRC.blend" -P cars/impreza/ortho.py -- <out folder> [view ...] [--maps]

Orthographic, processor only, under a soft even sky (brighter from above, as the 1997 cars'
painted shading), the paint without its clear coat: what the coat mirrors has no place in a
painted texture. The source file is only read. Axes everywhere: metres, x to the rear, y to
the car's right, z up (the source has x forward, y left). Each view's window is in `views.json`.
`--maps` writes `maps.npz`: how far the surface reaches at every point of a 1 cm grid.
"""
import json
import os
import sys

import bpy
import numpy as np
from mathutils import Matrix, Vector
from mathutils.bvhtree import BVHTree

args = [a for a in sys.argv[sys.argv.index('--') + 1:]]
MAPS = '--maps' in args
args = [a for a in args if a != '--maps']
OUT = os.path.abspath(args[0])
WANT = args[1:]
os.makedirs(OUT, exist_ok=True)

scene = bpy.data.scenes[0]
TOP = {}                        # object name -> its collection below the scene
for c in scene.collection.children:
    for o in c.all_objects:
        TOP[o.name] = c.name
SHELL = ('body_panels', 'bonnet_panels', 'frontbumper_panels', 'rearbumper_panels', 'tail_panels', 'body', 'vents_closed',
         'bonnet', 'frontbumper', 'frontlamps', 'rearbumper', 'tail')


def is_wing(n):
    return n.startswith('wing_nomirror')


def is_mirror(n):
    return n.startswith('frontlamps_mirror') or n.startswith('body_mirror')


def is_small(n):                # what stands off the body: aerial, wipers, washer jets, tow loops, flaps
    return n.startswith(('ant_', 'w1_', 'w2_', 'jet', 'rb_tow_loop', 'rb_mudflap', 'rb_flap', 'rb_arch_filler')) or 'mudflap' in n


def is_guard(n):
    return n.startswith('frontbumper_guard')


def body(n):
    return TOP.get(n) in SHELL and not is_wing(n) and not is_mirror(n) and not is_small(n)


# name: (looking along, picture's right, picture's up, window along right, window along up,
#        pixels per metre, which objects)
VIEWS = {
    'left': ((0, 1, 0), (1, 0, 0), (0, 0, 1), (-2.24, 2.24), (0.10, 1.46), 330, body),
    'right': ((0, -1, 0), (-1, 0, 0), (0, 0, 1), (-2.24, 2.24), (0.10, 1.46), 330, body),
    'top': ((0, 0, -1), (0, 1, 0), (-1, 0, 0), (-0.95, 0.95), (-2.24, 2.24), 330, body),
    'front': ((1, 0, 0), (0, -1, 0), (0, 0, 1), (-0.95, 0.95), (0.10, 1.46), 520, body),
    'front_bare': ((1, 0, 0), (0, -1, 0), (0, 0, 1), (-0.95, 0.95), (0.10, 1.46), 520, lambda n: body(n) and not is_guard(n)),
    'rear': ((-1, 0, 0), (0, 1, 0), (0, 0, 1), (-0.95, 0.95), (0.10, 1.46), 520, body),
    'under': ((0, 0, 1), (0, 1, 0), (1, 0, 0), (-0.95, 0.95), (-2.24, 2.24), 160, body),
    'wheel': ((0, 1, 0), (1, 0, 0), (0, 0, 1), (0.92, 1.60), (-0.03, 0.65), 800, lambda n: TOP.get(n) == 'stage_wheels' and n.startswith('RL_') and 'coilover' not in n),
    'tyre': ((-1, 0, 0), (0, 1, 0), (0, 0, 1), (-0.95, -0.60), (-0.03, 0.65), 800, lambda n: TOP.get(n) == 'stage_wheels' and n.startswith('RL_') and 'coilover' not in n),
    'wing_left': ((0, 1, 0), (1, 0, 0), (0, 0, 1), (1.60, 2.12), (0.92, 1.26), 520, is_wing),
    'wing_right': ((0, -1, 0), (-1, 0, 0), (0, 0, 1), (-2.12, -1.60), (0.92, 1.26), 520, is_wing),
    'wing_top': ((0, 0, -1), (0, 1, 0), (-1, 0, 0), (-0.72, 0.72), (-2.12, -1.60), 520, is_wing),
    'wing_rear': ((-1, 0, 0), (0, 1, 0), (0, 0, 1), (-0.72, 0.72), (0.92, 1.26), 520, is_wing),
}


def show(pick):
    for o in bpy.data.objects:
        if o.type not in ('LIGHT', 'CAMERA'):
            o.hide_render = not pick(o.name)
        if o.type == 'LIGHT':
            o.hide_render = True


def dull_paint():
    """The paint and its stickers without the mirror of the clear coat."""
    for m in bpy.data.materials:
        if not m.name.startswith('livery_paint') or not m.use_nodes:
            continue
        nt = m.node_tree
        b = next((n for n in nt.nodes if n.type == 'BSDF_PRINCIPLED'), None)
        out = next((n for n in nt.nodes if n.type == 'OUTPUT_MATERIAL'), None)
        if not b or not out:
            print('left as it is:', m.name)
            continue
        for k, v in (('Metallic', 0.0), ('Roughness', .42), ('Specular IOR Level', .35), ('Coat Weight', 0.0)):
            s = b.inputs[k]
            for l in list(s.links):
                nt.links.remove(l)
            s.default_value = v
        for l in list(b.inputs['Normal'].links):
            nt.links.remove(l)
        nt.links.new(b.outputs[0], out.inputs[0])


def maps():
    """Distances along the axes: arrays on 1 cm grids, NaN where there is nothing."""
    dg = bpy.context.evaluated_depsgraph_get()

    def tree(pick):
        V, T, n = [], [], 0
        for o in bpy.data.objects:
            if o.type != 'MESH' or not pick(o.name):
                continue
            e = o.evaluated_get(dg)
            me = e.to_mesh()
            me.calc_loop_triangles()
            v = np.empty(len(me.vertices) * 3, np.float32)
            me.vertices.foreach_get('co', v)
            t = np.empty(len(me.loop_triangles) * 3, np.int32)
            me.loop_triangles.foreach_get('vertices', t)
            M = np.array(o.matrix_world)
            v = v.reshape(-1, 3) @ M[:3, :3].T + M[:3, 3]
            V.append(v * (-1, -1, 1))
            T.append(t.reshape(-1, 3) + n)
            n += len(v)
            e.to_mesh_clear()
        V, T = np.concatenate(V), np.concatenate(T)
        print('tree', len(V), len(T), V.min(0), V.max(0), flush=True)
        return BVHTree.FromPolygons(V.tolist(), T.tolist(), all_triangles=True)

    xs, ys, zs = np.arange(-2.24, 2.2401, .01), np.arange(-.95, .9501, .01), np.arange(.0, 1.4601, .01)
    out = {'x': xs, 'y': ys, 'z': zs}
    # the bare shell: neither the guard before the nose nor what lies under the skin counts as such
    for name, pick in (('body', lambda n: body(n) and not is_guard(n)), ('guard', is_guard), ('wing', is_wing)):
        t = tree(pick)

        def cast(o, d):
            p, *_ = t.ray_cast(Vector(o), Vector(d))
            return p
        side = np.full((len(zs), len(xs)), np.nan, np.float32)
        top = np.full((len(ys), len(xs)), np.nan, np.float32)
        front = np.full((len(zs), len(ys)), np.nan, np.float32)
        rear = np.full((len(zs), len(ys)), np.nan, np.float32)
        low = np.full((len(ys), len(xs)), np.nan, np.float32)
        for i, z in enumerate(zs):
            for j, x in enumerate(xs):
                p = cast((x, -3, z), (0, 1, 0))
                if p:
                    side[i, j] = -p.y
            for j, y in enumerate(ys):
                p = cast((-5, y, z), (1, 0, 0))
                if p:
                    front[i, j] = p.x
                p = cast((5, y, z), (-1, 0, 0))
                if p:
                    rear[i, j] = p.x
        for i, y in enumerate(ys):
            for j, x in enumerate(xs):
                p = cast((x, y, 3), (0, 0, -1))
                if p:
                    top[i, j] = p.z
                p = cast((x, y, -1), (0, 0, 1))
                if p:
                    low[i, j] = p.z
        out.update({name + '_' + k: v for k, v in dict(side=side, top=top, front=front, rear=rear, low=low).items()})
    np.savez_compressed(os.path.join(OUT, 'maps.npz'), **out)
    print('maps written', flush=True)


if MAPS:
    maps()
    if not WANT:
        sys.exit()

dull_paint()
scene.render.engine = 'CYCLES'
cy = scene.cycles
cy.device = 'CPU'
cy.samples = 32
cy.use_adaptive_sampling = True
cy.adaptive_threshold = 0.02
cy.use_denoising = True
cy.denoiser = 'OPENIMAGEDENOISE'
cy.max_bounces = 6
scene.render.threads_mode = 'FIXED'
scene.render.threads = max(2, (os.cpu_count() or 8) // int(os.environ.get('SHARE', 2)))
scene.render.film_transparent = True
scene.render.use_border = False
scene.render.use_motion_blur = False
scene.render.image_settings.file_format = 'PNG'
scene.render.image_settings.color_mode = 'RGBA'
scene.render.image_settings.color_depth = '8'
scene.view_settings.view_transform = 'Standard'
scene.view_settings.look = 'None'
scene.view_settings.exposure = 0.0
scene.view_settings.gamma = 1.0
scene.view_settings.use_curve_mapping = False
scene.render.use_compositing = False
scene.render.use_sequencer = False

# the light: a sky whose brightness falls from the zenith to the ground
w = bpy.data.worlds.new('game light')
w.use_nodes = True
nt = w.node_tree
for n in list(nt.nodes):
    nt.nodes.remove(n)
tc = nt.nodes.new('ShaderNodeTexCoord')
sp = nt.nodes.new('ShaderNodeSeparateXYZ')
mr = nt.nodes.new('ShaderNodeMapRange')
mr.inputs[1].default_value = -1.0
mr.inputs[2].default_value = 1.0
ramp = nt.nodes.new('ShaderNodeValToRGB')
e = ramp.color_ramp.elements
e[0].position, e[0].color = 0.0, (0.16, 0.15, 0.14, 1)
e[1].position, e[1].color = 1.0, (1.75, 1.78, 1.85, 1)
for pos, col in ((0.47, (0.30, 0.28, 0.26, 1)), (0.52, (0.78, 0.80, 0.83, 1)), (0.75, (1.05, 1.07, 1.11, 1))):
    k = e.new(pos)
    k.color = col
bg = nt.nodes.new('ShaderNodeBackground')
out = nt.nodes.new('ShaderNodeOutputWorld')
nt.links.new(tc.outputs['Generated'], sp.inputs[0])
nt.links.new(sp.outputs[2], mr.inputs[0])
nt.links.new(mr.outputs[0], ramp.inputs[0])
nt.links.new(ramp.outputs[0], bg.inputs[0])
nt.links.new(bg.outputs[0], out.inputs[0])
scene.world = w

cam_data = bpy.data.cameras.new('ortho')
cam_data.type = 'ORTHO'
cam_data.clip_end = 50
cam = bpy.data.objects.new('ortho', cam_data)
scene.collection.objects.link(cam)
scene.camera = cam
TURN = Matrix(((-1, 0, 0), (0, -1, 0), (0, 0, 1)))      # our axes -> the source's

meta = {}
for name, (look, right, up, wr, wu, ppm, pick) in VIEWS.items():
    meta[name] = {'right': wr, 'up': wu, 'axes': [right, up]}
    if WANT and name not in WANT:
        continue
    show(pick)
    L, R, U = TURN @ Vector(look), TURN @ Vector(right), TURN @ Vector(up)
    centre = R * ((wr[0] + wr[1]) / 2) + U * ((wu[0] + wu[1]) / 2)
    cam.matrix_world = Matrix.Translation(centre - L * 10) @ Matrix((R, U, -L)).transposed().to_4x4()
    W, H = wr[1] - wr[0], wu[1] - wu[0]
    scene.render.resolution_x = round(W * ppm)
    scene.render.resolution_y = round(H * ppm)
    scene.render.resolution_percentage = 100
    scene.render.pixel_aspect_x = scene.render.pixel_aspect_y = 1
    cam_data.sensor_fit = 'HORIZONTAL'
    cam_data.ortho_scale = W
    scene.render.filepath = os.path.join(OUT, name + '.png')
    print('RENDER', name, scene.render.resolution_x, scene.render.resolution_y, flush=True)
    bpy.ops.render.render(write_still=True, scene=scene.name)
json.dump(meta, open(os.path.join(OUT, 'views.json'), 'w'), indent=1)
print('DONE')
