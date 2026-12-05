#!/usr/bin/env python3
"""Adds a targeted copy of the plugin's recheck_dead_parameters test to the build 2 source copy
(src-b2, never the project). Differences from the original: the parameters still dead are grouped by
band and section; in each group's 40 random states solo, mute and bypass stay at their defaults,
the band count is at its maximum and the group's own section (or the module limiter) is on.
Input src-b2/build/dead.txt, output src-b2/build/dead-targeted.tsv."""
import os

P = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "src-b2", "src", "lib.rs")
s = open(P).read()
assert "fn qa_targeted_recheck" not in s, "already added"
start = s.index("    #[test]\n    #[ignore]\n    fn recheck_dead_parameters")
end = s.index("    /// The host sweep's last suspects", start)
body = s[start:end]


def rep(a, b):
    global body
    assert body.count(a) == 1, a
    body = body.replace(a, b)


rep("fn recheck_dead_parameters", "fn qa_targeted_recheck")
rep("""            let mut left: Vec<usize> = dead.iter().copied().filter(|&d| d >= slot.base && d < slot.base + slot.count).collect();
            if left.is_empty() {
                continue;
            }
""", """            let mut groups: std::collections::BTreeMap<String, Vec<usize>> = Default::default();
            for d in dead.iter().copied().filter(|&d| d >= slot.base && d < slot.base + slot.count) {
                let parts: Vec<&str> = INFO.params[d].id.split('.').collect();
                let key = if parts.len() > 3 { format!("{}.{}", parts[1], parts[2]) } else { parts[1].to_owned() };
                groups.entry(key).or_default().push(d);
            }
            for (key, mut left) in groups {
""")
rep("""                    if !p.id.to_ascii_lowercase().contains("solo") {""",
    """                    let id = p.id.to_ascii_lowercase();
                    if !(id.contains("solo") || id.ends_with("mute") || id.ends_with("bypass")) {""")
rep("""                let reference = render(&values);""", """                for (i, p) in INFO.params.iter().enumerate().skip(slot.base).take(slot.count) {
                    let own = format!("{}.{}.on", slot.key, key);
                    if p.id.ends_with("bandCount") {
                        values[i] = p.from_normalized(1.0);
                    } else if p.id == own {
                        values[i] = p.from_normalized(1.0);
                    }
                }
                let reference = render(&values);""")
rep("""                eprintln!("{}: state {state}, {} still dead", slot.label, left.len());""",
    """                eprintln!("{} {key}: state {state}, {} still dead", slot.label, left.len());""")
rep("""            for d in left {
                out += &format!("{d}\\t{}\\tDEAD\\t-\\n", INFO.params[d].id);
            }
        }""", """            for d in left {
                out += &format!("{d}\\t{}\\tDEAD\\t-\\n", INFO.params[d].id);
            }
            }
        }""")
rep("""build/dead-check.tsv""", """build/dead-targeted.tsv""")
open(P, "w").write(s[:end] + body + s[end:])
print("added qa_targeted_recheck")
