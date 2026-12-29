"""Scene tools behind the panel's buttons: the SR_TRACK template, role tagging and the sr*
material attributes. Every function works on the open Maya scene and returns what it did,
so the panel can report it; nothing here talks to the game.
"""

import maya.cmds as cmds

from . import conventions as cv
from .collect import find_root, find_roots

# Example materials of the template: name -> (colour, {attribute: value}).
TEMPLATE_MATERIALS = {
    "sr_road_asphalt": ((0.25, 0.25, 0.26), {cv.ROAD_KIND_ATTR: "asphalt"}),
    "sr_road_gravel": ((0.45, 0.40, 0.33), {cv.ROAD_KIND_ATTR: "gravel"}),
    "sr_scenery": ((0.30, 0.45, 0.22), {cv.KIND_ATTR: "opaque"}),
    "sr_cutout": ((0.20, 0.40, 0.15), {cv.KIND_ATTR: "cutout", cv.DOUBLE_ATTR: True}),
    "sr_sky": ((0.45, 0.62, 0.85), {}),
}


class ToolError(Exception):
    """A tool cannot do what was asked (nothing selected, ...); the message says why."""


# --------------------------------------------------------------------------------------
# Template and role groups


def _root_or_none():
    """The SR_TRACK root, None when there is none (CollectError when there are several)."""
    return find_root() if find_roots() else None


def _ensure_string_attr(node, attr):
    if not cmds.attributeQuery(attr, node=node, exists=True):
        cmds.addAttr(node, longName=attr, dataType="string")


def ensure_root():
    """The SR_TRACK root (created with its attributes when missing)."""
    root = _root_or_none()
    if root is None:
        root = cmds.ls(cmds.group(empty=True, world=True, name=cv.ROOT_NAME), long=True)[0]
    _ensure_string_attr(root, cv.ROOT_NAME_ATTR)
    _ensure_string_attr(root, cv.ROOT_AUTHOR_ATTR)
    if not cmds.attributeQuery(cv.ROOT_SLOT_ATTR, node=root, exists=True):
        cmds.addAttr(root, longName=cv.ROOT_SLOT_ATTR, attributeType="long", minValue=1, maxValue=8,
                     defaultValue=cv.DEFAULT_SLOT, keyable=False)
        cmds.setAttr(f"{root}.{cv.ROOT_SLOT_ATTR}", edit=True, channelBox=True)
    return root


def role_group(role, root=None):
    """The group of a role below SR_TRACK (created when missing)."""
    root = root or ensure_root()
    group_name = cv.ROLE_GROUPS[role]
    for child in cmds.listRelatives(root, children=True, type="transform", fullPath=True) or ():
        if cv.role_from_group_name(child) == role:
            return child
    return cmds.ls(cmds.group(empty=True, parent=root, name=group_name), long=True)[0]


def create_template():
    """Creates SR_TRACK with every role group and the example materials; existing pieces are
    kept. Returns the names of what was created."""
    created = []
    if _root_or_none() is None:
        created.append(cv.ROOT_NAME)
    root = ensure_root()
    for role, group_name in cv.ROLE_GROUPS.items():
        existing = cmds.listRelatives(root, children=True, type="transform", fullPath=True) or ()
        if not any(cv.role_from_group_name(child) == role for child in existing):
            role_group(role, root)
            created.append(group_name)
    for name, (colour, attributes) in TEMPLATE_MATERIALS.items():
        if cmds.objExists(name):
            continue
        shader = cmds.shadingNode("lambert", asShader=True, name=name)
        engine = cmds.sets(renderable=True, noSurfaceShader=True, empty=True, name=name + "SG")
        cmds.connectAttr(f"{shader}.outColor", f"{engine}.surfaceShader")
        cmds.setAttr(f"{shader}.color", *colour, type="double3")
        for attr, value in attributes.items():
            set_material_attribute([shader], attr, value)
        created.append(name)
    return created


# --------------------------------------------------------------------------------------
# Selection helpers


def selected_transforms():
    """Transforms of the selection (shapes and components count as their object)."""
    found = []
    for node in cmds.ls(selection=True, objectsOnly=True, long=True) or ():
        if cmds.objectType(node, isAType="shape"):
            node = (cmds.listRelatives(node, parent=True, fullPath=True) or [None])[0]
        if node and cmds.objectType(node, isAType="transform") and node not in found:
            found.append(node)
    return found


def selected_materials():
    """Shaders of the selected objects (all their shading groups) and selected shaders."""
    materials = []

    def add(shader):
        if shader and shader not in materials:
            materials.append(shader)

    for node in cmds.ls(selection=True, objectsOnly=True, long=True) or ():
        if cmds.objectType(node, isAType="shadingEngine"):
            add(_shader_of_engine(node))
        elif cmds.objectType(node, isAType="dagNode"):
            shapes = cmds.listRelatives(node, allDescendents=True, type="shape", fullPath=True) or []
            if cmds.objectType(node, isAType="shape"):
                shapes.append(node)
            engines = cmds.listConnections(shapes, type="shadingEngine") if shapes else None
            for engine in engines or ():
                add(_shader_of_engine(engine))
        elif cmds.listConnections(node, type="shadingEngine", source=False, destination=True):
            add(node)  # a shader picked in the Hypershade or the Outliner
    return materials


def _shader_of_engine(engine):
    shaders = cmds.listConnections(f"{engine}.surfaceShader", source=True, destination=False)
    return shaders[0] if shaders else None


# --------------------------------------------------------------------------------------
# Roles


def move_to_role_group(nodes, role):
    """Reparents nodes under the role's group below SR_TRACK (world position kept).
    Returns the nodes moved."""
    if role not in cv.ROLE_GROUPS:
        raise ToolError(f"'{cv.ROLE_LABELS.get(role, role)}' has no group; use 'Set srRole' instead.")
    root = ensure_root()
    group = role_group(role, root)
    moved = []
    # A node whose parent is also selected moves with it (and its path would change).
    for node in [n for n in nodes if not any(n.startswith(other + "|") for other in nodes)]:
        if node == root or node == group or group.startswith(node + "|"):
            continue
        parent = (cmds.listRelatives(node, parent=True, fullPath=True) or [None])[0]
        if parent == group:
            continue
        moved += cmds.ls(cmds.parent(node, group), long=True)
    return moved


def set_role_attribute(nodes, role):
    """Sets srRole (string) on nodes. Returns the nodes changed."""
    value = cv.ROLE_NAMES[role]
    for node in nodes:
        _ensure_string_attr(node, cv.ROLE_ATTR)
        cmds.setAttr(f"{node}.{cv.ROLE_ATTR}", value, type="string")
    return list(nodes)


def clear_role_attribute(nodes):
    """Deletes srRole from nodes. Returns the nodes that had it."""
    cleared = []
    for node in nodes:
        if cmds.attributeQuery(cv.ROLE_ATTR, node=node, exists=True):
            cmds.deleteAttr(f"{node}.{cv.ROLE_ATTR}")
            cleared.append(node)
    return cleared


# --------------------------------------------------------------------------------------
# Material attributes


def _ensure_material_attr(shader, attr):
    if cmds.attributeQuery(attr, node=shader, exists=True):
        return
    if attr == cv.KIND_ATTR:
        cmds.addAttr(shader, longName=attr, attributeType="enum", enumName=":".join((cv.KIND_AUTO,) + cv.KIND_VALUES))
    elif attr == cv.ROAD_KIND_ATTR:
        cmds.addAttr(shader, longName=attr, attributeType="enum", enumName=":".join(cv.ROAD_KIND_VALUES))
    elif attr == cv.DOUBLE_ATTR:
        cmds.addAttr(shader, longName=attr, attributeType="bool")
    elif attr == cv.REFLECTION_ATTR:
        cmds.addAttr(shader, longName=attr, attributeType="enum", enumName=":".join(cv.REFLECTION_VALUES))
    else:
        raise ToolError(f"{attr} is not a material attribute of the track")


def set_material_attribute(materials, attr, value):
    """Sets srKind / srRoadKind (a value name) or srDoubleSided (bool) on shaders, adding the
    attribute when missing. Returns the shaders changed."""
    if not materials:
        raise ToolError("select objects (or materials) first")
    for shader in materials:
        _ensure_material_attr(shader, attr)
        plug = f"{shader}.{attr}"
        kind = cmds.getAttr(plug, type=True)
        if kind == "bool":
            cmds.setAttr(plug, bool(value))
        elif kind == "enum":
            labels = cmds.attributeQuery(attr, node=shader, listEnum=True)[0].split(":")
            if value not in labels:
                raise ToolError(f"{shader}.{attr} has no value '{value}' (it has {', '.join(labels)}). Delete the "
                                "attribute and apply again.")
            cmds.setAttr(plug, labels.index(value))
        elif kind == "string":
            cmds.setAttr(plug, str(value).lower() if not isinstance(value, bool) else str(int(value)), type="string")
        else:
            raise ToolError(f"{shader}.{attr} is a {kind} attribute; delete it and apply again.")
    return list(materials)
