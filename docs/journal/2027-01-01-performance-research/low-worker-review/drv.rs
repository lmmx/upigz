fn main(){let a:Vec<String>=std::env::args().collect();let t:usize=a[4].parse().unwrap();
macro_rules! go{($m:ident)=>{{let i=match $m::Input::open(&a[2]){Ok(i)=>i,Err(e)=>{println!("open {e}");return}};let mut d=$m::Decoder::new().threads(t);
for _ in 0..2{if a[3]=="fresh"{match d.decode(&i){Ok(v)=>println!("ok {}",v.len()),Err(e)=>println!("{e}")}}else{match d.decode_to(&i,std::io::sink()){Ok(v)=>println!("ok {v}"),Err(e)=>println!("{e}")}}}}}}
if a[1]=="base"{go!(base)}else{go!(lead)}}
