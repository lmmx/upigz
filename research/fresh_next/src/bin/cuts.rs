#![forbid(unsafe_code)]
//! Single-member constructor and full work on deterministic block-aligned cuts.
//! No parallel scheduling or speculative finder. No output consumer in counted runs.
use std::hint::black_box;
use upigz_w5_candidate::{
    pad_input,
    repairs::repaired_gzip::{parse_header_bounded, verify_trailer_bounded},
};

macro_rules! expanded {
    (po,$tok:expr) => {
        $tok.out_len
    };
    (tail,$tok:expr) => {
        $tok.symbolic
    };
}
macro_rules! measure {
    ($kind:ident,$module:path, $input:expr, $end:expr, $body:expr, $cb:expr, $mode:expr, $size:expr) => {{
        use $module as k;
        let mut worker=k::Pass1Worker::new();
        let mut tok=k::TokenBuf::with_chunk_cap($cb);
        let mut phi=Box::new([0u16;k::WINDOW]);
        let mut prev=Box::new([0u8;k::WINDOW]);
        let mut next=prev.clone();
        let mut bp=($body*8) as u64;
        let mut hist=0; let mut symbolic=0;
        let mut output=if $mode=="build" {Vec::new()} else {vec![0u8;$size]};
        let mut crc=crc32fast::Hasher::new();
        let (mut n,mut lits,mut commands,mut chunks,mut peak,mut cap)=(0,0,0,0,0,0);
        loop {
            let stop=bp+($cb*8) as u64;
            worker.run_start($input,$end,bp,stop,&mut tok,&mut phi).unwrap();
            tok.finalize_cmds();
            black_box((&tok,&phi));
            chunks+=1;symbolic+=expanded!($kind,tok);
            lits+=tok.lits_len;
            commands+=tok.cmds.len()*4;
            cap=cap.max(tok.lits.capacity()+4*tok.cmds.capacity());
            peak=peak.max(tok.lits.len()+4*tok.cmds.len());
            let end=n+tok.out_len;
            if $mode!="build" {
                let c=k::replay_tokens_k4(&tok,&prev,hist,&mut output[n..end]).unwrap();
                crc.combine(&crc32fast::Hasher::new_with_initial_len(c,tok.out_len as u64));
                hist=k::resolve_phi_valid(&phi,&prev,hist,tok.out_len,&mut next);
                std::mem::swap(&mut prev,&mut next);
                if $mode!="full" {assert_eq!(&prev[k::WINDOW-hist..],&output[end-hist..end]);}
            }
            n=end;
            assert!(tok.end_bitpos>bp);
            bp=tok.end_bitpos;
            if tok.finished {break;}
        }
        assert_eq!(bp as usize,$end*8);
        assert_eq!(n,$size);
        if $mode!="build" {
            verify_trailer_bounded($input,$end,$end+8,crc.finalize(),n as u32).unwrap();
            black_box(&output);
            if $mode!="full" {assert!(output==std::fs::read($mode).unwrap());}
        }
        drop(output);
        println!(r#"{{"symbolic":{symbolic},"bytes":{n},"chunks":{chunks},"literals":{lits},"cmd_bytes":{commands},"peak_token":{peak},"slot_capacity":{cap}}}"#);
    }}
}
fn main() {
    let a: Vec<_> = std::env::args().collect();
    let [_, file, arm, kib, mode, size] = a.as_slice() else {
        panic!()
    };
    let size = size.parse::<usize>().unwrap();
    let cb = kib.parse::<usize>().unwrap() * 1024;
    let gz = std::fs::read(file).unwrap();
    let body = parse_header_bounded(&gz, 0, gz.len()).unwrap();
    let input = pad_input(&gz);
    let end = gz.len() - 8;
    drop(gz);
    match arm.as_str() {
        "po" => measure!(
            po,
            upigz_fresh_pay_once::pay_once_kernels,
            &input,
            end,
            body,
            cb,
            mode,
            size
        ),
        "tail" => measure!(
            tail,
            fresh_next::pay_once_kernels,
            &input,
            end,
            body,
            cb,
            mode,
            size
        ),
        _ => panic!(),
    }
}
