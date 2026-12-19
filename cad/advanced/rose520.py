"""Recompute brass rose finishing Z against the actual two-sided triangle shell."""
from plan_axis520 import *
import re
def project_ball(a,xyz,reverse,radius,height):
    result=[]
    for i in range(0,len(xyz),66000):
        rays=[[x,-y,-height-z-radius,0,0,-1] if reverse else [x,y,z+radius,0,0,1] for x,y,z in xyz[i:i+66000]]
        delta=a(op='ball_contacts',radius=radius+.00035,rays=rays)
        result.extend([0. if t is None else t for t in delta])
    return np.array(result)
def stage(a,lines,r,rear,height):
    xyz=[]
    ids=[]
    x=y=z=0.
    for i,s in enumerate(lines):
        if not s.startswith(('G0 ','G1 ')):continue
        p={t:float(v) for t,v in re.findall(r'([XYZ])([0-9.\-]+)',s)}
        x,y,z=p.get('X',x),p.get('Y',y),p.get('Z',z)
        if s.startswith('G1 ') and 'Z' in p and z<.02:
            xyz.append([x,y,z]);ids.append(i)
    pos=np.asarray(xyz)
    shift=project_ball(a,pos,rear,r,height)
    # The fine passes may approach up to .02 mm closer than the raster
    # envelope. Keep the existing clearance over empty space and silhouettes.
    pos[:,2]+=np.maximum(shift,-.020)
    ids=np.asarray(ids)
    pairs=np.flatnonzero(np.diff(ids)==1)
    extra=np.zeros(len(pos))
    for f in (.5,.25,.75):
        use=pairs if f==.5 else pairs[np.linalg.norm(pos[pairs,:2]-pos[pairs+1,:2],axis=1)>.18]
        mid=pos[use]*(1-f)+pos[use+1]*f
        dz=project_ball(a,mid,rear,r,height)
        np.maximum.at(extra,use,dz)
        np.maximum.at(extra,use+1,dz)
    pos[:,2]+=extra
    for i,(_,_,z) in zip(ids,pos):
        lines[i]=re.sub('Z[-0-9.]+',f'Z{z:.6f}',lines[i])
    print('corrected',r,rear,len(ids),shift.min(),shift.max(),max(extra),flush=True)
    return lines

def generate(a):
    j=source('rose')
    a(op='load',**j)
    m=read(folder('rose')/'cam.json')
    assert j['code']==m['code']
    nc=j['code'].splitlines()
    edits=[]
    for op in m['operations']:
        if op['face'] not in ['rear','front','cross'] or op['tool']!=(2 if op['face']=='rear' else 4):continue
        b,e=op['start']-1,op['end']
        part=nc[b:e]
        new=stage(a,part,1.5 if op['face']=='rear' else 1.,op['face']=='rear',j['setup']['height'])
        assert len(new)==e-b
        nc[b:e]=new
    j['code']='\n'.join(nc)+'\n'
    return j
if __name__=='__main__':
    a=Replay(BASE)
    try:evaluate('rose',generate(a),a,'surface')
    finally:a.close()
