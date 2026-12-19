"""One-piece open brass rose, model coordinates in mm, foot Z=0."""
import math
import numpy as np
from scipy import ndimage as nd, optimize
from scipy.interpolate import make_interp_spline, BSpline
from pathlib import Path
import hashlib,json

ROOT=Path(__file__).resolve().parents[2]
HERE=Path(__file__).resolve().parent
OUT=ROOT/'cad/advanced/models/rose'
CACHE=ROOT/'build/rose-dev'
REPORT=ROOT/'reports/rose'
H=31.
D=64.
A=math.pi/6
C=23.
TIP=9.
FILLET=3.80
TWIST=.009
G=C*math.cos(A)+math.sqrt((TIP+FILLET)**2-(C*math.sin(A))**2)
BETA=math.atan2(G*math.sin(A),G*math.cos(A)-C)
BREAK=TIP*BETA/(TIP*BETA+FILLET*(BETA-A))
RHEX=16.
CORE_CLOCK=-.175
def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()
def save(path,item):
    path.write_text(json.dumps(item,ensure_ascii=False,indent=2,allow_nan=False)+'\n',encoding='utf8')
def smooth(t):
    t=np.clip(t,0,1)
    return t*t*(3-2*t)
def rotate(x,y,theta):
    return x*np.cos(theta)-y*np.sin(theta),x*np.sin(theta)+y*np.cos(theta)

def outline(v,j=0):
    """Six free outer petals. Arc fillets leave space for the perimeter end mill."""
    u=np.abs(v)
    phi=u*BETA/BREAK
    q=BETA-np.pi-(BETA-A)*(u-BREAK)/(1-BREAK)
    x=np.where(u<=BREAK,C+TIP*np.cos(phi),G*math.cos(A)+FILLET*np.cos(q))
    y=np.where(u<=BREAK,TIP*np.sin(phi),G*math.sin(A)+FILLET*np.sin(q))
    return rotate(x,np.sign(v)*y,2*A*j+TWIST*(np.hypot(x,y)-32))

def coords(index,u,v):
    u,v=np.broadcast_arrays(u,v)
    if index<6:
        x,y=outline(v*2-1)
        # Clock the inner hexagon toward the twisted root. Unclocked rulings
        # become tangent to the tight fillet and can fold over in projection.
        a,b=rotate(RHEX*math.cos(A),RHEX*(v-.5),CORE_CLOCK)
        return rotate((1-u)*a+u*x,(1-u)*b+u*y,index*2*A)
    return center_map(index,u,v)

def center_map(index,u,v):
    phi=(index-6)*4*A
    return rotate(RHEX*.5*(u+v),RHEX*math.cos(A)*(v-u),phi+A+CORE_CLOCK)

def rim_distance(x,y):
    r=np.hypot(x,y)
    a=np.arctan2(y,x)-TWIST*(r-32)
    p=abs(np.mod(a+A,2*A)-A)
    t,v=r*np.cos(p),r*np.sin(p)
    d=np.where(np.arctan2(v,t-C)<BETA,TIP-np.hypot(t-C,v),
        np.hypot(t-G*math.cos(A),v-G*math.sin(A))-FILLET)
    edge=14.24+.34*np.sin(9*a+1.3)+.42*np.sin(5*a+.3)+.23*np.sin(15*a+.3)
    return d,edge

def bottom(x,y):
    r=np.hypot(x,y);a=np.arctan2(y,x)
    start=np.maximum(r-6.8,0)
    h=(np.sqrt(start*start+3.24)-1.8)*.90
    d=np.maximum(r-14,0)
    h-=.447*(np.sqrt(d*d+9)-3)
    flutes=np.cos(6*a-.10*r+2.20)
    ridge=smooth((r-7)/11)*smooth((32-r)/9)
    relief=h-ridge*(1.38*flutes+.49*np.cos(12*a-.16*r)+.22*np.sin(3*a))
    d,edge=rim_distance(x,y)
    blend=(1-np.clip(d/6.8,0,1))**2
    return relief*(1-blend)+blend*edge
    
def petals(x,y):
    r0=np.hypot(x,y)
    # Stagger the crest positions and tilt each side of a petal independently.
    X=x-.63*np.exp(-(r0/10)**2)+.38*np.sin(y/5.4)+.18*np.sin((x-y)/5.2)
    Y=y+.32-.28*np.sin(x/4.6)+.27*np.sin((x+2*y)/6)
    r=np.hypot(X,Y)
    a=np.arctan2(Y,X)
    z=15.12+2.85*smooth((18-r)/14)
    rng=np.random.default_rng(719)
    for count,phase,rim,half,peak,slope in [
        (5,32,19.35,58,24.45,4.2),
        (4,5,13.86,71,27.05,4.28),
        (3,57,8.45,86,29.44,4.47),
    ]:
        for j in range(count):
            theta=np.deg2rad(phase+360*j/count+rng.uniform(-5,5))
            sz=rim+rng.uniform(-.62,.62)
            u=(np.mod(a-theta+np.pi,2*np.pi)-np.pi)/np.deg2rad(half*rng.uniform(.93,1.06))
            t=rng.uniform(-1,1)
            crest=sz*(1-.345*u**2+.218*u)+.36*np.sin(5*u+3*t)+.235*np.cos(8*u+2*t)
            crest-=.51*np.exp(-((u-.35*t)/.18)**2)
            k=r-crest
            lip=peak+rng.uniform(-.6,.6)-5.8*u*u+.55*np.sin(6*u+t*3)-.68*u
            fall=np.sqrt(k*k+.31**2)-.31
            z=np.maximum(z, lip-fall*slope*(1+.19*np.tanh(k))-12*smooth((abs(u)-.68)/.35))
    # Inner scroll, piercing the centre with a curled bud.
    b=np.mod(a+1.4,2*np.pi)
    for turns in (-1,0,1):
        v=b+turns*math.tau
        k=r-(1.02+.649*v)
        ridge=30.65-.028*(v-2.8)**2-5.65*(np.sqrt(k*k+.19)-.43)
        z=np.maximum(z,ridge-9*smooth((-v-.35)/1.5)-9*smooth((v-8.25)/2))
    # A separate scalloped lip on each open outer petal.
    alpha=np.arctan2(y,x)
    j=np.floor((alpha+A)/(2*A))
    p=alpha-2*A*j
    u=r0*np.sin(p)/TIP
    t=r0*np.cos(p)
    wobble=np.sin(1.8*j+2*u)
    swell=26.3+1.32*u-2.22*u*u+.55*np.sin(j*3+4*u)
    k=t-swell
    flare=20.6+1.35*wobble-.88*u+1.4*np.sin(3*u+.45*j)-.55*np.exp(-((u-.38)/.23)**2)
    surface=flare-1.65*(np.sqrt(k*k+1.3)-1.14)*np.where(k<0,1.38,.47)
    edge=16.92+1.15*wobble+.72*np.sin(3*u+.38*j)
    z=np.maximum(z,np.maximum(surface,edge-8*(1-smooth((t-21)/4.5)))-12*smooth((abs(p)-.315)/.21))
    d,edge=rim_distance(x,y)
    transition=1-(1-np.clip(d/4.25,0,1))**2
    z=np.maximum(z,16.42)
    return (edge+1.54)*(1-transition)+z*transition

class Field:
    def __init__(self,step=.12):
        n=math.ceil(35/step)
        self.step=step
        self.n=n
        x=np.arange(-n,n+1)*step
        xx,yy=np.meshgrid(x,x)
        raw=petals(xx,yy)
        raw=nd.gaussian_filter(raw,.248/step)
        radius=1.27
        k=int(radius/step)
        j,i=np.mgrid[-k:k+1,-k:k+1]*step
        sq=radius**2-i*i-j*j
        sag=np.sqrt(np.maximum(sq,0))-radius
        rolled=nd.grey_closing(raw,footprint=sq>=0,structure=sag)
        z=nd.gaussian_filter(rolled,.191/step)
        self.upper=nd.spline_filter(z)
        j,i=np.unravel_index(z.argmax(),z.shape)
        self.shift=0.
        opt=optimize.minimize(lambda pt:-self.top(*pt),[x[i],x[j]],method='Nelder-Mead')
        self.peak=opt.x
        self.shift=H+opt.fun
    def top(self,x,y):
        sp=np.shape(x)
        pts=np.array([y,x]).reshape(2,-1)/self.step+self.n
        return nd.map_coordinates(self.upper,pts,order=3,mode='nearest',prefilter=False).reshape(sp)+self.shift


def boundary(n=960):
    v=np.linspace(-1,1,n,endpoint=False)
    return np.vstack([np.column_stack(outline(v,j)) for j in range(6)])
