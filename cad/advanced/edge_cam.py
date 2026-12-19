"""Circular 45-degree edges and through keyways for the catalogue solids.

Cut the rear while it is exposed, then flip the remaining material once.
All paths are for the offline simulator, in the active work coordinate frame.
"""
from math import acos, ceil, cos, sin, tau


def circle(radius,feed,x=0.,y=0.):
    # Bound chordal deviation to 0.0006 mm without consuming the high
    # precision arc budget that the original bore paths use.
    count=ceil(tau/(2*acos(1-.0006/radius)))
    for i in range(1,count+1):
        a=tau*i/count
        yield f'G1 X{x+radius*cos(a):.5f} Y{y+radius*sin(a):.5f}'+(f' F{feed}' if i==1 else '')


def finish_edges(key, job):
    if key not in ('barrel','gear','impeller'):
        return job
    setup=job['setup']
    tools=setup['tools']
    height=setup['height']
    side={'gear':(12.,8.,3.3,3.,3.), 'barrel':(13.,8.,3.3,5.,9.),
          'impeller':(8.,5.,2.3,2.5,1.)}
    bore,width,reach,dia,back=side[key]
    limit=height-back+.1
    end_id=len(tools)+1
    # The gear already has a smaller end mill tracing the through slot.
    if key!='gear':
        tools.append(dict(id=end_id,diameter=dia,flute=limit+1,length=limit+9,
                          holder=18,ball=False,teeth=2))
    v_id=len(tools)+1
    tools.append(dict(id=v_id,diameter=3.4 if key=='impeller' else 4.,flute=7,
                      length=height+5,holder=18,profile='v',angle=90.,tip=.2,teeth=2))
    if key!='impeller':
        tools.append(dict(id=v_id+1,diameter=1.6,flute=4,length=23,holder=18,
                          profile='v',angle=90.,tip=.2,teeth=2))

    def paths(rear):
        # Start in the existing bore. Avoid cutting beneath the front
        # roughing core. Overlap the two keyway cuts by 0.1 mm.
        sy=-1 if rear else 1
        name='B' if rear else 'A'
        lines=[f'(KEYWAY {name})',f'T{end_id} M6','M3 S6800','M8','G0 Z3']
        half=width/2-dia/2-.008
        end=sy*(bore+reach-dia/2-.008)
        start=sy*(bore-dia)
        lines.append(f'G0 X{-half:.4f} Y{start:.4f}')
        depth=back if rear else limit
        n=ceil(depth/(dia*.5))
        for k in range(1,n+1):
            lines.extend([f'G1 Z{-k*depth/n:.5f} F65',f'G1 Y{end:.4f} F230',
                          f'G1 X{half:.4f}',f'G1 Y{start:.4f}',f'G1 X{-half:.4f}'])
        if key=='gear':
            lines=[]
        else:
            lines.extend(['G0 Z25','M9','M5'])
        lines.extend([f'(CHAMFER {name})',f'T{v_id} M6','M3 S7800','M8'])

        def ring(r,depth,x=0.,y=0.):
            # The tip has a 0.1 mm flat radius. Leave 0.024 mm axially.
            lines.extend([f'G0 X{r+x:.5f} Y{y:.5f}',f'G1 Z{-depth+.024:.5f} F90',
                          *circle(r,390,x,y),'G0 Z3'])
        if key=='impeller':
            ring(bore-.5,1.05)
            ring(72.5,1.4 if rear else 33.1)
        elif key=='barrel':
            if rear:
                ring(60.5,1.4)
                ring(23.5,1.4)
            else:
                ring(12.5,1.4)
                ring(21.5,1.4)
                ring(48.5,6.9)
                ring(40.5,6.4)
                ring(60.5,65.4)
        else:
            ring(11.5,1.4)
            if not rear:
                ring(24.5,1.4)
                for i in range(8):
                    a=tau*(i+.5)/8
                    ring(2.5,13.1,41*cos(a),41*sin(a))
        if key=='gear' or (key=='barrel' and not rear):
            # Narrow nose to avoid the straight walls above the 1 mm bevels.
            lines.extend(['G0 Z25','M9','M5',f'(WEB {name})',f'T{v_id+1} M6','M3 S8500','M8'])
            if key=='gear':
                ring(25.1,3 if rear else 12)
                ring(55.9,3 if rear else 12)
            else:
                ring(24.1,10)
                ring(39.9,10)
        return '\n'.join(lines+['G0 Z25','M9','M5','G0 X0 Y0',''])

    code=job['code']
    if key=='impeller':
        # Open the back of the bore before the first flip. Keep a central
        # seat until the normal front roughing program reaches it.
        opening=['(REAR BORE)','T1 M6','M3 S7600','M8','G0 X0 Y0 Z3']
        opening.append(f'G1 Z{-back:.5f} F85')
        for r in (1.7,3.35,5.,5.985):
            opening.extend([f'G1 X{r} F250',*circle(r,350)])
        opening.append('G1 X0')
        opening.extend(['G0 Z25','M9','M5',''])
        i=code.index('(OP A ')
        code=code[:i]+'\n'.join(opening)+'AXIS_FLIP_X\n'+code[i:]
    assert code.count('AXIS_FLIP_X')==1 and code.endswith('M30\n')
    job['code']=code[:-4].replace('AXIS_FLIP_X',paths(True)+'AXIS_FLIP_X')+paths(False)+'M30\n'
    job['edge_tools']={'bevel':v_id}
    if key!='gear':
        job['edge_tools'].update(keyway=end_id,key_depth=limit)
    if key!='impeller':
        job['edge_tools'].update(web=v_id+1)
    return job
