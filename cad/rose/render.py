"""Studio views of the exact input mesh. Run with Blender in background mode."""
import math,sys
from pathlib import Path
import bpy
from mathutils import Vector

root=Path(__file__).resolve().parents[2]
output=root/'reports/rose'
output.mkdir(parents=True,exist_ok=True)
bpy.ops.wm.read_factory_settings(use_empty=True)
scene=bpy.context.scene
scene.render.engine='CYCLES'
try:
    prefs=bpy.context.preferences.addons['cycles'].preferences
    prefs.compute_device_type='OPTIX'
    prefs.refresh_devices()
    for d in prefs.devices:d.use=(d.type=='OPTIX')
    if any(d.use for d in prefs.devices):scene.cycles.device='GPU'
except Exception:pass
scene.cycles.use_denoising=True
scene.cycles.max_bounces=8
scene.cycles.glossy_bounces=6
scene.cycles.sample_clamp_indirect=12
scene.render.resolution_percentage=100
scene.render.image_settings.color_mode='RGB'
scene.view_settings.view_transform='AgX'
scene.view_settings.exposure=-.42
scene.view_settings.look='AgX - Medium High Contrast'
scene.world=bpy.data.worlds.new('Studio')
scene.world.use_nodes=True
bg=scene.world.node_tree.nodes['Background']
bg.inputs['Color'].default_value=(.63,.69,.76,1)
bg.inputs['Strength'].default_value=.26

def material(name,color,metal,rough):
    m=bpy.data.materials.new(name)
    m.use_nodes=True
    bs=m.node_tree.nodes.get('Principled BSDF')
    bs.inputs['Base Color'].default_value=(*color,1)
    bs.inputs['Metallic'].default_value=metal
    bs.inputs['Roughness'].default_value=rough
    return m
def aim(loc,point):
    return (Vector(point)-Vector(loc)).to_track_quat('-Z','Y').to_euler()
def light(name,loc,energy,w,h,color):
    area=bpy.data.lights.new(name,'AREA')
    area.shape='RECTANGLE'
    area.energy=energy
    area.size=w
    area.size_y=h
    area.color=color
    ob=bpy.data.objects.new(name,area)
    scene.collection.objects.link(ob)
    ob.location=loc
    ob.rotation_euler=aim(loc,(0,0,15))
light('Window',(-91,-70,115),295000,90,58,(1,.945,.84))
light('Reflection',(0,105,76),240000,128,24,(.96,.985,1))
light('Strip',(135,20,45),115000,15,100,(.78,.9,1))
light('Fill',(-15,-104,22),38000,108,30,(1,.93,.86))
light('Edge',(-64,72,15),46000,29,54,(1,.8,.62))
bpy.ops.mesh.primitive_plane_add(size=2000)
plane=bpy.context.object
plane.data.materials.append(material('Slate',(.015,.028,.034),.25,.49))
bpy.ops.wm.stl_import(filepath=str(root/'cad/advanced/models/rose/rose.stl'))
rose=bpy.context.object
rose.data.set_sharp_from_angle(angle=math.radians(34))
for p in rose.data.polygons:p.use_smooth=True
rose.data.materials.append(material('Brass',(.89,.53,.156),.965,.265))
cam=bpy.data.cameras.new('Macro')
cam.type='ORTHO'
camera=bpy.data.objects.new('Camera',cam)
scene.collection.objects.link(camera)
scene.camera=camera
def render(out,loc,target,scale,w,h,samples):
    camera.location=loc
    camera.rotation_euler=aim(loc,target)
    cam.ortho_scale=scale
    scene.render.resolution_x=w
    scene.render.resolution_y=h
    scene.cycles.samples=samples
    scene.render.image_settings.file_format='JPEG' if out.suffix=='.jpg' else 'PNG'
    scene.render.image_settings.quality=95
    scene.render.filepath=str(out)
    bpy.ops.render.render(write_still=True)
render(root/'assets/samples/rose.jpg',(36,-131,139),(0,0,16),91,864,490,24)
render(output/'rose.png',(36,-131,150),(0,0,15.5),79,1650,1230,64)
render(output/'profile.png',(77,-155,42),(0,0,14.4),80,1450,840,48)


if (root/'build/rose-dev/nest.stl').is_file():
    bpy.ops.wm.stl_import(filepath=str(root/'build/rose-dev/nest.stl'))
    nest=bpy.context.object
    nest.data.set_sharp_from_angle(angle=math.radians(32))
    for p in nest.data.polygons:p.use_smooth=True
    nest.data.materials.append(material('Fixture',(.16,.235,.285),.67,.36))
    plane.location.z=-9
    rose.hide_render=True
    render(output/'nest.png',(52,-132,145),(0,0,0),120,1400,1040,32)
    rose.hide_render=False
    render(output/'seated.png',(55,-154,71),(0,0,5),121,1400,910,40)
