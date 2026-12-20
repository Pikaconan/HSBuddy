"""Decode the av_sync fixture. Requires PyAV, no external ffmpeg executable."""
import argparse
import json
import math
import statistics
from pathlib import Path

import av


def read_number(frame):
    """Read centers of the 16 luminance cells and verify the reference cells."""
    plane = frame.planes[0]
    row = memoryview(plane)[int(frame.height * 16 / 360) * plane.line_size:]
    cells = [row[int(frame.width * (bit + 0.5) / 20)] for bit in range(18)]
    if cells[16] - cells[17] < 120:
        return None
    return sum(1 << bit for bit, level in enumerate(cells[:16]) if level > 128)


def video(path):
    frames = []
    with av.open(str(path)) as container:
        codec = container.streams.video[0].name
        for frame in container.decode(video=0):
            if frame.time is None or (frames and frame.time <= frames[-1][0]):
                raise ValueError("Non-monotonic video timestamps")
            frames.append((frame.time, read_number(frame)))
    valid = [(t, n) for t, n in frames if n is not None]
    if len(valid) < 2 or valid[-1][1] < 60 or len(valid) < len(frames) * 0.95:
        raise ValueError("Insufficient moving frames. Check WGC availability and source visibility.")
    ids = [n for _, n in valid]
    span = valid[-1][0] - valid[0][0]
    unique = len(set(ids))
    return valid, {
        "codec": codec, "frames": len(frames), "unreadable": len(frames) - len(ids),
        "unique": unique, "repeated": len(ids) - unique,
        "missing_source_numbers": max(ids) - min(ids) + 1 - unique,
        "out_of_order": sum(a > b for a, b in zip(ids, ids[1:])),
        "decoded_fps": round((len(frames) - 1) / (frames[-1][0] - frames[0][0]), 2),
        "unique_fps": round((unique - 1) / span, 2),
        "max_gap_ms": round(max(b[0] - a[0] for a, b in zip(valid, valid[1:])) * 1000, 1),
    }


def ticks(path):
    # The only sound in this isolated process is an 80 ms tone. Locate its
    # leading edge using PCM timestamps, without assuming contiguous packets.
    hits = []
    with av.open(str(path)) as container:
        if not container.streams.audio:
            return hits
        resampler = av.AudioResampler(format="s16", layout="mono", rate=48000)
        for frame in container.decode(audio=0):
            for pcm in resampler.resample(frame):
                samples = memoryview(pcm.planes[0]).cast("h")[:pcm.samples]
                for i, sample in enumerate(samples):
                    if abs(sample) >= 90:
                        t = pcm.time + i / pcm.sample_rate
                        if not hits or t - hits[-1] > 0.5:
                            hits.append(t)
                        break
    return hits


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("path", type=Path)
    parser.add_argument("--tone", action="store_true", help="require one tick per odd second")
    parser.add_argument("--max-offset-ms", type=float, help="maximum absolute tone offset, includes device latency")
    parser.add_argument("--min-unique-fps", type=float, help="minimum rate of distinct source numbers")
    args = parser.parse_args()
    frames, report = video(args.path)
    failed = bool(report["out_of_order"])
    if args.min_unique_fps is not None and report["unique_fps"] < args.min_unique_fps:
        failed = True
    if args.tone or args.max_offset_ms is not None:
        audio = ticks(args.path)
        # Estimate the visual instant even if the exact numbered frame was skipped.
        visual = []
        for n in range(60, frames[-1][1] + 1, 120):
            t, number = min(frames, key=lambda pair: abs(pair[1] - n))
            if abs(number - n) > 5:
                raise ValueError("Too few video frames near tick")
            visual.append(t + (n - number) / 60)
        report.update(expected_ticks=len(visual), audio_ticks=len(audio))
        if len(visual) != len(audio) or not audio:
            failed = True
        else:
            offsets = [(a - v) * 1000 for a, v in zip(audio, visual)]
            absolute = sorted(map(abs, offsets))
            report.update(
                audio_minus_video_ms=[round(x, 1) for x in offsets],
                median_ms=round(statistics.median(offsets), 1),
                p95_abs_ms=round(absolute[math.ceil(0.95 * len(absolute)) - 1], 1),
                drift_ms=round(offsets[-1] - offsets[0], 1),
            )
            if args.max_offset_ms is not None and absolute[-1] > args.max_offset_ms:
                failed = True
    print(json.dumps(report, indent=2))
    if failed:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
