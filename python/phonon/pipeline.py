"""Glue between the layers: image objects <-> complete audio signal.

TX chain:
    objects (image_codec) -> per object: K source + R repair fountain symbols
            -> packets (header + CRC) -> FEC codewords (Reed-Solomon)
            -> blocks of D interleaved codewords -> modem -> audio

A transmission carries one or more objects (M7): the whole picture, tiles, or a
preview plus the picture. Each object has its own fountain code and its own
amount of repair symbols, so important objects (the preview) can be protected
more strongly than the rest (unequal error protection). Objects are sent one
after another (preview first, then tiles from the centre out; ProtocolParams.
sequential), so a transmission cut off early leaves the objects already sent.
Until 2026-11-25 their packets were spread over the whole transmission
(sequential=False): a short fade then costs every object a little, but a cut-off
leaves nothing complete.

Transmitted signal (M6): a sequence of SEGMENTS, each ~SYNC_INTERVAL_S long:

    | lead | preamble | gap | header | gap | block .. block | preamble | gap | header | ... | tail |

Every segment starts with the preamble (timing + frequency offset) and a
header (4-FSK, Reed-Solomon protected) that names the modem, FEC settings,
the number of blocks in the segment, the image ID and the picture layout.
Consequences:
  * the receiver needs no settings (automatic mode detection);
  * a destroyed preamble or header costs at most one segment;
  * a receiver can join in the middle of a transmission: the fountain codes
    accept ANY ~K packets, from whichever segments arrive.
"""

import dataclasses
from dataclasses import dataclass, field

import numpy as np

from . import analog, fec, fountain, header, ldpc, packets, sync
from . import doppler, echo
from . import ultra as ultrasonic
from .ultra import is_ultra
from .image_codec import LAYOUT_PREVIEW, Layout
from .modem import MODEMS, Modem, base_modulation, get_modem, split_band, supports_band, with_band

LEAD_SILENCE_S = 0.3
GAP_S = 0.02
TAIL_SILENCE_S = 0.3

# Target time between two preambles. Shorter = less lost per destroyed sync and
# quicker joining, longer = less overhead (preamble + robust header = 2.6 s each).
# 10 s until header v4; 30 s since (DESIGN.md M-H): the sync thresholds did not
# change in simulation, the airtime of long transmissions fell 12-15 %
# (narrow-qpsk/ldpc12 43.8 -> 38.5 s). Cost: a receiver that starts listening in
# the middle waits up to 30 s for the next preamble. A protocol constant: the
# receiver computes the segment grid from it.
SYNC_INTERVAL_S = 30.0

# Output level. 0.5 = -6 dBFS of headroom, so the signal is not clipped by
# sound cards or by the receiver's input stage.
AMPLITUDE = 0.5

# Below this normalized-correlation score we say "no signal found".
MIN_PREAMBLE_SCORE = 0.3

# A byte whose weakest symbol is below this fraction of the typical symbol
# level is passed to Reed-Solomon as an erasure. 0.4 = -8 dB: a real dropout
# (only noise left) falls far below it at SNR >= ~3 dB, while normal symbols
# almost never do, even at 0 dB.
ERASURE_THRESHOLD = 0.4

# Largest timing correction applied per block, in samples. Protects against a
# wild estimate from a bad block; the next block picks up the rest.
MAX_TIMING_STEP = 48

# Second pass (_second_pass): a residual frequency offset below this is not
# worth a retry of its own (0.05 Hz turns a 12.5 Hz room carrier by 0.4 %).
MIN_RESIDUAL_HZ = 0.05
# Clock search (_SegmentDecoder._search_clock): clock errors tried, smallest
# first, when the drift is not known yet and a block decodes nothing; 15 ppm
# steps (a long-block profile decoded with 10 ppm left uncorrected), +-105 ppm
# covers real sound cards (measured -40 ... +10 ppm). At most
# CLOCK_SEARCH_BLOCKS blocks per segment are searched, so a channel that is
# simply bad does not cost 14 demodulations per block.
CLOCK_SEARCH_PPM = [s * m for m in range(15, 106, 15) for s in (-1, 1)]
CLOCK_SEARCH_BLOCKS = 3
# ... of the candidates, only this many (the best block SNR) are LDPC-decoded: on a
# live air-1024qam recording with the pilot (no clock left to find) the full search was
# 20 of the receiver's 28 s for 10 s of audio.
CLOCK_SEARCH_DECODE = 2
# First pass: a block that did not decode completely is tried again with the channel of
# the segment's earlier blocks (their pilots, decoded or not) added to its own estimate,
# as the second pass does with all blocks (_channel_prior). Live 2026-11-27, air-1024qam
# at depth 24 (8 symbols per block): every block failed alone at 30 dB SNR (too few pilot
# looks per carrier), all decoded with the prior. False = only the second pass uses it.
FIRST_PASS_PRIOR = True
# Second pass, last try (phonon.echo, DESIGN E26): the room's echo beyond the cyclic
# prefix (E25: the live 1024QAM error) subtracted from a copy of the audio, rebuilt from
# the receiver's own decisions. Adds only codewords still lost. False = off.
ECHO_CANCEL = True
# Rounds of (cancel -> demodulate every block again for better decisions); the last one
# retries the lost codewords. 1 = cancel once from the first pass's decisions.
ECHO_ITERATIONS = 2

# Hybrid mode: the preview gets at least this many repair symbols and at least
# PREVIEW_REPAIR_FRACTION x K. It is small (2-3 symbols), so this is cheap, and
# with m extra symbols the fountain decode fails with probability < 2^-m.
PREVIEW_REPAIR_FRACTION = 1.0
PREVIEW_MIN_REPAIR = 3

# Hybrid mode: the preview is sent in its own segments with the next more
# robust modem. Extra repair symbols alone do not help on a channel where
# packets are lost all-or-nothing (below the threshold nearly every packet is
# lost); a more robust modulation lowers the threshold for the preview itself.
MORE_ROBUST = {
    "narrow-16qam": "narrow-qpsk", "narrow-qpsk": "narrow-bpsk", "narrow-bpsk": "fsk4",
    "fsk4": "fsk4",
    # room-bpsk is the most robust mode in a reverberant room (fsk4's 4 ms symbols
    # drown in the echoes, hardware tests), so it is its own fallback.
    "room-16qam": "room-qpsk", "room-qpsk": "room-bpsk", "room-bpsk": "room-bpsk",
    # air-bpsk already tolerates 18 ms of echo; room-bpsk would be 5x slower.
    "air-16qam": "air-qpsk", "air-qpsk": "air-bpsk", "air-bpsk": "air-bpsk",
    "air-64qam": "air-16qam", "air-256qam": "air-64qam", "air-1024qam": "air-256qam",
    "air-4096qam": "air-1024qam", "air-1024qam-lo64": "air-256qam",
    # near ultrasound: the preview stays inaudible too (pipeline shifts every part)
    "ultra-256qam": "ultra-64qam", "ultra-64qam": "ultra-16qam", "ultra-16qam": "ultra-qpsk",
    "ultra-qpsk": "ultra-bpsk", "ultra-bpsk": "ultra-bpsk",
}


def uses_fast_header(modem: str) -> bool:
    """16QAM and the wide (cable) modes need 16+ dB anyway: the 2.56 s robust
    header, built to decode wherever fsk4 does (0 dB), buys them nothing, and
    in a fast transmission it is ~25 % of the airtime. They get the 0.24 s fast
    header (header.FAST_HEADER_MODEM, since v4). So do the air modes: close-range
    acoustics with 30-45 dB of SNR (run 11), where speed is the point.

    A custom band that does not contain the fast header's 400-2600 Hz
    (header.FAST_HEADER_MODEM) gets the robust header, which fits any valid band.

    Returns the header kind: False = robust, True = fast, header.AIR = the air
    kind (v8): the air profile's modems in their own band, whose fast header broke
    on a room's echo at 50 cm (header.AIR, DESIGN E28), and since TX-7 the room
    profile's (E32, 100 simulated rooms: the fast header was lost in 73, the robust
    one in 24, the air header in none; DECISIONS C9)."""
    base, band = split_band(modem)
    if band is not None and not (band[0] <= header.FAST_HEADER_BAND_HZ[0]
                             and band[1] >= header.FAST_HEADER_BAND_HZ[1]):
        return False
    if band is None and (base.startswith("air") or base.startswith("room")):
        return header.AIR
    return (base_modulation(base) in ("16qam", "64qam", "256qam", "1024qam", "4096qam")
            or base.startswith("air"))


def data_freq_offset(modem: str, preamble_hz: float) -> float:
    """The frequency offset the data (and the air header) is read with. The air
    modems send the 7 kHz pilot, whose dewarping (doppler.py) already removed the
    clock error and the Doppler: what is left is ~0 (a laptop -> phone path has no
    other shift). The preamble's own estimate is biased by a room's long echo
    (sync._tone_turn: -2 Hz at 50 cm, 2026-11-27, which turned 66 % of the air
    header's bits), so it is not used for them."""
    return 0.0 if uses_fast_header(modem) == header.AIR else preamble_hz


def default_fec(modem: str) -> str:
    """The code a transmitter uses when none is given (since header v4).

    fsk4: rate 7/8, it already works from 0-4 dB and rate 1/2 would make its
    114 s about 200 s. BPSK / QPSK: rate 1/2: at the same airtime QPSK + 1/2 is
    4 dB more robust than BPSK + 7/8 (simulation, ssb) and it removes the error
    floor of real rooms. 16QAM: rate 2/3: rate 7/8 decoded room-16qam in hardware
    run 7 only at the code's limit (raw BER 1.7 %), acoustic-16qam not at all;
    2/3 corrects ~5 %. Speed is chosen with the modem, robustness comes with it.
    """
    modem = split_band(modem)[0]
    if modem == "fsk4":
        return "ldpc"
    if base_modulation(modem) in ("16qam", "64qam", "256qam", "1024qam", "4096qam"):
        return "ldpc23"
    return "ldpc12"


def default_repair(modem: str) -> float:
    """Fountain repair a transmitter adds when none is given: 10 %, 20 % for the
    air modes. An air block is 1.1 s, so one notification sound or a hand
    movement costs a whole block of up to 24 codewords (run 12); 10 % left no
    margin for a second one. Costs ~8 % of the speed."""
    return 0.2 if split_band(modem)[0].startswith(("air", "ultra")) else 0.1


# One line per modem for the GUI / app: when to pick it (hardware runs 9-13).
MODEM_HINTS = {
    "air-256qam": "EXPERIMENTAL: close range or cable (simulated from ~33 dB SNR; ~42 kbit/s "
                  "net, 58 with LDPC 7/8); not tested live yet",
    "air-4096qam": "EXPERIMENTAL: 12 bits per carrier, ~61 kbit/s net; simulated from ~48 dB, "
                   "with a raw BER of 1 % from the DAC limit alone: cable first",
    "air-1024qam": "EXPERIMENTAL: live over the air, phone at the laptop: 4K photo at 53 kbit/s "
                   "net (2026-11-26); cable ~70 with LDPC 7/8 (simulated)",
    "air-1024qam-lo64": "EXPERIMENTAL: air-1024qam with the carriers below 2.7 kHz at 64QAM "
                        "(a speaker's weak low end; E23): 5 % slower, should decode where "
                        "air-1024qam just fails; not tested live yet",
    "air-64qam": "EXPERIMENTAL: needs a very clean path (phone right at the speaker); "
                 "failed live at ~1 m (2026-11-25)",
    "air-16qam": "fastest at close range (laptop <-> phone, < 1 m) and for the audio cable; "
                 "a moving hand or phone costs blocks",
    "air-qpsk": "half the speed of air-16qam, close range; a moving hand did not hurt it in any test",
    "air-bpsk": "close range, most robust of the air modes",
    "room-16qam": "speaker -> mic across a room (1-3 m), still air",
    "room-qpsk": "across a room (1-3 m), robust",
    "room-bpsk": "the most robust mode in a reverberant room: the only one that decoded at ~2 m",
    "fsk4": "FM / SSB radio without fading: works down to ~0 dB SNR, slow; NOT for HF "
            "skywave (fails on 2 ms multipath: use narrow-bpsk, DESIGN E6)",
    "narrow-bpsk": "HF skywave (SSB, 100-1000+ km): the most robust there, ~6 dB on "
                   "moderate / poor fading (simulated, DESIGN E6)",
    "narrow-qpsk": "HF / radio, twice narrow-bpsk's speed; ~9-12 dB on HF fading",
    "ultra-bpsk": "EXPERIMENTAL: near ultrasound 17.4-20.4 kHz (inaudible to most adults); "
                  "most robust of them; speaker -> mic directly, no radio, no Telegram",
    "ultra-qpsk": "EXPERIMENTAL: near ultrasound, twice ultra-bpsk's speed",
    "ultra-16qam": "EXPERIMENTAL: near ultrasound, close range, hold the phone still",
    "ultra-64qam": "EXPERIMENTAL: near ultrasound, very close range (not tested live)",
    "ultra-256qam": "EXPERIMENTAL: near ultrasound, needs ~30 dB at 19 kHz (not tested live)",
}


def modem_hint(modem: str) -> str:
    return MODEM_HINTS.get(split_band(modem)[0], "")


DEPTH_STEPS = (4, 6, 8, 12, 16, 24, 32, 48, 64)


def default_depth(modem: str, fec_name: str) -> int:
    """Interleaving depth (codewords per block) a transmitter uses when none is
    given: 4, or for a profile with min_block_symbols the smallest step of
    DEPTH_STEPS whose block has at least that many OFDM symbols (air-16qam with
    rate 2/3: 24 codewords = 1.1 s). The depth is in the header, so the
    receiver needs no rule."""
    profile = getattr(get_modem(modem), "profile", None)
    need = getattr(profile, "min_block_symbols", 0)
    if not need:
        return 4
    for depth in DEPTH_STEPS:
        p = ProtocolParams(modem=modem, fec=fec_name, interleave_depth=depth)
        if p.block_samples >= need * profile.symbol:
            return depth
    return DEPTH_STEPS[-1]


@dataclass(frozen=True)
class ProtocolParams:
    modem: str = "narrow-bpsk"    # see modem.MODEMS; the default since 2026-11-26 (was fsk4)
    rs_parity: int = 32           # fec="rs" only: parity bytes per 255-byte codeword; 0 = no FEC
    # Codewords per interleaved block; 1 = no interleaving. None = by modem
    # (default_depth: 4, more for the air profile), filled in by __post_init__.
    interleave_depth: int | None = None
    use_erasures: bool = True     # receiver only: mark weak bytes as RS erasures
    # Transmitter only: fountain repair symbols, x K (rounded up to whole blocks,
    # so in practice ~13-15 %). 0.2 until header v4; 0.1 since: with LDPC rate
    # 1/2 or 2/3 a codeword is lost only in a burst (raw BER of runs 6-7:
    # 0.03-4.7 %, the codes correct ~5-10 %), and repair costs its % of airtime.
    # None = by modem (default_repair: 0.1, air 0.2), filled in by __post_init__.
    repair_fraction: float | None = None
    fm_emphasis_comp: bool = False  # transmitter only: pre-tilt for an FM radio's pre-emphasis
    # "ldpc" (rate 7/8), "ldpc23" (2/3), "ldpc12" (1/2): soft bits, 2-4 dB better
    # than RS on OFDM, the lower rates several dB more on hard channels
    # (ldpc.CODES); or "rs" (Reed-Solomon, hard bytes). None = by modem
    # (default_fec), filled in by __post_init__.
    fec: str | None = None
    robust_preview: bool = True   # transmitter only: hybrid preview in its own, more robust segments
    # Transmitter only: objects (tiles) one after another, in Layout.send_order;
    # False = all objects' packets spread over the whole transmission (see schedule).
    sequential: bool = True
    # Transmitter only: the postamble (PROTOCOL 3.5) after the last block. None = auto
    # (postamble_kind), True = always (in the auto kind), False = never.
    postamble: bool | None = None
    # Transmitter only: a steady LEAD_IN_HZ tone of this many seconds before the first
    # preamble (PROTOCOL 3.1), so a radio's VOX keys up and a squelch / CTCSS opens
    # before the preamble. 0 = none (acoustics, cable, PTT by hand).
    lead_in_s: float = 0.0

    def __post_init__(self):
        # frozen dataclass: fields can only be set this way, once, here
        if self.fec is None:
            object.__setattr__(self, "fec", default_fec(self.modem))
        if self.repair_fraction is None:
            object.__setattr__(self, "repair_fraction", default_repair(self.modem))
        if not self.interleave_depth:     # None (or 0 from a UI: "auto")
            object.__setattr__(self, "interleave_depth", default_depth(self.modem, self.fec))

    @property
    def m(self) -> Modem:
        """The modem object for self.modem."""
        return get_modem(self.modem)

    @property
    def sample_rate(self) -> int:
        return self.m.sample_rate

    @property
    def fast_header(self) -> bool:
        return uses_fast_header(self.modem)

    @property
    def is_ldpc(self) -> bool:
        return self.fec in ldpc.CODES

    @property
    def ldpc_k(self) -> int:
        return ldpc.CODES[self.fec]

    @property
    def packet_size(self) -> int:
        if self.is_ldpc:
            return ldpc.message_bytes(self.ldpc_k)
        return fec.message_size(self.rs_parity)

    @property
    def symbol_size(self) -> int:
        return packets.data_size(self.packet_size)

    @property
    def block_bytes(self) -> int:
        return self.interleave_depth * fec.CODEWORD_SIZE

    @property
    def block_samples(self) -> int:
        return self.m.samples_for_bytes(self.block_bytes)

    @property
    def blocks_per_segment(self) -> int:
        # Normative (PROTOCOL 3.2): 30 s / block rounded half UP with integers. Not
        # round(): Python rounds 12.5 to 12, C / Rust to 13 (REVIEW 2.4).
        b = self.block_samples
        interval = int(SYNC_INTERVAL_S * 1000) * self.sample_rate // 1000   # 30 s: 1 440 000
        return max(1, min(255, (2 * interval + b) // (2 * b)))

    def n_symbols_sent(self, payload_len: int) -> int:
        """Single object: K source + repair symbols, rounded up to whole blocks."""
        return len(schedule([payload_len], [self.repair_fraction], self))

    def n_blocks(self, payload_len: int) -> int:
        return self.n_symbols_sent(payload_len) // self.interleave_depth

    def label(self) -> str:
        if self.is_ldpc:
            fec_name, erasures = ldpc.rate_name(self.ldpc_k), ""
        else:
            fec_name = f"RS(255,{self.packet_size})" if self.rs_parity else "no FEC"
            erasures = " +erasures" if self.rs_parity and self.use_erasures else ""
        repair = f", +{self.repair_fraction:.0%} repair" if self.repair_fraction else ""
        return f"{self.modem}, {fec_name}, D={self.interleave_depth}{erasures}{repair}"

    def postamble_kind(self, n_segments: int) -> bool | None:
        """Header kind of the postamble a transmission whose LAST part has these settings
        and n_segments segments ends with: True = fast, False = robust, None = none.
        Auto (PROTOCOL 3.5): a single segment gets one in its own kind (it could not be
        joined late otherwise); longer ones a fast one as an end marker (0.65 s), if the
        band carries the fast header."""
        if self.postamble is False:
            return None
        if n_segments <= 1:
            return self.fast_header
        base, band = split_band(self.modem)
        if band is not None and not (band[0] <= header.FAST_HEADER_BAND_HZ[0]
                                     and band[1] >= header.FAST_HEADER_BAND_HZ[1]):
            return None if self.postamble is None else False
        return header.AIR if self.fast_header == header.AIR else True

    def lead_in_samples(self) -> int:
        return int(round(self.lead_in_s * 1000)) * self.sample_rate // 1000 if self.lead_in_s else 0

    def airtime_for_blocks(self, n_blocks: int, last: bool = True) -> float:
        """Seconds on air for a transmission (or, last=False, a part that is not the
        last one: no postamble) of n_blocks blocks with these settings."""
        n_segments = -(-n_blocks // self.blocks_per_segment)
        sr = self.sample_rate
        kind = self.postamble_kind(n_segments) if last else None
        lead_in = self.lead_in_samples() + (int(GAP_S * sr) if self.lead_in_s else 0)
        return (LEAD_SILENCE_S + TAIL_SILENCE_S + lead_in / sr
                + n_segments * _sync_samples(sr, self.fast_header) / sr
                + (_sync_samples(sr, kind) / sr if kind is not None else 0.0)
                + n_blocks * self.block_samples / sr)

    def airtime_s(self, payload_len: int) -> float:
        """Duration of the whole transmission for a single object of payload_len bytes."""
        return self.airtime_for_blocks(self.n_blocks(payload_len))


DEFAULT_PARAMS = ProtocolParams()

# The apps run receive / transmit_objects / stream.StreamReceiver on the Rust core when
# they switch it on (rust_core.enable()); the library itself stays on this reference.
USE_CORE = False


def segment_label(h) -> str:
    """ "blocks 12-23 of 96, ~41 s left" for a segment header (GUI / app).
    The time left counts from this segment's start to the end of the whole
    transmission (header v6 total_blocks); approximate for a hybrid picture,
    whose preview part has other settings."""
    text = f"blocks {h.first_block}-{h.first_block + h.n_blocks - 1}"
    if not h.total_blocks:
        return text
    p = ProtocolParams(h.modem, h.rs_parity, h.depth, fec=h.fec)
    left = p.airtime_for_blocks(h.total_blocks - h.first_block) - LEAD_SILENCE_S - TAIL_SILENCE_S
    return f"{text} of {h.total_blocks}, ~{left:.0f} s left"


def params_from_spec(spec: str) -> ProtocolParams:
    """ "narrow-qpsk" (default FEC) or "narrow-qpsk/ldpc12" (MODEM/FEC), as the
    test tools (hwtest.py, compare.py) name a transmission setting; a custom
    band goes with the modem: "narrow-qpsk@1000-2000/ldpc12"."""
    modem, _, fec_name = spec.partition("/")
    if split_band(modem)[0] not in MODEMS:
        raise ValueError(f"unknown modem {modem!r}")
    get_modem(modem)                              # raises on a band it cannot use
    fec_name = fec_name or default_fec(modem)
    if fec_name not in header.FEC_IDS:
        raise ValueError(f"unknown FEC {fec_name!r} (one of {header.FEC_IDS})")
    return ProtocolParams(modem=modem, fec=fec_name)


def _sync_samples(sr: int, fast: bool = False) -> int:
    """Length of the preamble + gap + header + gap at the start of every segment."""
    return int(round(sync.PREAMBLE_SECONDS * sr)) + 2 * int(GAP_S * sr) + header.n_samples(fast)


# Robust header retries at these timing shifts (ms) when it fails at the preamble's
# timing. In a reverberant room the preamble's correlation peak lands LATE: in the
# 2 m room (run9) by 9-10 ms after the direct path, while the 16 ms header symbols
# read best 4-10 ms earlier (0-1 byte errors there, 9-13 at the found timing: 6 of
# 24 headers lost at any SNR; E9 / E14 in DESIGN). The CRC-16 and RS of the header
# reject a wrong try, so the first one that decodes is taken.
HEADER_RETRY_SHIFTS_MS = (-4.0, -8.0, -6.0, -2.0, -10.0, 2.0)


def _read_header(samples, s, sr, ultra: bool = False, newer: list | None = None) -> tuple:
    """(header or None, timing offset) after preamble `s`. The blip said which
    header kind follows; if that one fails (or the blip was unclear), the other
    kind is tried too. A header must have come in the kind its modem uses,
    otherwise it is taken as garbage. The robust kind is also retried at
    HEADER_RETRY_SHIFTS_MS; the shift is then part of the timing returned, so the
    data after it is read with the same correction.

    ultra: `samples` are the shifted-down copy (phonon.ultra); only an ultra
    modem's header counts there, and only a non-ultra one in plain audio.
    newer: a list that collects the versions of headers too NEW for this receiver."""
    at = s.start + int(round(sync.PREAMBLE_SECONDS * sr)) + int(GAP_S * sr)
    # The blip says fast or robust; the fast kinds are two (narrow fast, air), tried both.
    kinds = ([False, True, header.AIR] if s.fast_header is None
             else [True, header.AIR, False] if s.fast_header else [False, True, header.AIR])
    if ultra:                                      # the ultra modems never use the air kind
        kinds = [k for k in kinds if k != header.AIR]
    for fast in kinds:
        df = 0.0 if fast == header.AIR else s.freq_offset_hz    # data_freq_offset
        h, timing = header.demodulate(samples, at, df, fast, newer)
        # A header must come in its modem's kind; a postamble may also be fast (3.5).
        if (h is not None and (uses_fast_header(h.modem) == fast or (h.postamble and fast))
                and is_ultra(h.modem) == ultra):
            return h, timing
    if kinds[0] is False:                          # the robust header was expected / possible
        for ms in HEADER_RETRY_SHIFTS_MS:
            shift = int(round(ms * 1e-3 * sr))
            if at + shift < 0:
                continue
            h, timing = header.demodulate(samples, at + shift, s.freq_offset_hz, False, newer)
            if h is not None and not uses_fast_header(h.modem) and is_ultra(h.modem) == ultra:
                return h, timing + shift
    return None, 0.0


def newer_version(h, newer: list) -> str | None:
    """For the "preamble" event: what in a header is too new for this receiver, as
    text ("header v8", "modem id 33"; None: decoded, or nothing newer). A display shows
    "sent with a NEWER protocol (...): update the program"."""
    if h is not None or not newer:
        return None
    versions = [v for v in newer if isinstance(v, int)]
    return f"header v{max(versions)}" if versions else str(newer[0])


class ReceiveError(Exception):
    """Nothing could be received (no preamble/header, or not a single valid packet).

    raw_blocks: whatever was demodulated before giving up, so measurements can
    still compute the raw BER.
    """

    def __init__(self, message: str, raw_blocks: dict | None = None):
        super().__init__(message)
        self.raw_blocks = raw_blocks or {}


@dataclass
class ReceiveResult:
    payload: bytes | None       # single-object transmissions: the object, if complete
    objects: dict               # obj -> bytes (complete) or None, for every object
    layout: Layout              # how the objects form the picture (from the headers)
    codec: int
    image_id: int
    payload_len: int            # size of object 0
    modem: str                  # detected from the headers
    fec: str
    rs_parity: int
    interleave_depth: int
    k: int                      # source symbols needed, all objects
    symbols_received: int       # distinct valid packets, all objects
    source_missing: list[int]   # object 0: source symbols that could not be recovered
    codewords_total: int        # codewords the receiver tried to decode
    codewords_failed: int       # ... of which could not be decoded / failed CRC
    bytes_corrected: int        # total bytes fixed by Reed-Solomon
    syncs_found: int            # preambles found
    headers_ok: int             # ... whose header decoded
    preamble_start_s: float     # anchor preamble
    preamble_score: float
    freq_offset_hz: float
    timing_drift: float         # samples drifted within the longest segment (clock error)
    raw_blocks: dict = field(default_factory=dict)  # block index -> demodulated bytes
    # Valid packets of this picture the receiver already had from EARLIER
    # transmissions (RxMemory), included in symbols_received.
    earlier_packets: int = 0
    # Analog modems (phonon.analog): carrier SNR estimated from the training symbols.
    analog_snr_db: float | None = None
    # Objects NOT complete whose first bytes arrived without a gap: obj ->
    # (those bytes, object length); image_codec.compose shows their top rows.
    partial: dict = field(default_factory=dict)

    @property
    def ok(self) -> bool:
        """Everything arrived (all objects complete)."""
        return all(v is not None for v in self.objects.values())

    @property
    def objects_complete(self) -> int:
        return sum(v is not None for v in self.objects.values())


# --- transmitter ------------------------------------------------------------

def schedule(sizes: list[int], repairs: list[float], params: ProtocolParams,
             first_esi: list[int] | None = None,
             n_packets: list[int] | None = None,
             rank: list[int] | None = None) -> list[tuple[int, int]]:
    """Order of (object, esi) packets on air.

    Object o sends K_o source symbols then ceil(K_o * repair_o) repair symbols.
    A "send more" round (transmit_objects(more=r)) instead sends n_packets[o]
    repair symbols starting at first_esi[o]: symbols no earlier round sent.
    rank (place of each object in Layout.send_order) with params.sequential:
    object after object, each one's source symbols then its repair symbols, so a
    cut-off leaves the objects already sent complete and a short fade costs
    only the object on air (its own repair covers it). Otherwise all objects'
    packets are spread evenly over the transmission (packet i of an object with
    n packets sits at position (i + 0.5) / n), so a fade or a late start costs
    every object a little. The total is rounded up to whole
    interleaver blocks with extra repair symbols of the largest object.
    """
    entries = []
    counts = []
    for o, (size, r) in enumerate(zip(sizes, repairs)):
        k = packets.n_source(size, params.packet_size)
        if k > packets.MAX_K:
            raise ValueError(f"object {o} of {size} bytes needs {k} fountain symbols "
                             f"(at most {packets.MAX_K}): send it as tiles, at a lower "
                             "quality, or as a file")
        n = k + int(np.ceil(k * r)) if n_packets is None else n_packets[o]
        e0 = 0 if first_esi is None else first_esi[o]
        counts.append(e0 + n)                         # next unused esi
        if rank is not None and params.sequential:
            entries += [((rank[o], i), o, e0 + i) for i in range(n)]
        else:
            entries += [((-1, (i + 0.5) / n), o, e0 + i) for i in range(n)]
    entries.sort()
    order = [(o, esi) for _, o, esi in entries]
    d = params.interleave_depth
    big = int(np.argmax(sizes))
    while len(order) % d:
        order.append((big, counts[big]))
        counts[big] += 1
    if max(counts) - 1 > packets.MAX_ESI:
        raise ValueError("Object too large for 16-bit symbol IDs")
    return order


def object_repairs(layout: Layout, sizes: list[int], params: ProtocolParams) -> list[float]:
    """Repair fraction per object: the preview (hybrid) gets extra protection."""
    repairs = [params.repair_fraction] * len(sizes)
    if layout.mode == LAYOUT_PREVIEW:
        k = packets.n_source(sizes[0], params.packet_size)
        repairs[0] = max(PREVIEW_REPAIR_FRACTION, PREVIEW_MIN_REPAIR / k, params.repair_fraction)
    return repairs


def _fec_encode(packet: bytes, params: ProtocolParams) -> bytes:
    """One packet -> one 255-byte codeword with the transmission's FEC."""
    if params.is_ldpc:
        return ldpc.encode(packet, params.ldpc_k)
    return fec.encode(packet, params.rs_parity)


def _fec_decode_block(d, p: ProtocolParams) -> list[tuple[bytes | None, int]]:
    """Decode the D codewords of one demodulated block. Returns (message or
    None, corrected bytes) per codeword, in codeword order."""
    depth = p.interleave_depth
    if p.is_ldpc:
        # Same reordering as the bytes: the 8 soft bits of every byte travel together.
        byte_rows = fec.deinterleave_values(np.arange(p.block_bytes), depth)
        llr = d.llr.reshape(p.block_bytes, 8)
        cw_llr = np.stack([llr[rows].ravel() for rows in byte_rows])
        out = []
        for (msg, _), cw in zip(ldpc.decode(cw_llr, p.ldpc_k), cw_llr):
            fixed = 0
            if msg is not None:  # bytes that differ from the plain hard decision
                hard = np.packbits((cw < 0).astype(np.uint8)[ldpc.info_positions(p.ldpc_k)])
                fixed = int(np.count_nonzero(hard != np.frombuffer(msg, np.uint8)))
            out.append((msg, fixed))
        return out
    out = []
    codewords = fec.deinterleave(d.data, depth)
    qualities = fec.deinterleave_values(d.quality, depth)
    for cw, q in zip(codewords, qualities):
        erasures = np.flatnonzero(q < ERASURE_THRESHOLD) if p.use_erasures else None
        out.append(fec.decode(cw, p.rs_parity, erasures))
    return out


def build_blocks_objects(objects: list[bytes], repairs: list[float],
                         codec: int, params: ProtocolParams, image_id: int) -> list[bytes]:
    """The interleaved blocks of codewords that go into the modem, in order."""
    sources = [fountain.split_source(o, params.symbol_size) for o in objects]
    codewords = [
        _fec_encode(packets.build_packet(codec, image_id, o, len(objects[o]), esi,
                                         fountain.encode_symbol(sources[o], image_id, esi)),
                    params)
        for o, esi in schedule([len(o) for o in objects], repairs, params)
    ]
    d = params.interleave_depth
    return [fec.interleave(codewords[i : i + d]) for i in range(0, len(codewords), d)]


def build_blocks(payload: bytes, codec: int = packets.CODEC_WEBP,
                 params: ProtocolParams = DEFAULT_PARAMS) -> list[bytes]:
    """Single object (raw payload): the blocks that go into the modem."""
    return build_blocks_objects([payload], [params.repair_fraction], codec, params,
                                packets.make_image_id(payload))


def build_stream(payload: bytes, codec: int = packets.CODEC_WEBP,
                 params: ProtocolParams = DEFAULT_PARAMS) -> bytes:
    """All blocks joined (what the modem carries, before modulation)."""
    return b"".join(build_blocks(payload, codec, params))


FILE_PARTIALS = 3     # a file's object 0: "partial" events for its first 3 source symbols
PARTIAL_STEP = 0.1    # "partial" event each time the file's received start grows by 10 % of K
MORE_FRACTION = 0.3   # "send more": each round adds this x K new repair symbols per object


def _more_part(objects: list[bytes], layout: Layout, params: ProtocolParams, more: int,
               fraction: float):
    """The single part of "send more" round `more` (1, 2, ...): every object,
    ceil(K x fraction) repair symbols with esi values no earlier round used:
    after the full transmission's last esi, then one slot of
    (n + interleave depth) per round (a round pads up to d symbols for whole blocks).
    All parts of a transmission share the FEC, so the symbol size is the same and
    a receiver can merge the packets (RxMemory)."""
    used: dict[int, int] = {}
    for p, objs, repairs in _parts(objects, layout, params):
        for i, esi in schedule([len(objects[o]) for o in objs], repairs, p):
            used[objs[i]] = max(used.get(objs[i], 0), esi + 1)
    objs = list(range(len(objects)))
    n = [int(np.ceil(packets.n_source(len(o), params.packet_size) * fraction)) for o in objects]
    first = [used[o] + (more - 1) * (n[o] + params.interleave_depth) for o in objs]
    return [(params, objs, [fraction] * len(objs), first, n)]


def _parts(objects: list[bytes], layout: Layout, params: ProtocolParams):
    """Split a transmission into parts sent with different settings.

    Normally one part. Hybrid with robust_preview: part 1 = the preview alone,
    with the next more robust modem; part 2 = the rest. Returns a list of
    (params, object numbers, repair fractions).
    """
    sizes = [len(o) for o in objects]
    repairs = object_repairs(layout, sizes, params)
    base, band = split_band(params.modem)
    robust = MORE_ROBUST.get(base, base)
    if band is not None and supports_band(robust):   # fsk4's tones fit any valid band
        robust = with_band(robust, band)
    if layout.mode == LAYOUT_PREVIEW and params.robust_preview and robust != params.modem:
        # Depth 1: the preview is only a few packets; rounding them up to blocks
        # of 4 slow codewords would double its airtime. Not for a profile that
        # needs long blocks (air: one codeword fills a single symbol).
        needs_long = getattr(getattr(get_modem(robust), "profile", None), "min_block_symbols", 0)
        preview_params = ProtocolParams(robust, params.rs_parity, None if needs_long else 1,
                                        params.use_erasures, params.repair_fraction, fec=params.fec)
        rest = list(range(1, len(objects)))
        return [(preview_params, [0], [repairs[0]]),
                (params, rest, [repairs[o] for o in rest])]
    return [(params, list(range(len(objects))), repairs)]


@dataclass(frozen=True)
class BlockOnAir:
    """Where one interleaved block sits in the transmitted signal (for displays:
    which packets are on air at a given moment)."""
    start: int                       # first sample of the block in the signal
    end: int                         # one past its last sample
    block: int                       # block index across the whole transmission
    segment: int                     # segment number, from 0
    modem: str
    packets: tuple                   # (object, esi) of the block's codewords
    n_source: dict                   # object -> K (source symbols) for those objects


def transmit_objects(objects: list[bytes], layout: Layout, codec: int = packets.CODEC_WEBP,
                     params: ProtocolParams = DEFAULT_PARAMS,
                     timeline: list | None = None, more: int = 0,
                     more_fraction: float = MORE_FRACTION) -> np.ndarray:
    """Build the complete audio signal for a picture made of objects (M7).

    timeline: if a list is given, one BlockOnAir per block is appended to it, in
    order (the signal itself does not change).
    more: 0 = the normal transmission; r >= 1 = "send more" round r: only new
    repair symbols (more_fraction x K per object, never sent before), same
    image_id and layout, so a receiver that kept the first attempt's packets
    (RxMemory) completes the picture with them. Nothing new on air: packets carry
    their own object number and esi."""
    if USE_CORE:
        from . import rust_core
        return rust_core.transmit_objects(objects, layout, codec, params, timeline, more, more_fraction)
    sr = params.sample_rate
    image_id = packets.make_image_id(*objects)
    gap = np.zeros(int(GAP_S * sr))

    out = [np.zeros(int(LEAD_SILENCE_S * sr))]
    if params.lead_in_s:
        if is_ultra(params.modem):
            raise ValueError("a lead-in tone is for a radio's VOX, not for the ultra modems")
        out += [lead_in_tone(params.lead_in_samples(), sr), np.zeros(int(GAP_S * sr))]
    pos = sum(len(x) for x in out)   # running length of `out`, in samples
    segment = 0
    block_index = 0  # blocks are numbered across all parts
    parts = ([p + (None, None) for p in _parts(objects, layout, params)] if not more
             else _more_part(objects, layout, params, more, more_fraction))
    built = []
    for part_params, objs, repairs, first_esi, n_packets in parts:
        # Objects keep their global numbers: build the part's blocks with the
        # other objects' slots empty, so packets carry the right object number.
        part_objects = [objects[o] if o in objs else b"" for o in range(max(objs) + 1)]
        part_repairs = [repairs[objs.index(o)] if o in objs else 0.0
                        for o in range(max(objs) + 1)]
        seq = layout.send_order()
        rank = [seq.index(o) for o in objs]
        blocks = _build_part_blocks(part_objects, objs, part_repairs, codec, part_params, image_id,
                                    first_esi, n_packets, rank)
        # The same packet order _build_part_blocks used (schedule is deterministic).
        order = schedule([len(part_objects[o]) for o in objs], [part_repairs[o] for o in objs],
                         part_params, first_esi, n_packets, rank)
        order = [(objs[i], esi) for i, esi in order]
        built.append((part_params, objs, blocks, order))
    # Every header announces the length of the whole transmission (all parts,
    # header v6): the receiver can show its progress and tell "the transmitter
    # stopped" from "a fade".
    total_blocks = sum(len(blocks) for _, _, blocks, _ in built)
    last_h = None
    for part_params, objs, blocks, order in built:
        k_of = {o: packets.n_source(len(objects[o]), part_params.packet_size) for o in objs}
        d = part_params.interleave_depth
        per_seg = part_params.blocks_per_segment
        for first in range(0, len(blocks), per_seg):
            seg_blocks = blocks[first : first + per_seg]
            # The header's FEC parameter is the RS parity; LDPC has none, send 0.
            fec_param = part_params.rs_parity if part_params.fec == "rs" else 0
            h = header.Header(part_params.modem, part_params.fec, fec_param,
                              part_params.interleave_depth, len(seg_blocks),
                              block_index + first, image_id, layout, total_blocks,
                              round=min(int(more), 255))
            last_h = h
            fast = part_params.fast_header
            pieces = [sync.make_preamble(sr, fast), gap, header.modulate(h, fast), gap,
                      part_params.m.modulate_blocks(seg_blocks)]
            if timeline is not None:
                at = pos + sum(len(x) for x in pieces[:4])   # where the blocks begin
                bs = part_params.block_samples
                for j in range(len(seg_blocks)):
                    b = first + j
                    pk = tuple(order[b * d:(b + 1) * d])
                    timeline.append(BlockOnAir(at + j * bs, at + (j + 1) * bs, block_index + b,
                                               segment, part_params.modem, pk,
                                               {o: k_of[o] for o, _ in pk}))
            out += pieces
            pos += sum(len(x) for x in pieces)
            segment += 1
        block_index += len(blocks)
    # The postamble (PROTOCOL 3.5): the last segment's header once more, flagged, right
    # after the last block. A late joiner finds the transmission at its end; everyone
    # learns that it ended.
    last_params, _, last_blocks, _ = built[-1]
    kind = last_params.postamble_kind(-(-len(last_blocks) // last_params.blocks_per_segment))
    if kind is not None and last_h is not None:
        out += [sync.make_preamble(sr, kind), gap,
                header.modulate(dataclasses.replace(last_h, postamble=True), kind), gap]
    out.append(np.zeros(int(TAIL_SILENCE_S * sr)))
    signal = np.concatenate(out)
    if params.fm_emphasis_comp:
        if is_ultra(params.modem):
            raise ValueError("FM pre-emphasis compensation is for a radio, not for the ultra modems")
        signal = _fm_emphasis_compensation(signal, sr)
    if is_ultra(params.modem):
        # Built in the baseband (400-3400 Hz) like a narrow transmission, every part
        # of it (MORE_ROBUST keeps a preview ultra too): now up to 17.4-20.4 kHz.
        signal = ultrasonic.shift_up(signal)
    else:
        signal = signal + air_pilot(params.modem, len(signal))
    return AMPLITUDE * signal


LEAD_IN_HZ = 1500.0          # the lead-in tone (PROTOCOL 3.1): mid-band for any radio
LEAD_IN_AMPLITUDE = 0.5


def lead_in_tone(n: int, sr: int) -> np.ndarray:
    """A steady tone for a radio's VOX (5 ms fades). The preamble search scores a steady
    tone <= 0.2 (threshold 0.3), so it is never taken for a preamble."""
    x = LEAD_IN_AMPLITUDE * np.sin(2 * np.pi * LEAD_IN_HZ * np.arange(n) / sr)
    r = min(n // 2, int(0.005 * sr))
    w = 0.5 - 0.5 * np.cos(np.pi * np.arange(r) / max(r, 1))
    x[:r] *= w
    x[n - r:] *= w[::-1]
    return x


def air_pilot(modem: str, n: int) -> np.ndarray:
    """The Doppler pilot (doppler.py) for a modem whose profile has one in its band
    (the air profile: 6 kHz, in a notch of its carriers), else zeros."""
    hz = getattr(getattr(get_modem(modem), "profile", None), "pilot_hz", None)
    return doppler.pilot(n, hz) if hz else np.zeros(n)


def _build_part_blocks(objects: list[bytes], include: list[int], repairs: list[float],
                       codec: int, params: ProtocolParams, image_id: int,
                       first_esi=None, n_packets=None, rank=None) -> list[bytes]:
    """Blocks for the objects in `include` only (object numbers stay global)."""
    sources = {o: fountain.split_source(objects[o], params.symbol_size) for o in include}
    sizes = [len(objects[o]) for o in include]
    order = schedule(sizes, [repairs[o] for o in include], params, first_esi, n_packets, rank)
    codewords = [
        _fec_encode(packets.build_packet(codec, image_id, include[i], len(objects[include[i]]),
                                         esi, fountain.encode_symbol(sources[include[i]],
                                                                     image_id, esi)),
                    params)
        for i, esi in order
    ]
    d = params.interleave_depth
    return [fec.interleave(codewords[i : i + d]) for i in range(0, len(codewords), d)]


def transmit(payload: bytes, codec: int = packets.CODEC_WEBP,
             params: ProtocolParams = DEFAULT_PARAMS, timeline: list | None = None) -> np.ndarray:
    """Single opaque payload (raw layout): used by tests and measurements."""
    return transmit_objects([payload], Layout(), codec, params, timeline)


def airtime_objects(objects: list[bytes], layout: Layout, params: ProtocolParams,
                    more: int = 0, more_fraction: float = MORE_FRACTION) -> float:
    total = LEAD_SILENCE_S + TAIL_SILENCE_S
    parts = ([p + (None, None) for p in _parts(objects, layout, params)] if not more
             else _more_part(objects, layout, params, more, more_fraction))
    for i, (p, objs, repairs, first_esi, n_packets) in enumerate(parts):
        n_blocks = len(schedule([len(objects[o]) for o in objs], repairs, p, first_esi,
                                n_packets)) // p.interleave_depth
        total += (p.airtime_for_blocks(n_blocks, last=i == len(parts) - 1)
                  - LEAD_SILENCE_S - TAIL_SILENCE_S
                  - (p.lead_in_samples() + int(GAP_S * p.sample_rate)) / p.sample_rate
                  * bool(p.lead_in_s))
    total += (params.lead_in_samples() + int(GAP_S * params.sample_rate)) / params.sample_rate \
        * bool(params.lead_in_s)
    return total


FM_EMPHASIS_TAU_S = 750e-6  # NBFM pre-emphasis time constant (6 dB/octave above ~212 Hz)


def _fm_emphasis_compensation(signal: np.ndarray, sr: int) -> np.ndarray:
    """Tilt the spectrum down by 6 dB/octave (a de-emphasis filter) before it
    enters an FM radio, whose pre-emphasis then tilts it back up to flat.

    Without this, the radio's pre-emphasis lifts our top carriers (2.6 kHz) by
    ~8 dB relative to 1 kHz straight into its deviation limiter, which clips
    them. The result is rescaled to the same peak as before, so the comparison
    is at equal peak level. The receiver needs no change: the radio's
    de-emphasis tilts the received audio, and the OFDM per-carrier channel
    estimate (or FSK's tone detection) absorbs any remaining tilt.
    """
    from .channel import emphasis  # the same first-order filter the simulator uses
    peak_before = np.max(np.abs(signal))
    tilted = emphasis(signal, FM_EMPHASIS_TAU_S, sr, inverse=True)
    peak_after = np.max(np.abs(tilted))
    return tilted * (peak_before / peak_after) if peak_after > 0 else tilted


# --- receiver ---------------------------------------------------------------

def find_data_start(samples: np.ndarray, params: ProtocolParams = DEFAULT_PARAMS):
    """Strongest preamble: (start of its header, sync result). Kept for tools/tests."""
    sr = params.sample_rate
    try:
        s = sync.find_preamble(samples, sr)
    except ValueError as e:
        raise ReceiveError(str(e)) from e
    if s.score < MIN_PREAMBLE_SCORE:
        raise ReceiveError(f"No preamble found (best score {s.score:.2f})")
    return s.start + int(round(sync.PREAMBLE_SECONDS * sr)) + int(GAP_S * sr), s


class _ObjectState:
    """Everything the receiver has collected for one object."""

    def __init__(self, first: packets.Packet, params: ProtocolParams):
        self.first = first
        k = packets.n_source(first.obj_len, params.packet_size)
        self.decoder = fountain.Decoder(k, params.symbol_size, first.image_id)
        self.solved = None  # (source, known) once solved
        self.partial_reported = 0  # source symbols in the last "partial" event

    def try_solve(self) -> bool:
        if len(self.decoder.symbols) >= self.decoder.k:
            self.solved = self.decoder.solve()
        return self.solved is not None and bool(self.solved[1].all())

    def data(self) -> bytes | None:
        if self.solved is None or not self.solved[1].all():
            return None
        return self.solved[0].tobytes()[: self.first.obj_len]

    def quick_prefix(self) -> tuple[int, bytes | None]:
        """(n, bytes): the first n source symbols, all received directly, in
        order; no solving (cheap enough for every packet, even with K ~ 1000)."""
        sym = self.decoder.symbols
        n = 0
        while n < self.decoder.k and n in sym:
            n += 1
        if n == 0:
            return 0, None
        return n, b"".join(sym[i] for i in range(n))[: self.first.obj_len]

    def prefix(self) -> bytes | None:
        """The object's first bytes, as far as they are known without a gap
        (the code is systematic: source symbols are the file itself, in order),
        for an object not complete; None if the first symbol is missing."""
        if self.solved is None:
            self.solved = self.decoder.solve()
        known = self.solved[1]
        n = int(np.argmin(known)) if not known.all() else len(known)
        if n == 0:
            return None
        return self.solved[0][:n].tobytes()[: self.first.obj_len]


def _no_events(kind: str, **data) -> None:
    pass


def receive(samples: np.ndarray, params: ProtocolParams | None = None,
            events=None, memory: "RxMemory | None" = None) -> ReceiveResult:
    """Find the transmission in a recording and recover the picture's objects:
    receive_band on the audio as it is, and if nothing is received there, on its
    near-ultrasonic band shifted down (phonon.ultra). The error raised is the
    audible one unless a preamble was found in the ultrasonic band."""
    if USE_CORE:
        from . import rust_core
        return rust_core.receive(samples, params, events, memory)
    try:
        # the air pilot's warp undone first (no pilot: the audio unchanged)
        return receive_band(doppler.dewarp(samples), params, events, memory)
    except ReceiveError as audible:
        try:
            return receive_band(ultrasonic.to_baseband(samples), params, events, memory,
                                ultra=True)
        except ReceiveError as e:
            if str(e).startswith("No preamble"):
                raise audible from None
            raise


def receive_band(samples: np.ndarray, params: ProtocolParams | None = None,
                 events=None, memory: "RxMemory | None" = None,
                 ultra: bool = False) -> ReceiveResult:
    """Find the transmission in a recording and recover the picture's objects.

    ultra: `samples` are a recording's ultrasonic band shifted down
    (ultra.to_baseband): only the ultra modems' segments are taken, and only
    those then (pipeline.receive tries both).

    No settings are needed: each segment's header names the modem and FEC.
    `params` is only used for receiver options (use_erasures).

    How segments are located: within one PART of a transmission (all segments
    with the same settings), segments follow each other without gaps and have
    the same length (except the last), which follows from the header. So ONE
    good header fixes the layout of the whole part. Segment j (counted from
    that "anchor") starts near anchor + j * segment_length; where a preamble was
    found its exact position is used, elsewhere the position is interpolated
    from the preambles found (they also absorb the clock drift). This recovers
    segments whose preamble was destroyed, and the part of the transmission
    before the first preamble the receiver heard (late joining).

    A transmission has one part, or two in hybrid mode (the preview with a more
    robust modem, then the picture). Parts are handled one after the other.

    events: optional callable(kind, **data), told what happens as it happens
    (for a live display; the result is the same without it):
      "preamble"  sync (sync.SyncResult), header (header.Header or None)
      "layout"    layout (the picture's image_codec.Layout, from the first header)
      "packet"    obj, esi, k (source symbols of obj), block: a codeword decoded
      "codeword_failed"  block, index: a codeword that could not be decoded
      "object"    obj, data: an object (picture / tile / preview) complete
      "memory"    image_id, packets, known [(obj, esi)], k {obj: K}: this picture
                  was heard before (RxMemory); its earlier packets are used
      "partial"   obj, data, length: the start of an object not complete yet, as
                  far as its source packets arrived without a gap (the code is
                  systematic: they are the file itself); shown progressively
                  (image_codec.decode_partial), every PARTIAL_STEP of K

    memory: an RxMemory: packets of pictures not completed before are added to
    this recording's (and this recording's are kept if it is not complete).
    """
    emit = events or _no_events
    use_erasures = params.use_erasures if params is not None else True
    sr = get_modem(header.HEADER_MODEM).sample_rate
    syncs = [s for s in sync.find_all_preambles(samples, sr) if s.score >= MIN_PREAMBLE_SCORE]
    if not syncs:
        raise ReceiveError("No preamble found")

    newer = [[] for _ in syncs]
    headers = [_read_header(samples, s, sr, ultra, nv) for s, nv in zip(syncs, newer)]
    headers_ok = sum(h is not None for h, _ in headers)
    good = [i for i, (h, _) in enumerate(headers) if h is not None]
    for s, (h, _), nv in zip(syncs, headers, newer):
        emit("preamble", sync=s, header=h, newer=newer_version(h, nv))
    if not good:
        what = newer_version(None, [v for nv in newer for v in nv])
        if what:
            raise ReceiveError(f"sent with a NEWER protocol version ({what}; this program "
                               f"reads header v{header.VERSION}): update the program")
        raise ReceiveError(f"{len(syncs)} preambles found, but no header could be decoded")

    syncs, headers = _place_postambles(syncs, headers, sr)
    if analog.is_analog(headers[good[0]][0].modem):      # an analog picture: other receiver
        s, (h, timing) = syncs[good[0]], headers[good[0]]
        r = analog_result(samples, s, h, timing, emit)
        if r is None:
            raise ReceiveError("analog picture: its meta frame could not be decoded")
        return r

    # The transmission (image) of the first good header; its parts in time order.
    image_id = headers[good[0]][0].image_id
    layout = headers[good[0]][0].layout
    emit("layout", layout=layout)

    def key(h):
        return key_of(h)

    parts: dict[tuple, list[int]] = {}
    for i in good:
        if headers[i][0].image_id == image_id:
            parts.setdefault(key(headers[i][0]), []).append(i)
    part_list = sorted(parts.values(), key=lambda idx: syncs[idx[0]].start)

    st = memory.state(image_id, emit) if memory is not None else _RxState()
    st.emit = emit
    first_part_params = None
    for p_i, idx in enumerate(part_list):
        # Time window of this part: after the previous part's last preamble,
        # before the next part's first one.
        t_from = syncs[part_list[p_i - 1][-1]].start + 1 if p_i > 0 else -np.inf
        t_to = syncs[part_list[p_i + 1][0]].start if p_i + 1 < len(part_list) else len(samples)
        p = _receive_part(samples, sr, syncs, headers, idx, t_from, t_to, use_erasures,
                          layout, st)
        first_part_params = first_part_params or p
        if st.all_complete(layout):
            break

    if not st.objects and st.unknown_codec is not None:
        raise ReceiveError(packets.unknown_codec_text(st.unknown_codec), st.raw_blocks)
    if not st.objects:
        raise ReceiveError(f"No valid packet in {st.total} codewords "
                           f"({len(syncs)} preambles, {headers_ok} headers)", st.raw_blocks)
    if memory is not None and st.all_complete(layout):
        memory.forget(image_id)
    return _make_result(st, layout, image_id, len(syncs), headers_ok, syncs[good[0]], sr,
                        first_part_params)


def _place_postambles(syncs, headers, sr):
    """A postamble (PROTOCOL 3.5) describes the segment that ENDED where it starts:
    turn it into that segment's start (a "preamble" there with the header, unflagged),
    so the grouping below treats it like the segment's own preamble. Its score is
    lowered so that the segment's real preamble, if heard too, wins (it is exact; the
    postamble's position carries the clock drift over the segment). That drift is kept:
    `span` lets _receive_part measure the clock from the two (_postamble_clock)."""
    syncs, headers = list(syncs), list(headers)
    for i, (h, _) in enumerate(headers):
        if h is None or not h.postamble:
            continue
        p = ProtocolParams(h.modem, h.rs_parity, h.depth, fec=h.fec)
        span = h.n_blocks * p.block_samples + _sync_samples(sr, p.fast_header)
        syncs[i] = dataclasses.replace(syncs[i], start=syncs[i].start - span,
                                       score=syncs[i].score - 1.0, span=span)
        headers[i] = (dataclasses.replace(h, postamble=False), 0.0)
    return syncs, headers


MAX_CLOCK_PPM = 300.0   # a measured clock error beyond this is a wrong detection


def _postamble_clock(pre, post) -> float | None:
    """Clock ratio (recording samples per sent sample) of a segment whose preamble `pre`
    and postamble `post` (moved to the segment's start, with its span) were both heard:
    the recording's distance between the two over the sent one. Why: a short
    transmission has one preamble, so the clock came only from its blocks, which needs
    blocks that decode without it. Live (2026-11-27, phone 12 ppm off the laptop):
    air-1024qam at depth 24 without the Doppler pilot decoded nothing, its 1.4 s blocks
    turning ~1 sample each; the two starts measure 9-16 ppm (error ~3 ppm)."""
    if post is None or pre.span is not None or not post.span:
        return None
    ratio = (post.start + post.span - pre.start) / post.span
    return ratio if abs(ratio - 1.0) * 1e6 <= MAX_CLOCK_PPM else None


def analog_receiver(s, h, timing) -> "analog.Receiver":
    """The analog receiver for the picture after preamble s / header h."""
    fast = uses_fast_header(h.modem)
    data = s.start + _sync_samples(48000, fast) + int(round(np.clip(timing, -MAX_TIMING_STEP,
                                                                    MAX_TIMING_STEP)))
    return analog.Receiver(h, data, data_freq_offset(h.modem, s.freq_offset_hz))


def analog_result(samples, s, h, timing, emit=_no_events, rx=None) -> "ReceiveResult | None":
    """An analog picture (phonon.analog) after its header: ReceiveResult with the
    picture as a PNG object (or None if the meta frame is lost). Raises
    analog.NeedMoreAudio if the recording ends inside the body.

    rx: an analog_receiver kept between calls with more and more audio (the
    streaming receiver): each call decodes what is new and emits
    "analog_progress" (obj 0, data = PNG of the picture so far, rows not received
    yet grey) when the picture grew."""
    sr = 48000
    rx = rx or analog_receiver(s, h, timing)
    shown = rx.step(samples)
    if rx.lost:
        return None
    if not rx.finished:
        if shown is not None:
            emit("analog_progress", obj=0, data=analog.picture_png(shown))
        raise analog.NeedMoreAudio
    pic, snr = rx.result
    png = analog.picture_png(pic)
    emit("layout", layout=h.layout)
    emit("object", obj=0, data=png)
    return ReceiveResult(
        payload=None, objects={0: png}, layout=h.layout, codec=packets.CODEC_WEBP,
        image_id=h.image_id, payload_len=len(png), modem=h.modem, fec="analog", rs_parity=0,
        interleave_depth=1, k=0, symbols_received=0, source_missing=[], codewords_total=0,
        codewords_failed=0, bytes_corrected=0, syncs_found=1, headers_ok=1,
        preamble_start_s=s.start / sr, preamble_score=s.score, freq_offset_hz=s.freq_offset_hz,
        timing_drift=0.0, analog_snr_db=snr)


def _make_result(st: "_RxState", layout: Layout, image_id: int, n_syncs: int, headers_ok: int,
                 anchor, sr: int, fallback_params: ProtocolParams) -> ReceiveResult:
    """The ReceiveResult of a receiver state that has at least one packet."""
    for o in st.objects.values():
        if o.solved is None or not o.solved[1].all():
            o.solved = o.decoder.solve()
    results = {o: (st.objects[o].data() if o in st.objects else None)
               for o in range(layout.n_objects)}
    obj0 = st.objects.get(0)
    first = next(iter(st.objects.values())).first
    main_params = st.main_params or fallback_params
    return ReceiveResult(
        payload=results.get(0) if layout.n_objects == 1 else None,
        objects=results,
        layout=layout,
        codec=first.codec,
        image_id=image_id,
        payload_len=obj0.first.obj_len if obj0 else 0,
        modem=main_params.modem,
        fec=main_params.fec,
        rs_parity=main_params.rs_parity,
        interleave_depth=main_params.interleave_depth,
        k=sum(o.decoder.k for o in st.objects.values()),
        symbols_received=sum(len(o.decoder.symbols) for o in st.objects.values()),
        source_missing=([int(i) for i in np.flatnonzero(~obj0.solved[1])] if obj0 else []),
        codewords_total=st.total,
        codewords_failed=st.failed,
        bytes_corrected=st.corrected,
        syncs_found=n_syncs,
        headers_ok=headers_ok,
        preamble_start_s=anchor.start / sr,
        preamble_score=anchor.score,
        freq_offset_hz=anchor.freq_offset_hz,
        timing_drift=st.max_drift,
        raw_blocks=st.raw_blocks,
        earlier_packets=st.n_before,
        partial={o: (p, st.objects[o].first.obj_len) for o in st.objects
                 if results.get(o) is None and (p := st.objects[o].prefix())},
    )


class _RxState:
    """What the receiver has collected so far, over all parts and segments."""

    def __init__(self):
        self.objects: dict[int, _ObjectState] = {}
        self.raw_blocks: dict[int, bytes] = {}
        self.total = self.failed = self.corrected = 0
        self.max_drift = 0.0
        self.main_params: ProtocolParams | None = None  # part that carries object 1 (or 0)
        self.emit = _no_events          # receive(events=...)
        self.reported: set[int] = set()  # objects already reported complete
        self.n_before = 0               # packets from earlier transmissions (RxMemory)
        self.unknown_codec: int | None = None   # a packet in a codec this receiver lacks

    def all_complete(self, layout: Layout) -> bool:
        return (len(self.objects) == layout.n_objects
                and all(o.try_solve() for o in self.objects.values()))


class RxMemory:
    """Packets of pictures not received completely, kept by image_id, so that
    the next transmission of the same picture (sent again, a "send more" round,
    or a beacon repeating it) only has to bring what is still missing.

    The fountain code makes this work: ANY K distinct packets of an object solve
    it, no matter which transmission they came from. image_id is computed from
    the picture's bytes, so the same picture sent again has the same id.
    At most MAX_IMAGES pictures are kept (the oldest is dropped).
    """

    MAX_IMAGES = 8

    def __init__(self):
        self._states: dict[int, _RxState] = {}

    def state(self, image_id: int, emit=_no_events) -> _RxState:
        """The state to receive into: the remembered one with fresh counters
        (statistics are per transmission), or a new one."""
        st = self._states.pop(image_id, None)
        if st is None:
            st = _RxState()
        else:
            objs = st.objects
            st.__init__()               # counters, reported objects: per transmission
            st.objects = objs
            st.n_before = sum(len(o.decoder.symbols) for o in objs.values())
            if st.n_before:
                emit("memory", image_id=image_id, packets=st.n_before,
                     known=[(o, e) for o, ob in objs.items() for e in ob.decoder.symbols],
                     k={o: ob.decoder.k for o, ob in objs.items()})
        st.emit = emit
        self._states[image_id] = st     # dicts keep insertion order: newest last
        while len(self._states) > self.MAX_IMAGES:
            self._states.pop(next(iter(self._states)))
        return st

    def forget(self, image_id: int) -> None:
        self._states.pop(image_id, None)

    def packets(self, image_id: int) -> int:
        if USE_CORE and getattr(self, "_core", None) is not None:
            return self._core.packets(image_id)     # the core's copy (rust_core._memory)
        st = self._states.get(image_id)
        return sum(len(o.decoder.symbols) for o in st.objects.values()) if st else 0


def _receive_part(samples, sr, syncs, headers, idx, t_from, t_to, use_erasures,
                  layout: Layout, st: _RxState) -> ProtocolParams:
    """Decode every segment of one part (see receive()). Returns the part's settings."""
    anchor_i = idx[0]
    anchor_sync, (anchor_h, _) = syncs[anchor_i], headers[anchor_i]
    part_params = ProtocolParams(anchor_h.modem, anchor_h.rs_parity, anchor_h.depth,
                                 use_erasures, fec=anchor_h.fec)
    bps = part_params.blocks_per_segment
    block_samples = part_params.block_samples
    sync_len = _sync_samples(sr, part_params.fast_header)
    seg_len = sync_len + bps * block_samples

    # Segment index of every preamble in this part's time window, relative to
    # the anchor; then a straight-line fit start(j) = a + b*j (b absorbs the
    # clock error). A preamble must have this part's header, or no header and
    # sit on the anchor's grid (within the drift of 200 ppm); anything else is
    # a false detection or belongs to another part.
    in_part = set(idx)
    found: dict[int, int] = {}
    posts: dict[int, int] = {}           # segment -> its postamble (moved to its start)
    for i, s in enumerate(syncs):
        if not (t_from <= s.start < t_to):
            continue
        offset = s.start - anchor_sync.start
        j = int(round(offset / seg_len))
        on_grid = abs(offset - j * seg_len) <= max(200, 200e-6 * abs(offset))
        if i not in in_part and not (headers[i][0] is None and on_grid):
            continue
        if s.span is not None:
            posts[j] = i
        if j not in found or s.score > syncs[found[j]].score:
            found[j] = i
    js = np.array(sorted(found))
    starts = np.array([syncs[found[j]].start for j in js], dtype=float)
    if len(js) >= 2:
        b, a = np.polyfit(js, starts, 1)
        # Clock error over the whole part: recording samples per sent sample.
        clock_ratio = b / seg_len
    else:
        a, b = starts[0] - js[0] * seg_len, float(seg_len)
        clock_ratio = None  # one preamble: _decode_segment measures it from its blocks
    # One segment: its preamble and its postamble, if both were heard, give a first
    # guess of the clock (blocks decoded later measure it better: they take over).
    clock_guess = (_postamble_clock(syncs[found[js[0]]], syncs[posts[js[0]]])
                   if clock_ratio is None and js[0] in posts else None)

    # Segments to try: inside the time window, up to one past the last preamble
    # found (in case the last preamble was lost).
    j_first = int(np.floor((max(t_from, -seg_len) - a) / b))
    j_last = min(int(js.max()) + 1, int(np.floor((t_to - a) / b)))
    order = sorted(range(j_first, j_last + 1), key=lambda j: (j not in found, abs(j)))

    for j in order:  # segments with a preamble first, then the inferred ones
        if j in found:
            s = syncs[found[j]]
            h, h_timing = headers[found[j]]
            seg_start, df = s.start, data_freq_offset(anchor_h.modem, s.freq_offset_hz)
        else:
            h, h_timing = None, 0.0
            seg_start = int(round(a + b * j))
            df = data_freq_offset(anchor_h.modem, anchor_sync.freq_offset_hz)
        if seg_start < t_from or seg_start >= t_to:
            continue
        if h is not None and key_of(h) == key_of(anchor_h):
            seg_params = part_params
            n_blocks, first_block = h.n_blocks, h.first_block
        else:  # header lost or never heard: the layout is known from the anchor
            seg_params = part_params
            n_blocks, first_block = bps, anchor_h.first_block + j * bps
        if first_block < 0:
            continue
        _decode_segment(samples, seg_start + sync_len + int(round(
            np.clip(h_timing, -MAX_TIMING_STEP, MAX_TIMING_STEP))), n_blocks, first_block,
            df, seg_params, anchor_h.image_id, st, clock_ratio, clock_guess)
        if st.all_complete(layout):
            break
    return part_params


def key_of(h) -> tuple:
    """Segments with the same key form one part (the round too: a "send more" round
    numbers its blocks from 0 again)."""
    return (h.modem, h.fec, h.rs_parity, h.depth, h.round)


def _decode_segment(samples, start, n_blocks, first_block, df, p: ProtocolParams,
                    image_id: int, st: _RxState, clock_ratio: float | None = None,
                    clock_guess: float | None = None) -> None:
    """Demodulate and decode the blocks of one segment into the receiver state.

    clock_ratio (recording samples per sent sample) is passed to the modem; if
    the caller does not know it (a part with a single preamble), it is measured
    here from the timing of the blocks decoded so far (a straight line through
    their measured positions), from the third block on. Until then clock_guess
    (preamble + postamble, _postamble_clock) is used, else a search per block.

    Second pass (OFDM): if a codeword failed, the failed blocks are demodulated
    again with what the whole segment taught us (no format change), in two tries:
      1. the frequency offset: the preamble's estimate is biased in reverberant
         rooms (up to 0.5 Hz on a path with none, run 3/4 impulse responses);
         each block measures what is left from its pilots, the segment's
         average corrects df;
      2. still failing: also the channel averaged over all blocks of the segment
         as a prior (more pilot looks per carrier than one short block has).
         This helps on a static channel (simulator) but NOT on the real run-5
         recording, whose channel changes within ~0.5 s: there it raised the
         raw BER. Hence a second try only, after the plain one.
    Only codewords that failed so far are added, so a try can never lose any.
    """
    dec = _SegmentDecoder(start, n_blocks, first_block, df, p, image_id, st, clock_ratio,
                          clock_guess)
    dec.step(samples)
    dec.finish(samples)


class _SegmentDecoder:
    """_decode_segment in steps, for a receiver that gets the audio piece by
    piece (stream.StreamReceiver): step() decodes every block whose audio is
    complete and returns; call it again when there is more. finish() runs the
    second pass and reports the codewords that stayed lost."""

    def __init__(self, start, n_blocks, first_block, df, p: ProtocolParams, image_id: int,
                 st: _RxState, clock_ratio: float | None = None,
                 clock_guess: float | None = None):
        self.start, self.n_blocks, self.first_block = start, n_blocks, first_block
        self.df, self.p, self.image_id, self.st = df, p, image_id, st
        self.clock_ratio = clock_ratio
        self.ratio_guess = None           # from _search_clock, until two blocks are seen
        # Preamble + postamble (_postamble_clock): one more candidate of the search (its
        # ~3 ppm error is too much for a 3 s block, whose search finds better), and the
        # clock of the second pass when the search found none (short blocks).
        self.post_guess = clock_guess
        self.df_checked = False           # _fix_offset done (first OFDM block)
        self.searches = 0
        self.blk = 0                      # next block to decode
        self.drift = 0.0
        self.seen: list[tuple[int, float]] = []  # (block index, measured block position)
        self.done: list = []              # (block, start, ratio, DemodResult, ok per codeword)

    @property
    def finished(self) -> bool:
        return self.blk >= self.n_blocks

    def step(self, samples) -> None:
        p, st, bs = self.p, self.st, self.p.block_samples
        while self.blk < self.n_blocks:
            if self.start < 0:
                self.start += bs  # this block began before the recording did
                self.blk += 1
                continue
            if self.start + bs > len(samples):
                return            # its audio is not (yet) there
            ratio = self.clock_ratio
            if ratio is None and len(self.seen) >= 2:
                ratio = np.polyfit(*zip(*self.seen), 1)[0] / bs
            if ratio is None:
                ratio = self.ratio_guess
            try:
                d = p.m.demodulate_block(samples, self.start, p.block_bytes, self.df, ratio)
            except ValueError:
                return
            results = _fec_decode_block(d, p)
            if not self.df_checked and d.channel is not None:
                d, results = self._fix_offset(samples, ratio, d, results)
            if (ratio is None and d.channel is not None and self.searches < CLOCK_SEARCH_BLOCKS
                    and not all(m is not None for m, _ in results)):
                self.searches += 1
                found = self._search_clock(samples, sum(m is not None for m, _ in results))
                if found is not None:
                    ratio, d, results = found
                    self.ratio_guess = ratio
            if FIRST_PASS_PRIOR and d.channel is not None and not all(m is not None for m, _ in results):
                d, results = self._with_prior(samples, ratio, d, results)
            b = self.first_block + self.blk
            st.raw_blocks[b] = d.data
            oks = []
            for message, n_fixed in results:
                st.total += 1
                oks.append(_add_codeword(message, n_fixed, p, self.image_id, st, b))
            st.failed += oks.count(False)
            # For a receiver display (rx_status): how this block went, and its SNR.
            st.emit("block", block=b, ok=sum(oks), n=len(oks), snr_db=d.snr_db,
                    modem=p.modem, fec=p.fec)
            self.done.append((self.blk, self.start, ratio, d, oks))
            # Clock tracking within the segment (see M5); only from blocks where at least
            # half the codewords decoded: a block half inside a dropout may decode one
            # codeword and still give a wild timing (PROTOCOL 18.6, approved 2026-11-26).
            step = 0
            if 2 * sum(oks) >= len(oks):
                self.seen.append((self.blk, self.start + d.timing_offset))
                step = int(round(np.clip(d.timing_offset, -MAX_TIMING_STEP, MAX_TIMING_STEP)))
            self.drift += step
            self.start += bs + step
            self.blk += 1

    def _fix_offset(self, samples, ratio, d, results):
        """First OFDM block of the segment: correct the preamble's frequency
        offset with what the block's pilots measured, before the other blocks.

        Why: in a reverberant room the preamble's estimate is biased (live,
        2026-11-25: +0.27 Hz every segment while the pilots of every block said
        -0.27, i.e. no real offset). On 12.5 Hz carriers that cost air-64qam
        15-23 % of the codewords of EVERY block in the first pass; the second
        pass at the segment's end fixed them all, so a live display showed
        holes for ~20 s, and a cut-off transmission would lose them. The block
        is demodulated again with the correction, which is kept only if it
        decodes at least as many codewords (so a bad measurement cannot hurt)."""
        self.df_checked = True
        res = d.freq_residual_hz
        if abs(res) < MIN_RESIDUAL_HZ:
            return d, results
        try:
            d2 = self.p.m.demodulate_block(samples, self.start, self.p.block_bytes,
                                           self.df + res, ratio)
        except ValueError:
            return d, results
        results2 = _fec_decode_block(d2, self.p)
        if sum(m is not None for m, _ in results2) >= sum(m is not None for m, _ in results):
            self.df += res
            return d2, results2
        return d, results

    def _with_prior(self, samples, ratio, d, results):
        """The block again with the channel of the segment's earlier blocks added
        (FIRST_PASS_PRIOR); kept only if it decodes more codewords, so a channel that
        changed since then cannot make the first pass worse."""
        before = [x[3] for x in self.done if x[3].channel is not None]
        if not before:
            return d, results
        try:
            d2 = self.p.m.demodulate_block(samples, self.start, self.p.block_bytes, self.df,
                                           ratio, channel_prior=_channel_prior(before))
        except ValueError:
            return d, results
        results2 = _fec_decode_block(d2, self.p)
        # (d2.channel is still the block's own estimate: the prior is not counted twice
        # by the next block or the second pass)
        if sum(m is not None for m, _ in results2) > sum(m is not None for m, _ in results):
            # The display's SNR stays the block's own: rx_status' thresholds were
            # calibrated on it; against the prior the pilots scatter 1-3 dB more (live).
            d2.snr_db = d.snr_db
            return d2, results2
        return d, results

    def _search_clock(self, samples, n_now: int):
        """Try clock errors CLOCK_SEARCH_PPM on the current block; the one that
        decodes the most codewords, if more than n_now (decoded without a drift
        term), wins: (ratio, DemodResult, results) or None.

        Why: OFDM demodulation needs the clock drift WITHIN a block (it is a
        phase slope growing with time and frequency). The drift is measured
        from the preamble spacing (two segments) or from decoded blocks, so
        until then it is unknown, assumed 0. Short blocks do not care, but
        a 1.4 s block reaching 20 kHz drifts 2 samples at 30 ppm, 5 rad at
        the top carrier, and decodes nothing - so no block is ever decoded
        to measure the drift from (profile study 2026-11-25).
        """
        p = self.p
        best, best_n = None, n_now
        ratios = [1.0 / (1.0 + ppm * 1e-6) for ppm in CLOCK_SEARCH_PPM]  # clock_offset's convention
        # Every candidate is demodulated (cheap), only the CLOCK_SEARCH_DECODE with the
        # best block SNR (the pilots fit the channel best at the right clock) and the
        # postamble's guess go through LDPC, the costly part (SPEED, 2026-11-27).
        cands = []
        for ratio in ratios:
            try:
                d = p.m.demodulate_block(samples, self.start, p.block_bytes, self.df, ratio)
            except ValueError:
                return None
            cands.append((d.snr_db if d.snr_db is not None else -np.inf, ratio, d))
        cands.sort(key=lambda c: -c[0])
        tries = [(r, d) for _, r, d in cands[:CLOCK_SEARCH_DECODE]]
        if self.post_guess is not None:
            try:
                tries.insert(0, (self.post_guess, p.m.demodulate_block(
                    samples, self.start, p.block_bytes, self.df, self.post_guess)))
            except ValueError:
                return None
        for ratio, d in tries:
            results = _fec_decode_block(d, p)
            n = sum(m is not None for m, _ in results)
            if n > best_n:
                best, best_n = (ratio, d, results), n
                if n == len(results):
                    break
        return best

    def finish(self, samples) -> None:
        st = self.st
        st.max_drift = max(st.max_drift, abs(self.drift))
        _second_pass(samples, self.done, self.first_block, self.df, self.p, self.image_id, st,
                     self.post_guess)
        for blk, _, _, _, oks in self.done:     # what even the second pass could not save
            for i, ok in enumerate(oks):
                if not ok:
                    st.emit("codeword_failed", block=self.first_block + blk, index=i)


def _add_codeword(message, n_fixed, p: ProtocolParams, image_id: int, st: _RxState,
                  block: int = -1) -> bool:
    """Hand one decoded codeword to the fountain decoder. False = not usable."""
    pkt = packets.parse_packet(message) if message is not None else None
    if (pkt is None or pkt.image_id != image_id
            or packets.n_source(pkt.obj_len, p.packet_size) > packets.MAX_K):
        return False
    if pkt.codec not in packets.KNOWN_CODECS:
        st.unknown_codec = pkt.codec    # a newer format (PROTOCOL 8.1): never decoded as WebP
        return True                     # the codeword itself was fine (clock tracking)
    st.corrected += n_fixed
    o = st.objects.get(pkt.obj)
    if o is not None and (o.first.obj_len != pkt.obj_len or o.decoder.symbol_size != p.symbol_size):
        o = None    # remembered packets of another size (sent with another FEC): start over
    if o is None:
        o = st.objects[pkt.obj] = _ObjectState(pkt, p)
    o.decoder.add(pkt.esi, pkt.data)
    if pkt.obj == max(st.objects):  # the part with the main picture
        st.main_params = p
    st.emit("packet", obj=pkt.obj, esi=pkt.esi, k=o.decoder.k, block=block)
    # Report an object the moment it can be solved (a live display shows a tile
    # or the preview then). Solving needs >= K packets, so before that it is free.
    if (st.emit is not _no_events and pkt.obj not in st.reported
            and len(o.decoder.symbols) >= o.decoder.k and o.try_solve()):
        st.reported.add(pkt.obj)
        st.emit("object", obj=pkt.obj, data=o.data())
    elif (st.emit is not _no_events and pkt.obj not in st.reported and pkt.esi < o.decoder.k
          and (pkt.codec == packets.CODEC_WEBP or (pkt.codec == packets.CODEC_FILE and pkt.obj == 0))):
        # Progressive display: a picture's start grew by PARTIAL_STEP of K since the last
        # report (sequential sending: source packets arrive in order); a file: its first
        # FILE_PARTIALS source symbols only, enough for its name (rx_status, filedata.peek).
        n, data = o.quick_prefix()
        due = (n >= o.partial_reported + max(2, int(PARTIAL_STEP * o.decoder.k))
               if pkt.codec == packets.CODEC_WEBP else o.partial_reported < n <= FILE_PARTIALS)
        if due:
            o.partial_reported = n
            st.emit("partial", obj=pkt.obj, data=data, length=o.first.obj_len)
    return True


def _channel_prior(demods: list) -> tuple:
    """(channel, looks) per carrier from blocks' pilot estimates (DemodResult.channel /
    channel_looks; demodulate_block's channel_prior): their sum weighted by the looks,
    each block first turned onto the first one's common phase (every block has its own).
    The pilots are known symbols: a block that did not decode still adds its looks."""
    acc = demods[0].channel * demods[0].channel_looks
    looks = demods[0].channel_looks.astype(float)
    for d in demods[1:]:
        turn = (np.conj(acc) * d.channel * d.channel_looks).sum()
        acc = acc + d.channel * d.channel_looks * np.exp(-1j * np.angle(turn))
        looks = looks + d.channel_looks
    return np.where(looks > 0, acc / np.maximum(looks, 1e-12), 0), looks


def _second_pass(samples, done, first_block, df, p: ProtocolParams, image_id: int,
                 st: _RxState, clock_guess: float | None = None) -> None:
    """See _decode_segment. done: (block, start, clock ratio, DemodResult, ok per
    codeword) of the first pass."""
    failed = [x for x in done if not all(x[4])]
    with_channel = [x[3] for x in done if x[3].channel is not None]
    if not failed or not with_channel:
        return  # all decoded, or not OFDM
    # Offset left over: average of the blocks, weighted by their pilot looks.
    w = np.array([d.channel_looks.sum() for d in with_channel], dtype=float)
    residual = float(np.average([d.freq_residual_hz for d in with_channel], weights=w))
    prior = _channel_prior(with_channel)
    tries = [None, prior] if abs(residual) >= MIN_RESIDUAL_HZ else [prior]

    def retry(audio, offset, blocks, tries):
        for blk, start, ratio, _, oks in blocks:   # oks is updated in place (see the caller)
            if all(oks):
                continue
            if ratio is None:
                ratio = clock_guess                 # no clock found in the first pass
            for channel_prior in tries:
                try:
                    d = p.m.demodulate_block(audio, start - offset, p.block_bytes, df + residual,
                                             ratio, channel_prior=channel_prior)
                except ValueError:
                    break
                results = _fec_decode_block(d, p)
                if sum(m is not None for m, _ in results) > sum(oks):
                    st.raw_blocks[first_block + blk] = d.data
                # Only codewords still lost are added (LDPC converged + packet CRC):
                # a try never replaces one that decoded.
                for i, (message, n_fixed) in enumerate(results):
                    if not oks[i] and _add_codeword(message, n_fixed, p, image_id, st,
                                                    first_block + blk):
                        oks[i] = True
                        st.failed -= 1
                if all(oks):
                    break

    retry(samples, 0, failed, tries)
    failed = [x for x in failed if not all(x[4])]
    if ECHO_CANCEL and failed:
        # Still lost: the late echo (E26) subtracted from a copy of the audio, using
        # the receiver's own decisions; the channel is then estimated again.
        # Every OFDM block's decisions are used, decoded or not: a block that lost most
        # of its codewords still has most of its POINTS right. They are not perfect
        # (with the echo still in, 256QAM had 7 % bit errors before LDPC, and the audio
        # rebuilt from them was only 18 dB clean), so the canceller iterates: every block
        # is demodulated again on the cleaned audio (better decisions, no LDPC: cheap),
        # the echo estimated and removed again from the ORIGINAL audio, and the blocks
        # still lost retried.
        blocks = {blk: (s, r if r is not None else clock_guess, d)
                  for blk, s, r, d, _ in done if d.channel is not None}
        for it in range(ECHO_ITERATIONS):
            cleaned = echo.cancel(samples, list(blocks.values()), list(blocks.values()),
                                  p.m, p.block_samples, df)
            if cleaned is None:
                break
            off, audio = cleaned
            retry(audio, off, failed, [None, prior])
            failed = [x for x in failed if not all(x[4])]
            if not failed or it == ECHO_ITERATIONS - 1:
                break
            for blk, (s, r, _) in blocks.items():
                try:
                    blocks[blk] = (s, r, p.m.demodulate_block(audio, s - off, p.block_bytes,
                                                              df + residual, r))
                except ValueError:
                    pass
