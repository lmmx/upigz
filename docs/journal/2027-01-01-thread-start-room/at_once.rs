// conc FILE DECODERS THREADS REPEATS : several Decoders at once in one process
fn main(){let a:Vec<String>=std::env::args().collect();let inp=upigz::Input::open(&a[1]).unwrap();let (d,t,r):(usize,usize,usize)=(a[2].parse().unwrap(),a[3].parse().unwrap(),a[4].parse().unwrap());
let (ok,err)=(std::sync::atomic::AtomicUsize::new(0),std::sync::atomic::AtomicUsize::new(0));
std::thread::scope(|s|{for i in 0..d{let(inp,ok,err)=(&inp,&ok,&err);s.spawn(move||{let mut dec=upigz::Decoder::new().threads(t);for _ in 0..r{match dec.decode_to(inp,std::io::sink()){Ok(n)=>{assert_eq!(n,268385295);ok.fetch_add(1,std::sync::atomic::Ordering::Relaxed);}Err(_)=>{err.fetch_add(1,std::sync::atomic::Ordering::Relaxed);}}let _=i;}});}});
println!("{:?} {:?}",ok,err);}
