pub const FRAMES: usize = 2048;

pub type Params = &'static [(&'static str, f32)];
pub type Changes = &'static [(usize, Params)];

pub fn stimulus(n: usize) -> (Vec<f32>, Vec<f32>) {
    let mut seed = 0x1357_9bdfu32;
    let mut l = Vec::with_capacity(n);
    let mut r = Vec::with_capacity(n);
    for i in 0..n {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let nz_l = (seed >> 8) as f32 / (1u32 << 23) as f32 - 1.0;
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let nz_r = (seed >> 8) as f32 / (1u32 << 23) as f32 - 1.0;
        let env = if (i / 256) % 2 == 1 { 1.6 } else { 0.35 };
        let t = i as f32;
        let xl = env
            * (0.45 * (t * 0.011).sin()
                + 0.30 * (t * 0.14).sin()
                + 0.20 * (t * 0.93).sin()
                + 0.15 * nz_l);
        let xr = env
            * (0.40 * (t * 0.017).cos()
                + 0.35 * (t * 0.19).sin()
                + 0.15 * (t * 1.11).cos()
                + 0.15 * nz_r);
        l.push(xl);
        r.push(xr);
    }
    (l, r)
}

pub fn render_cases<T>(run_case: impl Fn(f32, usize, &[usize], Params, Changes) -> T) -> [T; 6] {
    const MID1: Params = &[
        ("allDrive", 9.0),
        ("blend", 30.0),
        ("mix", 70.0),
        ("b1.bypass", 1.0),
        ("outCeilingOn", 0.0),
    ];
    const MID2: Params = &[("algorithm", 0.0)];

    [
        run_case(48_000.0, 256, &[256], &[], &[]),
        run_case(
            48_000.0,
            256,
            &[1, 17, 64, 129, 256, 33],
            &[
                ("input", 2.0),
                ("output", -1.0),
                ("bandCount", 5.0),
                ("xoverSlope", 2.0),
                ("algorithm", 3.0),
                ("shape", 45.0),
                ("character", 70.0),
                ("aa", 1.0),
                ("oversampling", 1.0),
                ("blend", 40.0),
                ("mix", 65.0),
                ("singleDrive", 8.0),
                ("singleCeiling", -6.0),
                ("allDrive", 6.0),
                ("allCeiling", -3.0),
                ("allGain", -2.0),
                ("b1.drive", 3.0),
                ("b2.ceiling", -4.5),
                ("b3.bypass", 1.0),
                ("b5.mute", 1.0),
                ("outCeilingOn", 1.0),
                ("outCeiling", -1.5),
            ],
            &[],
        ),
        run_case(
            44_100.0,
            512,
            &[128, 300],
            &[
                ("bandCount", 2.0),
                ("xoverSlope", 0.0),
                ("algorithm", 2.0),
                ("aa", 0.0),
                ("oversampling", 2.0),
                ("curveDraw", 1.0),
                ("curve1", 10.0),
                ("curve4", 40.0),
                ("curve8", 68.0),
                ("curve12", 82.0),
                ("curve16", 90.0),
                ("outCeilingOn", 0.0),
            ],
            &[],
        ),
        run_case(
            96_000.0,
            256,
            &[256],
            &[
                ("bandCount", 3.0),
                ("algorithm", 4.0),
                ("shape", 25.0),
                ("character", 80.0),
                ("b2.solo", 1.0),
                ("b2.drive", 9.0),
                ("b2.ceiling", -6.0),
                ("b2.gain", 3.0),
                ("outCeilingOn", 1.0),
                ("outCeiling", -0.5),
            ],
            &[],
        ),
        run_case(
            48_000.0,
            256,
            &[64, 192],
            &[
                ("zeroLatency", 1.0),
                ("bandCount", 0.0),
                ("algorithm", 1.0),
                ("allDrive", 10.0),
                ("allCeiling", -4.0),
                ("blend", 75.0),
                ("mix", 80.0),
                ("singleDrive", 6.0),
                ("singleCeiling", -5.0),
                ("outCeilingOn", 1.0),
                ("outCeiling", -2.0),
            ],
            &[],
        ),
        run_case(
            48_000.0,
            256,
            &[128],
            &[
                ("bandCount", 3.0),
                ("algorithm", 5.0),
                ("aa", 2.0),
                ("oversampling", 1.0),
            ],
            &[(512, MID1), (1024, MID2)],
        ),
    ]
}
