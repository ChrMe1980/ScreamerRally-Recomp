"""Make the editable Blender file of the low-polygon Impreza.

    blender -b -P cars/impreza/build_blend.py -- <model.json> <out.blend>

One collection for each detail level, one object for each part of the game model, named
`L<level> <part>`; the mirror faces under the windows are objects of their own
(`L0 MV_mauto mirror`), because Blender does not keep two faces on the same corners. Metres,
x to the rear, y to the car's right, z up, in the real car's proportions (`pack.py` makes the
game's model lower, for the game's picture is stretched upwards). The materials show
the pictures of `textures/`; `export_blend.py` writes the json back.
"""
import json
import os
import sys

import bpy

args = sys.argv[sys.argv.index('--') + 1:]
HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.abspath(args[1])
data = json.load(open(args[0]))

bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
scene.name = 'Impreza low polygon'
mats = {}


def material(name):
    if name in mats:
        return mats[name]
    m = mats[name] = bpy.data.materials.new(name)
    m.use_nodes = True
    m.use_backface_culling = True
    nt = m.node_tree
    nt.nodes.clear()
    out = nt.nodes.new('ShaderNodeOutputMaterial')
    em = nt.nodes.new('ShaderNodeEmission')
    path = os.path.join(HERE, 'textures', name + '_0.png')
    if name == 'flat':
        # the wheel wells' flat colour, 18C3h; also what the solid view shows
        m.diffuse_color = em.inputs[0].default_value = (.0097, .0093, .0097, 1)
        nt.links.new(em.outputs[0], out.inputs[0])
        return m
    t = nt.nodes.new('ShaderNodeTexImage')
    t.image = bpy.data.images.load(path, check_existing=True)
    t.interpolation = 'Linear'
    if name == 'mirror':        # the game's trick: the picture is looked up by the reflection
        t.projection = 'SPHERE'
        tc = nt.nodes.new('ShaderNodeTexCoord')
        nt.links.new(tc.outputs['Reflection'], t.inputs[0])
    else:
        t.extension = 'EXTEND'
    nt.links.new(t.outputs[0], em.inputs[0])
    mix = nt.nodes.new('ShaderNodeMixShader')
    tr = nt.nodes.new('ShaderNodeBsdfTransparent')
    nt.links.new(t.outputs[1], mix.inputs[0])
    nt.links.new(tr.outputs[0], mix.inputs[1])
    nt.links.new(em.outputs[0], mix.inputs[2])
    nt.links.new(mix.outputs[0], out.inputs[0])
    return m


def add(coll, name, place, polys):
    verts, index, faces = [], {}, []
    for q in polys:
        f = []
        for p in q['pts']:
            k = tuple(round(c, 5) for c in p)
            if k not in index:
                index[k] = len(verts)
                verts.append(p)
            f.append(index[k])
        faces.append(f)
    me = bpy.data.meshes.new(name)
    me.from_pydata(verts, [], faces)
    assert len(me.polygons) == len(faces), name
    used = []
    for q in polys:
        if q['tex'] not in used:
            used.append(q['tex'])
            me.materials.append(material(q['tex']))
    uv = me.uv_layers.new(name='UVMap')
    for poly, q in zip(me.polygons, polys):
        poly.material_index = used.index(q['tex'])
        for li, t in zip(poly.loop_indices, q['uv']):
            uv.data[li].uv = (t[0] / 256, 1 - t[1] / 256)
    ob = bpy.data.objects.new(name, me)
    ob.location = place
    coll.objects.link(ob)


for level, parts in enumerate(data['levels']):
    coll = bpy.data.collections.new('Level %d' % level)
    scene.collection.children.link(coll)
    for slot, part in enumerate(parts):
        name = 'L%d %s' % (level, part['name'])
        solid = [q for q in part['polys'] if q['tex'] != 'mirror']
        mirror = [q for q in part['polys'] if q['tex'] == 'mirror']
        add(coll, name, part['place'], solid)
        coll.objects[-1]['slot'] = slot
        if mirror:
            add(coll, name + ' mirror', part['place'], mirror)
            coll.objects[-1]['slot'] = slot
    if level:
        bpy.context.view_layer.layer_collection.children[coll.name].hide_viewport = True
        coll.hide_render = True

world = bpy.data.worlds.new('World')
scene.world = world
scene.view_settings.view_transform = 'Standard'
bpy.ops.wm.save_as_mainfile(filepath=OUT, compress=True)
bpy.ops.file.make_paths_relative()
bpy.ops.wm.save_as_mainfile(filepath=OUT, compress=True)
print('saved', OUT)
