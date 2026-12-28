# SPDX-FileCopyrightText: WallKiln Contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Runs inside Blender, without its window, for the editor:
#   glb <model> <to.glb> [<copy.blend>]   any model as GLB; the copy has its pictures inside
#   blend <model.glb> <to.blend>          a GLB as a file for Blender
#   new <to.blend>                        a cube to begin with
import bpy, os, sys

args = sys.argv[sys.argv.index("--") + 1 :]


def call(op, **wanted):
    """Versions of Blender differ in what an operator takes."""
    known = {p.identifier for p in op.get_rna_type().properties}
    return op(**{k: v for k, v in wanted.items() if k in known})


def have(op):
    try:
        op.get_rna_type()
        return True
    except (KeyError, RuntimeError, AttributeError):
        return False


def load(path):
    kind = os.path.splitext(path)[1].lower()
    if kind == ".blend":
        # Code in a file from somebody else does not run.
        bpy.ops.wm.open_mainfile(filepath=path, load_ui=False, use_scripts=False)
        if bpy.context.mode != "OBJECT":
            bpy.ops.object.mode_set(mode="OBJECT")
    else:
        bpy.ops.wm.read_factory_settings(use_empty=True)
        if kind == ".obj":
            (bpy.ops.wm.obj_import if have(bpy.ops.wm.obj_import) else bpy.ops.import_scene.obj)(filepath=path)
        elif kind == ".fbx":
            (bpy.ops.wm.fbx_import if have(bpy.ops.wm.fbx_import) else bpy.ops.import_scene.fbx)(filepath=path)
        else:
            bpy.ops.import_scene.gltf(filepath=path)
    # Pictures that came along are found by their names.
    bpy.ops.file.find_missing_files(directory=os.path.dirname(path))


def seen():
    return any(o.type in {"MESH", "CURVE", "SURFACE", "FONT", "META"} for o in bpy.context.scene.objects)


def save(path):
    bpy.context.preferences.filepaths.save_version = 0
    bpy.ops.wm.save_as_mainfile(filepath=path, check_existing=False)


if args[0] == "glb":
    load(args[1])
    if not seen():
        sys.exit("WALLKILN: there is no model in this file")
    if len(args) > 3:
        try:
            bpy.ops.file.pack_all()
        except RuntimeError as e:
            print(e)
        save(args[3])
    call(bpy.ops.export_scene.gltf, filepath=args[2], export_format="GLB", export_apply=True, export_morph=False, export_draco_mesh_compression_enable=False, export_cameras=False, export_lights=False, export_yup=True, check_existing=False)
elif args[0] == "blend":
    load(args[1])
    try:
        bpy.ops.file.pack_all()
    except RuntimeError as e:
        print(e)
    save(args[2])
else:
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.mesh.primitive_cube_add()
    m = bpy.data.materials.new("Material")
    m.use_nodes = True
    bpy.context.object.data.materials.append(m)
    save(args[1])
