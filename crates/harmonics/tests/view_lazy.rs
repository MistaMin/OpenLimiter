//! `view()` runs the harmonic analysis of its first values itself, on the curve and peak of the
//! last block. Its values must not depend on how often or when it is read: one instance reads it
//! after every block, the other only now and then, after parameter changes, a reset or a prepare
//! made since the block, and twice in a row; every read has the first instance's bits.

use harmonics::*;
use olm_api::Module;

struct Rng(u32);
impl Rng {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }
    fn f(&mut self) -> f32 {
        self.next() as f32 / u32::MAX as f32
    }
}

fn bits(v: &[f32]) -> Vec<u32> {
    v.iter().map(|x| x.to_bits()).collect()
}

#[test]
fn view_is_the_same_however_often_it_is_read() {
    let mut rng = Rng(0x2545_f491);
    let (mut every, mut sometimes) = (Harmonics::default(), Harmonics::default());
    let (mut va, mut vb) = ([0.0f32; 16], [0.0f32; 16]);
    let mut reads = 0;
    for case in 0..40 {
        let rate = [44_100.0f32, 48_000.0, 96_000.0][case % 3];
        let block = [1usize, 17, 64, 512][case % 4];
        for m in [&mut every, &mut sometimes] {
            m.set_param(P_FAMILY, (case % 3) as f32);
            m.set_param(P_ANTI_ALIAS, (case % 5) as f32);
            m.set_param(P_DRIVE, 3.0 * (case % 6) as f32);
            m.prepare(rate, block);
        }
        // a fresh prepare: both show the floor
        assert_eq!(every.view(&mut va), sometimes.view(&mut vb));
        assert_eq!(bits(&va), bits(&vb), "case {case} after prepare");
        assert!(va[..view::LEN].iter().all(|&v| v == view::FLOOR_DB), "case {case}: not the floor after prepare");
        let mut t = 0.0f32;
        for blk in 0..60 {
            let amp = [0.0f32, 1e-7, 0.05, 0.7, 1.5][(blk / 7) % 5];
            let (mut l, mut r): (Vec<f32>, Vec<f32>) = (0..block)
                .map(|_| {
                    t += 0.031;
                    (amp * t.sin(), amp * (0.6 * t.sin() + 0.4 * (rng.f() - 0.5)))
                })
                .unzip();
            let (mut lc, mut rc) = (l.clone(), r.clone());
            every.process(&mut l, &mut r);
            sometimes.process(&mut lc, &mut rc);
            let na = every.view(&mut va);
            let read = rng.next().is_multiple_of(5);
            // changes made after the block and before the read: the view still shows the block
            let (p, v) = ([P_H2, P_H3, P_H4, P_H5, P_DRIVE, P_BIAS, P_FAMILY][(rng.next() % 7) as usize], rng.f() * 20.0);
            for m in [&mut every, &mut sometimes] {
                m.set_param(p, v);
            }
            if read {
                let nb = sometimes.view(&mut vb);
                assert_eq!(na, nb);
                assert_eq!(bits(&va[..na]), bits(&vb[..nb]), "case {case} block {blk}");
                let nb = sometimes.view(&mut vb);
                assert_eq!(bits(&va[..na]), bits(&vb[..nb]), "case {case} block {blk}, read twice");
                reads += 1;
            }
            if rng.next().is_multiple_of(23) {
                every.reset();
                sometimes.reset();
                every.view(&mut va);
                sometimes.view(&mut vb);
                assert_eq!(bits(&va), bits(&vb), "case {case} block {blk} after reset");
                assert!(va[..view::LEN].iter().all(|&v| v == view::FLOOR_DB), "case {case} block {blk}: not the floor after reset");
            }
        }
    }
    assert!(reads > 300, "{reads} reads");
}
