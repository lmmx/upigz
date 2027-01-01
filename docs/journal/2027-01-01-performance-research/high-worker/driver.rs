use std::time::Instant; use std::io::Write;
struct N(u64); impl Write for N{fn write(&mut self,b:&[u8])->std::io::Result<usize>{self.0+=b.len() as u64;std::hint::black_box(b.as_ptr());Ok(b.len())} fn flush(&mut self)->std::io::Result<()>{Ok(())}}
fn main(){let a:Vec<String>=std::env::args().collect();let i=upigz::Input::open(&a[1]).unwrap();let t:usize=a[3].parse().unwrap();
let mut d=upigz::Decoder::new().threads(t);if a.len()>4{d=d.chunk_size(a[4].parse().unwrap());}
let out=std::io::stdout();
match &*a[2]{
"outs"=>{let mut v=Vec::new();let r=d.decode_to(&i,&mut v);out.lock().write_all(&v).unwrap();eprintln!("{r:?}");}
"outf"=>{match d.decode(&i){Ok(v)=>out.lock().write_all(&v).unwrap(),Err(e)=>eprintln!("{e:?}")}}
m=>{let s=Instant::now();if m=="fresh"{let v=d.decode(&i).unwrap();let e=s.elapsed();std::hint::black_box(&v);println!("{}",e.as_nanos());std::process::exit(0)}
d.decode_to(&i,N(0)).unwrap();println!("{}",s.elapsed().as_nanos());}}}
