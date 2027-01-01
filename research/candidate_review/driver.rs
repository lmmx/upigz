use std::time::Instant;
struct N(u64); impl std::io::Write for N{fn write(&mut self,b:&[u8])->std::io::Result<usize>{self.0+=b.len() as u64;std::hint::black_box(b.as_ptr());Ok(b.len())} fn flush(&mut self)->std::io::Result<()>{Ok(())}}
fn main(){let a:Vec<String>=std::env::args().collect();let i=upigz::Input::open(&a[1]).unwrap();let t:usize=a[3].parse().unwrap();
let mut d=upigz::Decoder::new().threads(t);let s=Instant::now();
let n=if a[2]=="fresh"{let v=d.decode(&i).unwrap();let e=s.elapsed();std::hint::black_box(&v);println!("{} {}",e.as_nanos(),v.len());std::process::exit(0)}else{d.decode_to(&i,N(0)).unwrap()};
println!("{} {}",s.elapsed().as_nanos(),n);}
