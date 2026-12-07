//! 93f98c5 and 07d50dc. (a) The new read-out: does the plugin's sidechain reach the module (view value 6): before any block, with
//! no sidechain, with a silent one, with noise, and with none again. (b) The Suppressor's Floor: the stem tool's default and value in
//! a fresh module, the chain's module default, Depth's default; and that the default is what the DSP uses: Unmask on the other stem
//! keyed by the vocals at full Depth with the Floor untouched equals the Floor set to -60 dB bit for bit, differs from -80, and how
//! much the other stem loses while the voice sings.
//!
//!   h7side IN.wav MODEL.onnx
use h7probe::*;
use olm_api::Module;
use reso_suppress::ResonanceSuppressor;
use stem_master::StemMaster;

fn read_view(rig: &Rig) -> Vec<f32> {
    let mut out = [9.0f32; 16];
    let len = rig.m.view(&mut out);
    out[..len].to_vec()
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut rig = Rig::new(StemMaster::default(), &a[1], None, &a[2]);
    let n = rig.len();
    println!("== (b) the Suppressor's Floor");
    let fi = rig.at("suppFloor");
    let (fd, di) = (rig.params[fi], rig.at("suppDepth"));
    let fresh = StemMaster::default();
    println!("   stem tool: suppFloor min {} max {} default {}; suppDepth default {}", fd.min, fd.max, fd.default, rig.params[di].default);
    let fresh_idx = fresh.params().iter().position(|p| p.id == "suppFloor").expect("floor");
    println!("   a second fresh module, before prepare: suppFloor default {}", fresh.params()[fresh_idx].default);
    let chain = ResonanceSuppressor::default();
    let cf = chain.params().iter().position(|p| p.id == "floor").expect("chain floor");
    let cd = chain.params().iter().position(|p| p.id == "depth").expect("chain depth");
    println!("   chain Suppressor (reso_suppress::ResonanceSuppressor, what the chain makes): floor default {}, depth default {}", chain.params()[cf].default, chain.params()[cd].default);

    let vocals = rig.stem(0);
    let mut off_v = rig.defaults.clone();
    off_v[rig.at("otherSolo")] = 1.0;
    let off = rig.render(&off_v);
    let on_v = |rig: &Rig, floor: Option<f32>| {
        let mut v = off_v.clone();
        for (id, x) in [("suppOn", 1.0f32), ("suppStem", 1.0), ("suppSidechain", 1.0), ("suppUnmask", 1.0), ("suppDepth", 100.0), ("suppSharpness", 100.0), ("suppExtKey", 1.0)] {
            v[rig.at(id)] = x;
        }
        if let Some(f) = floor {
            v[rig.at("suppFloor")] = f;
        }
        v
    };
    let (default_out, m60, m80) = (rig.render(&on_v(&rig, None)), rig.render(&on_v(&rig, Some(-60.0))), rig.render(&on_v(&rig, Some(-80.0))));
    println!("   Unmask on the other stem keyed by the vocals, Depth 100: Floor untouched vs set to -60: {:.1} dBFS; vs set to -80: {:.1} dBFS",
        db(rig.diff(&default_out, &m60, 0)), db(rig.diff(&default_out, &m80, 0)));
    // the loss of the other stem while the voice sings: frames of 4096 samples by the vocal stem's own level
    let win = 4096usize;
    let level = |f: usize| -> f64 { 10.0 * ((0..2).map(|c| (0..win).map(|k| f64::from(vocals[c][f * win + k]).powi(2)).sum::<f64>()).sum::<f64>() / (2 * win) as f64 + 1e-30).log10() };
    let frames = (n - 2 * win) / win;
    let sing: Vec<usize> = (1..frames).filter(|&f| level(f) > -40.0).collect();
    let quiet: Vec<usize> = (1..frames).filter(|&f| level(f) < -60.0).collect();
    let loss = |on: &Audio, set: &[usize]| -> f64 {
        let e = |x: &Audio, f: usize| (0..2).map(|c| (0..win).map(|k| f64::from(x.data[c * n + f * win + k + x.latency]).powi(2)).sum::<f64>()).sum::<f64>();
        let (a, b): (f64, f64) = set.iter().fold((0.0, 0.0), |s, &f| (s.0 + e(on, f), s.1 + e(&off, f)));
        10.0 * ((a + 1e-30) / (b + 1e-30)).log10()
    };
    println!("   other stem against the tool off, in {} frames where the vocals are above -40 dBFS / {} frames below -60 dBFS: Floor -80 {:.1} / {:.1} dB, -60 {:.1} / {:.1} dB, untouched {:.1} / {:.1} dB",
        sing.len(), quiet.len(), loss(&m80, &sing), loss(&m80, &quiet), loss(&m60, &sing), loss(&m60, &quiet), loss(&default_out, &sing), loss(&default_out, &quiet));
    println!("\n== (a) the sidechain read-out, view()[6]; the view has {} values", read_view(&rig).len());
    // The rig's pass ends with a block that comes without a sidechain, so the read-out is taken from blocks given here, one at a time.
    let mut rng = 0x2468_ace1u32;
    let mut noise_block = || -> Vec<f32> {
        (0..BLOCK)
            .map(|_| {
                rng ^= rng << 13;
                rng ^= rng >> 17;
                rng ^= rng << 5;
                0.1 * ((rng >> 8) as f32 / 8_388_608.0 - 1.0)
            })
            .collect()
    };
    let v = rig.defaults.clone();
    println!("   fresh rig, before any block of mine: view[6] = {:?}", read_view(&rig).get(6));
    let _ = rig.render(&v);
    println!("   after the rig's own render (which ends with a block without a sidechain): view[6] = {:?}", read_view(&rig).get(6));
    for playing in [false, true] {
        rig.m.set_transport(playing, 0);
        let mut seq = Vec::new();
        for (label, side) in [("no sidechain", 0u8), ("a silent sidechain", 1), ("a sidechain with noise", 2), ("no sidechain again", 0), ("noise again", 2), ("a sidechain one sample too short", 3)] {
            let (mut l, mut r) = (noise_block(), noise_block());
            let (kl, kr) = (noise_block(), noise_block());
            let zeros = vec![0.0f32; BLOCK];
            match side {
                0 => rig.m.process(&mut l, &mut r),
                1 => rig.m.process_keyed(&mut l, &mut r, &zeros, &zeros),
                2 => rig.m.process_keyed(&mut l, &mut r, &kl, &kr),
                _ => rig.m.process_keyed(&mut l, &mut r, &kl[..BLOCK - 1], &kr[..BLOCK - 1]),
            }
            seq.push(format!("{label}: {:?}", read_view(&rig).get(6)));
        }
        println!("   {}: view[6] after a block with {}", if playing { "host playing" } else { "host stopped" }, seq.join("; "));
    }

}
