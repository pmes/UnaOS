#![no_std]
#[panic_handler] fn p(_:&core::panic::PanicInfo)->!{loop{}}
#[inline(never)] fn libm_f(id:u32,a:u64,b:u64)->u64{ let (x,y)=(f64::from_bits(a),f64::from_bits(b)); let (xf,yf)=(f32::from_bits(a as u32),f32::from_bits(b as u32)); match id {
0=>libm::sqrt(x).to_bits(),
1=>libm::sin(x).to_bits(),
2=>libm::cos(x).to_bits(),
3=>libm::tan(x).to_bits(),
4=>libm::exp(x).to_bits(),
5=>libm::exp2(x).to_bits(),
6=>libm::log(x).to_bits(),
7=>libm::log2(x).to_bits(),
8=>libm::log10(x).to_bits(),
9=>libm::atan(x).to_bits(),
10=>libm::acos(x).to_bits(),
11=>libm::floor(x).to_bits(),
12=>libm::ceil(x).to_bits(),
13=>libm::trunc(x).to_bits(),
14=>libm::round(x).to_bits(),
15=>libm::fabs(x).to_bits(),
16=>libm::sincos(x).0.to_bits(),
17=>libm::sincos(x).1.to_bits(),
18=>libm::pow(x,y).to_bits(),
19=>libm::atan2(x,y).to_bits(),
20=>libm::hypot(x,y).to_bits(),
21=>libm::sqrtf(xf).to_bits() as u64,
22=>libm::sinf(xf).to_bits() as u64,
23=>libm::cosf(xf).to_bits() as u64,
24=>libm::expf(xf).to_bits() as u64,
25=>libm::exp2f(xf).to_bits() as u64,
26=>libm::log2f(xf).to_bits() as u64,
27=>libm::cbrtf(xf).to_bits() as u64,
28=>libm::floorf(xf).to_bits() as u64,
29=>libm::ceilf(xf).to_bits() as u64,
30=>libm::roundf(xf).to_bits() as u64,
31=>libm::fabsf(xf).to_bits() as u64,
32=>libm::powf(xf,yf).to_bits() as u64,
_=>0}}
#[inline(never)] fn math_core_f(id:u32,a:u64,b:u64)->u64{ let (x,y)=(f64::from_bits(a),f64::from_bits(b)); let (xf,yf)=(f32::from_bits(a as u32),f32::from_bits(b as u32)); match id {
0=>math_core::sqrt(x).to_bits(),
1=>math_core::sin(x).to_bits(),
2=>math_core::cos(x).to_bits(),
3=>math_core::tan(x).to_bits(),
4=>math_core::exp(x).to_bits(),
5=>math_core::exp2(x).to_bits(),
6=>math_core::log(x).to_bits(),
7=>math_core::log2(x).to_bits(),
8=>math_core::log10(x).to_bits(),
9=>math_core::atan(x).to_bits(),
10=>math_core::acos(x).to_bits(),
11=>math_core::floor(x).to_bits(),
12=>math_core::ceil(x).to_bits(),
13=>math_core::trunc(x).to_bits(),
14=>math_core::round(x).to_bits(),
15=>math_core::fabs(x).to_bits(),
16=>math_core::sincos(x).0.to_bits(),
17=>math_core::sincos(x).1.to_bits(),
18=>math_core::pow(x,y).to_bits(),
19=>math_core::atan2(x,y).to_bits(),
20=>math_core::hypot(x,y).to_bits(),
21=>math_core::sqrtf(xf).to_bits() as u64,
22=>math_core::sinf(xf).to_bits() as u64,
23=>math_core::cosf(xf).to_bits() as u64,
24=>math_core::expf(xf).to_bits() as u64,
25=>math_core::exp2f(xf).to_bits() as u64,
26=>math_core::log2f(xf).to_bits() as u64,
27=>math_core::cbrtf(xf).to_bits() as u64,
28=>math_core::floorf(xf).to_bits() as u64,
29=>math_core::ceilf(xf).to_bits() as u64,
30=>math_core::roundf(xf).to_bits() as u64,
31=>math_core::fabsf(xf).to_bits() as u64,
32=>math_core::powf(xf,yf).to_bits() as u64,
_=>0}}

fn rng(s:&mut u64)->u64{ *s=s.wrapping_add(0x9e3779b97f4a7c15); let mut z=*s; z=(z^z>>30).wrapping_mul(0xbf58476d1ce4e5b9); z=(z^z>>27).wrapping_mul(0x94d049bb133111eb); z^z>>31 }
/// Runs function `id` over `n` seeded inputs of kind `k` through both; the count of unequal, a digest of the results, the first unequal input.
#[unsafe(no_mangle)] pub extern "C" fn run(id:u32,k:u32,seed:u64,n:u64,digest:&mut u64,first:&mut [u64;4])->u64{
 let mut s=seed; let mut bad=0; let mut h=0xcbf29ce484222325u64;
 for i in 0..n { let (mut a,mut b)=(rng(&mut s),rng(&mut s));
  let f32s=id>=21;
  match k { 0=>{}, // any bits
   1=>{ if f32s { a=((a%0x1000000) as f32/65536.0-128.0).to_bits() as u64; b=((b%0x100000) as f32/65536.0-8.0).to_bits() as u64 } else { a=((a>>11) as f64/9007199254740992.0*800.0-400.0).to_bits(); b=((b>>11) as f64/9007199254740992.0*80.0-40.0).to_bits() } }, // the callers' magnitudes
   2=>{ if f32s { a=((a>>40) as f32/16777216.0).to_bits() as u64; b=((b>>40) as f32/4194304.0).to_bits() as u64 } else { a=((a>>11) as f64/9007199254740992.0*1.1e18).to_bits(); b=((b>>11) as f64/9007199254740992.0*8.0).to_bits() } },
   _=>{ if f32s { a=(i*4294967)&0xffffffff } else { a=(i%4096)<<52|a>>12 } } }
  let x=libm_f(id,a,b); let y=math_core_f(id,a,b);
  let nan=if (18..21).contains(&id)||id<18 { y<<1>0xffe0000000000000 } else { (y as u32)<<1>0xff000000 }; h=(h.rotate_left(23)^if nan {0x7ff8000000000000} else {y}).wrapping_mul(0x100000001b3);
  if x!=y { if bad==0 { *first=[a,b,x,y]; } bad+=1; } }
 *digest=h; bad }
