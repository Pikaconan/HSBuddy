//! Align process loopback packets with the start of WGC. Positions count
//! interleaved sample frames, never bytes or successfully encoded packets.
pub(super) const SAMPLE_RATE: u32 = 48_000;
const HNS_PER_SEC: i128 = 10_000_000;

pub(super) fn time_hns(frame: u64) -> i64 {
    (frame as i128 * HNS_PER_SEC / SAMPLE_RATE as i128) as i64
}

#[derive(Default)]
pub(super) struct AudioClock {
    next: Option<u64>,
}

impl AudioClock {
    /// WASAPI timestamps the first sample. On drivers without a usable QPC
    /// timestamp, estimate it from the arrival of the end of the packet.
    pub(super) fn place(
        &mut self,
        packet_hns: Option<i128>,
        elapsed_hns: i128,
        frames: u32,
    ) -> Option<(u64, usize)> {
        let to_frames = |hns: i128| hns * SAMPLE_RATE as i128 / HNS_PER_SEC;
        let measured = packet_hns
            .filter(|&t| t <= elapsed_hns + 100_000 && t >= elapsed_hns - 20_000_000)
            .map(to_frames)
            .unwrap_or_else(|| to_frames(elapsed_hns) - frames as i128);
        // Absorb polling jitter, but resynchronize after an actual discontinuity.
        let first = match self.next {
            Some(next) if (next as i128 - measured).abs() < SAMPLE_RATE as i128 / 50 => {
                next as i128
            }
            _ => measured,
        };
        let start = first.max(self.next.unwrap_or(0) as i128);
        let trim = start - first;
        if trim >= frames as i128 {
            return None;
        }
        self.next = Some((first + frames as i128) as u64);
        Some((start as u64, trim as usize))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_preroll_even_when_a_packet_straddles_video_start() {
        let mut clock = AudioClock::default();
        assert_eq!(clock.place(Some(-300_000), 0, 480), None);
        assert_eq!(clock.place(Some(-50_000), 60_000, 480), Some((0, 240)));
        assert_eq!(clock.place(Some(50_000), 160_000, 480), Some((240, 0)));
    }

    #[test]
    fn fallback_handles_jitter_gaps_and_invalid_driver_timestamps() {
        let mut clock = AudioClock::default();
        assert_eq!(clock.place(None, 100_000, 480), Some((0, 0)));
        assert_eq!(clock.place(None, 240_000, 480), Some((480, 0)));
        assert_eq!(
            clock.place(Some(i64::MAX as i128), 1_100_000, 480),
            Some((4800, 0))
        );
        assert_eq!(clock.place(Some(100_000), 1_200_000, 480), None);
        assert_eq!(
            clock.place(Some(1_100_000), 1_200_000, 480),
            Some((5280, 0))
        );
    }

    #[test]
    fn lost_channel_packet_does_not_shorten_the_remaining_audio() {
        let mut clock = AudioClock::default();
        for i in 0..100 {
            let t = i * 100_000;
            let (start, _) = clock.place(Some(t), t + 105_000, 480).unwrap();
            if i != 50 {
                assert_eq!(time_hns(start), t as i64);
            }
        }
        assert_eq!(time_hns(clock.next.unwrap()), 10_000_000);
        assert_eq!(time_hns(48_000 * 3600), 36_000_000_000);
    }
}
