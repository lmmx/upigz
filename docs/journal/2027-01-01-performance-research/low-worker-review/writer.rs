// A writer that fails or panics at a random byte, on 2 and 4 workers: its own error, the right bytes before it, no hang, and the decoder good again.
use std::io::{self,Write};
struct W{out:Vec<u8>,at:usize,panics:bool,slow:bool}
impl Write for W{fn write(&mut self,b:&[u8])->io::Result<usize>{if self.slow{std::thread::sleep(std::time::Duration::from_micros(300))}
 if self.out.len()+b.len()>self.at{if self.panics{panic!("writer")}return Err(io::Error::other("mine"))}self.out.extend_from_slice(b);Ok(b.len())}fn flush(&mut self)->io::Result<()>{Ok(())}}
fn main(){let a:Vec<String>=std::env::args().collect();let secs:u64=a[1].parse().unwrap();std::panic::set_hook(Box::new(|_|{}));
 let i=lead::Input::open(&a[2]).unwrap();let want=base::Decoder::new().threads(1).decode(&base::Input::open(&a[2]).unwrap()).unwrap();
 let t0=std::time::Instant::now();let mut x=88172645463325252u64;let mut n=0;let mut d=lead::Decoder::new();
 while t0.elapsed().as_secs()<secs{x^=x<<13;x^=x>>7;x^=x<<17;let at=(x>>8) as usize%want.len();let th=if x&1==0{2}else{4};
  let mut w=W{out:vec![],at,panics:x&2==0,slow:x&12==0};d=d.threads(th).chunk_size([16<<10,64<<10,256<<10,1<<20][(x>>4) as usize&3]);
  let p=w.panics;let r=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||d.decode_to(&i,&mut w)));
  match r{Err(_)=>assert!(p),Ok(r)=>{assert!(!p);assert_eq!(r.unwrap_err().to_string(),"mine")}}
  assert!(want.starts_with(&w.out));n+=1;
  if n%5==0{assert!(d.decode(&i).unwrap()==want);let mut o=vec![];d.decode_to(&i,&mut o).unwrap();assert!(o==want)}}
 println!("writer: {n} failures and panics, all as they should be");}
