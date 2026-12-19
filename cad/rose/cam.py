"""Two setups. Surface milling uses a rolling tool envelope on the design field.
The stock is removed by the Rust engine from the emitted moves alone.
Feeds, tool lengths and clamping here are offline simulation parameters.
"""
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from shapely import Polygon,LineString
from design import *

@dataclass(frozen=True)
class Scan:
    face:str
    tool:int
    pitch:float
    skip:int
    allowance:float
    chord:float
    layers:int

tools=[
    dict(id=i,diameter=d,ball=b,teeth=2,flute=h,length=l,holder=20.)
    for i,d,b,h,l in [(1,6.,False,19.,27.),(2,3.,True,18.,25.),(3,5.,False,32.,40.),(4,2.,True,17.,23.)]]
def begin(i):
    rpm,feed=[(9500,670),(12000,490),(8000,415),(14000,390)][i-1]
    return [f'T{i} M6',f'S{rpm} M3','M8',f'F{feed}']
END=['G0 Z5','M9','M5','G0 Z25','G0 X0 Y0']
R=33.
def envelope(field,p):
    tool=tools[p.tool-1]
    radius=tool['diameter']*.5+(0 if tool['ball'] else .115)
    n=math.ceil((R+radius+.62)/p.pitch)
    axis=np.arange(-n,n+1)*p.pitch
    key=sha(HERE/'design.py')[:12]
    variant='b' if p.face=='rear' else 'a'
    path=CACHE/f'{key}-{p.face}-{radius}-{p.pitch}-{variant}.npy'
    if not path.exists():
        x,y=np.meshgrid(axis,axis)
        if p.face=='rear':
            d,e=rim_distance(x,-y)
            z=-bottom(x,-y)+2*np.minimum(d,0)+.006*smooth((1.7-d)/1.5)
        else:
            z=field.top(x,y)-H
        z=np.maximum(z,-15.50).astype('f4')
        m=math.ceil(radius/p.pitch)
        j,i=np.mgrid[-m:m+1,-m:m+1]*p.pitch
        sq=radius**2-i*i-j*j
        disk=sq>=-1e-10
        sag=np.sqrt(np.maximum(sq,0))-radius if tool['ball'] else None
        def stripe(a):
            b=min(len(z),a+112)
            start=max(0,a-m)
            chunk=nd.grey_dilation(z[start:b+m],footprint=disk,structure=sag,mode='nearest')
            return chunk[a-start:b-start].copy()
        with ThreadPoolExecutor(12) as pool:
            grid=np.vstack(list(pool.map(stripe,range(0,len(z),112))))
        np.save(path,grid,allow_pickle=False)
    else:
        grid=np.load(path,allow_pickle=False)
    m=math.ceil((32.2 if p.face=='front' else R)/(p.pitch*p.skip))
    ids=n+np.arange(-m,m+1)*p.skip
    return axis,axis[ids],grid[ids]+p.allowance

def raster(field,p):
    x,rows,z=envelope(field,p)
    pre=begin(p.tool)
    lines=[f'({p.face.upper()}  T{p.tool} STEP {p.pitch*p.skip:.3f})',*pre]
    for k,depth in enumerate(np.linspace(-15.5/p.layers,-15.5,p.layers)):
        lines.extend([f'(LEVEL {k+1})',f'G0 X{x[0]:.4f} Y{rows[0]:.4f}',
                      'G0 Z2',f'G1 Z{max(depth,z[0,0]):.4f} F190',pre[-1]])
        for i,y in enumerate(rows):
            row=np.maximum(z[i],depth)
            if i!=0: lines.append(f'G1 Y{y:.4f} Z{row[-1 if i%2 else 0]:.4f}')
            curve=np.asarray(LineString(np.c_[x,row]).simplify(p.chord,preserve_topology=False).coords)
            for u,h in (curve[::-1] if i%2 else curve)[1:]:
                lines.append(f'G1 X{u:.4f} Z{h:.4f}')
        lines.append('G0 Z5')
    lines.extend(END[1:])
    return lines

def cross_finish(field,p):
    # The scallop on a steep wall grows with the component of slope
    # perpendicular to the rows. Recross those regions along the gradient.
    x,_,z=envelope(field,Scan('front',4,p.pitch,1,p.allowance,p.chord,1))
    y=np.arange(-(len(z)//2),len(z)//2+1)*p.pitch
    op=['(BUD AND PETAL WALLS / CROSS FINISH)',*begin(p.tool)]
    for i in range(0,len(x),p.skip):
        if abs(x[i])>25:continue
        row=z[:,i]
        steep=(np.abs(np.gradient(row,p.pitch))>1.65)&(np.hypot(y,x[i])<24)
        mask=nd.maximum_filter1d(steep.astype('i1'),size=69,mode='constant')
        spans=np.flatnonzero(np.diff(np.r_[0,mask,0])).reshape(-1,2)
        for a,b in spans:
            curve=LineString(np.c_[y[a:b],row[a:b]]).simplify(p.chord,preserve_topology=False).coords
            op.extend([f'G0 X{x[i]:.4f} Y{curve[0][0]:.4f}','G0 Z1',f'G1 Z{curve[0][1]:.4f} F180',begin(p.tool)[-1]])
            op.extend(f'G1 Y{v:.4f} Z{h:.4f}' for v,h in curve[1:])
            op.append('G0 Z3')
    op.extend(END[1:])
    return op

def offset_profile(radius):
    # Preserve every concave junction. A general polygon buffer may simplify
    # the inner arcs before doing the offset. Use tangents for the valleys
    # and trace the true cutter radius around convex vertices.
    loop=boundary()
    delta=np.roll(loop,-1,axis=0)-loop
    unit=delta/np.linalg.norm(delta,axis=1)[:,None]
    normals=np.c_[unit[:,1],-unit[:,0]]
    prev=np.roll(normals,1,axis=0)
    out=[]
    for pt,a,b in zip(loop,prev,normals):
        angle=math.atan2(a[0]*b[1]-a[1]*b[0],a@b)
        if angle<=0:
            out.append(pt+radius*(a+b)/(1+a@b))
        else:
            for t in np.linspace(0,angle,1+math.ceil(angle/.002)):
                out.append(pt+radius*np.array(rotate(*a,t)))
    xy=np.asarray(out)*[1,-1]
    assert LineString(np.vstack((xy,xy[0]))).is_simple
    xy=np.roll(xy,-xy[:,0].argmax(),axis=0)
    return np.vstack((xy,xy[0]))

def profile():
    """Open the six radial slots and consume the offcut from outside in."""
    poly=Polygon(boundary()*[1,-1])
    assert poly.is_valid
    radius=tools[2]['diameter']/2
    def loop(offset):
        shape=poly.buffer(radius+offset,quad_segs=24)
        assert shape.geom_type=='Polygon' and not shape.interiors
        shape=shape.simplify(.022)
        xy=np.asarray(shape.exterior.coords)[:-1]
        xy=np.roll(xy,-xy[:,0].argmax(),axis=0)
        assert xy[0,0]>R
        return np.vstack([xy,xy[:1]])
    def cut(points,depth):
        lines=[f'G0 X37 Y{points[0,1]:.6f}', 'G0 Z2',f'G1 Z{depth:.5f} F240','F415']
        lines.extend(f'G1 X{x:.6f} Y{y:.6f}' for x,y in points)
        lines+=['G1 X37','G0 Z5']
        return lines
    paths=[loop(o) for o in (7.4,5.6,3.8,2.,.13)]
    lines=['(REAR PERIMETER)',*begin(3)]
    for z in np.linspace(-11.5,-H,14):
        for pts in paths:
            lines.extend(cut(pts,z))
    lines.extend(cut(offset_profile(radius),-H))
    lines.extend(END[1:])
    return lines

def run():
    check=json.loads((OUT/'check.json').read_bytes())
    assert sha(OUT/'rose.step')==check['step_hash'] and sha(OUT/'rose.stl')==check['stl_hash']
    assert sha(HERE/'design.py')==check['design']
    f=Field()
    lines=['(AXIS SIMULATION ONLY / ONE PIECE ROSE / BRASS / 66 x 31)',
           '(STEP SHA256 '+check['step_hash']+')','G21 G90 G17 G94','G0 Z25']
    ops=[]
    def add(op,face,tool,stepover,stock):
        ops.append(dict(face=face,tool=tool,start=len(lines)+1,end=len(lines)+len(op),stepover=stepover,allowance=stock))
        print(face,'T',tool,'lines',len(op),flush=True)
        lines.extend(op)
    for p in [Scan('rear',1,.1,19,.22,.020,11),Scan('rear',2,.06,2,.004,.002,1),None,
              Scan('front',1,.1,19,.22,.020,11),Scan('front',2,.06,6,.088,.007,1),Scan('front',4,.02,5,.005,.0027,1)]:
        if p is None:
            add(profile(),'perimeter',3,1.8,0)
            lines.append('AXIS_FLIP_X')
        else:
            add(raster(f,p),p.face,p.tool,p.pitch*p.skip,p.allowance)
    add(cross_finish(f,p),'cross',4,p.pitch*p.skip,p.allowance)
    lines.append('M30')
    setup=dict(material='brass',density=8.55,kc=700.,width=66.,depth=66.,round=True,height=H,pitch=.125,
               rapid=6500.,accel=450.,jaw=0.,bonded=True,parallels=False,precise_arcs=True,
               tolerance=dict(rough_stock_mm=.26,over_mm=.02,left_mm=.05),tools=tools)
    code='\n'.join(lines)+'\n'
    print('total',len(lines),len(code),flush=True)
    assert len(lines)<500000 and len(code)<16000000
    h=0xcbf29ce484222325
    for b in (OUT/'rose.stl').read_bytes():
        h=((h^b)*0x100000001b3)&0xffffffffffffffff
    save(OUT/'cam.json',dict(setup=setup,code=code,source_id=h,operations=ops,step_sha256=check['step_hash']))
if __name__=='__main__':run()
