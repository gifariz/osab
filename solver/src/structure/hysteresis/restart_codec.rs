//! Bit-exact binary codec for [`Memory`] used by direct-history restart points.

use super::{LongSliders, Memory, Mode, State};

fn push_f64(out: &mut Vec<u8>, v: f64) {
    out.extend_from_slice(&v.to_bits().to_le_bytes());
}

fn take_bytes<'a>(input: &mut &'a [u8], n: usize) -> Result<&'a [u8], String> {
    if input.len() < n {
        return Err("truncated hysteresis memory".into());
    }
    let (head, tail) = input.split_at(n);
    *input = tail;
    Ok(head)
}

fn take_u8(input: &mut &[u8]) -> Result<u8, String> {
    Ok(take_bytes(input, 1)?[0])
}

fn take_u32(input: &mut &[u8]) -> Result<u32, String> {
    let b = take_bytes(input, 4)?;
    Ok(u32::from_le_bytes(b.try_into().unwrap()))
}

fn take_f64(input: &mut &[u8]) -> Result<f64, String> {
    let b = take_bytes(input, 8)?;
    Ok(f64::from_bits(u64::from_le_bytes(b.try_into().unwrap())))
}

impl Memory {
    /// Encodes all committed hysteretic state bit-exactly for restart storage.
    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(96);
        push_f64(&mut out, self.force);
        push_f64(&mut out, self.max);
        push_f64(&mut out, self.min);
        push_f64(&mut out, self.f_max);
        push_f64(&mut out, self.f_min);
        push_f64(&mut out, self.peak);
        out.extend_from_slice(&self.reversals.to_le_bytes());
        out.push(self.dir as u8);
        out.push(match self.mode {
            Mode::Envelope => 0,
            Mode::Unload => 1,
            Mode::Toward => 2,
            Mode::Knee => 3,
            Mode::Chord => 4,
        });
        match &self.state {
            State::Path(p) => {
                out.push(0);
                for &v in p {
                    push_f64(&mut out, v);
                }
            }
            State::CappedPath { p, cap } => {
                out.push(4);
                for &v in p {
                    push_f64(&mut out, v);
                }
                push_f64(&mut out, *cap);
            }
            State::Sliders { z, len } => {
                out.push(1);
                out.push(*len);
                for &v in z {
                    push_f64(&mut out, v);
                }
            }
            State::Long(long) => {
                out.push(2);
                out.extend_from_slice(&(long.z.len() as u32).to_le_bytes());
                for &v in long.z.iter() {
                    push_f64(&mut out, v);
                }
            }
            State::Capped { z, cap } => {
                out.push(3);
                for &v in z {
                    push_f64(&mut out, v);
                }
                push_f64(&mut out, *cap);
            }
        }
        out
    }

    /// Decodes committed hysteretic state previously written by [`Memory::encode`].
    pub(crate) fn decode(mut bytes: &[u8]) -> Result<Self, String> {
        let force = take_f64(&mut bytes)?;
        let max = take_f64(&mut bytes)?;
        let min = take_f64(&mut bytes)?;
        let f_max = take_f64(&mut bytes)?;
        let f_min = take_f64(&mut bytes)?;
        let peak = take_f64(&mut bytes)?;
        let reversals = take_u32(&mut bytes)?;
        let dir = take_u8(&mut bytes)? as i8;
        if !matches!(dir, -1..=1) {
            return Err(format!("invalid hysteresis direction {dir}"));
        }
        let mode = match take_u8(&mut bytes)? {
            0 => Mode::Envelope,
            1 => Mode::Unload,
            2 => Mode::Toward,
            3 => Mode::Knee,
            4 => Mode::Chord,
            other => return Err(format!("invalid hysteresis mode {other}")),
        };
        let state = match take_u8(&mut bytes)? {
            0 => State::Path([
                take_f64(&mut bytes)?,
                take_f64(&mut bytes)?,
                take_f64(&mut bytes)?,
                take_f64(&mut bytes)?,
            ]),
            1 => {
                let len = take_u8(&mut bytes)?;
                if len > 4 {
                    return Err(format!("invalid hysteresis slider count {len}"));
                }
                State::Sliders {
                    z: [
                        take_f64(&mut bytes)?,
                        take_f64(&mut bytes)?,
                        take_f64(&mut bytes)?,
                        take_f64(&mut bytes)?,
                    ],
                    len,
                }
            }
            2 => {
                let n = take_u32(&mut bytes)? as usize;
                let mut long = LongSliders::new(n);
                for slot in long.z.iter_mut() {
                    *slot = take_f64(&mut bytes)?;
                }
                State::Long(long)
            }
            3 => State::Capped {
                z: [take_f64(&mut bytes)?, take_f64(&mut bytes)?],
                cap: take_f64(&mut bytes)?,
            },
            4 => State::CappedPath {
                p: [
                    take_f64(&mut bytes)?,
                    take_f64(&mut bytes)?,
                    take_f64(&mut bytes)?,
                    take_f64(&mut bytes)?,
                ],
                cap: take_f64(&mut bytes)?,
            },
            other => return Err(format!("invalid hysteresis state tag {other}")),
        };
        if !bytes.is_empty() {
            return Err("trailing bytes in hysteresis memory".into());
        }
        Ok(Self {
            force,
            max,
            min,
            f_max,
            f_min,
            peak,
            reversals,
            dir,
            mode,
            state,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_codec_round_trips_all_state_variants_and_special_floats() {
        let mut long = LongSliders::new(6);
        long.z
            .copy_from_slice(&[-0.0, 1.25e-310, -42.5, f64::INFINITY, 0.0, 99.75]);
        let samples = [
            Memory {
                force: -0.0,
                max: 0.015,
                min: -0.022,
                f_max: 120.5,
                f_min: -118.25,
                peak: 120.5,
                reversals: 7,
                dir: -1,
                mode: Mode::Knee,
                state: State::Path([0.01, -50.0, 1234.5, 0.25]),
            },
            Memory {
                force: 45.0,
                max: 0.03,
                min: -0.0,
                f_max: 50.0,
                f_min: 0.0,
                peak: 50.0,
                reversals: 0,
                dir: 1,
                mode: Mode::Envelope,
                state: State::Sliders {
                    z: [1.0, -2.0, 3.0, -0.0],
                    len: 3,
                },
            },
            Memory {
                force: -12.5,
                max: 0.05,
                min: -0.04,
                f_max: 80.0,
                f_min: -75.0,
                peak: 80.0,
                reversals: 14,
                dir: 0,
                mode: Mode::Chord,
                state: State::Long(long),
            },
            Memory {
                force: 10.0,
                max: 0.08,
                min: -0.08,
                f_max: 60.0,
                f_min: -60.0,
                peak: 60.0,
                reversals: 3,
                dir: 1,
                mode: Mode::Unload,
                state: State::Capped {
                    z: [0.002, -0.001],
                    cap: 48.25,
                },
            },
            Memory {
                force: -82.54,
                max: 0.02,
                min: -0.018,
                f_max: 453.97,
                f_min: -82.54,
                peak: 453.97,
                reversals: 2,
                dir: -1,
                mode: Mode::Chord,
                state: State::CappedPath {
                    p: [0.015, 82.54, 12000.0, 82.54],
                    cap: 82.54,
                },
            },
        ];

        for orig in &samples {
            let encoded = orig.encode();
            let decoded = Memory::decode(&encoded).expect("decode");
            assert_eq!(decoded, *orig);
            assert_eq!(decoded.encode(), encoded);
        }

        // Reject truncated or trailing data.
        let bytes = samples[0].encode();
        assert!(Memory::decode(&bytes[..bytes.len() - 1]).is_err());
        let mut with_tail = bytes;
        with_tail.push(0);
        assert!(Memory::decode(&with_tail).is_err());
    }

    #[test]
    fn memory_codec_round_trips_f4_isotropic_and_fiber_kinematic_bit_for_bit() {
        use super::super::{Backbone, Hysteretic, Rule};

        let check_resume = |name: &str, h: Hysteretic, path: &[f64]| {
            let mut full_m = h.fresh();
            let mut full_d = 0.0;
            let mut full_steps = Vec::with_capacity(path.len());
            for &x in path {
                let r = h.respond(&full_m, full_d, x);
                full_steps.push((
                    r.force.to_bits(),
                    r.tangent.to_bits(),
                    r.branch,
                    r.memory.encode(),
                ));
                full_m = r.memory;
                full_d = x;
            }
            // Restart from every single step and verify the rest of the path matches bit-for-bit.
            for split in 0..path.len() {
                let mut m = Memory::decode(&full_steps[split].3)
                    .unwrap_or_else(|e| panic!("{name} split {split}: {e}"));
                let mut d = path[split];
                for i in (split + 1)..path.len() {
                    let r = h.respond(&m, d, path[i]);
                    assert_eq!(
                        r.force.to_bits(),
                        full_steps[i].0,
                        "{name} split {split} step {i} force"
                    );
                    assert_eq!(
                        r.tangent.to_bits(),
                        full_steps[i].1,
                        "{name} split {split} step {i} tangent"
                    );
                    assert_eq!(
                        r.branch, full_steps[i].2,
                        "{name} split {split} step {i} branch"
                    );
                    assert_eq!(
                        r.memory.encode(),
                        full_steps[i].3,
                        "{name} split {split} step {i} memory"
                    );
                    m = r.memory;
                    d = path[i];
                }
            }
        };

        let falling_bb = Backbone::new(vec![
            [-0.025, -82.54],
            [-0.0155, -82.54],
            [-0.015, -276.66],
            [-0.0001, -276.66],
            [0.0, 0.0],
            [0.0001, 276.66],
            [0.015, 276.66],
            [0.0155, 82.54],
            [0.025, 82.54],
        ])
        .unwrap();
        let hinge_path = [0.005, -0.008, 0.0152, 0.016, -0.010, 0.018, -0.020, 0.012];
        check_resume(
            "IsotropicHinge",
            Hysteretic::new(
                falling_bb.clone(),
                Rule::IsotropicHinge { flat_slope: 3.6888 },
            )
            .unwrap(),
            &hinge_path,
        );
        check_resume(
            "Isotropic plastic link",
            Hysteretic::new(falling_bb, Rule::Isotropic).unwrap(),
            &hinge_path,
        );

        let unsym_steel = Backbone::new(vec![
            [-0.050, -55.0],
            [-0.0034, -55.0],
            [-0.0032, -550.0],
            [-0.0030, -550.0],
            [-0.002625, -525.0],
            [0.0, 0.0],
            [0.002625, 525.0],
            [0.050, 650.0],
            [0.090, 650.0],
            [0.095, 65.0],
            [0.100, 65.0],
        ])
        .unwrap();
        let steel_path = [
            0.010, -0.002, 0.020, -0.0028, 0.015, -0.0033, 0.030, -0.005, 0.092, -0.010, 0.050,
        ];
        check_resume(
            "FiberKinematic unsymmetric",
            Hysteretic::new(unsym_steel, Rule::FiberKinematic).unwrap(),
            &steel_path,
        );

        let sym_steel = Backbone::new(vec![
            [-0.050, -55.0],
            [-0.0034, -55.0],
            [-0.0032, -550.0],
            [-0.0030, -550.0],
            [-0.002625, -525.0],
            [0.0, 0.0],
            [0.002625, 525.0],
            [0.0030, 550.0],
            [0.0032, 550.0],
            [0.0034, 55.0],
            [0.050, 55.0],
        ])
        .unwrap();
        let sym_path = [0.0028, -0.0028, 0.0033, -0.004, 0.006, -0.002, 0.010];
        check_resume(
            "FiberKinematic symmetric",
            Hysteretic::new(sym_steel, Rule::FiberKinematic).unwrap(),
            &sym_path,
        );
    }
}
