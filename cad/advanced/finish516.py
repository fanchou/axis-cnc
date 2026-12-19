"""Offline CAD-derived finishing passes for AXIS 5.16. Work coordinates in mm."""
from math import cos,sin,pi,tau,sqrt,atan2,acos,hypot,ceil
import numpy as np
from check_finish516 import project,PREV,ROOT,OUT,WORK,ENGINE,read,attempt
from rest_cam import PARAMS


def prepend(j,code):
    assert j['code'].endswith('M30\n')
    j['code']=j['code'][:-4]+code.rstrip()+'\nM30\n'
    return j


def start(title,t,rpm=7600):
    return [f'({title})',f'T{t} M6',f'M3 S{rpm}','M8','G0 Z8']


def finish(nc):
    nc.extend(['G0 Z25','M9','M5','G0 X0 Y0'])


def groove_envelope(rho, angles, r, margin):
    """Allowed Z of a radial flat tool at a fixed tip radius and every C station.
    Intersect restrictions from both flanks across the entire engaged flute.
    Include extrema of the sinusoid inside the radial interval, not only its ends.
    """
    p=PARAMS['barrel']
    outer=p['diameter']*.5
    amp=p['lift']*.5
    count=p['cycles']
    mid=(p['body_h']+p['base'])*.5-73.
    g=p['slot_h']*.5
    assert outer-p['slot_depth']<=rho<outer
    theta=np.linspace(-pi*.5,pi*.5,257)
    u=r*np.sin(theta)
    disk=r*np.cos(theta)
    # Outer contact is limited by the outside cylinder, not a tangent plane.
    phase=angles[:,None]*count+.25
    ends=count*np.arcsin(u/outer)
    starts=count*np.arctan2(u,rho)
    lo=phase+np.minimum(ends,starts)
    hi=phase+np.maximum(ends,starts)
    y1,y2=np.sin(lo),np.sin(hi)
    peak=np.where(np.ceil((lo-pi/2)/tau)<=np.floor((hi-pi/2)/tau),1.,np.maximum(y1,y2))
    trough=np.where(np.ceil((lo+pi/2)/tau)<=np.floor((hi+pi/2)/tau),-1.,np.minimum(y1,y2))
    lower=mid+np.max(amp*peak+disk,axis=1)-g+margin
    upper=mid+np.min(amp*trough-disk,axis=1)+g-margin
    if not (upper>lower).all():raise ValueError('当前刀具与槽壁干涉')
    return lower,upper


def barrel_groove(j,n=9,margin=.014,res=720,tip=41.016):
    tool=j['setup']['tools'][3]
    assert tool['id']==4 and tool['diameter']>7 and j['setup']['drive']['full_tilt']
    radius=tool['diameter']*.5
    nc=start('MULTI RADIUS CAM SIDEWALL FINISH',4)
    nc+=['G0 X0 Y0 Z8','G0 C90','G0 X62','G0 A90']
    theta=np.linspace(0,tau,res+1)
    from flank_envelope import constraints
    from solid_cam import mesh
    datum=-read(ROOT/'reports/precision/step/barrel.json')['offset'][0]
    tri=mesh(ROOT/'cad/advanced/models/barrel/barrel.stl')[0]
    tri[:,:,0]-=datum
    rhos=np.linspace(tip,47.79,n)
    meshlo,meshhi=constraints(tri,theta,rhos,radius)
    turns=0
    # Approach through the already cut centre of the groove. Move radially
    # outwards between turns and return to centre before changing flanks.
    mid=-34.5+12*sin(.25)
    nc+=[f'G0 Z{mid:.6f}','G0 X51']
    for side in (0,1):
        for k,rho in enumerate(rhos):
            lower,upper=groove_envelope(rho,theta,radius,margin)
            lower=np.maximum(lower,meshlo[k]+margin)
            upper=np.minimum(upper,meshhi[k]-margin)
            assert (lower<upper).all()
            height=(lower,upper)[side]
            if rho==tip:
                nc+= [f'G1 X{rho+datum:.6f} F135']
            nc+=[f'G1 X{rho+datum:.6f} Z{height[0]:.6f} F160']
            for i in range(1,res+1):
                angle=theta[i]
                x=rho*cos(angle)+datum
                # Use the same STL-centred datum as the original STEP probes.
                c=90-360*turns-i*360/res
                nc.append(f'G1 X{x:.6f} Y{rho*sin(angle):.6f} Z{height[i]:.6f} C{c:.6f}'+(' F335' if i==1 else ''))
            turns+=1
        nc+=[f'G1 Z{mid:.6f} F170']
    nc+=['G1 X62 F190','G0 Y0 Z8','G0 A0','G0 X0','G0 C0']
    finish(nc)
    return '\n'.join(nc)

def yoke_deck(j,step=.042):
    # Top of four gussets, plateau and the sloping 16 x 14 mm web.
    z0=78.99263000488281
    tool=j['setup']['tools'][6]
    assert tool['id']==7 and tool['diameter']==5.
    r=tool['diameter']/2.
    nc=start('RIB SLOPE AND UPPER LAND',7)
    for sign in [-1,1]:
        for sy in [-1,1]:
            # The cylinder end face runs across the web. Its leading rim is
            # tangent to the high side. Adjacent levels overlap by a diameter.
            nc+=[f'G0 X{sign*(33-r-.009):.6f} Y{sy*16:.6f} Z5',
                 f'G1 Z{31-z0+.009:.6f} F110',f'G1 Y{sy*28} F235']
            for i,h in enumerate(np.linspace(31,17,ceil(14/step)+1)):
                x=15+16*(h-17)/14-r
                nc+=[f'G1 X{sign*x:.6f} Z{h-z0+.009:.6f} F150',
                     f'G1 Y{sy*(16 if i%2==0 else 28)} F270']
            nc+=['G0 Z5']
    finish(nc)
    return '\n'.join(nc)


def yoke_sides(j,inner=True):
    # Index around the gussets in Y. The opposite gusset blocks a second
    # horizontal approach, so tilt the inner cut up into the centre window.
    tool=j['setup']['tools'][5]
    assert tool['id']==6 and not tool['ball']
    r=tool['diameter']*.5
    nc=start('WEB OUTSIDE AND INSIDE WALLS',6)
    for inv in ([False,True] if inner else [False]):
        angle=59 if inv else 76
        a=angle*pi/180
        for sy in (1,-1):
            axis=-sy if inv else sy
            c=0 if axis>0 else 180
            near=sy*(19-r*cos(a)-.016 if inv else 25+r*cos(a)+.012)
            high=-48.2
            low=12-78.99263+r*sin(a)+.011
            nc+=['G0 X0 Y0 Z8',f'G0 C{c}',f'G0 Y{axis*62}',f'G0 A{angle}']
            for sign in [-1,1]:
                x=sign*(33-r-.01)
                yaw=2 if inv else 0
                nc+=[f'G0 C{c-sign*axis*yaw}']
                # Lift axially until clear of the web before re-indexing X.
                dy=axis*25 if inv else axis*35
                dz=abs(dy)*cos(a)/(sin(a)*cos(yaw*pi/180))
                dx=-sign*abs(dy)*sin(yaw*pi/180)/cos(yaw*pi/180)
                nc+=[f'G0 X{sign*28} Y{near+dy:.6f} Z8',
                     f'G0 Z{high+dz:.6f}',
                     f'G1 X{x+dx:.6f} F120',f'G1 X{x:.6f} Y{near:.6f} Z{high:.6f} F100',
                     f'G1 Z{low:.6f} F185',f'G1 X{sign*15:.6f}',
                     f'G1 Y{near+dy:.6f} Z{low+dz:.6f}',
                     'G0 Z8']
            nc+=[f'G0 Y{axis*62}','G0 A0','G0 Y0 X0','G0 C0']
    finish(nc)
    return '\n'.join(nc)


def barrel_chamfers(j,step=.047):
    """Finish the shoulders the short conical tool cannot reach at full height."""
    t=j['setup']['tools'][4]
    assert t['id']==5 and t['flute']>64 and t['diameter']==5
    x0=-read(ROOT/'reports/precision/step/barrel.json')['offset'][0]
    nc=start('TURNED SHOULDERS BY AXIAL LEVELS',5)
    for radius,base in ((23,9),(48,63)):
        nc+=[f'G0 X{x0+radius+3.65:.6f} Y0',f'G1 Z{-base:.6f} F180']
        count=ceil(pi/acos(1-.0017/(radius+4)))
        for d in np.linspace(0,1,ceil(1/step)+1)[1:]:
            r=radius+2.5+.009+d
            nc+=[f'G1 X{x0+r:.6f} Z{-base-d:.6f} F100']
            for i in range(1,count+1):
                a=tau*i/count
                nc+=[f'G1 X{x0+r*cos(a):.6f} Y{r*sin(a):.6f}'+(' F360' if i==1 else '')]
        nc+=['G0 Z8']
    finish(nc)
    return '\n'.join(nc)


def yoke_crown(j,step=.045):
    """Finish the bearing mouth, shoulder, and tangent crown perpendicular to X."""
    t=j['setup']['tools'][4]
    assert t['id']==5 and t['diameter']==10. and j['setup']['drive']['full_tilt']
    z=48-78.99263000488281
    angle=atan2(-37,39)+acos(31/hypot(39,37))
    nc=start('BEARING LIP AND TANGENT CROWN',5)
    for side in (1,-1):
        nc += ['G0 X0 Y0 Z8',f'G0 C{90*side}',f'G0 X{62*side}','G0 A90']
        # Straight portion and outside bevel. Work towards the narrower
        # exterior, staying on the taper at the matching X height.
        nc+= [f'G0 Y42 Z{z-25:.6f}']
        for i,inset in enumerate(np.linspace(0.,1.2,ceil(1.2/step)+1)):
            radius=36+.012-inset
            extent=radius/cos(angle)+25*np.tan(angle)
            x=32.98 if i==0 else 47.8+inset
            s=1 if i%2==0 else -1
            nc+=[f'G1 X{side*x:.6f} F150',f'G1 Y{s*extent:.6f} F260']
            for a in (np.linspace(angle,pi-angle,240) if s>0 else np.linspace(pi-angle,angle,240)):
                nc+=[f'G1 Y{radius*cos(a):.6f} Z{z+radius*sin(a):.6f}']
            nc+=[f'G1 Y{-s*extent:.6f} Z{z-25:.6f}',f'G1 Y{-s*42}']
        nc+=[f'G1 X{side*62} F220',f'G0 Y0 Z{z:.6f}']
        # Straight journal followed by the 45 degree lip of the spotface.
        for x,r in [(32.9,10-.008)]+[(48.1+d,15+d-.009) for d in np.linspace(0,.885,ceil(.885/step)+1)]:
            nc+=[f'G1 X{side*x:.6f} Y0 Z{z:.6f} F130',f'G1 Y{r:.6f} F240']
            for a in np.linspace(0,tau,225)[1:]:
                nc+=[f'G1 Y{r*cos(a):.6f} Z{z+r*sin(a):.6f}']
            nc+=['G1 Y0 F190']
        nc += [f'G1 X{62*side} F235','G0 Y0 Z8','G0 A0','G0 X0','G0 C0']
    finish(nc)
    return '\n'.join(nc)

def key_slot(j,key,diam=None):
    """Peck and follow both keyway corners, overlapping from opposite setups.
    Only the corners outside the earlier slot are targeted. The same cutter
    is used from both ends. A round end mill leaves a positive corner radius.
    """
    w,reach,old,number,d={'gear':(8,15.3,1.6,8,1.0),'barrel':(8,16.3,5.,2,3.),
                            'impeller':(5,10.3,2.5,7,1.4)}[key]
    tools=j['setup']['tools']
    d=d if diam is None else diam
    if key=='gear':
        # The old ball cycle removed less than 0.08 cubic mm in six setups.
        before,mark,_=j['code'].partition('(AXIS REST BALL T8)')
        assert mark and before.endswith('M9\nM5\nG0 X0 Y0\n')
        j['code']=before+'M30\n'
    if key=='barrel':
        # Both tools in the source are Ø7.6 with the same gauge and flute.
        # Run the two operations with T3 and free pocket 2 for the key mill.
        assert tools[1]['diameter']==tools[2]['diameter']
        assert tools[1]['length']==tools[2]['length'] and tools[1]['flute']==tools[2]['flute']
        assert j['code'].count('T2 M6\n')==1
        j['code']=j['code'].replace('T2 M6\n','T3 M6\n')
    depth=j['setup']['height']*.5+.08
    cutter=dict(tools[0],id=number,diameter=d,flute=round(depth+.62,4),
                length=ceil(depth)+3.,holder=18.,teeth=2)
    if len(tools)==number-1:tools.append(cutter)
    else:tools[number-1]=cutter
    off=-read(ROOT/'reports/precision/step'/(key+'.json'))['offset'][0]
    clearance=.001 if key=='gear' else .006
    edge=w/2-d/2-clearance
    top=reach-d/2-clearance
    dist=.18 if key=='gear' else (old-d)/2+.07
    def paths(reverse):
        sy=-1 if reverse else 1
        nc=start('KEYWAY CORNERS B' if reverse else 'KEYWAY CORNERS A',number,9200)
        for sign in (-1,1):
            x=off+edge*sign
            nc.extend([f'G0 X{x:.6f} Y{sy*(top-dist):.6f} Z5','G1 Z0.1 F95'])
            for i,z in enumerate(np.linspace(0.,depth,ceil(depth/(.28*d))+1)[1:]):
                nc+=[f'G1 Z{-z:.6f} F27', f'G1 Y{sy*top:.6f} F65',
                      f'G1 X{x-sign*dist:.6f}',f'G1 Y{sy*(top-dist):.6f}',
                      f'G1 X{x:.6f}',f'G1 Z{-z+(.35 if i%6 else 1.7):.6f} F110']
            nc+=['G0 Z8']
        finish(nc)
        return '\n'.join(nc)
    assert j['code'].count('AXIS_FLIP_X')==1
    j['code']=j['code'].replace('AXIS_FLIP_X',paths(True)+'\nAXIS_FLIP_X')
    return prepend(j,paths(False))


def rear_relief(j,key):
    # Pre-rough a continuous channel to the existing bore. This prevents
    # isolated islands at breakthrough of the front-side roughing tool.
    d,y0,y1,half,base={'barrel':(5,6,13.775,1.475,9),'impeller':(2.5,5.5,9.03,1.225,1)}[key]
    end=j['setup']['height']*.5+.27
    nc=start('OPEN KEYWAY CORE BEFORE FLIP',5)
    nc+= [f'G0 X{-half} Y{-y0}',f'G1 Z{-base+.2} F100']
    for z in np.linspace(base,end,ceil((end-base)/(.28*d))+1)[1:]:
        nc+= [f'G1 Z{-z:.6f} F54',f'G1 Y{-y1} F190',f'G1 X{half}',f'G1 Y{-y0}',f'G1 X{-half}']
    finish(nc)
    j['code']=j['code'].replace('(KEYWAY CORNERS B)','\n'.join(nc)+'\n(KEYWAY CORNERS B)')
    return j

def yoke_root(j,alpha=46.8):
    # Vertical rest passes track the straight leg tangent to R31 at the base.
    r=2.5
    h=78.99263
    slope=atan2(-37,39)+acos(31/hypot(39,37))
    nc=start('EAR FOOT TANGENT FINISH',7)
    for sx in (-1,1):
        for sy in (-1,1):
            nc+=[f'G0 X{sx*29} Y{sy*43} Z5',f'G1 Z{-54} F170']
            for i,z in enumerate(np.linspace(25.,12.01,88)):
                y=(31-(z-48)*sin(slope))/cos(slope)+r+.009
                nc+=[f'G1 Y{sy*y:.6f} Z{z-h:.6f} F190',
                     f'G1 X{sx*(53 if i%2==0 else 29)} F380']
            nc+=['G0 Z8']
    finish(nc)
    # Approach from the centre along X, across the low gap between the ears.
    # The disk end and the shank must both clear the opposite ear.
    nc+=start('WEB CROSS AXIS FINISH',6)
    r=j['setup']['tools'][5]['diameter']/2
    for sx in (-1,1):
        nc+=['G0 X0 Y0 Z8',f'G0 C{-90*sx}',f'G0 A{alpha}']
        a=alpha*pi/180.
        x=sx*(33-r*cos(a)-.003)
        for sy in (1,-1):
            for y in [sy*(25+r+.003),sy*(19-r-.003)]:
                z=-48.05
                dx=-(8-z)*np.tan(a)*sx
                nc+=[f'G0 X{x+dx:.6f} Y{y:.6f} Z8',
                     f'G1 X{x:.6f} Z{z:.6f} F180',
                     'G1 Z-62.57 F130',
                     f'G1 X{x+dx:.6f} Z{-62.57+8-z:.6f} F230',
                     'G0 Z8']
        nc+=['G0 A0','G0 X0 Y0','G0 C0']
    finish(nc)
    return '\n'.join(nc)

def gear_edges(j):
    # The pressure side, coast side and R0.75 root are evaluated as one
    # continuous shadow of the complete tooth at the final through level.
    from solid_cam import mesh,Shadow
    import shapely as sh
    tri=mesh(ROOT/'cad/advanced/models/gear/gear.stl')[0]
    h=j['setup']['height']
    assert h==26 and j['setup']['tools'][6]['id']==7
    r=j['setup']['tools'][6]['diameter']/2.
    roof=Shadow(tri).at(h,.000035)
    loops=sh.get_parts(sh.line_merge(roof.buffer(r+.00033,quad_segs=160).boundary))
    nc=start('PRECISE INVOLUTE AND WINDOW WALLS',7,9300)
    for part in loops:
        if part.length<1:continue
        line=list(part.simplify(.00013,preserve_topology=False).coords)
        x,y=line[0]
        nc+=[f'G0 X{x:.6f} Y{y:.6f}',f'G1 Z{-h:.5f} F60']
        for i,(x,y) in enumerate(line[1:]):
            nc+=[f'G1 X{x:.6f} Y{y:.6f}'+(' F145' if i==0 else '')]
        nc+=['G0 Z8']
    finish(nc)
    return prepend(j,'\n'.join(nc))


def gear_bevel(j):
    from edge_cam import circle
    for rear in [True,False]:
        nc=start('WEB CONICAL SHOULDER FINISH',6)
        for r in (25.1,55.9):
            depth=3 if rear else 12
            nc+=[f'G0 X{r} Y0',f'G1 Z{-depth+.011:.6f} F90',*circle(r,290),'G0 Z5']
        finish(nc)
        if rear:j['code']=j['code'].replace('AXIS_FLIP_X','\n'.join(nc)+'\nAXIS_FLIP_X')
        else:prepend(j,'\n'.join(nc))
    return j
