//! Copy this file and cases.rs into the original engine's tests directory to regenerate fixtures.

mod cases;

use openclipmultiband::OpenClipMultiband;
use openplugin::prelude::Plugin;
use std::process::Command;

#[test]
#[ignore = "writes a reference fixture from the original engine"]
fn record() {
    let target = std::env::var("CLIP_BANDS_TARGET").unwrap();
    let source = std::env::var("CLIP_BANDS_SOURCE_REV").unwrap();
    assert_eq!(target, format!("{}-apple-darwin", std::env::consts::ARCH));
    let compiler = Command::new("rustc").arg("--version").output().unwrap();
    assert!(compiler.status.success());
    let compiler = std::str::from_utf8(&compiler.stdout).unwrap().trim();
    let metadata = format!(
        "source_revision={source}\ntarget={target}\ncompiler={compiler}\ncommand=CLIP_BANDS_OUTPUT=reference.bin CLIP_BANDS_SOURCE_REV={source} CLIP_BANDS_TARGET={target} cargo test --release --locked --target {target} --test clip_bands_reference -- --ignored\n"
    );
    let mut bytes = b"OCMBREF2".to_vec();
    bytes.extend_from_slice(&(metadata.len() as u32).to_le_bytes());
    bytes.extend_from_slice(metadata.as_bytes());
    let rendered = cases::render_cases(|rate, max_block, blocks, setup, changes| {
        let mut plugin = OpenClipMultiband::default();
        assert!(plugin.set_param("autoGain", 0.0));
        assert!(plugin.set_param("delta", 0.0));
        for &(id, value) in setup {
            assert!(plugin.set_param(id, value));
        }
        plugin.prepare(rate, max_block, 2);
        let (mut left, mut right) = cases::stimulus(cases::FRAMES);
        let mut at = 0;
        for &block in blocks.iter().cycle() {
            for &(_, parameters) in changes.iter().filter(|(when, _)| *when == at) {
                for &(id, value) in parameters {
                    assert!(plugin.set_param(id, value));
                }
            }
            let end = (at + block).min(left.len());
            plugin.process(&mut [&mut left[at..end], &mut right[at..end]], end - at);
            at = end;
            if at == left.len() {
                break;
            }
        }
        (plugin.latency() as u32, left, right)
    });
    bytes.extend_from_slice(&(rendered.len() as u32).to_le_bytes());
    for (latency, left, right) in rendered {
        bytes.extend_from_slice(&latency.to_le_bytes());
        bytes.extend_from_slice(&(left.len() as u32).to_le_bytes());
        for (l, r) in left.into_iter().zip(right) {
            bytes.extend_from_slice(&l.to_le_bytes());
            bytes.extend_from_slice(&r.to_le_bytes());
        }
    }
    std::fs::write(std::env::var_os("CLIP_BANDS_OUTPUT").unwrap(), bytes).unwrap();
}
