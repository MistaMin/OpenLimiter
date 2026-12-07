//! Writes the module's own stems of the excerpt as raw floats (left then right), so that the EQ crate alone and
//! both commits are fed the very same audio: `fx_export IN.wav MODEL.onnx OUTDIR`.
use pfix::*;
use stem_master::StemMaster;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut rig = Rig::new(StemMaster::default(), &a[1], None, &a[2]);
    std::fs::create_dir_all(&a[3]).expect("dir");
    for q in 0..4 {
        let s = rig.stem(q);
        let mut b = Vec::new();
        s[0].iter().chain(&s[1]).for_each(|v| b.extend(v.to_le_bytes()));
        std::fs::write(format!("{}/stem-{}.f32", a[3], STEMS[q]), b).expect("write");
    }
    println!("stems written to {}", a[3]);
}
