#include <metal_stdlib>
using namespace metal;
struct U {
  float3 face, neck, eyeA, eyeB, toA, toB, foot;
  float roll, lean, turn, tall, lift, slide, wing, tail, lid, arc, note, small, sway;
  float cx, cy, wide, ground;
  int who, coat, n, spp, seed, bare;
};
// who: 0 pip 1 puff 2 pebble 3 kite. coat: 0 snow 1 robin 2 tit 3 finch
enum { FUR, EYE, STONE, HORN, FEATHER, RED, CREAM, TAPE, PAPER, LINE };
static float3 rx3(float3 p, float a) { float s = sin(a), c = cos(a); return float3(p.x, c*p.y - s*p.z, s*p.y + c*p.z); }
static float3 ry3(float3 p, float a) { float s = sin(a), c = cos(a); return float3(c*p.x + s*p.z, p.y, -s*p.x + c*p.z); }
static float3 rz3(float3 p, float a) { float s = sin(a), c = cos(a); return float3(c*p.x - s*p.y, s*p.x + c*p.y, p.z); }
static float sm(float a, float b, float x) { float t = clamp((x-a)/(b-a), 0., 1.); return t*t*(3.-2.*t); }
static float hash(int3 q) {
  uint h = uint(q.x)*374761393u + uint(q.y)*668265263u + uint(q.z)*(2147483647u ^ 0x5bd1e995u);
  h = (h ^ (h >> 13)) * 1274126177u; h ^= h >> 16; return float(h & 0xffffffu) / 16777215.;
}
static float noise(float3 p) {
  float3 f = floor(p); int3 i = int3(f); float3 t = p - f; t = t*t*(3.-2.*t);
  return mix(mix(mix(hash(i), hash(i+int3(1,0,0)), t.x), mix(hash(i+int3(0,1,0)), hash(i+int3(1,1,0)), t.x), t.y),
             mix(mix(hash(i+int3(0,0,1)), hash(i+int3(1,0,1)), t.x), mix(hash(i+int3(0,1,1)), hash(i+int3(1,1,1)), t.x), t.y), t.z);
}
static float fbm(float3 p, int n) { float a=.5, s=0.; for (int i=0;i<n;i++){ s += a*noise(p); p = p*2.03 + float3(7.1,3.3,1.7); a*=.5; } return s; }
static float ell(float3 p, float3 r) { float k0 = length(p/r), k1 = length(p/(r*r)); return k0*(k0-1.)/max(k1,1e-6); }
static float smin(float a, float b, float k) { float h = max(k-abs(a-b),0.)/k; return min(a,b)-h*h*k*.25; }
static float caps(float3 p, float3 a, float3 b, float ra, float rb) { float3 pa=p-a, ba=b-a; float h=clamp(dot(pa,ba)/dot(ba,ba),0.,1.); return length(pa-ba*h)-(ra+(rb-ra)*h); }
static float dot2(float3 v) { return dot(v,v); }
static float tri(float3 p, float3 a, float3 b, float3 c) {
  float3 ba=b-a, pa=p-a, cb=c-b, pb=p-b, ac=a-c, pc=p-c, n=cross(ba,ac);
  return sqrt(sign(dot(cross(ba,n),pa))+sign(dot(cross(cb,n),pb))+sign(dot(cross(ac,n),pc)) < 2.
    ? min(min(dot2(ba*clamp(dot(ba,pa)/dot2(ba),0.,1.)-pa), dot2(cb*clamp(dot(cb,pb)/dot2(cb),0.,1.)-pb)), dot2(ac*clamp(dot(ac,pc)/dot2(ac),0.,1.)-pc))
    : dot(n,pa)*dot(n,pa)/dot2(n));
}
static float3 hex(uint h) { float3 c = float3((h>>16)&255u, (h>>8)&255u, h&255u)/255.; return pow(c, 2.2); }

// Where a point of the world is on the character at rest.
static float3 home(constant U& u, float3 p) {
  if (u.who == 3) return p;
  float3 q = p - u.foot; q.y -= u.lift; q.x -= u.slide;
  float bend = u.who == 2 ? 1. : .5 + .5*sm(0., 1.25, q.y);
  q = rz3(q, -u.lean*bend); q = ry3(q, -u.turn*bend);
  float side = 1./sqrt(u.tall);
  return float3(q.x/side, q.y/u.tall, q.z/side) + u.foot;
}
static float3 head(constant U& u) { return float3(-.17,.21,.16) + u.neck; }
static float body(constant U& u, float3 p) {
  if (u.who == 1) {
    float k=.11; float3 up = u.neck;
    // Small, it is drawn closer together and rounder: a cloud of few words.
    if (u.small>1.) {
      k=.06;
      float d = length(p-float3(-.02,-.12,.10))-.55;
      d = smin(d, length(p-float3(-.53,-.20,.06)-up*.25)-.36, k);
      d = smin(d, length(p-float3(.52,-.21,.06)+up*.25)-.35, k);
      d = smin(d, length(p-float3(-.22,.30,-.02)-up)-.44, k);
      d = smin(d, length(p-float3(.31,.22,-.02)-up*.8)-.37, k);
      float fl = -(p.y+.50); float h = max(.30-abs(d-fl),0.)/.30;
      return max(d,fl)+h*h*.30*.25;
    }
    float d = length(p-float3(-.02,-.10,.08))-.60;
    d = smin(d, length(p-float3(-.60,-.24,.02)-up*.25)-.40, k);
    d = smin(d, length(p-float3(.62,-.26,0)+up*.25)-.38, k);
    d = smin(d, length(p-float3(-.26,.30,-.04)-up)-.44, k);
    d = smin(d, length(p-float3(.30,.20,-.02)-up*.8)-.42, k);
    float fl = -(p.y+.52); float h = max(.22-abs(d-fl),0.)/.22;
    return max(d,fl)+h*h*.22*.25;
  }
  if (u.who == 0) {
    float d = ell(p-float3(.08,-.17,0), float3(.76,.60,.66));
    return smin(d, length(p-head(u))-.545, .26);
  }
  return 1e3;
}
static float3 bodyN(constant U& u, float3 p, float e) { float b = body(u,p); return normalize(float3(body(u,p+float3(e,0,0))-b, body(u,p+float3(0,e,0))-b, body(u,p+float3(0,0,e))-b)); }
static float tailD(constant U& u, float3 p) {
  float3 a=float3(.48,-.18,-.18), b=float3(1.10,.30,-.40);
  float3 q=rz3(p-a, -u.tail), ax=normalize(b-a), side=normalize(cross(ax,float3(0,0,1))), up=cross(side,ax);
  q = float3(dot(q,ax),dot(q,side),dot(q,up)); float l=length(b-a), d=1e3;
  float sp[3]={-.085,0.,.085}, lo[3]={.92,1.,.90};
  for (int i=0;i<3;i++) { float open = sp[i]*(1.+u.tail*.8); d=min(d, caps(float3(q.x,q.y,q.z*1.9), float3(0,open*.2,0), float3(l*lo[i],open,i==1?.02:0.), .075,.062)*.6); }
  return d;
}
static float wingD(constant U& u, float3 p) {
  float3 q = rz3(ry3(p-float3(.60,-.17,.44)-u.neck*.3, -.80), -.42);
  // It lifts from its shoulder.
  float3 s = float3(-.34,.06,0.); q = rz3(q-s, -u.wing)+s; q = ry3(q-s, u.wing*.35)+s;
  float e = ell(q, float3(.42,.24,.16));
  for (int i=0;i<3;i++) { float y=-.02-.075*i*(1.+u.wing*.6); e=smin(e, caps(q,float3(.05,y,.03),float3(.52-.07*i,y-.02,.05),.075,.04), .03); }
  return e;
}
static float furred(constant U& u, float3 p, float d, float eye) {
  float lng = (u.who==1?.045:.05)*(u.small>1.?(u.who==1?.6:.8):1.);
  if (u.who==1 && u.small<=1. && d<.12) d -= .035*(fbm(p*5.,2)-.4);
  if (d > lng+.01) return d-lng;
  float3 n = bodyN(u,p,.004), comb = u.who==1?float3(.2,-.3,0):float3(.5,-.8,-.1);
  float3 q = p-n*d-comb*(max(d,0.)*.9);
  float h = noise(q*74.)*.55+noise(q*150.+float3(3,9,2))*.45, clump=noise(q*11.), near=sm(0.,.07,eye);
  return d-lng*near*min(h*1.05*(.62+.55*clump),1.);
}
static float3 kiteIn(constant U& u, float3 p) { return ry3(rz3(p-float3(.06+u.slide,.20+u.lift,0), -.42-u.lean), .28+u.turn); }
static float3 kiteOut(constant U& u, float3 q) { return rz3(ry3(q,-.28-u.turn), .42+u.lean)+float3(.06+u.slide,.20+u.lift,0); }
// The kite's string of bows: it hangs after the sail and follows it late.
static float3 tailAt(constant U& u, float k) {
  return float3(.16*sin(k*4.4+u.sway*1.5)*sqrt(k)+.10*k+u.sway*k*k*.45, -.72-.62*k, -.12+.10*cos(k*5.));
}
static float3 noteQ(constant U& u, float3 p) {
  if (u.who==0) { float3 f=u.face, o=head(u)+f*.545; float k=u.small>1.?1.35:1.; float3 c=o+float3(0,-.05,0)+f*.13*k;
    return rz3(ry3(p-c-float3(.03,-.12,.03),.42),-.14); }
  if (u.who==1) return rz3(rx3(ry3(p-float3(-.30,-.33,.74),.30),.16),.12);
  if (u.who==2) return rz3(rx3(ry3(p-float3(.34,-.38,.66),-.18),.34),-.16);
  float3 q=kiteIn(u,p)-tailAt(u,1.)-float3(0,-.10,.02); return rz3(q,.12-u.sway*.4);
}
static float3 noteR(constant U& u) { return (u.who==3?float3(.125,.10,.003):u.who==0?float3(.15,.10,.004):float3(.17,.12,.004))*max(u.note,1e-3); }
struct Hit { float d; int m; };
static Hit mapAt(constant U& u, float3 w) {
  float3 p = home(u,w); Hit b={1e3,FUR}; float eye=1e3;
  for (int i=0;i<2;i++) {
    float3 c=i?u.eyeB:u.eyeA; if (c.z<-5.) continue;
    float3 r=(u.who==1?float3(.078,.114,.05):u.who==0?float3(.076,.082,.062):u.who==3?float3(.055,.082,.02):float3(.066,.098,.03))*u.small;
    float3 f=i?u.toB:u.toA, side=normalize(cross(float3(0,1,0),f)), up=cross(f,side), q=p-c;
    q=float3(dot(q,side),dot(q,up),dot(q,f)); q=rz3(q,-(u.who==3?.42+u.lean:u.roll));
    if (q.x*q.x+q.y*q.y+q.z*q.z > .09) { eye=min(eye,length(q)-.15); if (length(q)-.15<b.d) b={length(q)-.15,EYE}; continue; }
    if (u.lid>.26) { r.y*=min(u.lid,1.1); r.x*=1.+.12*(1.-min(u.lid,1.)); float d=ell(q,r)*min(1.,.55+.45*u.lid); eye=min(eye,d); if (d<b.d) b={d,EYE}; }
    else { float wd=.10*u.small, t=.022*u.small, y=q.y-u.arc*(.035-(q.x*q.x)/(wd*wd)*.07)*u.small, dx=max(abs(q.x)-wd,0.);
      float d=sqrt(dx*dx+y*y*.6+q.z*q.z)-t; eye=min(eye,d); if (d*.7<b.d) b={d*.7,EYE}; }
  }
#define PUT(D,M) { float _d=(D); if (_d<b.d) b={_d,(M)}; }
  if (u.who==1) PUT(furred(u,p,body(u,p),eye)*.62, FUR)
  else if (u.who==0) {
    PUT(furred(u,p,body(u,p),eye)*.62, FUR)
    float3 f=u.face, o=head(u)+f*.545, dn=float3(0,-.05,0); float k=u.small>1.?1.35:1.;
    PUT(caps(p,o+dn-f*.08,o+dn+f*.115*k+float3(0,-.02,0),.066*k,.012), HORN)
    PUT(tailD(u,p)*.9, FEATHER)
    PUT((wingD(u,p)-.012*(noise(float3(p.x*9.,p.y*26.+p.x*14.,p.z*9.))-.5))*.8, FEATHER)
  } else if (u.who==2) {
    float3 q=rz3(p,.10); float d=smin(ell(q-float3(.05,-.04,0),float3(.86,.66,.56)), ell(q-float3(-.24,.12,0),float3(.56,.54,.50)), .35);
    PUT((d+.004*fbm(p*14.,2))*.9, STONE)
  } else {
    float3 q=kiteIn(u,p); float3 t=float3(0,.86,-.10), l=float3(-.60,.22,-.20), r=float3(.60,.22,-.20), bt=float3(0,-.72,-.12), c=float3(0,.22,.06);
    // The cloth swells with the wind.
    PUT(tri(q,t,l,c)-.008, RED) PUT(tri(q,r,t,c)-.008, CREAM) PUT(tri(q,l,bt,c)-.008, CREAM) PUT(tri(q,bt,r,c)-.008, RED)
    PUT(caps(q,t,c,.011,.011), TAPE) PUT(caps(q,c,bt,.011,.011), TAPE) PUT(caps(q,l,c,.011,.011), TAPE) PUT(caps(q,c,r,.011,.011), TAPE)
    float3 a=tailAt(u,0.); for (int i=1;i<=12;i++) { float3 e=tailAt(u,i/12.); PUT(caps(q,a,e,.012,.012), LINE) a=e; }
    float ks[3]={.38,.68,.98};
    for (int i=0;i<3;i++) { if (i==2 && u.note>.3) continue; float3 e=tailAt(u,ks[i]); float s=.115-.012*i, up=(i%2==0?.25:-.2)+u.sway*.3; int m=i%2==0?RED:CREAM;
      PUT(tri(q,e,e+float3(-s,s*(.55+up),.03),e+float3(-s,-s*(.55-up),.03))-.008, m)
      PUT(tri(q,e,e+float3(s,s*(.55-up),.03),e+float3(s,-s*(.55+up),.03))-.008, m) }
  }
  if (u.note>.03) { float3 q=noteQ(u,p), e=abs(q)-noteR(u); PUT((length(max(e,0.))+min(max(e.x,max(e.y,e.z)),0.)-.004)*.9, PAPER) }
  b.d*=min(1.,u.tall)*.97; return b;
}
static float3 normalAt(constant U& u, float3 p, float e) {
  float3 k0=float3(1,-1,-1),k1=float3(-1,-1,1),k2=float3(-1,1,-1),k3=float3(1,1,1);
  return normalize(k0*mapAt(u,p+k0*e).d+k1*mapAt(u,p+k1*e).d+k2*mapAt(u,p+k2*e).d+k3*mapAt(u,p+k3*e).d);
}
static float3 coatAt(constant U& u, float3 p) {
  if (u.who==1) {
    // On white, only its own shade tells a small cloud from the ground.
    if (u.small>1.) return mix(hex(0xF0F2F5),hex(0xA3AAB7),sm(.25,-.55,p.y));
    return hex(0xE0E2E6);
  }
  float3 h=p-head(u), f=u.face;
  // The markings of the head go where the head goes.
  float3 hs=normalize(cross(float3(0,1,0),f)), hu=cross(f,hs); hu=hu*cos(u.roll)-hs*sin(u.roll); h.y=dot(h,hu);
  float front=dot(normalize(p-head(u)),f);
  float back=sm(.05,.35,(p.y-.05)*.7-p.z*.9+.25), cap=sm(.24,.34,h.y+.10*front);
  float j=(noise(p*16.)-.5)*.055+(noise(p*60.)-.5)*.03;
  if (u.coat==1) { float mask=sm(.62,.40,length(p-(head(u)+f*.36+float3(.02,-.26,0)))+j);
    return mix(mix(hex(0x8B8478),hex(0xEDE8DF),sm(-.10,-.42,p.y+j)),hex(0xE2672B),mask); }
  if (u.coat==2) { float white=sm(.40,.30,abs(h.y+.02)*1.3+j)*sm(-.35,.05,front), line=sm(.07,.035,abs(h.y-.075+j*.2));
    return mix(mix(mix(hex(0xF0CB45),hex(0xF4F3EE),white),hex(0x3F78B8),max(cap,back*.7*sm(-.2,.2,h.y))),hex(0x1E2C40),line*sm(-.6,-.2,front)*sm(.98,.9,front)); }
  if (u.coat==3) return mix(mix(hex(0xF2EEE6),hex(0xC9A26B),max(back,sm(0.,-.3,front))),hex(0xC8322B),sm(.80,.90,front+j*.3));
  return mix(hex(0xE6E6E4),hex(0xCFCFCD),back*.6);
}
struct Mat { float3 c; float gloss, rough; };
static Mat matter(constant U& u, float3 w, int m) {
  float3 p=home(u,w);
  switch (m) {
    case FUR: return {coatAt(u,p),0.,1.};
    case EYE: return {hex(0x131417),.05,.02};
    case HORN: return {u.coat==3?hex(0xD9C2A0):hex(0x33353A),.05,.3};
    case PAPER: { float3 q=noteQ(u,p)/noteR(u); float3 c=hex(0xF7F6F2);
      for (int i=0;i<3;i++) { float y=.42-.42*i; if (abs(q.y-y)<.085 && q.x>-.70 && q.x<(i==2?.15:.70)) c=i==0?hex(0x55585F):hex(0xA9ACB2); }
      return {c,0.,1.}; }
    case LINE: return {hex(0xB9BBC0),0.,1.};
    case TAPE: return {hex(0xEFEDE6),0.,1.};
    case FEATHER: { float q=noise(float3(p.x*9.,p.y*26.+p.x*14.,p.z*9.));
      float3 k=u.coat==1?hex(0x6E675C):u.coat==2?hex(0x4A7FB4):u.coat==3?hex(0x2A2B2F):hex(0x3B3D43); return {k*(.75+.5*q),.03,.4}; }
    case RED: case CREAM: { float3 q=kiteIn(u,p); float wv=1.+.05*sin(q.x*260.)*sin(q.y*260.); return {(m==RED?hex(0xE9573A):hex(0xF2EDE1))*wv,.02,.5}; }
    default: { float3 q=rz3(p,.62)+float3(0,.08*(noise(p*5.)-.5),0);
      float band=sm(.062,.048,abs(q.x-.36-.03*sin(q.y*5.)))+.8*sm(.018,.010,abs(q.x-.50-.03*sin(q.y*4.)));
      float g=fbm(p*9.,3), s=noise(p*70.), s2=noise(p*48.+5.); float3 k=mix(hex(0x8F9399),hex(0x767A81),g);
      if (s>.80) k=mix(k,hex(0xC9CCD0),.5); if (s2>.82) k=mix(k,hex(0x4C4F55),.5);
      return {mix(k,hex(0xF3F1EC),min(band,1.)),.045,.28}; }
  }
}
struct Way { float t; int m; };
static Way march(constant U& u, float3 o, float3 d, float far) {
  float b=dot(o,d), c=dot(o,o)-1.7*1.7, h=b*b-c; if (h<0.) return {-1.,0}; h=sqrt(h);
  float t=max(-b-h,0.), end=min(-b+h,far);
  for (int i=0;i<230;i++) { if (t>end) return {-1.,0}; Hit k=mapAt(u,o+d*t); if (k.d<.0009) return {t,k.m}; t+=max(k.d,.0008); }
  return {-1.,0};
}
struct Rng { uint s; float f() { s = s*747796405u+2891336453u; uint w=((s>>((s>>28)+4u))^s)*277803737u; return float((w>>22)^w)/4294967296.; } };
static float3 ball(thread Rng& r) { float z=r.f()*2.-1., a=r.f()*6.2831853, s=sqrt(max(0.,1.-z*z)); return float3(s*cos(a),s*sin(a),z); }
static float3 sky(float3 d) { return mix(float3(.62,.62,.64)*.42, float3(.94,.97,1.02)*.98, sm(.08,.85,d.y*.5+.5)); }
static float4 light(constant U& u, float3 o, float3 d, thread Rng& r) {
  float3 key=normalize(float3(-.50,.78,.62)), got=0., w=1.; bool mirror=false;
  for (int bounce=0;bounce<4;bounce++) {
    Way h=march(u,o,d,99.);
    if (h.t<0.) {
      if (bounce==0) {
        // The ground takes the shadow and nothing else.
        if (u.who==3 || u.bare || d.y>=0.) return 0.;
        float3 g=o+d*((u.ground-o.y)/d.y); float2 off=(g.xz-float2(u.foot.x,0.))/float2(1.02,1.25);
        float edge=sm(1.,.45,length(off)); if (edge<=0.) return 0.;
        float3 l=normalize(key+ball(r)*(.34*sqrt(r.f()))), s=normalize(float3(0,1,0)+ball(r));
        float dark=(march(u,g+float3(0,.004,0),l,9.).t>=0.?.42:0.)+(march(u,g+float3(0,.004,0),s,1.1).t>=0.?.58:0.);
        return float4(0,0,0,dark*edge*.62);
      }
      got+=w*sky(d); if (mirror && dot(d,key)>.93) got+=w*6.; break;
    }
    float3 p=o+d*h.t, n=normalAt(u,p,.0012); int m=h.m; float deep=0.;
    if (m==FUR) { float e=.01, b=body(u,home(u,p)); deep=b;
      float3 s=normalize(float3(body(u,home(u,p+float3(e,0,0)))-b,body(u,home(u,p+float3(0,e,0)))-b,body(u,home(u,p+float3(0,0,e)))-b)); n=normalize(n*.26+s*.74); }
    else if (dot(n,d)>0.) n=-n;
    Mat a=matter(u,p,m); float3 c=a.c; if (m==FUR) c*=.70+.30*sm(-.005,.035,deep);
    float fres=a.gloss+(1.-a.gloss)*pow(clamp(1.+dot(n,d),0.,1.),5.)*(a.gloss>0.?.5:0.);
    float3 start=p+n*(m==FUR?.02:.006);
    if (a.gloss>0. && bounce==0) {
      float3 v=normalize(reflect(d,n)+ball(r)*(a.rough*r.f()));
      float lamp=sm(.955,.985,dot(v,key))*(a.rough<.1?11.:3.5), fill=sm(.90,.97,dot(v,normalize(float3(.62,.30,.72))))*(a.rough<.1?1.2:0.);
      got+=(sky(v)*.5+lamp+fill)*fres; w*=1.-fres;
    } else if (r.f()<fres) { d=normalize(reflect(d,n)+ball(r)*(a.rough*r.f())); o=start; mirror=true; continue; }
    mirror=false; w*=c;
    float3 l=normalize(key+ball(r)*(.20*sqrt(r.f()))); float wrap=m==FUR?.28:0., nl=max((dot(n,l)+wrap)/(1.+wrap),0.);
    if (nl>0. && march(u,start,l,9.).t<0.) got+=w*(nl*2.);
    if (m==RED||m==CREAM) { float b=max(dot(-n,l),0.); if (b>0. && march(u,p-n*.03,l,9.).t<0.) got+=w*(b*.7); }
    if (bounce==3) break;
    d=normalize(n+ball(r)); o=start;
    // From below comes what the ground gives back.
    if (u.who!=3 && !u.bare && d.y<0.) { float t=(u.ground-o.y)/d.y; if (t>0. && t<.25) w*=.75; }
  }
  return float4(got,1.);
}
kernel void settle(constant U& u [[buffer(0)]], device float4* out [[buffer(1)]], uint i [[thread_position_in_grid]]) {
  float s=i?1.:-1.; float3 o,d;
  if (u.who==0) { float3 f=u.face, side=normalize(cross(float3(0,1,0),f)), up=cross(f,side); float a=.47;
    float3 v=normalize(f*cos(a)+side*(sin(a)*s)+up*.10); float x=dot(v,side), y=dot(v,up), sn=sin(u.roll), c=cos(u.roll);
    v=f*dot(v,f)+side*(c*x-sn*y)+up*(sn*x+c*y); o=head(u)+v*1.2; d=-v; }
  else if (u.who==3) { float3 q=float3(s*.17+u.face.x*.07,.05+u.face.y*.10,0); o=kiteOut(u,q+float3(0,0,1)); d=normalize(kiteOut(u,q)-o); }
  else { bool near=u.who==1 && u.small>1.; float x=u.who==1?0.:-.10, y=near?-.03:u.who==1?-.06:.06, w=u.who==1?.20:.19; float2 e=float2(s*w*(1.+.12*(u.small-1.)),0.); float sn=sin(u.roll), c=cos(u.roll);
    o=float3(x+e.x*c-e.y*sn+u.face.x*.22, y+e.x*sn+e.y*c+u.face.y*(!near?.18:u.face.y<0.?.10:.24), 2.); d=float3(0,0,-1); }
  float t=0.;
  for (int k=0;k<260;k++) { float3 p=o+d*t; float b;
    if (u.who<2) b=body(u,p);
    else if (u.who==2) { float3 q=rz3(p,.10); b=smin(ell(q-float3(.05,-.04,0),float3(.86,.66,.56)), ell(q-float3(-.24,.12,0),float3(.56,.54,.50)), .35); }
    else { float3 q=kiteIn(u,p); float3 tt=float3(0,.86,-.10),l=float3(-.60,.22,-.20),r=float3(.60,.22,-.20),bt=float3(0,-.72,-.12),cc=float3(0,.22,.06);
      b=min(min(tri(q,tt,l,cc),tri(q,r,tt,cc)),min(tri(q,l,bt,cc),tri(q,bt,r,cc)))-.008; }
    if (b<.0008) break; t+=b*.8; }
  out[i*2]=float4(o+d*(t-(u.who==3?0.:.004)),0); float3 f=u.who==0?-d:float3(0,0,1);
  if (u.who==3) { // Each eye lies on its own side of the fold.
    float3 l=float3(i?.60:-.60,.22,-.20), bt=float3(0,-.72,-.12), cc=float3(0,.22,.06), nn=normalize(cross(cc-l,bt-l)); if (nn.z<0.) nn=-nn;
    f=normalize(kiteOut(u,nn)-kiteOut(u,float3(0.))); }
  if (u.who==1 && u.lid<.3) f=normalize(float3(0,0,1)+bodyN(u,o+d*t,.01)*1.6);
  out[i*2+1]=float4(f,0);
}
kernel void draw(constant U& u [[buffer(0)]], device float4* acc [[buffer(1)]], constant int2& pass [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {
  Rng r; r.s=(g.y*uint(u.n)+g.x)*1973u+9277u+uint(pass.x)*26699u+uint(u.seed); r.f(); r.f();
  float4 sum=0.;
  for (int i=0;i<pass.y;i++) {
    float x=((g.x+r.f())/u.n-.5)*u.wide+u.cx, y=(.5-(g.y+r.f())/u.n)*u.wide+u.cy;
    float3 from=float3(u.cx,u.cy+.55,7.), d=normalize(float3(x,y,0)-from); float4 c=light(u,from,d,r);
    float m=max(c.x,max(c.y,c.z)); if (m>4.) c.xyz*=4./m; sum+=float4(c.xyz*c.w,c.w);
  }
  acc[g.y*uint(u.n)+g.x]+=sum;
}
