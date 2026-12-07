
## R3. Key Source with Ext Key (plugin sidechain, each of the four stems, no sidechain, own stem; key in step)

Result: **the stem keys are sample-exact copies of the plugin sidechain fed that stem; the tool follows the key it is given.
One tool, the multiband, reacts 61 ms before its key (a property of the multiband, below).**
Method (`h3keys`, `logs/h3keys2.txt`; `h3onset`, `h3mbkey`): nine cases, each tool with settings under which it depends strongly on
its key, on its stem and again behind another tool (a Suppressor or a PrecisionEQ) on the same stem so that the key has to be
delayed: compressor on vocals / behind a Suppressor, Dynamics Restore on drums / behind a PrecisionEQ, multiband on drums /
behind a PrecisionEQ, DynEQ on bass / on vocals behind a Suppressor, Suppressor on vocals. The tool's stem is soloed.
Route A: Ext Key = stem X must give the very same output as Ext Key = Sidechain when the plugin's sidechain carries exactly
stem X as the module has separated it (`rig.stem`), and a different one when that sidechain is one sample late.
Route B: a stem key equal to the tool's own stem against the tool's Internal detector; and the onset of the tool's reaction to a
burst in the key (`h3onset`).

| what | result |
|---|---|
| stem key = sidechain carrying that stem, 4 stems x 9 cases (36 pairs) | **bit equal, -240 dBFS, in 35 of 36 pairs**; the 36th is the Suppressor's own stem, which it refuses on purpose. In the 7 cases without a PrecisionEQ in front they are bit equal from the first sample. With a PrecisionEQ in front they are bit equal (Restore) or at most -117 dBFS apart (multiband, the PrecisionEQ's own rounding) from 0.25 s on |
| the same, with the sidechain one sample late | different in all 35: compressor -71 to -77 dBFS, Restore -45 to -77, DynEQ -73 to -86, Suppressor -87 to -100, multiband -96 to -107 (bit different; the multiband's long time constants make one sample small) |
| a stem key with a plugin sidechain present as well | the stem key wins: -240 dBFS in all 36 |
| the four stem keys against one another | four different outputs in every case |
| Ext Key = the tool's own stem | the Suppressor refuses it (bit equal to no key, by design: `not_by_itself`); compressor, DynEQ, Restore take it and equal their Internal detector from 0.25 s on (compressor -135, DynEQ -100 to -106, Restore -240 dBFS; from 0.5 s -132 to -240); **the multiband does not: -23 dBFS throughout, see below** |
| no sidechain, Ext Key = Sidechain | compressor = tool off (-240 dBFS); multiband, DynEQ, Restore, Suppressor = their Internal detector (-240 against Internal) |
| silent sidechain | the tool sees silence: it does not fall back to its Internal detector (compressor = tool off, -240) |

Why the first 0.25 s differ with a PrecisionEQ in front, and in the own-stem line: a render that has a PrecisionEQ in it cannot
start from a reset (its filters are designed again on a thread of its own), so it starts with the stems' gate open and with the
sidechain history of the pass before in the first `before` samples; the comparisons are therefore also made from 0.25 s.

**Observation (multiband): its external key is not band-split and not delayed by the band split; the multiband reacts 61 ms early.**
In `crates/multiband/src/lib.rs:547-549` every band's section gets the key as given (full band) while `band_left` is the output of
the linear-phase band split, 3047 samples late. `h3onset`: a 20 ms burst in the plugin sidechain at 0.9 s keys each tool on its
stem, gain of the stem against the tool off, in input time (output aligned by the reported latency):

| tool (stem), latency | gain first moves, from the burst | largest change |
|---|---|---|
| compressor (vocals), 87 | +0 samples | -26.2 dB at +960 |
| Dynamics Restore (drums), 103 | +64 | +5.3 dB at +928 |
| DynEQ (bass), 0 | +192 (its attack) | -23.2 dB at +2080 |
| Suppressor Unmask (vocals), 2047 | -1184 (its 2048 window: a frame that contains the burst's first samples ducks the whole frame) | -17.9 dB at +1792 |
| **multiband (drums), 3047** | **-2912 (61 ms before the burst)** | -17.7 dB at -1344, before the burst |

The multiband's own-stem key against its Internal detector is -22 to -23 dBFS apart from the first to the last sample, with the
gate, de-expander and limiter off as well, and for a key shifted by anything from -1024 to +1024 samples (`logs/h3mbkey.txt`): the
difference is that every band detects from the full-band key, not from its band. For a duck-the-bass-on-the-kick use the bass
is ducked before the kick sounds. The module aligns the key to the tool's input as it says (its job); how a tool then meets its key
is the tool's. Not changed here.
