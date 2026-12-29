#![forbid(unsafe_code)]
//! Single-member constructor and full work on deterministic block-aligned cuts.
//! No parallel scheduling or speculative finder. No output consumer in counted runs.
use std::hint::black_box;
use upigz_w5_candidate::{
    pad_input,
    repairs::repaired_gzip::{parse_header_bounded, verify_trailer_bounded},
};

macro_rules! stage {
    (owned, $w:ident, $phi:ident, $input:expr, $end:expr, $bp:ident,$stop:ident,$tok:ident) => {{
        $w.start_held($input, $end, $bp, $stop, &mut $tok).unwrap();
        black_box(&$w.ring);
    }};
    (copied, $w:ident, $phi:ident, $input:expr, $end:expr, $bp:ident,$stop:ident,$tok:ident) => {{
        $w.run_start($input, $end, $bp, $stop, &mut $tok, &mut $phi)
            .unwrap();
    }};
}

macro_rules! resolve {
    (owned,$k:ident,$w:ident,$phi:ident,$prev:ident,$hist:ident,$tok:ident,$next:ident) => {
        $w.resolve_held(&$prev, $hist, &mut $next)
    };
    (copied,$k:ident,$w:ident,$phi:ident,$prev:ident,$hist:ident,$tok:ident,$next:ident) => {
        $k::resolve_phi_valid(&$phi, &$prev, $hist, $tok.out_len, &mut $next)
    };
}

macro_rules! temporary {
    (owned,$k:ident) => {
        ()
    };
    (copied,$k:ident) => {
        Box::new([0u16; $k::WINDOW])
    };
}

macro_rules! slot {
    (owned, $k:ident,$input:expr,$end:expr,$body:expr,$cb:expr) => {{
        let hint = upigz_w5_candidate::lowthread::direct_1t::bomb_safe_prealloc_cap($input, $end);
        $k::TokenBuf::with_estimate($cb, hint >= ($end - $body).saturating_mul(4))
    }};
    (copied, $k:ident,$input:expr,$end:expr,$body:expr,$cb:expr) => {
        $k::TokenBuf::with_chunk_cap($cb)
    };
}

macro_rules! measure {
    ($variant:ident, $module:path, $input:expr, $end:expr, $body:expr, $cb:expr, $mode:expr, $size:expr) => {{
        use $module as k;
        let mut worker=k::Pass1Worker::new();
        let mut tok=slot!($variant,k,$input,$end,$body,$cb);
        #[allow(unused_mut)] let mut phi=temporary!($variant,k);
        let mut prev=Box::new([0u8;k::WINDOW]);
        let mut next=prev.clone();
        let mut bp=($body*8) as u64;
        let mut hist=0;
        let mut output=if $mode=="build" {Vec::new()} else {vec![0u8;$size]};
        let mut crc=crc32fast::Hasher::new();
        let (mut n,mut lits,mut commands,mut chunks,mut peak,mut cap)=(0,0,0,0,0,0);
        loop {
            let stop=bp+($cb*8) as u64;
            stage!($variant,worker,phi,$input,$end,bp,stop,tok);
            tok.finalize_cmds();
            black_box((&tok,&phi));
            chunks+=1;
            lits+=tok.lits_len;
            commands+=tok.cmds.len()*4;
            cap=cap.max(tok.lits.capacity()+4*tok.cmds.capacity());
            peak=peak.max(tok.lits.len()+4*tok.cmds.len());
            let end=n+tok.out_len;
            if $mode!="build" {
                let c=k::replay_tokens_k4(&tok,&prev,hist,&mut output[n..end]).unwrap();
                crc.combine(&crc32fast::Hasher::new_with_initial_len(c,tok.out_len as u64));
                hist=resolve!($variant,k,worker,phi,prev,hist,tok,next);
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
        println!(r#"{{"bytes":{n},"chunks":{chunks},"literals":{lits},"cmd_bytes":{commands},"peak_token":{peak},"slot_capacity":{cap}}}"#);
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
            copied,
            upigz_fresh_pay_once::pay_once_kernels,
            &input,
            end,
            body,
            cb,
            mode,
            size
        ),
        "next" => measure!(
            owned,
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
