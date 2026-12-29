"""Straight-on pictures of the high-polygon Stratos, the raw material of the game textures.

    blender -b "<Lancia>/Stratos HF.blend" -P cars/stratos/ortho.py -- <out folder> [view ...]

Orthographic, processor only, a soft even sky light (brighter from above, as the 1997 cars'
painted shading). The source file is only read. Each view's window is in `views.json`
(metres in the source's axes: x to the rear, y to the car's right, z up), which is what
`textures.py` uses to cut the textures out.
"""
import json
import math
import os
import sys

import bpy
from mathutils import Matrix, Vector

args = sys.argv[sys.argv.index('--') + 1:]
OUT = os.path.abspath(args[0])
WANT = args[1:]
os.makedirs(OUT, exist_ok=True)

# name: (looking along, picture's right, picture's up, window along right, window along up,
#        pixels per metre, parts hidden besides the cabin)
WHEELS = ('03   •', '04   •')
GLASS = ('Panoramic', 'Door glass', 'Rear window', 'Wiper', 'Single blade', 'Blade spring', 'Spindle', 'Acorn')
MIRRORS = ('Mirror', 'Stalk', 'Pivot', 'Streamlined')
SPATS = ('Trailing spat', 'Mount')
FOGS = ('Fog',)
VIEWS = {
    'left': ((0, 1, 0), (1, 0, 0), (0, 0, 1), (-2.02, 1.80), (0.10, 1.16), 540, WHEELS, MIRRORS + SPATS),
    'right': ((0, -1, 0), (-1, 0, 0), (0, 0, 1), (-1.80, 2.02), (0.10, 1.16), 540, WHEELS, MIRRORS + SPATS),
    'top': ((0, 0, -1), (0, 1, 0), (-1, 0, 0), (-0.95, 0.95), (-1.80, 2.02), 540, (), MIRRORS),
    'front': ((1, 0, 0), (0, -1, 0), (0, 0, 1), (-0.95, 0.95), (0.10, 1.16), 800, WHEELS, MIRRORS + SPATS),
    'rear': ((-1, 0, 0), (0, 1, 0), (0, 0, 1), (-0.95, 0.95), (0.10, 1.16), 800, WHEELS, MIRRORS + SPATS),
    'under': ((0, 0, 1), (0, 1, 0), (1, 0, 0), (-0.95, 0.95), (-2.02, 1.80), 300, WHEELS, MIRRORS + SPATS),
    'wheel': ((0, 1, 0), (1, 0, 0), (0, 0, 1), (-1.42, -0.76), (-0.03, 0.63), 1200, None, ()),
    'fog': ((1, 0, 0), (0, -1, 0), (0, 0, 1), (0.143, 0.343), (0.161, 0.361), 1600, None, ()),
}

scene = bpy.data.scenes[0]
if bpy.context.window:
    bpy.context.window.scene = scene
car = next(c for c in scene.collection.children if c.name.startswith('HF'))
for c in scene.collection.children:
    if c is not car:
        c.hide_render = True

scene.render.engine = 'CYCLES'
cy = scene.cycles
cy.device = 'CPU'
cy.samples = 48
cy.use_adaptive_sampling = True
cy.adaptive_threshold = 0.02
cy.use_denoising = True
cy.denoiser = 'OPENIMAGEDENOISE'
cy.max_bounces = 6
scene.render.threads_mode = 'FIXED'
scene.render.threads = max(2, (os.cpu_count() or 8) // 2)
scene.render.film_transparent = True
scene.render.image_settings.file_format = 'PNG'
scene.render.image_settings.color_mode = 'RGBA'
scene.render.image_settings.color_depth = '8'
scene.view_settings.view_transform = 'Standard'
scene.view_settings.look = 'None'
scene.view_settings.exposure = 0.0
scene.view_settings.gamma = 1.0
scene.render.use_compositing = False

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

CABIN = ('08   •', '09   •')
meta = {}
for name, (look, right, up, wr, wu, ppm, hidden_colls, hidden_names) in VIEWS.items():
    meta[name] = {'right': wr, 'up': wu, 'axes': [right, up]}
    if WANT and name not in WANT:
        continue
    for c in car.children:
        if name == 'wheel':
            show = c.name.startswith('03') and c.name.rstrip().endswith('L')
        elif name == 'fog':
            show = c.name.startswith('05')
        else:
            show = not c.name.startswith(CABIN + tuple(hidden_colls))
        for o in c.objects:
            vis = show and not o.name.startswith(GLASS + tuple(hidden_names) if name not in ('wheel', 'fog') else ('\0',))
            if name == 'wheel' and o.name.startswith(('Rear axle', 'Caliper')):
                vis = False
            if name == 'fog':
                # only the two low yellow lamps
                vis = show and o.name.startswith(('Lamp bucket', 'Crimp', 'Protector', 'KC')) and min((o.matrix_world @ Vector(b)).z for b in o.bound_box) < 0.3
            o.hide_render = not vis
    L, R, U = Vector(look), Vector(right), Vector(up)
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
