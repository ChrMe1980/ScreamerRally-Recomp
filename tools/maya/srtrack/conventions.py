"""Screamer Rally track conventions shared by the collector, the validator and the scene tools.

Everything here comes from docs/06-track-editor.md ("Maya scene conventions", "SRTS" and
"The live link protocol"). This module has no Maya dependency.
"""

ROOT_NAME = "SR_TRACK"

# Role ids as written in the SRTS NODE / CURV / LOCR chunks.
ROLE_NONE = 0
ROLE_ROAD = 1
ROLE_SCENERY = 2
ROLE_SKY = 3
ROLE_AILINE = 4
ROLE_START = 5
ROLE_CAMERA = 6
ROLE_PACENOTE = 7

ROLE_IDS = {
    "none": ROLE_NONE,
    "road": ROLE_ROAD,
    "scenery": ROLE_SCENERY,
    "sky": ROLE_SKY,
    "ailine": ROLE_AILINE,
    "start": ROLE_START,
    "camera": ROLE_CAMERA,
    "pacenote": ROLE_PACENOTE,
}
ROLE_NAMES = {role_id: name for name, role_id in ROLE_IDS.items()}

# Role group names below SR_TRACK, in the order the template creates them.
ROLE_GROUPS = {
    ROLE_ROAD: "ROAD",
    ROLE_SCENERY: "SCENERY",
    ROLE_SKY: "SKY",
    ROLE_AILINE: "AI_LINE",
    ROLE_START: "START",
    ROLE_CAMERA: "CAMERAS",
    ROLE_PACENOTE: "PACENOTES",
}
GROUP_ROLES = {group: role for role, group in ROLE_GROUPS.items()}

# Labels the panel shows for each role.
ROLE_LABELS = {
    ROLE_ROAD: "Road",
    ROLE_SCENERY: "Scenery",
    ROLE_SKY: "Sky",
    ROLE_AILINE: "AI line",
    ROLE_START: "Start",
    ROLE_CAMERA: "Camera",
    ROLE_PACENOTE: "Pace note",
    ROLE_NONE: "None (not sent)",
}

# Node attributes.
ROLE_ATTR = "srRole"
# An object the game knows by its name (NAME_SPRITE: a picture that turns to the eye; lag, reflex: water and what hangs
# mirrored below it, docs/06-track-editor.md). It is sent as "<path>||<name>", so the Maya name stays free.
NAME_ATTR = "srName"
NAME_MARK = "||"  # no Maya path has it
NAME_SPRITE = "sprite"
SHADE_ATTR = "srShade"
# props (and their attributes) that an object takes from the groups above it when it has no attribute of its
# own: Mesh > Separate and Edit Mesh > Extract make the old object a group and leave its attributes there
INHERITED = {"name": NAME_ATTR, "shade": SHADE_ATTR, "double": "srDoubleSided"}
ARROW_ATTR = "srArrow"
ROOT_NAME_ATTR = "srName"
ROOT_AUTHOR_ATTR = "srAuthor"
ROOT_SLOT_ATTR = "srSlot"
DEFAULT_SLOT = 8

# Material attributes and the SRTS material props they become.
KIND_ATTR = "srKind"
ROAD_KIND_ATTR = "srRoadKind"
DOUBLE_ATTR = "srDoubleSided"  # on an object: its own word, before its materials'
REFLECTION_ATTR = "srReflection"
FRAMES_ATTR = "srFrames"  # the picture is a strip of this many frames, the first on top (a waving flag)
MAX_FRAMES = 64  # crates/sr-track/src/texture.rs
KIND_AUTO = "auto"  # enum entry meaning "let the converter decide" (no prop is sent)
KIND_VALUES = ("opaque", "cutout", "blend")
# what the car windows reflect (crates/sr-track/src/reflection.rs): materials that are drawn nowhere
REFLECTION_VALUES = ("day", "night", "tunnel", "tunnel_night")
# the converter's surfaces (crates/sr-track/src/data.rs ROAD_KINDS: grip, bumps, dust and
# sounds taken from the original tracks); new names are appended so that the enum attributes
# already in scenes keep their meaning ("mud" drives as "earth", "void" as "asphalt")
ROAD_KIND_VALUES = ("asphalt", "gravel", "dirt", "cobbles", "grass", "snow", "sand", "mud", "wood", "void",
                    "asphalt_worn", "asphalt_snow", "grass_wet", "earth")
MATERIAL_PROPS = {KIND_ATTR: "kind", ROAD_KIND_ATTR: "roadkind", DOUBLE_ATTR: "double"}

# Every other user attribute named sr<Name> becomes the prop <name> (srArrow -> arrow).
ATTR_PREFIX = "sr"

# The game's grid: 256 x 256 cells of 8192 units at 300 units per metre, around the origin.
GRID_LIMIT_M = 3495.0
# AI line and other curves are sampled at most this far apart (metres, world space).
CURVE_STEP_M = 1.0
# Textures are capped to this size (longest side; of a strip, each frame's) before hashing and sending.
TEXTURE_MAX_SIZE = 1024
# The highest strip a scene file can have (crates/sr-track/src/scene.rs, TEXR).
STRIP_MAX_HEIGHT = 16384

DEFAULT_HOST = "127.0.0.1"
DEFAULT_PORT = 47820


def prop_name(attr):
    """The SRTS prop name of a node or material attribute (srArrow -> arrow, srKind -> kind)."""
    if attr in MATERIAL_PROPS:
        return MATERIAL_PROPS[attr]
    rest = attr[len(ATTR_PREFIX):]
    return rest[:1].lower() + rest[1:]


def frame_count(value):
    """The frames an srFrames value stands for, 1..MAX_FRAMES (1: a still picture), or None when it is no such
    number."""
    try:
        frames = float(value)
    except (TypeError, ValueError):
        return None
    return int(frames) if 1 <= frames <= MAX_FRAMES and frames == int(frames) else None


def strip_size(width, height, frames=1, max_size=TEXTURE_MAX_SIZE):
    """The size a picture is sent in: no side of a frame above ``max_size``, the aspect kept, and a strip whose
    frames are whole rows high stays one."""
    scale = min(max_size / max(width, height / frames), STRIP_MAX_HEIGHT / height, 1.0)
    if scale == 1.0:
        return width, height
    step = frames if height % frames == 0 else 1
    return max(1, round(width * scale)), min(max(1, round(height * scale / step)), STRIP_MAX_HEIGHT // step) * step


def role_from_group_name(name):
    """Role id of a group called ROAD, SCENERY, ... (namespace, case and Maya's numeric
    duplicate suffix ignored: "set1:Road2" is ROAD), or None."""
    short = name.rsplit("|", 1)[-1].rsplit(":", 1)[-1].upper().rstrip("0123456789")
    return GROUP_ROLES.get(short)


def is_root_name(name):
    """True for the SR_TRACK root group (any namespace)."""
    return name.rsplit("|", 1)[-1].rsplit(":", 1)[-1] == ROOT_NAME


def short_name(path):
    """Last component of a DAG path, for messages."""
    return path.rsplit("|", 1)[-1]
