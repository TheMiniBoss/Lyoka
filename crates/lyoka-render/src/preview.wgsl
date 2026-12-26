struct Frame {
    view_projection: mat4x4f,
    eye: vec4f,
    light: vec4f,
    radiance: vec4f,
 sun:mat4x4f,
 screen:vec4f, sky:vec4f, effects:vec4f, inv_vp:mat4x4f, far_sun:mat4x4f,
}
struct Object {
    model: mat4x4f,
    inverse_model: mat4x4f,
    base_metal: vec4f,
    roughness: f32,
    base_map: u32,
    orm_map: u32,
    normal_map: u32,
    emission_unlit: vec4f,
    emissive_map: u32,
    occlusion_map: u32,
    occlusion_strength: f32,
    normal_scale: f32,
    opacity: f32,
    opacity_threshold: f32,
    transparent: f32,
}
@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var<storage, read> objects: array<Object>;
@group(0) @binding(2) var<storage, read> pixels: array<u32>;

@group(0) @binding(3) var shadow_map:texture_depth_2d;
struct Light { pos:vec4f, energy:vec4f, axis:vec4f }
@group(0) @binding(4) var<storage,read> lights:array<Light>;
@group(0) @binding(5) var<storage,read> tiles:array<u32>;

struct ShadowVertex {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) id: u32,
}
@vertex fn shadow_vs(@location(0) p:vec3f,@location(2) uv:vec2f,@builtin(instance_index) id:u32)->ShadowVertex{
    return ShadowVertex(frame.sun*objects[id].model*vec4f(p,1),uv,id);
}
@fragment fn shadow_fs(v:ShadowVertex) {
    let obj=objects[v.id];
    if obj.opacity_threshold>0. && sample_map(obj.base_map,v.uv).a*obj.opacity<obj.opacity_threshold {
        discard;
    }
}

fn cascade(c:vec4f, index:i32)->f32{
    if any(abs(c.xy)>=vec2f(1.)) || c.z<=0. || c.z>=1. {return 1.;}
    let size=vec2i(i32(textureDimensions(shadow_map).y));
    let center=vec2i((c.xy*vec2f(0.5,-0.5)+0.5)*vec2f(size));
    var shadow=0.;
    for(var i=-1;i<=1;i++){for(var j=-1;j<=1;j++){
        let z=textureLoad(shadow_map,vec2i(size.x*index,0)+clamp(center+vec2i(i,j),vec2i(0),size-1),0);
        shadow+=select(0.,1.,c.z-0.00015<=z);
    }}
    return shadow/9.;
}
fn sunlight(p:vec3f,n:vec3f)->f32{
    if frame.light.w==0. {return 1.;}
    let c=frame.sun*vec4f(p+n*0.012,1.);
    let blend=smoothstep(0.82,1.,max(abs(c.x),abs(c.y)));
    if blend==0. && c.z>0. && c.z<1. {return cascade(c,0);}
    let far=cascade(frame.far_sun*vec4f(p+n*0.06,1.),1);
    if c.z<=0. || c.z>=1. {return far;}
    return mix(cascade(c,0),far,blend);
}

@group(0) @binding(6) var<storage,read> panorama:array<f32>;
@group(0) @binding(7) var hdr:texture_2d<f32>;

fn environment(dir:vec3f)->vec3f{
    if frame.screen.z==0. {return mix(vec3f(0.055,0.048,0.05),frame.sky.rgb,dir.y*0.5+0.5);}
    let uv=vec2f(atan2(dir.z,dir.x)/6.2831853+0.5,acos(clamp(dir.y,-1.,1.))/3.14159265);
    let xy=vec2u(min(uv*frame.screen.zw,frame.screen.zw-1.0));
    let i=(xy.y*u32(frame.screen.z)+xy.x)*3u;
    return vec3f(panorama[i],panorama[i+1],panorama[i+2]);
}

struct Vertex {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(2) @interpolate(flat) id: u32,
    @location(3) uv: vec2f,
}
@vertex fn vs(@location(0) p: vec3f, @location(1) n: vec3f, @location(2) uv: vec2f,@builtin(instance_index) id: u32) -> Vertex {
    let world = objects[id].model * vec4f(p,1);
    let normal = transpose(objects[id].inverse_model) * vec4f(n,0);
    return Vertex(frame.view_projection * world, world.xyz, normal.xyz, id, uv);
}

fn texel(offset:u32, size:vec2u, coord:vec2u)->vec4f {
    let c = coord % size;
    return unpack4x8unorm(pixels[offset+2u+c.x+c.y*size.x]);
}

fn sample_map(offset:u32, uv:vec2f)->vec4f {
    if offset==0u {return vec4f(1);}
    let size = vec2u(pixels[offset],pixels[offset+1u]);
    let p=(fract(uv)+1.0)*vec2f(size)-0.5;
    let c=vec2u(p);
    let f=fract(p);
    return mix(mix(texel(offset,size,c),texel(offset,size,c+vec2u(1,0)),f.x),
        mix(texel(offset,size,c+vec2u(0,1)),texel(offset,size,c+vec2u(1,1)),f.x),f.y);
}

// Cook-Torrance direct reflection with GGX and Schlick Fresnel.
fn shade(n:vec3f,v:vec3f,l:vec3f,base:vec3f,metal:f32,rough:f32)->vec3f {
    let h = normalize(v+l);
    let nv=max(dot(n,v),0.001);
    let nl=max(dot(n,l),0.0);
    let nh=max(dot(n,h),0.0);
    let a2=rough*rough*rough*rough;
    let d=nh*nh*(a2-1.0)+1.0;
    let distribution=a2/max(0.000001,3.141593*d*d);
    let k=(rough+1.0)*(rough+1.0)/8.0;
    let visibility=0.25/((nv*(1.0-k)+k)*(nl*(1.0-k)+k));
    let f0=mix(vec3f(0.04),base,metal);
    let fresnel=f0+(1.0-f0)*pow(1.0-clamp(dot(h,v),0.0,1.0),5.0);
    return nl*((1.0-fresnel)*(1.0-metal)*base + 3.141593*distribution*visibility*fresnel);
}

fn decode_srgb(srgb:vec3f)->vec3f {
    return select(srgb/12.92,pow((srgb+0.055)/1.055,vec3f(2.4)),srgb>vec3f(0.04045));
}

@fragment fn fs(v:Vertex)->@location(0) vec4f {
    let obj=objects[v.id];
    var n=normalize(v.normal);
    let dx=dpdx(v.world);
    let dy=dpdy(v.world);
    let u=dpdx(v.uv);
    let v2=dpdy(v.uv);
    let det=u.x*v2.y-v2.x*u.y;
    if obj.normal_map!=0u && obj.normal_scale!=0. && abs(det)>0.000000001 {
        let t=normalize((dx*v2.y-dy*u.y)/det);
        let b=normalize((dy*u.x-dx*v2.x)/det);
        let local=sample_map(obj.normal_map,v.uv).rgb*2.-1.;
        n=normalize((t*local.x+b*local.y)*obj.normal_scale+n*local.z);
    }
    let parallel=frame.effects.w>0.;
    let eye=select(normalize(frame.eye.xyz-v.world),-normalize(frame.inv_vp[2].xyz),parallel);
    let albedo=sample_map(obj.base_map,v.uv);
    if albedo.a*obj.opacity<obj.opacity_threshold { discard; }
    let base=obj.base_metal.rgb*decode_srgb(albedo.rgb);
    var result=base;
    if obj.emission_unlit.w==0. {
        let ao=mix(1.,sample_map(obj.occlusion_map,v.uv).r,obj.occlusion_strength);
        let orm=sample_map(obj.orm_map,v.uv);
        let metal=obj.base_metal.w*orm.b;
        let rough=clamp(obj.roughness*orm.g,0.07,1.);
        let sky=mix(environment(n),environment(reflect(-eye,n)),metal*(1.-rough));
        result=base*sky*ao+shade(n,eye,frame.light.xyz,base,metal,rough)*frame.radiance.rgb*sunlight(v.world,n);
        let tile=(u32(v.clip.x)/32u+(u32(frame.screen.x)+31u)/32u*(u32(v.clip.y)/32u))*2u;
        for(var i=0u;i<tiles[tile+1u];i++){
            let light=lights[tiles[tiles[tile]+i]];
            let delta=light.pos.xyz-v.world;
            let dist=max(length(delta),0.001);
            let l=delta/dist;
            let cutoff=clamp(1.-dist*dist/(light.pos.w*light.pos.w),0.,1.);
            var power=cutoff*cutoff/max(dist*dist,0.01);
            if light.energy.w>=0. {power*=smoothstep(light.energy.w,mix(light.energy.w,1.,0.2),dot(-l,light.axis.xyz));}
            result+=shade(n,eye,l,base,metal,rough)*light.energy.rgb*power;
        }
        result+=obj.emission_unlit.rgb*decode_srgb(sample_map(obj.emissive_map,v.uv).rgb);
    }
    if frame.effects.z>0. {
        let scatter=pow(max(dot(-eye,frame.light.xyz),0.),12.);
        let haze=environment(-eye)+0.4*scatter*frame.radiance.rgb;
        result=mix(result,haze,1.-exp(-frame.effects.z*select(distance(frame.eye.xyz,v.world),abs(dot(frame.eye.xyz-v.world,eye)),parallel)));
    }
    return vec4f(result,select(1.,albedo.a*obj.opacity,obj.transparent!=0.));
}
@vertex fn fullscreen(@builtin(vertex_index) i:u32)->@builtin(position) vec4f{
    return vec4f(f32(i&1u)*4.-1.,f32(i>>1u)*4.-1.,0.,1.);
}

fn mapped(pos:vec4f)->vec4f{
    let uv=pos.xy/frame.screen.xy;
    let clip=vec4f(uv*vec2f(2,-2)+vec2f(-1,1),0.5,1);
    let world=frame.inv_vp*clip;
    let px=textureLoad(hdr,vec2i(pos.xy),0);
    var c=px.rgb;
    if px.a<1.{c+=environment(select(normalize(world.xyz/world.w-frame.eye.xyz),normalize(frame.inv_vp[2].xyz),frame.effects.w>0.))*(1.-px.a);}
    if frame.effects.x>0. {
        var glow=vec3f(0);
        for(var i=0;i<16;i++){
            let a=f32(i)*2.399963;
            let offset=vec2f(cos(a),sin(a))*sqrt(f32(i)+1.)*frame.screen.y*0.003;
            let sample_pos=clamp(vec2i(pos.xy+offset),vec2i(0),vec2i(frame.screen.xy)-1);
            glow+=max(textureLoad(hdr,sample_pos,0).rgb-1.,vec3f(0));
        }
        c+=frame.effects.x*glow/16.;
    }
    let radial=dot(uv-0.5,uv-0.5);
    c*=frame.sky.w*(1.-frame.effects.y*smoothstep(0.04,0.5,radial));
    // Smooth highlight compression above middle grey.
    let high=max(c-0.65,vec3f(0));
    return vec4f(min(c,vec3f(0.65))+0.35*high/(0.35+high),1.);
}

@fragment fn post(@builtin(position) pos:vec4f)->@location(0) vec4f {
    return mapped(pos);
}

// Veka's BGRA8 target expects encoded values and premultiplied alpha.
@fragment fn present(@builtin(position) pos:vec4f)->@location(0) vec4f {
    let c = max(mapped(pos).rgb,vec3f(0.));
    let encoded = select(1.055*pow(c,vec3f(1./2.4))-0.055,12.92*c,c<=vec3f(0.0031308));
    return vec4f(encoded,1.);
}
