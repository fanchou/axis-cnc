"""Offline preview from the exported meshes. No changes to CAD geometry.
blender --background --factory-startup --python render.py -- [overview|model_key] [width]
"""
from pathlib import Path
import json, math, sys
import bpy
from mathutils import Vector

root=Path(__file__).resolve().parent
parts=json.loads((root/'designs.json').read_text(encoding='utf8'))
args=sys.argv[sys.argv.index('--')+1:] if '--' in sys.argv else []
choice=args[0] if args else 'overview'
atlas=choice=='overview'
card=not atlas and len(args)>2 and args[2]=='card'
width=int(args[1]) if len(args)>1 else (3000 if atlas else 1600)
bpy.ops.wm.read_factory_settings(use_empty=True)
scene=bpy.context.scene
scene.render.engine='CYCLES'
try:
    prefs=bpy.context.preferences.addons['cycles'].preferences
    prefs.compute_device_type='OPTIX'
    prefs.refresh_devices()
    for d in prefs.devices:
        d.use=(d.type=='OPTIX')
    if any(d.use for d in prefs.devices):
        scene.cycles.device='GPU'
except Exception as e:
    print('Using CPU',e)
scene.cycles.samples=24 if width<1900 else 48
scene.cycles.use_denoising=True
scene.cycles.max_bounces=6
scene.cycles.diffuse_bounces=2
scene.cycles.glossy_bounces=4
scene.cycles.sample_clamp_indirect=12
scene.render.resolution_x=width
scene.render.resolution_y=round(width*(.59 if atlas else .54 if card else .8))
scene.render.resolution_percentage=100
scene.render.image_settings.file_format='PNG'
scene.render.image_settings.color_mode='RGB'
scene.view_settings.view_transform='AgX'
scene.view_settings.exposure=-.23
scene.view_settings.look='AgX - Medium High Contrast'
scene.world=bpy.data.worlds.new('Studio')
scene.world.use_nodes=True
bg=scene.world.node_tree.nodes['Background']
bg.inputs['Color'].default_value=(.58,.65,.76,1)
bg.inputs['Strength'].default_value=.52

def material(name,color,metal,rough,bevel=0):
    m=bpy.data.materials.new(name)
    m.use_nodes=True
    tree=m.node_tree
    bs=tree.nodes.get('Principled BSDF')
    bs.inputs['Base Color'].default_value=(*color,1)
    bs.inputs['Metallic'].default_value=metal
    bs.inputs['Roughness'].default_value=rough
    if bevel:
        edge=tree.nodes.new('ShaderNodeBevel')
        edge.samples=4
        edge.inputs['Radius'].default_value=bevel
        tree.links.new(edge.outputs['Normal'],bs.inputs['Normal'])
    return m

bpy.ops.mesh.primitive_plane_add(size=5000)
plane=bpy.context.object
plane.data.materials.append(material('Stage',(.65,.69,.74),0,.55))
def orient(pos,target):
    return (Vector(target)-Vector(pos)).to_track_quat('-Z','Y')
def light(name,loc,energy,size,xsize=None,color=(1,1,1)):
    data=bpy.data.lights.new(name,'AREA')
    data.shape='RECTANGLE'
    data.energy=energy
    data.size=size
    data.size_y=xsize or size
    data.color=color
    ob=bpy.data.objects.new(name,data)
    scene.collection.objects.link(ob)
    ob.location=loc
    ob.rotation_euler=orient(loc,(0,0,12)).to_euler()
light('Large softbox',(-320,-160,480),4200000,320,200,(1,.94,.86))
light('Overhead strip',(35,310,360),3200000,600,85,(.94,.97,1))
light('Right strip',(430,30,190),1850000,260,90,(.8,.9,1))
light('Camera fill',(-80,-480,95),780000,430,82,(.98,.98,1))
camera=bpy.data.cameras.new('Orthographic')
camera.type='ORTHO'
camera.ortho_scale=620 if atlas else 213
camera.clip_end=4000
cam=bpy.data.objects.new('Camera',camera)
scene.collection.objects.link(cam)
scene.camera=cam
cam.location=(0,-900,760)
angle=orient(cam.location,(0,0,0))
cam.rotation_euler=angle.to_euler()
front=angle @ Vector((0,0,1))
up=angle @ Vector((0,1,0))
positions={
  'impeller':(-16,(.485,.57,.66),.92,.23),
  'gear':(-8,(.88,.51,.185),.84,.295),
  'yoke':(-53,(.117,.235,.385),.74,.30),
  'plate':(-21,(.89,.355,.183),.83,.32),
  'barrel':(29,(.285,.34,.43),.87,.27),
  'rocker':(-13,(.39,.515,.57),.86,.28)}
for index,key in enumerate(parts):
    if not atlas and key!=choice: continue
    spin,color,metal,rough=positions[key]
    bpy.ops.wm.stl_import(filepath=str(root/'models'/key/(key+'.stl')))
    ob=bpy.context.object
    ob.name=key
    ob.data.set_sharp_from_angle(angle=math.radians(22))
    for p in ob.data.polygons:
        p.use_smooth=True
    ob.rotation_euler.z=math.radians(spin)
    bpy.context.view_layer.update()
    xyz=[ob.matrix_world @ v.co for v in ob.data.vertices]
    xs=[p.x for p in xyz]
    ys=[p.dot(up) for p in xyz]
    xx,yy=(max(xs)+min(xs))*.5,(max(ys)+min(ys))*.5
    scale=min((171 if atlas else 184)/(max(xs)-min(xs)),(119 if atlas else 104 if card else 138)/(max(ys)-min(ys)))
    dx,dy=((index%3-1)*200,(.5-index//3)*179+13) if atlas else (0,1)
    ob.scale=(scale,)*3
    ob.location=(dx-xx*scale,(dy-yy*scale)/up.y,.015)
    ob.data.materials.append(material('Satin '+key,color,metal,rough,.24))

if atlas:
    font=bpy.data.fonts.load('C:/Windows/Fonts/msyhbd.ttc')
    din=bpy.data.fonts.load('C:/Windows/Fonts/DINNextLTPro-Medium.ttf')
    def label(caption,x,y,size,color,face):
        cu=bpy.data.curves.new('Type','FONT')
        cu.body=caption
        cu.font=face
        cu.align_x='CENTER'
        cu.align_y='CENTER'
        cu.size=size
        ob=bpy.data.objects.new('Label',cu)
        scene.collection.objects.link(ob)
        ob.location=Vector((x,0,0))+y*up+front*350
        ob.rotation_euler=cam.rotation_euler
        ob.visible_shadow=ob.visible_diffuse=ob.visible_glossy=False
        m=bpy.data.materials.new('Ink')
        m.use_nodes=True
        nodes=m.node_tree.nodes
        ink=nodes.new('ShaderNodeEmission')
        ink.inputs['Color'].default_value=(*color,1)
        m.node_tree.links.new(ink.outputs[0],nodes['Material Output'].inputs[0])
        cu.materials.append(m)
    for i,(key,p) in enumerate(parts.items()):
        x,y=(i%3-1)*200,(.5-i//3)*179
        label(p['title'],x,y-62,10.5,(.018,.031,.053),font)
        dims=json.loads((root/'models'/key/'check.json').read_text(encoding='utf8'))['size']
        size = ' x '.join(f'{v:g}' for v in dims)
        if key in ('barrel','impeller'):
            size=f'D{dims[0]:g}  /  H{dims[2]:g}'
        elif key=='gear':
            size=f"M{p['module']}  /  Z{p['teeth']}"
        label(f'{i+1:02d}    /    {size}',x,y-74,7.7,(.04,.074,.111),din)
scene.render.filepath=str(root/(choice+'.png'))
if card:
    scene.render.filepath=str(root.parents[1]/'assets'/'samples'/(choice+'.jpg'))
    scene.render.image_settings.file_format='JPEG'
    scene.render.image_settings.quality=93
bpy.ops.render.render(write_still=True)

