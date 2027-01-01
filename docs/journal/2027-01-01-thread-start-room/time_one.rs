use std::{io::{self,Write},time::Instant};
struct N(u64); impl Write for N{fn write(&mut self,b:&[u8])->io::Result<usize>{self.0+=b.len() as u64;std::hint::black_box(b);Ok(b.len())}fn flush(&mut self)->io::Result<()>{Ok(())}}
fn main(){let a:Vec<String>=std::env::args().collect();let inp=upigz::Input::open(&a[3]).unwrap();let t:usize=a[2].parse().unwrap();
let s=Instant::now();let n=if a[1]=="stream"{let mut n=N(0);upigz::Decoder::new().threads(t).decode_to(&inp,&mut n).unwrap();n.0}else{let v=upigz::Decoder::new().threads(t).decode(&inp).unwrap();std::hint::black_box(&v).len() as u64};
println!("{} {}",s.elapsed().as_nanos(),n);}
