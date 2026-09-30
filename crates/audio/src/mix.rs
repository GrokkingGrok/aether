// SPDX-License-Identifier: GPL-2.0-or-later

//! Channel folding into interleaved stereo.

/// Weight of each rear channel when folding surround 4.0 into stereo.
///
/// Fronts stay dominant. A rear that differs from the front still moves the
/// stereo image, which the analyzer reads as width.
const REAR_GAIN: f32 = 0.7;

/// Folds one surround-4.0 frame into stereo.
///
/// Channel order is front-left, front-right, rear-left, rear-right.
#[must_use]
pub fn downmix_surround40(frame: [f32; 4]) -> [f32; 2] {
    [frame[0] + REAR_GAIN * frame[2], frame[1] + REAR_GAIN * frame[3]]
}

/// Folds an interleaved buffer into interleaved stereo.
///
/// One, two, and four channels are the layouts the default-sink probe asks for.
/// Any other count is averaged into a dual mono pair so a surprise device still
/// produces samples.
#[must_use]
pub fn fold_interleaved(channels: u16, input: &[f32]) -> Vec<f32> {
    match channels {
        1 => input.iter().flat_map(|sample| [*sample, *sample]).collect(),
        2 => input.to_vec(),
        4 => input
            .chunks_exact(4)
            .flat_map(|frame| downmix_surround40([frame[0], frame[1], frame[2], frame[3]]))
            .collect(),
        count if count > 0 => average_to_stereo(count, input),
        _ => Vec::new(),
    }
}

fn average_to_stereo(channels: u16, input: &[f32]) -> Vec<f32> {
    let width = usize::from(channels);
    let scale = 1.0 / f32::from(channels);
    input
        .chunks_exact(width)
        .flat_map(|frame| {
            let mean = frame.iter().sum::<f32>() * scale;
            [mean, mean]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{downmix_surround40, fold_interleaved};

    #[test]
    fn fronts_pass_through_and_rears_stay_on_their_side() {
        let only_fronts = downmix_surround40([0.5, -0.25, 0.0, 0.0]);
        assert!((only_fronts[0] - 0.5).abs() < 1e-6);
        assert!((only_fronts[1] + 0.25).abs() < 1e-6);

        let rear_left = downmix_surround40([0.0, 0.0, 1.0, 0.0]);
        assert!((rear_left[0] - 0.7).abs() < 1e-6);
        assert!(rear_left[1].abs() < 1e-6);
    }

    #[test]
    fn fold_keeps_channel_count_pairs() {
        let mono = fold_interleaved(1, &[0.2, -0.2]);
        assert_eq!(mono, vec![0.2, 0.2, -0.2, -0.2]);

        let stereo = fold_interleaved(2, &[0.1, 0.2, 0.3, 0.4]);
        assert_eq!(stereo, vec![0.1, 0.2, 0.3, 0.4]);

        let surround = fold_interleaved(4, &[1.0, 0.0, 0.0, 1.0]);
        assert!((surround[0] - 1.0).abs() < 1e-6);
        assert!((surround[1] - 0.7).abs() < 1e-6);
    }
}
