use std::io::Read;

pub type Render = (u32, Vec<f32>, Vec<f32>);
const MAX_SAMPLE_ERROR: f32 = 2e-6;

pub fn references() -> (Vec<Render>, Vec<Render>) {
    (
        read_fixture(
            include_bytes!("openclip_aarch64.bin"),
            "aarch64-apple-darwin",
        ),
        read_fixture(include_bytes!("openclip_x86_64.bin"), "x86_64-apple-darwin"),
    )
}

fn next_word(bytes: &mut &[u8]) -> [u8; 4] {
    let mut word = [0; 4];
    bytes.read_exact(&mut word).unwrap();
    word
}

fn read_fixture(mut bytes: &[u8], target: &str) -> Vec<Render> {
    let (magic, tail) = bytes.split_at(8);
    assert_eq!(magic, b"OCMBREF2");
    bytes = tail;
    let metadata_len = u32::from_le_bytes(next_word(&mut bytes)) as usize;
    let (metadata, tail) = bytes.split_at(metadata_len);
    let metadata = std::str::from_utf8(metadata).unwrap();
    assert!(metadata
        .lines()
        .any(|line| line == format!("target={target}")));
    for key in ["source_revision=", "compiler=", "command="] {
        assert!(metadata.lines().any(|line| line
            .strip_prefix(key)
            .is_some_and(|value| !value.is_empty())));
    }
    bytes = tail;
    let count = u32::from_le_bytes(next_word(&mut bytes));
    assert_eq!(count, 6);
    let mut cases = Vec::new();
    for _ in 0..count {
        let latency = u32::from_le_bytes(next_word(&mut bytes));
        let frames = u32::from_le_bytes(next_word(&mut bytes)) as usize;
        let (left, right) = (0..frames)
            .map(|_| {
                (
                    f32::from_le_bytes(next_word(&mut bytes)),
                    f32::from_le_bytes(next_word(&mut bytes)),
                )
            })
            .unzip();
        cases.push((latency, left, right));
    }
    assert!(bytes.is_empty());
    cases
}

/// A deliberate difference from the original engine: in `case`, from `frame` on, every sample is
/// within `limit` of the reference instead of equal to it.
pub type Window = (usize, usize, f32);

pub fn compare(actual: &[Render], expected: &[Render], exact: bool, windows: &[Window]) {
    assert_eq!(actual.len(), expected.len());
    for (case, ((actual_delay, left, right), (expected_delay, ref_left, ref_right))) in
        actual.iter().zip(expected).enumerate()
    {
        assert_eq!(actual_delay, expected_delay, "case {case} latency");
        for (channel, (actual, expected)) in [(left, ref_left), (right, ref_right)]
            .into_iter()
            .enumerate()
        {
            assert_eq!(
                actual.len(),
                expected.len(),
                "case {case}, channel {channel}"
            );
            for (frame, (&actual, &expected)) in actual.iter().zip(expected).enumerate() {
                if let Some(&(_, _, limit)) = windows.iter().find(|w| w.0 == case && frame >= w.1) {
                    assert!(
                        (actual - expected).abs() <= limit,
                        "case {case} channel {channel} frame {frame}: {actual} vs {expected}, inside the window"
                    );
                } else if exact {
                    assert_eq!(
                        actual.to_bits(),
                        expected.to_bits(),
                        "case {case} channel {channel} frame {frame}"
                    );
                } else {
                    assert!(
                        (actual - expected).abs() <= MAX_SAMPLE_ERROR,
                        "case {case} channel {channel} frame {frame}: {actual} vs {expected}"
                    );
                }
            }
        }
    }
}
