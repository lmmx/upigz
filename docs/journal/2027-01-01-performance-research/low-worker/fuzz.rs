// Random members, whole and damaged: lead against 0.1.6, whole output and streamed, on 2 workers.
use std::io::Write;
struct R(u64);
impl R{fn n(&mut self,n:usize)->usize{self.0^=self.0<<13;self.0^=self.0>>7;self.0^=self.0<<17;(self.0.wrapping_mul(0x2545F4914F6CDD1D)>>20) as usize%n.max(1)}}
fn data(r:&mut R,c:&[Vec<u8>])->Vec<u8>{let e=r.n(23);let n=r.n(1<<e);match r.n(7){
 0=>(0..n.min(1<<20)).map(|_|r.n(256) as u8).collect(),1=>vec![r.n(256) as u8;n],
 2=>(0..n.min(1<<20)).map(|_|b'A'+r.n(40) as u8).collect(),
 k=>{let s=&c[k%c.len()];let a=r.n(s.len()-n);s[a..a+n].to_vec()}}}
fn member(r:&mut R,d:&[u8])->Vec<u8>{let mut g=flate2::write::GzEncoder::new(vec![],flate2::Compression::new(r.n(10) as u32));
 if r.n(3)==0{let st=[5000,100000,700000][r.n(3)];for x in d.chunks(st){g.write_all(x).unwrap();g.flush().unwrap();}}else{g.write_all(d).unwrap()}g.finish().unwrap()}
macro_rules! run{($l:ident,$d:ident,$i:expr,$t:expr,$c:expr)=>{{let mut d=std::mem::take($d).threads($t);if $c>0{d=d.chunk_size($c)}
 let a=d.decode(&$i).map_err(|e|e.to_string());let mut o=vec![];let b=d.decode_to(&$i,&mut o).map_err(|e|e.to_string());*$d=d;(a,b,o)}}}
fn main(){let a:Vec<String>=std::env::args().collect();let mut r=R(a[1].parse::<u64>().unwrap()*7919+1);let secs:u64=a[2].parse().unwrap();
 let c:Vec<Vec<u8>>=a[3..].iter().map(|p|{let i=lead::Input::open(p).unwrap();let mut v=lead::Decoder::new().threads(1).decode(&i).unwrap();v.truncate(120<<20);v}).collect();
 let t0=std::time::Instant::now();let(mut n,mut bad,mut valid,mut pre)=(0,0,0,0);let mut kinds=std::collections::BTreeMap::new();
 let(mut db,mut dl)=(base::Decoder::new(),lead::Decoder::new());
 while t0.elapsed().as_secs()<secs{let k=[1,1,1,2,3,12][r.n(6)];let raw:Vec<Vec<u8>>=(0..k).map(|_|data(&mut r,&c)).collect();let mut g=vec![];for d in &raw{g.extend(member(&mut r,d))}
  let m=r.n(2)==0;if m{match r.n(4){0=>{let l=r.n(g.len());g.truncate(l)}1=>{let i=r.n(g.len());g[i]^=1<<r.n(8)}2=>{for _ in 0..r.n(60){g.push(r.n(256) as u8)}}_=>{let i=r.n(g.len());let e=(i+r.n(300)).min(g.len());for x in &mut g[i..e]{*x=r.n(256) as u8}}}}
  let th=[2,2,2,2,1,3][r.n(6)];let ch=[0,16<<10,16<<10,64<<10,256<<10,3000][r.n(6)];
  let(pb,pl)=(&mut db,&mut dl);let x=run!(base,pb,base::Input::from(g.clone()),th,ch);let y=run!(lead,pl,lead::Input::from(g.clone()),th,ch);n+=1;
  if !m{valid+=1;let w=raw.concat();assert!(y.0.as_ref()==Ok(&w)&&y.2==w,"WRONG valid {n}")}
  if let Ok(v)=&y.0{assert!(y.1==Ok(v.len() as u64)&&y.2==*v,"decode and decode_to differ")}
  if x.2!=y.2{pre+=1;assert!(x.1.is_err());assert!(x.2.starts_with(&y.2)||y.2.starts_with(&x.2),"bytes before the error differ")}
  for (p,q) in [(x.0.as_ref().map(|v|v.len() as u64).map_err(|e|e.clone()),y.0.as_ref().map(|v|v.len() as u64).map_err(|e|e.clone())),(x.1.clone(),y.1.clone())]{if p!=q{bad+=1;*kinds.entry(format!("{th}: {p:?} -> {q:?}")).or_insert(0)+=1}}
  if let (Ok(p),Ok(q))=(&x.0,&y.0){assert!(p==q)}
 }println!("seed {} files {n} valid {valid} errdiff {bad} partial-output-length-differs {pre} {kinds:#?}",a[1]);}
