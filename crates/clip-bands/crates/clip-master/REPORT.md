# Master 8x

**Use Master 8x on the summed output.** At the default settings and 48 kHz, worst alias power was −67.9 dBc at +12 dB and −61.1 dBc at +24 dB. The sample peak reached 0.99654× ceiling. The shared 4× meter read 1.000004× and the independent 16× meter read 0.99446× on the 37-sample step train. Latency is 64 samples, or 1.33 ms at 48 kHz.

## Controls and gain staging

| Control | Recommended start | Action |
|---|---:|---|
| Master drive | 0 dB | The host applies drive before this engine. Raise it until the master takes about 0.5–1 dB off occasional summed peaks. |
| Master ceiling | −1.0 dBFS | Sets the strict sample limit and gives the rendered file some headroom for later rate conversion. |
| Shape | 50% | Sets the half-width of the knee from 3.5% to 43.5% of the ceiling. At 50%, the static curve is linear through 76.5% of the ceiling and reaches its plateau at 123.5%. |
| Character | 50% | Sets the linked peak guard’s recovery time constant from 8 to 80 ms. The default is 44 ms. Shorter settings restore level sooner after a crest. |
| Output trim | 0 dB | Keep positive gain and loudness compensation upstream of the final guard to preserve the output rail. |

Start the bands at **0 dB drive, 0 dBFS ceiling and 0 dB trim**. Add drive, or lower the ceiling, on the band responsible for an excessive crest. Aim for roughly **1–3 dB on isolated band peaks**. Adjust its output trim to keep the spectral balance. A strong bass hit or snare can then lose most of its excess before it meets the rest of the mix. The master catches coincident band peaks and crossover-related waveform changes that only exist after summation. If the master regularly removes more than about 2 dB, check the band trims and dominant transients. Sustained broadband clipping makes unrelated bands intermodulate. These are starting settings for a listening pass.

## Signal path

Three 2× interpolators produce an 8× stream for each channel. A symmetric local interval average clips that stream. Three decimators return it to host rate. A linked look-ahead gain stage examines the reconstructed output of both channels, applies one gain to both, then clamps each emitted sample to the current ceiling.

### Transfer curve and interval integral

Let `C` be the linear ceiling, `w = C(0.035 + 0.40·shape)`, `k = C − w`, `D = 2w`, and `a = |x|`. On the positive half-axis the static curve is

```text
f(a) = a                                      a ≤ k
     = k + D(t − t³ + t⁴/2),  t = (a−k)/D    k < a < k+D
     = C                                      a ≥ k+D
```

Odd reflection supplies the negative half. The knee integrates the slope `1 − 3t² + 2t³`, so value, slope and curvature join continuously at both ends.

For the even antiderivative, set `b = min(a,k)`, `d = clamp(a−k,0,D)` and `t = d/D`.

```text
F(x) = b²/2 + k·d + d²(1/2 − t²/4 + t³/10) + C·max(a−k−D, 0)
```

For oversampled centre `m = u[j]`, approximate the local waveform with its centred tangent. Its half-interval in amplitude is `r = |u[j+1] − u[j−1]|/4`. The output is `(F(m+r)−F(m−r))/(2r)`. Entirely linear or saturated intervals give `m` or the signed ceiling directly. For `r ≤ 0.002w` the midpoint value avoids cancellation. The implementation evaluates other divided differences in double precision. Integrating an affine segment around its centre preserves its level exactly. The slope estimate is an approximation to the input between 8× samples. The quadrature test checks the integral separately from that approximation.

### Resampling and latency

Each interpolation stage passes the delayed integer phase directly. For a half-sample between indices `n` and `n+1`, the other phase is `Σ h[i](x[n−i]+x[n+1+i])`. The stages use 18, 5 and 4 symmetric pairs, from host rate outward. Their coefficients approximate a unit half-sample delay over 0.908, 0.54 and 0.32 of the respective input Nyquist frequencies. They are normalized to unity at DC. The two inner decimators use the corresponding half-band filters at half the interpolation gain.

The final decimator uses a separate 73-tap symmetric low-pass. Its transition ends at the output Nyquist frequency. At 48 kHz the passband fit extends to 20.16 kHz. The separate 44.1 kHz coefficient bank extends the passband to 20.04 kHz. This matters for a tone near 8 kHz whose third harmonic sits at the reconstruction boundary. Leaving a large component there makes the linked gain follow a slow beat as its sample phase rotates. Replacing the half-band output filter with this decimator improved the measured 4× prototype’s +12 dB result from −28.2 to −42.2 dBc.

The outer, middle and inner round trips contribute 36, 5 and 2 host samples. The centred nonlinear stage adds 1 and the peak guard adds 20. The **64-sample latency** is fixed at all four tested rates. The FIRs are symmetric and introduce pre- and post-ringing around sharp events.

### Peak guard

The detector inspects the integer sample and the three quarter-sample phases in a 32-tap interpolation window. At 48 kHz and above its kernel is `sinc(t)·(1+cos(πt/16))/2`. At 44.1 kHz a wider-band fractional-delay fit covers 0.955 of host Nyquist, with greater weight below 0.855 Nyquist. The two quarter phases share sums and differences of symmetric tap pairs.

The largest sampled magnitude `|b|` in an interval has signed neighbours `a` and `d` on that 4× grid. Write `k₂ = |2b−a−d|` and `s = min(|d−a|, k₂)`. The peak estimate is `|b| + s²/(8·max(k₂,10⁻¹²))`. Limiting the slope bounds the fitted vertex to half a grid interval. Sub-grid refinement reduces phase-dependent gain modulation on steady high tones.

Using the larger channel estimate `P`, the gain demand is `min(1, 0.996C/max(P,10⁻¹²))`. A falling demand attacks immediately in the detector. Recovering gain moves toward unity with coefficient `1/(sample_rate·(0.008+0.072·character))`. A five-sample moving average spreads the gain attack over the forecast. Both channels receive that same gain so a left-only overshoot cannot pull the stereo image sideways through independent safety gains.

The last operation is `clamp(y, −C_target, C_target)`. This gives a strict **sample** bound, including the first sample after a ceiling change. For **inter-sample** peaks the guarantee is empirical. Meter bandwidth, interpolation length, grid spacing and subsequent processing affect the answer. The denser independent fixtures reached 1.01556×.

## Design comparisons

Prototype timings are local release measurements in ns per stereo frame at the default macro settings. These exploratory builds used a 0.998 detector margin and single-precision interval arithmetic. The final bench below includes the revised detector margin and numerical precision.

| Nonlinear stage with refined guard | Worst alias at +12 dB | Worst alias at +24 dB | ns/stereo frame |
|---|---:|---:|---:|
| 8× point sampling | −68.1 dBc | −42.0 dBc | 63.0 |
| 16× point sampling | −68.2 dBc | −54.6 dBc | 84.0 |
| 4× with centred interval integral | −66.3 dBc | −55.5 dBc | 77.6 |
| 8× with centred interval integral | −67.9 dBc | −61.2 dBc | 103.0 |

At 4× the integral gave a lower alias floor at +24 dB than point sampling at 16×, saving about 6 ns. At 8× the integral suppressed another 5.7 dB on the hardest drive. At ordinary mastering levels the 8× point-sampled prototype already did well. The extra work in the selected engine buys rejection on unusually hot input to the final slot.

### Linear-phase versus minimum-phase

For an offline comparison, each of the six FIRs was also factored to minimum phase. The calculation used the real cepstrum of its log magnitude, a 524288-point transform and the original FIR support. Both signal paths used the same centred clipping integral. The alias measurement here is immediately after decimation and before the peak guard. The group delays below describe the resampling filters alone, in host samples at 48 kHz.

| Resampling filters | 20 Hz | 1 kHz | 10 kHz | 20 kHz | Worst alias +12 dB | Worst alias +24 dB |
|---|---:|---:|---:|---:|---:|---:|
| Linear phase | 43.00 | 43.00 | 43.00 | 43.00 | −67.9 dBc | −61.7 dBc |
| Minimum phase | 3.62 | 3.62 | 4.22 | 10.44 | −56.8 dBc | −54.3 dBc |

The small-signal filter impulse maximum moved from sample 43 to sample 4. Retaining the tangent stage and guard would put those maxima at 64 and 25 respectively. The minimum-phase design has less delay at low frequencies and its high-frequency delay varies. The linear-phase design keeps one delay for summation, bypass and delta alignment. It also reduced the worst alias by 11.1 dB at +12 dB in this comparison.

## Shared release bench

The 48 kHz run used the local arm64 machine and the shared bench’s stereo, 512-frame noise timing. The alias, harmonics, flatness and CPU rows follow the stated macro settings. The shared rail helper always uses Shape and Character at 50% and takes the maximum across sines, noise and steps at two ceilings. Its printed 1.0000× rounds 1.00000380×. The separate 37-sample step result above identifies the step fixture specifically.

### Master 8x (shape 0.5, character 0.5, 48 kHz, latency 64 smp)

| Worst alias dBc over 1k..12k tones, -6 dBFS + drive | 0 dB | +6 dB | +12 dB | +24 dB |
|---|---:|---:|---:|---:|
| alias | -138.1 | -73.9 | -67.9 | -61.1 |

1 kHz at +12 dB, H2..H9 dBc: -300.0 / -13.0 / -300.0 / -27.3 / -300.0 / -36.6 / -300.0 / -34.2
Small-signal (-40 dBFS) worst level error 20 Hz..20 kHz: 0.0090 dB
Worst peak / ceiling at +24 dB (sines, noise, steps; ceilings 1.0 and 0.5): sample 0.9965x, true-peak 1.0000x
CPU: 106.0 ns per stereo frame (noise, +12 dB, release build)

### Master 8x (shape 0, character 0, 48 kHz, latency 64 smp)

| Worst alias dBc over 1k..12k tones, -6 dBFS + drive | 0 dB | +6 dB | +12 dB | +24 dB |
|---|---:|---:|---:|---:|
| alias | -138.1 | -77.0 | -66.9 | -55.2 |

1 kHz at +12 dB, H2..H9 dBc: -300.0 / -12.9 / -300.0 / -27.0 / -300.0 / -35.7 / -300.0 / -33.0
Small-signal (-40 dBFS) worst level error 20 Hz..20 kHz: 0.0090 dB
Worst peak / ceiling at +24 dB (sines, noise, steps; ceilings 1.0 and 0.5): sample 0.9965x, true-peak 1.0000x
CPU: 90.7 ns per stereo frame (noise, +12 dB, release build)

### Master 8x (shape 1, character 1, 48 kHz, latency 64 smp)

| Worst alias dBc over 1k..12k tones, -6 dBFS + drive | 0 dB | +6 dB | +12 dB | +24 dB |
|---|---:|---:|---:|---:|
| alias | -138.1 | -75.0 | -68.0 | -64.0 |

1 kHz at +12 dB, H2..H9 dBc: -300.0 / -13.3 / -300.0 / -28.0 / -300.0 / -39.1 / -300.0 / -37.7
Small-signal (-40 dBFS) worst level error 20 Hz..20 kHz: 0.0090 dB
Worst peak / ceiling at +24 dB (sines, noise, steps; ceilings 1.0 and 0.5): sample 0.9965x, true-peak 1.0000x
CPU: 116.4 ns per stereo frame (noise, +12 dB, release build)

The plain hard-clip reference reads −154 / −154 / −12.7 / −7.6 dBc across the same four drives, has zero latency and a flat clean passband. At +6 dB the test tone already enters the default master knee, which accounts for the higher distortion floor at that drive.

## Verification and limits

| Check | Result |
|---|---|
| Shared contract | Passed at 44.1, 48, 96 and 192 kHz for three macro settings, irregular blocks, reset, extreme samples and silence. |
| Small-signal response | Worst absolute errors on a 10 Hz frequency grid through 20 kHz were 0.03060, 0.01421, 0.00432 and 0.00214 dB at those rates respectively. The impulse maximum fell at the reported delay and its two sides matched. |
| Static and integrated curve | Quadrature and odd-reflection tests passed at both joins, close endpoints, broad crossing intervals and three shapes. |
| Control changes | Repeated and single-frame processing agree within 0.000001. The end-to-end Shape sweep on a held near-rail tone stayed below 0.0006 sample-to-sample change. |
| Stereo | Channel swapping and polarity reversal reproduced the corresponding output. A one-sided transient attenuated both channels, and Character changed the measured recovery on the steady side. |
| Independent 16× reconstruction | A 128-tap windowed-sinc analysis measured up to 1.00829× on steps, near-Nyquist tones, noise, impulses and sweeps. A separate phase-shifted multitone and burst set reached 1.01556× over three ceilings at 44.1 and 48 kHz. |
| Release tests | Nine normal tests passed, plus the separately invoked ignored report. The crate also passed the linter with warnings treated as errors. |

The FIR and interval histories are fixed-size. Work is tiled in up to 64 frames to vectorize the convolutions. Every history advances by the actual sample count. Processing, parameter updates and reset use bounded loops and fixed storage. Inputs smaller than 10⁻²⁴ are zeroed before the filters. The gain state stays near unity and silence flushes the finite audio history.

Shape, Character and the working ceiling slew with a 4 ms time constant. A new lower absolute rail takes effect immediately. A large instantaneous ceiling drop during a sustained loud signal can consequently produce a discontinuity. For an audible fade, automate the ceiling along a ramp. After a loud crest the shared recovery can briefly attenuate quiet material. At the strongest settings the result will depend on programme material and listening level.

Reproduce from the project root:

```sh
CARGO_TARGET_DIR=target/clip-master cargo test --release -p clip-master
CARGO_TARGET_DIR=target/clip-master cargo test --release -p clip-master -- --ignored --nocapture
```

## Ranked recommendation

**1. Ship Master 8x as the master-slot default.** Against the plain hard clip, it lowered worst alias power by 55.2 dB at +12 dB and 53.5 dB at +24 dB. The shared reconstructed peak fell from 2.38× to 1.0000× while 1 kHz H3 stayed within 0.1 dB of the reference. The 64-sample delay and measured CPU fit the final-slot budget. Keep the master focused on coincident peaks and use band drive to shape individual transients.
