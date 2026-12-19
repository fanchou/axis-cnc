// Screen-space contact shadows. The main view and 384 x 216 inset share a
// texture, never a depth neighbourhood. Colour is only read in the resolve.
@group(0) @binding(0) var colour:texture_2d<f32>;
@group(0) @binding(1) var depth:texture_depth_multisampled_2d;
@group(0) @binding(2) var<uniform> lens:vec4f;
@group(0) @binding(3) var visibility:texture_2d<f32>;

@vertex fn vs(@builtin(vertex_index) id:u32)->@builtin(position) vec4f {
    let p=vec2f(f32((id<<1u)&2u),f32(id&2u));
    return vec4f(p*2.-1.,0.,1.);
}

struct Camera {
    lo:vec2i, hi:vec2i, near:f32, far:f32, pixel:f32,
}
fn camera(p:vec2i)->Camera {
    let mainSize=vec2i(textureDimensions(depth))-vec2i(0,216);
    let inset=p.y>=mainSize.y;
    let size=select(mainSize,vec2i(384,216),inset);
    let lo=select(vec2i(0),vec2i(0,mainSize.y),inset);
    return Camera(lo,lo+size-1,select(lens.x,0.5,inset),select(lens.y,4000.,inset),
                  select(lens.z,0.776,inset)/f32(size.y));
}
fn distanceAt(pixel:vec2i,c:Camera)->f32 {
    let z=textureLoad(depth,clamp(pixel,c.lo,c.hi),0);
    return c.near*c.far/(c.far-z*(c.far-c.near));
}
fn slope(a:f32,b:f32,tolerance:f32)->f32 {
    let one=select(b,a,abs(a)<abs(b));
    // Do not straddle the silhouette of a different object.
    return select(one,.5*(a+b),abs(a-b)<tolerance);
}

@fragment fn contact(@builtin(position) coord:vec4f)->@location(0) f32 {
    let p=vec2i(coord.xy);
    let c=camera(p);
    if any(p>=c.hi)||any(p<=c.lo) {return 1.;}
    let z=distanceAt(p,c);
    if z>=c.far*.99 {return 1.;}
    let scale=z*c.pixel;
    // An axis-aligned dexel edge can be much wider than one pixel under
    // magnification. Estimate the tangent over multiple samples and give
    // sub-grid depth changes no occlusion weight.
    let cell=clamp(lens.w/scale,0.,6.);
    let step=i32(clamp(ceil(cell*1.8),1.,7.));
    let span=f32(step)*scale;
    let x=vec2i(step,0);
    let y=vec2i(0,step);
    let dx=slope(z-distanceAt(p-x,c),distanceAt(p+x,c)-z,span*1.8);
    let dy=slope(z-distanceAt(p-y,c),distanceAt(p+y,c)-z,span*1.8);
    let normal=normalize(vec3f(dx,dy,span));
    let radius=clamp(f32(c.hi.y-c.lo.y+1)*.061,11.,76.);
    let seed=fract(52.982*fract(dot(vec2f(p),vec2f(.06711056,.00583715))));
    var dir=vec2f(cos(seed*1.67),sin(seed*1.67));
    var occ=0.;
    for(var i=0;i<20;i++){
        let f=(f32(i)+.4)/20.;
        let delta=round(dir*(1.55+radius*f*f));
        let other=clamp(p+vec2i(delta),c.lo,c.hi);
        let v=vec3f(vec2f(other-p),(z-distanceAt(other,c))/scale);
        let len2=dot(v,v);
        let facing=max((dot(normal,v)-cell*.78)*inverseSqrt(max(1.,len2))-.082,0.);
        occ+=facing/(1.+1.36*len2/(radius*radius));
        dir=vec2f(-.737369*dir.x-.67549*dir.y,.67549*dir.x-.737369*dir.y);
    }
    let fade=select(1.,1.-smoothstep(4800.,7950.,z),c.near>10.);
    return clamp(1.-.159*occ*fade,.37,1.);
}

@fragment fn fs(@builtin(position) coord:vec4f)->@location(0) vec4f {
    let p=vec2i(coord.xy);
    let raw=textureLoad(colour,p,0).rgb;
    let c=camera(p);
    if any(p>=c.hi)||any(p<=c.lo) {return vec4f(raw,1.);}
    let z=distanceAt(p,c);
    if z>=c.far*.99 {return vec4f(raw,1.);}
    // Cross-bilateral resolve only the visibility field. No smoothing of
    // the colour, silhouette, toolpath overlay or deviation values.
    var shade=0.;
    var weight=0.;
    let sigma=max(2.4*z*c.pixel,lens.w);
    for(var j=-1;j<=1;j++){
        for(var i=-1;i<=1;i++){
            let q=p+vec2i(i,j);
            let d=(distanceAt(q,c)-z)/sigma;
            let w=f32((2-abs(i))*(2-abs(j)))/(1.+d*d);
            shade+=w*textureLoad(visibility,q,0).r;
            weight+=w;
        }
    }
    let uv=(coord.xy-vec2f(c.lo))/vec2f(c.hi-c.lo+1)-.5;
    let vignette=1.-dot(uv,uv)*.22;
    let preserve=smoothstep(.86,1.,min(min(raw.r,raw.g),raw.b));
    return vec4f(raw*mix(shade/weight*vignette,1.,preserve),1.);
}
