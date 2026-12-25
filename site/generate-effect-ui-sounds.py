"""Generate five original non-musical, single-gesture UI sound effects as PCM."""
from pathlib import Path
import math
import struct
import wave

RATE = 24000
# Duration (ms), start/end frequency (Hz), harmonic warmth, peak amplitude.
# These are continuous pitch glides/transients, not notes, chords or melodies.
CUES = {
    "click": (55, 780, 430, 0.08, 0.24),
    "run": (105, 280, 900, 0.13, 0.25),
    "success": (165, 540, 1100, 0.06, 0.25),
    "failure": (185, 420, 140, 0.21, 0.24),
    "fatal": (245, 170, 67, 0.28, 0.25),
}

def generate(name, spec):
    duration, start, end, warmth, peak = spec
    count = RATE * duration // 1000
    phase = 0.0
    samples = []
    for i in range(count):
        x = i / (count - 1)
        phase += math.tau * (start * (end / start) ** x) / RATE
        # A brief smooth attack and short release; harmonic coefficients bound
        # peak level and remove abrupt discontinuities.
        envelope = min(1.0, x * 12.0) * (1 - x) ** 2
        carrier = (math.sin(phase) + warmth * math.sin(2 * phase)
                   + warmth * 0.3 * math.sin(3 * phase)) / (1 + warmth * 1.3)
        samples.append(round(32767 * peak * envelope * carrier))
    out = Path(__file__).parent / "assets" / f"effect-ui-{name}.wav"
    with wave.open(str(out), "wb") as stream:
        stream.setparams((1, 2, RATE, count, "NONE", "not compressed"))
        stream.writeframes(struct.pack(f"<{count}h", *samples))

if __name__ == "__main__":
    for cue, parameters in CUES.items():
        generate(cue, parameters)
