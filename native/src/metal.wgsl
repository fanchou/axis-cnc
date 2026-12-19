struct Scene {
    lens:vec4f,
    view:mat4x4f,
    sun:mat4x4f,
    eye:vec4f,
    tip:vec4f,
    params:vec4f,
    axes:vec4f,
    status:vec4f,
    models:array<mat4x4f,34>,
    stock_finish:vec4f,
}
@group(0) @binding(0) var<uniform> s:Scene;
@group(0) @binding(1) var shadow:texture_depth_2d;
@group(0) @binding(2) var shadow_sampler:sampler_comparison;
@group(0) @binding(3) var lettering:texture_2d<f32>;
@group(0) @binding(4) var label_sampler:sampler;

struct Input {
    @location(0) p:vec3f,
    @location(1) n:vec3f,
    @location(2) material:f32,
    @location(3) ao:f32,
    @builtin(instance_index) index:u32,
    @builtin(vertex_index) vertex:u32,
}
struct Output {
    @builtin(position) clip:vec4f,
    @location(0) world:vec3f,
    @location(1) normal:vec3f,
    @location(2) local:vec3f,
    @location(3) mat:f32,
    @location(4) ao:f32,
}
@vertex fn depth_main(v:Input)->@builtin(position) vec4f {
    if v.material>=40. && v.material<44. {return vec4f(2.,2.,2.,1.);}
    return s.sun*s.models[v.index]*vec4f(v.p,1);
}
@vertex fn vs(v:Input)->Output {
    var o:Output;
    let model=s.models[v.index];
    var local=v.p;
    if v.index==8u {

        let seed=f32(v.vertex/24u);
        let u=fract(s.params.x*4.+seed*.382);
        let dir=vec2f(cos(seed*2.4),sin(seed*2.4));
        local+=vec3f(dir*(s.params.w+u*(5.+3.*cos(seed))),u*(27.+8.*sin(seed*5.))-35.*u*u);
    }
    let p=model*vec4f(local,1);
    o.world=p.xyz;
    o.clip=s.view*p;
    o.normal=model[0].xyz*v.n.x/dot(model[0].xyz,model[0].xyz)+model[1].xyz*v.n.y/dot(model[1].xyz,model[1].xyz)+model[2].xyz*v.n.z/dot(model[2].xyz,model[2].xyz);
    o.local=v.p;
    o.mat=v.material;
    o.ao=v.ao;
    return o;
}

// Broad ceiling panels, dark tooling and the paired work lights reflected in
// satin steel. Directions are in the fixed workshop frame.
fn boxlight(v:f32,b:f32,w:f32,edge:f32)->f32 {
    return 1.-smoothstep(w,w+edge,abs(v-b));
}
fn reflected_light(r:vec3f,blur:f32)->vec3f {
    let top=smoothstep(-.16,.86,r.z);
    let az=dot(r.xy,vec2f(.805,-.593));
    let rail=dot(r.xy,vec2f(.593,.805));
    var c=mix(vec3f(.044,.057,.073),vec3f(.60,.65,.70),top);
    let silver=vec3f(.95,.987,1.);
    c+=silver*boxlight(abs(az),.67,.075,blur)*.49;
    c+=silver*boxlight(rail,-.26,.047,blur*.6)*.79;
    c+=silver*boxlight(r.z,.10,.038,blur)*.32;
    c+=vec3f(.97,.94,.88)*boxlight(az,-.03,.115,blur)*.48;
    c*=1.-.70*boxlight(az,.376,.11,blur*.79);
    c+=silver*.74*boxlight(abs(rail),.65,.016,blur*.31)*smoothstep(-.4,.43,r.z);
    return c;
}
fn grain(p:vec2f)->f32 {
    return fract(52.982*fract(dot(p,vec2f(.06711056,.00583715))))-.5;
}
// Integrate soft, elongated lights over a reflection footprint. Grazing
// angles and small features cover more directions per pixel. Widening
// those lobes avoids undersampling a thin studio strip on a curved part.
fn softbox(r:vec3f,axis:vec3f,across:vec3f,spread:f32)->f32 {
    let a=1.-clamp(dot(axis,r),-1.,1.);
    let b=dot(across,r);
    let t=(a*4.6+b*b*22.)/spread;
    return 1./(1.+t*t);
}
fn work_light(r:vec3f,spread:f32)->vec3f {
    let sky=smoothstep(-.63,.89,r.z);
    var light=mix(vec3f(.048,.059,.073),vec3f(.67,.72,.76),sky);
    let key=softbox(r,normalize(vec3f(-.75,-.31,.58)),normalize(vec3f(.58,0.,.75)),spread);
    let rim=softbox(r,normalize(vec3f(.36,.67,.62)),normalize(vec3f(.67,-.36,0.)),spread);
    let fill=softbox(r,normalize(vec3f(.92,-.38,.04)),normalize(vec3f(.38,.92,0.)),spread);
    let low=softbox(r,normalize(vec3f(-.23,-.95,-.21)),normalize(vec3f(0.,-.21,.95)),spread);
    light+= (key*vec3f(1.44,1.36,1.21)+rim*vec3f(1.13,1.25,1.38)+
        fill*vec3f(1.07,1.12,1.2)+low*vec3f(.49,.51,.53))/sqrt(spread);
    return light;
}
// A broad studio sweep reflected by the formed shell. The shutter softboxes
// have fixed world positions so glints travel correctly as the camera orbits.
fn booth(r:vec3f, p:vec3f, blur:f32)->vec3f {
    let a=normalize(r+p*.00018);
    let f=vec3f(.91,.964,1.);
    let z=a.z;
    let az=dot(a.xy,vec2f(.946,.325));
    var c=mix(vec3f(.061,.085,.113),vec3f(.42,.48,.54),smoothstep(-.37,.79,z));
    c+=f*.68*boxlight(z,.6,.085,blur);
    c+=f*.65*boxlight(az,-.55,.127,blur)*smoothstep(-.46,.34,z);
    c+=f*.24*boxlight(az,-.36,.018,blur);
    c+=f*.33*boxlight(az,.68,.13,blur);
    c+=vec3f(1.,.971,.91)*.55*boxlight(az,.88,.056,blur);
    c*=1.-.73*boxlight(az,.145,.21,blur);
    return c;
}
fn ground_light(p:vec3f)->vec3f {
    let v=normalize(p-s.eye.xyz);
    let q=p.xy-vec2f(-125.,316.);
    let t=abs(q)-vec2f(935.,721.);
    let dist=length(max(t,vec2f(0.)))+min(max(t.x,t.y),0.);
    let contact=.18+.82*smoothstep(-152.,300.,dist);
    let penumbra=length(max(abs(q-vec2f(290.,216.))-vec2f(845.,642.),vec2f(0.)));
    let spread=exp(-penumbra*penumbra*.00000195);
    let sweep=1.-smoothstep(-.32,.16,v.z);
    let rim=exp(-abs(v.z+.076)*4.4);
    let back=mix(vec3f(.192,.247,.295),vec3f(.453,.511,.558),sweep);
    let pool=1.-smoothstep(600.,4900.,length(q+vec2f(1100.,850.)));
    var shade=back+vec3f(.162,.16,.154)*rim+vec3f(.188,.183,.178)*pool;
    shade*=1.-.32*spread;
    let foot=vec2f(clamp(round((p.x+111.)/795.),-1.,1.)*795.-111.,select(-313.,919.,p.y>303.));
    shade*=.32+.68*smoothstep(42.,149.,distance(p.xy,foot));
    let bin=abs(p.xy-vec2f(-2116.,315.));
    let box=length(max(bin-vec2f(198.),vec2f(0.)));
    shade*=.39+.61*smoothstep(-121.,342.,box);
    shade*=.46+.54*smoothstep(33.,114.,distance(bin,vec2f(212.,224.)));
    shade*=.77+.23*smoothstep(.0,504.,length(max(abs(p.xy-vec2f(-1460.,315.))-vec2f(244.,140.),vec2f(0.))));
    shade*=contact;
    return shade+grain(floor(p.xy*.37))*.013*pool;
}
fn panel(q:vec2f,legend:f32,dx:vec2f,dy:vec2f)->vec3f {
    let p=q*vec2f(1024.,640.);
    let x=p.x;let y=p.y;
    let dark=vec3f(.056,.11,.16);
    let accent=vec3f(.05,.75,.75);
    var bg=vec3f(.809,.841,.856);
    var ink=dark;
    if y<61. {
        bg=vec3f(.062,.174,.245);
        ink=vec3f(.92,.974,.99);
        if x<13.{bg=accent;}
    }else if y>569. {
        bg=select(vec3f(.17,.252,.304),vec3f(.065,.541,.597),x<128.);
        ink=vec3f(.94);
        if fract(x/128.)<.02 {bg=dark;}
    }else if y<117. {
        bg=vec3f(.68,.737,.782);
    }else if x<481.{
        let row=clamp(i32((y-122.)/67.),0,5);
        let iy=fract((y-122.)/67.);
        if row%2==0 {bg=vec3f(.94,.957,.965);}
        if x<92. {bg=vec3f(.54,.602,.65);}
        var value=s.status.y;
        if row<4 {value=s.axes[u32(row)];}
        if row==4 {value=s.status.x;}
        let ix=(x-146.)/43.;
        if ix>=0. && ix<7. && y>122. && y<524. {
            let digit=i32(abs(value)*select(100.,1.,row==5)/pow(10.,6.-floor(ix)))%10;
            let cell=vec2f(f32(max(digit-1,0)%3),f32(3-(digit+2)/3));
            let d=vec2f(fract(ix),iy);
            let uv=(vec2f(1800.,370.)+cell*76.+vec2f(38.)+(d-vec2f(.44,.5))*vec2f(39.,66.))/vec2f(2048.,1024.);
            let factor=vec2f(.45,.617);
            let weight=textureSampleGrad(lettering,label_sampler,uv,dx*factor,dy*factor).r;
            bg=mix(bg,dark,weight);
            if row<5 && abs(ix-4.91)<.075 && abs(iy-.79)<.048 {bg=dark;}
        }
        if value<0. && abs(x-116.)<13. && abs(iy-.5)<.044 {bg=dark;}
    }else if y<450. {
        bg=vec3f(.1,.169,.205);
        let v=p-vec2f(744.,283.);
        if min(abs(fract(v.x/40.)-.5),abs(fract(v.y/40.)-.5))<.018 {bg+=.047;}
        let theta=radians(s.status.x);
        let a=cos(radians(s.axes.w));
        let d=vec2f(v.x,v.y/a);
        let len=length(d);
        if len<132. {bg=vec3f(.2,.31,.355);}
        if abs(len-132.)<3. || abs(len-109.)<2. {bg=vec3f(.72,.83,.875);}
        let spoke=cos(atan2(d.y,d.x)*6.-theta*6.);
        if abs(spoke)*len<2.5 && len<122. {bg=accent;}
        if length(d-vec2f(cos(theta),sin(theta))*125.)<9.{bg=vec3f(1.,.59,.13);}
        if abs(v.y)<1.5||abs(v.x)<1.5 {bg+=vec3f(.26,.145,.135);}
    }else if y>517. && y<544. && x>520. && x<989. {
        bg=select(vec3f(.37,.43,.47),vec3f(.0,.56,.53),x<520.+469.*s.status.z);
    }
    return mix(bg,ink,legend);
}
fn heat(value:f32)->vec3f{
    let cold=mix(vec3f(.08,.24,.84),vec3f(.01,.73,.54),smoothstep(.0,.5,value));
    let warm=mix(vec3f(1.,.79,.05),vec3f(.94,.16,.03),smoothstep(.76,1.,value));
    return mix(cold,warm,smoothstep(.5,.77,value));
}
@fragment fn fs(v:Output)->@location(0) vec4f{
    let p=v.world;
    // A helper pixel can fall just outside a printed rectangle. Leave headroom
    // on both ends to avoid a wrapped derivative across the first column.
    let m=i32(floor(v.mat+.25));
    let labelUV=vec2f((v.mat-f32(m))*2.,v.ao);
    let dx=dpdx(labelUV);
    let dy=dpdy(labelUV);
    if m==43 {
        // A single optical layer, sorted after the solids. The environment
        // reflection moves with the viewer, the black frit with the door.
        let view=normalize(s.eye.xyz-p);
        let spec=booth(vec3f(-view.x,view.y,-view.z),p,.048);
        let edge=max(abs(v.local.x)/388.,abs(v.local.z-346.)/442.);
        let fresnel=pow(1.-abs(view.y),3.);
        let d=p.x-p.z*.46;
        let band=boxlight(d,-384.,82.,36.)+.58*boxlight(d,-266.,13.,8.);
        let tint=vec3f(.022,.091,.113)+spec*vec3f(.31,.373,.412);
        let a=.135+.075*band+.35*fresnel+.28*smoothstep(.968,1.,edge);
        return vec4f(tint+band*.277,a);
    }
    if m==47 {
        let stripe=(v.local.x+v.local.y)*.32;
        let mask=smoothstep(.39,.49,abs(fract(stripe)-.5))*(1.-smoothstep(.14,.42,fwidth(stripe)));
        return vec4f(mix(vec3f(.095,.61,.494),vec3f(.43,.94,.774),mask),1.);
    }
    if (m>=40 && m<=42) || m==26 {
        if m==26 {
            let offset=vec2f(0.,362./1024.);
            let factor=vec2f(.5,.625);
            let legend=textureSampleGrad(lettering,label_sampler,offset+factor*labelUV,dx*factor,dy*factor).r;
            return vec4f(panel(labelUV,legend,dx,dy),1.);
        }
        let coverage=smoothstep(.045,.87,textureSampleGrad(lettering,label_sampler,labelUV,dx*.78,dy*.78).r);
        if coverage<.004 {discard;}
        let tone=select(vec3f(.89,.912,.925),vec3f(.046,.071,.096),m==40);
        return vec4f(select(tone,vec3f(.578,.668,.742),m==42),coverage);
    }
    let eye=normalize(s.eye.xyz-p);
    let n0=normalize(v.normal+vec3f(0.,0.,.00001));
    let n=select(-n0,n0,dot(n0,eye)>0.);
    let radial=length(v.local.xy);
    let stepSize=fwidth(radial);
    let reflectionFootprint=min(1.,length(fwidth(n0)));
    let obj=s.sun*vec4f(p+n*.32,1.);
    let uv=obj.xy*vec2f(.5,-.5)+.5;
    var lit=0.;
    for(var i=-1;i<=1;i++){
        for(var j=-1;j<=1;j++){
            lit+=textureSampleCompareLevel(shadow,shadow_sampler,uv+vec2f(f32(i),f32(j))*.00062,obj.z-.00065)/9.;
        }
    }
    lit=select(1.,lit,all(uv>vec2f(0.)) && all(uv<vec2f(1.)));

    if m==11 {
        if s.eye.w==3. {return vec4f(ground_light(p),1.);}
        if s.eye.w==0. {
            let studio=1.-smoothstep(0.,195.,length(v.local.xy));
            return vec4f((.42+.58*lit)*mix(vec3f(.052,.064,.08),vec3f(.235,.265,.305),studio),1.);
        }
        let q=max(abs(p.xy-vec2f(0.,40.))-vec2f(513.,380.),vec2f(0));
        let ao=smoothstep(.0,230.,length(q));
        let pool=1.-smoothstep(350.,2300.,length(p.xy));
        let intensity=(.56+.44*lit)*(.34+.66*ao);
        let g=abs(fract((p.xy+vec2f(150.,528.))/972.+.5)-.5)*972.;
        let seam=1.-smoothstep(.75,2.7,min(g.x,g.y));
        let concrete=grain(floor(p.xy*0.45))*.033+grain(floor(p.xy*.105))*.012;
        return vec4f((mix(vec3f(.032,.043,.06),vec3f(.29,.329,.357),pool)+concrete-seam*.065)*intensity,1.);
    }
    if m==30 {
        let sheen=pow(1.-abs(dot(n,eye)),2.);
        let foam=grain(floor(v.local.xz*2.7+vec2f(0.,s.params.x*31.)));
        return vec4f(vec3f(.82,.925,.98)+.18*sheen+.11*foam,.39+.33*sheen+.23*foam);
    }
    if m==16 {return vec4f(.96,.996,1.,1.);}
    if m==9 {return vec4f(.01,.74,.74,1.);}
    if m==14 {return vec4f(.99,.49,.10,1.);}
    if m==15 {return vec4f(.1,.44,.93,1.);}
    if m==36 {return vec4f(select(select(vec3f(.22,.84,1.),vec3f(.24,1.,.702),s.status.w>0.),vec3f(1.,.095,.017),s.status.w<0.),1.);}
    if m>=27 && m<=29 {
        let on=select(select(28,27,s.status.w>0.),29,s.status.w<0.);
        let lens=array<vec3f,3>(vec3f(.035,1.,.58),vec3f(1.,.64,.025),vec3f(1.,.064,.04))[m-27];
        return vec4f(lens*select(.37,.97,m==on)+.11*abs(n.x)+.032*sin(v.local.z*1.93),1.);
    }
    let light=normalize(vec3f(-.57,-.82,1.));
    let k1=normalize(vec3f(-323.,-178.,380.)-p);
    let k2=normalize(vec3f(301.,172.,284.)-p);
    let centre=1.-smoothstep(139.,635.,length(p*vec3f(.87,.92,1.04)));
    let overhead=clamp(n.z*.5+.5,0.,1.);
    let accent=max(dot(n,k1),0.)*.27+max(dot(n,k2),0.)*.22;
    let fill=.47+.16*overhead+.22*max(dot(n,light),0.)+.11*max(dot(n,normalize(vec3f(1.,-.8,.14))),0.);
    let diffuse=fill+.085*overhead+centre*(accent+.085);
    let rim=pow(max(1.-abs(dot(eye,n)),0.),4.);
    let reflection=reflect(-eye,n);
    let brush=grain(floor(vec2f(v.local.x*.032+v.local.y*.025,(v.local.z+v.local.y*.018)*3.7)));
    let textureNoise=grain(floor(vec2f(v.local.x+v.local.y*.414,v.local.z-v.local.y*.8)*3.8));
    var env=reflected_light(reflection,select(.155,.067,m==2 || m==13 || m==1 || m==7));
    if (m>=31 && m<=37) || m==44 {
        let height=smoothstep(-1100.,1575.,p.z);
        let key=max(0.,dot(n,normalize(vec3f(.51,-.86,1.08))));
        let bounce=max(0.,dot(n,normalize(vec3f(-.76,-.85,.11))));
        let soft=booth(reflection,p,select(.16,.037,m==32));
        let lighting=.34+.086*overhead+.26*height+.33*key+.126*bounce;
        var c=vec3f(.938,.958,.97)*lighting+soft*.064;
        switch m {
            case 32: {
                let band=boxlight(p.x-p.z*.46,-384.,82.,36.)+.58*boxlight(p.x-p.z*.46,-266.,13.,8.);
                c=vec3f(.017,.033,.046)+soft*vec3f(.252,.268,.29)+.04*height+band*.047;
            }
            case 33: {c=vec3f(.46,.481,.49)*lighting+.46*soft+.015*brush;}
            case 34: {c=vec3f(.128,.156,.182)*lighting+.073*soft;}
            case 35: {c=vec3f(.042,.052,.062)*lighting+.022*soft;}
            case 37: {c=vec3f(.19,.22,.249)*lighting+.189*soft;}
            case 44: {c=vec3f(.083,.307,.442)*lighting+.085*soft;}
            default: {}
        }
        c+=rim*select(.15,.32,m==32);
        c*=.78+.22*lit;
        return vec4f(c+grain(v.clip.xy)*.009,1.);
    }
    var base=vec3f(.63,.666,.696);
    var intensity=.64;
    var detail=0.;
    switch m {
        case 13:{
            base=vec3f(.718,.748,.77);
            intensity=.47;
            env=env*.79+.038;
            let dir=normalize(vec3f(v.local.xy,.0001));
            let brushed=pow(abs(dot(dir,normalize(vec3f(eye.xy,.001)))),5.);
            let marks=cos(radial*6.5)*.025*(1.-smoothstep(.3,1.2,stepSize));
            detail=(brushed*.23-.091+marks)*abs(n.z)+.012*sin(v.local.z*14.);
        }
        case 1,46:{
            // Tool marks come from stock samples. A radial or Z-periodic
            // texture here would invent cuts even on a pristine blank.
            base=s.stock_finish.rgb;
            intensity=s.stock_finish.a;
            let tint=base/max(.01,max(max(base.r,base.g),base.b));
            let spread=1.+max(.0,.47-intensity)*2.+reflectionFootprint*3.;
            let studio=work_light(normalize(reflection+v.world*.0006),spread);
            env=studio*mix(vec3f(1.),tint,.79);
            if intensity<.15 {detail=.018*textureNoise;}
            if s.params.y>0. && m==1{
                let depth=clamp(1.+v.local.z/s.params.z,0.,1.);
                let error=clamp(0.5+v.ao*0.5/max(.01,s.params.y-1.),0.,1.);
                return vec4f((.75+.25*lit)*heat(select(depth,error,s.params.y>1.))*diffuse,1.);
            }
        }
        case 3:{base=vec3f(.167,.202,.24);intensity=.11;}
        case 4,12:{base=vec3f(.038,.051,.069);intensity=.037;}
        case 5:{base=vec3f(.822,.843,.854);intensity=.095;}
        case 6:{base=vec3f(.98,.243,.046);intensity=.075;}
        case 7:{base=vec3f(.96,.673,.213);intensity=.43;env*=vec3f(1.08,.77,.31);}
        case 8:{base=vec3f(1.,.704,.066);intensity=.029;}
        case 10:{base=vec3f(.304,.36,.413);intensity=.165;}
        case 17:{base=vec3f(.466,.505,.531);intensity=.54;}
        case 18:{
            // Long grained stainless covers and fine oil streaks.
            base=vec3f(.416,.445,.46);intensity=.47;
            let streak=sin(v.local.x*.036+v.local.y*.041+v.local.z*.020);
            detail=.044*brush+.034*streak;
        }
        case 38:{base=vec3f(.218,.262,.294);intensity=.34;env=env*.64+.067;detail=.015*brush;}
        case 45:{
            base=vec3f(.195,.247,.273);
            intensity=.036;
            detail=.028*textureNoise+.009*grain(v.clip.xy);
        }
        case 39:{
            base=vec3f(.62,.663,.696);intensity=.33;
            let u=p.x*.72+p.y*.58;
            let strip=sin(.011*u+.005*p.z)+.31*sin(.034*u);
            detail=.018*brush+.046*strip;
        }
        case 19:{base=vec3f(.087,.108,.133);intensity=.062;detail=.017*textureNoise;}
        case 20:{base=vec3f(.39,.427,.46);intensity=.14;detail=.021*textureNoise;}
        case 21:{base=vec3f(.023,.032,.046);intensity=.022;}
        case 22:{base=vec3f(.92,.92,.899);intensity=.064;detail=.014*textureNoise;}
        case 23:{base=vec3f(.978,.048,.034);intensity=.085;}
        case 24:{base=vec3f(.044,.785,.48);intensity=.095;}
        case 25:{base=vec3f(.026,.158,.49);intensity=.086;}
        default:{}
    }
    let spec=pow(max(0.,dot(k1,reflection)),48.)+.87*pow(max(0.,dot(k2,reflection)),34.);
    var color=mix(base*diffuse,env,intensity)+rim*.114+detail+spec*(.18+.38*intensity)*centre;
    if m==17 && v.local.z>-.05 {
        // Recessed marks use one surface. This avoids depth fighting between
        // coincident engravings, the contact plane and the blank.
        let phi=atan2(v.local.y,v.local.x);
        let groove=abs(sin(phi*6.))*radial/6.;
        let aa=clamp(stepSize*.76,.028,.66);
        let cut=(1.-smoothstep(2.27-aa,2.4+aa,groove))*smoothstep(21.,25.,radial)*(1.-smoothstep(116.,120.,radial));
        let rimLine=(1.-smoothstep(.14,.38+aa,abs(groove-2.76)))*step(23.,radial)*(1.-step(119.,radial));
        let hole=min(min(abs(radial-42.),abs(radial-63.)),min(abs(radial-85.),abs(radial-106.)));
        let edge=length(vec2f(hole,abs(cos(phi*6.))*radial/6.));
        let score=min(min(abs(radial-121.),abs(radial-137.)),abs(radial-25.));
        let brush=cos(radial*7.)*.019*(1.-smoothstep(.1,.6,aa));
        let ray=pow(abs(cos(phi-atan2(eye.y,eye.x)-.94)),9.);
        color=(color*.67+brush+rimLine*.16+ray*.21)*(1.-.46*(1.-smoothstep(.10,.41+aa,score)));
        color=mix(color,vec3f(.045,.056,.068)+min(.135,groove*.036),cut);
        color=mix(color,vec3f(.79,.82,.84),1.-smoothstep(.04,.32+aa,abs(edge-3.44)));
        color=mix(color,vec3f(.041,.052,.073),1.-smoothstep(2.84-aa,3.05+aa,edge));
        // Countersunk fasteners are cut into the contact face in one pass.
        let pBolt=vec2f(radial-130.,cos(phi*6.)*radial/6.);
        let r=length(pBolt);
        let hex=max(abs(pBolt.x),dot(abs(pBolt),vec2f(.5,.866)));
        let dark=vec3f(.046,.059,.078);
        let head=mix(dark,vec3f(.38,.42,.45)+.07*pBolt.y,smoothstep(2.19-aa,2.32+aa,hex));
        let edgeBolt=mix(head,dark,smoothstep(3.84-aa,4.28+aa,r));
        color=mix(edgeBolt,color,smoothstep(4.94-aa,5.18+aa,r));
        color+=.147*(1.-smoothstep(.1,.39+aa,abs(r-5.4)));
    }

    let localShadow=1.-.32*exp(-length(p-s.tip.xyz)*.085);
    if m==1 {color*=localShadow;}
    if m==3 && p.z<0.{color*=.84+.16*smoothstep(95.,120.,radial);}
    if m==2 || m==13 {color+=vec3f(.028)*sin(v.local.z*145.+radial*31.)*(1.-smoothstep(.05,.7,stepSize));}
    let corner=clamp(1.-.39*smoothstep(231.,454.,p.y)-.23*smoothstep(273.,475.,abs(p.x)),.42,1.);
    let internal=abs(p.x)<474. && p.y> -405. && p.y<410. && p.z> -215. && p.z<865.;
    if internal {
        let led=exp(-length(vec2f(abs(p.x)-408.,p.y-309.))*.012);
        let sideLED=exp(-length(vec2f(abs(p.x)-436.,abs(p.y)-340.))*.014);
        let lower=1.-.34*(1.-smoothstep(-185.,-28.,p.z));
        color*=corner*lower*(.85+.139*centre)+min(.36,led*.72+sideLED*.51);
        color+=vec3f(.82,.926,1.)*(led+sideLED)*.15;
        // The work lights are inside the enclosure. The roof occludes the
        // external key but should not attenuate the overhead LED strips.
        let uplight=smoothstep(455.,855.,p.z);
        let wash=.058*overhead+.071*uplight;
        color+=wash*vec3f(.865,.944,1.)*smoothstep(.075,.765,color.g);
        lit=mix(lit,1.,select(.13,.72,s.eye.w==3.));
    }
    color*=.71+.29*lit;
    if m==1 {
        color*=.82+.18*smoothstep(-s.params.z,0.,v.local.z);
        let wet=s.tip.w*(1.-smoothstep(3.,18.,length(p-s.tip.xyz)));
        color*=vec3f(1.)-vec3f(.17,.13,.10)*wet;
    }
    // Roll off broad metallic highlights without clipping the machined
    // surface, retaining the grooves through a full table revolution.
    if m==1 || m==46 || m==2 || m==13 || m==17 || m==18 {
        let peak=max(.665,max(max(color.r,color.b),color.g));
        color*= (.665+.33*(1.-exp((.665-peak)*2.94)))/peak;
    }
    return vec4f(color+grain(v.clip.xy)*.012,1.);
}

