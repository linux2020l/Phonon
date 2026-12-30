"""Write core/phonon-api/src/table.json: the texts and numbers the apps show about the
modems (labels, descriptions, hints, TX / RX versions). The texts live here (the apps'
words, not the protocol's); every number comes from the core (phonon_core.modem_facts:
bit rate, default FEC, depth, repair, header kind (PROTOCOL 5.2), airtime), the versions from
phonon/versions.py. phonon-api (modems.rs) embeds the file; tests/test_core_checks.py fails when
it is out of date. Run from python/ after changing a modem, a text or a version:

    & $py ../core/phonon-api/make_modem_table.py

(Until DECISIONS I4 the texts and numbers came from the Python twin of the protocol; the
first table made this way was byte-identical to its last one.)
"""
import json
import sys
from pathlib import Path

import phonon_core

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "python"))   # the phonon package
from phonon import versions  # noqa: E402

OUT = Path(__file__).with_name("src") / "table.json"
RANK_BYTES = 4000          # the modems are ranked by their airtime for 4 kB

# (digital modems, then the analog ones)
DIGITAL = ['fsk4', 'narrow-bpsk', 'narrow-qpsk', 'narrow-16qam', 'room-bpsk', 'room-qpsk', 'air-bpsk', 'air-qpsk', 'air-16qam', 'air-64qam', 'air-256qam', 'air-1024qam', 'air-4096qam', 'extreme-4096qam', 'extreme-16384qam', 'ultra-bpsk', 'ultra-qpsk', 'ultra-16qam', 'ultra-64qam', 'ultra-256qam', 'air-1024qam-lo64',
           'narrow-64qam', 'narrow-256qam', 'narrow-1024qam', 'narrow-4096qam',
           'room-move-16qam', 'room-move-qpsk', 'room-firm-qpsk', 'ultra-move-bpsk',
           'ultra-1024qam', 'ultra-4096qam',
           'fsk16', 'fsk64', 'fsk256', 'ultra-room-fsk16', 'ultra-fsk64', 'ultra-fsk256',
           'room-fsk64', 'room-fsk256', 'ultra-room-fsk64',
           'ultra-room-bpsk', 'ultra-room-qpsk', 'ultra-room-16qam', 'ultra-room-64qam', 'ultra-room-256qam', 'ultra-room-1024qam', 'ultra-room-4096qam',
           'room-qpsk-x23', 'room-qpsk-x11', 'room-qpsk-x6', 'room-qpsk-x3', 'ultra-qpsk-x21', 'ultra-qpsk-x11', 'ultra-qpsk-x5', 'ultra-qpsk-x3']
ANALOG = ['air-analog']
DESCRIPTIONS = {
    'room-qpsk-x23': 'QPSK with every bit sent 23 times (room): slow OFDM, 320 carriers x 6.25 Hz, 500-2500 Hz, prefix 20 ms; one LDPC codeword a block, no header',
    'room-qpsk-x11': 'QPSK with every bit sent 11 times (room): slow OFDM, 320 carriers x 6.25 Hz, 500-2500 Hz, prefix 20 ms; one LDPC codeword a block, no header',
    'room-qpsk-x6': 'QPSK with every bit sent 6 times (room): slow OFDM, 320 carriers x 6.25 Hz, 500-2500 Hz, prefix 20 ms; one LDPC codeword a block, no header',
    'room-qpsk-x3': 'QPSK with every bit sent 3 times (room): slow OFDM, 320 carriers x 6.25 Hz, 500-2500 Hz, prefix 20 ms; one LDPC codeword a block, no header',
    'ultra-qpsk-x21': 'QPSK with every bit sent 21 times (ultra): slow OFDM, 320 carriers x 6.25 Hz, 17500-19500 Hz, prefix 20 ms; one LDPC codeword a block, no header',
    'ultra-qpsk-x11': 'QPSK with every bit sent 11 times (ultra): slow OFDM, 320 carriers x 6.25 Hz, 17500-19500 Hz, prefix 20 ms; one LDPC codeword a block, no header',
    'ultra-qpsk-x5': 'QPSK with every bit sent 5 times (ultra): slow OFDM, 320 carriers x 6.25 Hz, 17500-19500 Hz, prefix 20 ms; one LDPC codeword a block, no header',
    'ultra-qpsk-x3': 'QPSK with every bit sent 3 times (ultra): slow OFDM, 320 carriers x 6.25 Hz, 17500-19500 Hz, prefix 20 ms; one LDPC codeword a block, no header',
    'fsk4': '4-FSK, 250 baud, tones 1000-1750 Hz, constant envelope',
    'fsk16': '16-FSK, 125 baud, tones 500-2500 Hz, constant envelope; one LDPC codeword a block, Costas sync',
    'fsk64': '64-FSK, 31.25 baud, tones 500-2500 Hz, constant envelope; one LDPC codeword a block, Costas sync',
    'fsk256': '256-FSK, 7.8 baud, tones 500-2500 Hz, constant envelope; one LDPC codeword a block, Costas sync',
    'ultra-room-fsk16': '16-FSK hopping over 4 groups of 4 tones (ultra, room), 125 baud, tones 17500-19500 Hz, constant envelope; the echo gathered (RAKE), Costas sync',
    'ultra-fsk64': '64-FSK (ultra), 31.25 baud, tones 17500-19500 Hz, constant envelope; one LDPC codeword a block, Costas sync',
    'ultra-fsk256': '256-FSK (ultra), 7.8 baud, tones 17500-19500 Hz, constant envelope; one LDPC codeword a block, Costas sync',
    'room-fsk64': '64-FSK hopping over 4 groups of 16 tones (room), 31.25 baud, tones 500-2500 Hz, constant envelope; the echo gathered (RAKE), Costas sync',
    'room-fsk256': '256-FSK hopping over 4 groups of 64 tones (room), 7.8 baud, tones 500-2500 Hz, constant envelope; the echo gathered (RAKE), Costas sync',
    'ultra-room-fsk64': '64-FSK hopping over 4 groups of 16 tones (ultra, room), 31.25 baud, tones 17500-19500 Hz, constant envelope; the echo gathered (RAKE), Costas sync',
    'ultra-room-bpsk': 'OFDM BPSK (ultra, room), 480 carriers x 6.25 Hz, 17400-20394 Hz, prefix 45 ms',
    'ultra-room-qpsk': 'OFDM QPSK (ultra, room), 480 carriers x 6.25 Hz, 17400-20394 Hz, prefix 45 ms',
    'ultra-room-16qam': 'OFDM 16QAM (ultra, room), 480 carriers x 6.25 Hz, 17400-20394 Hz, prefix 45 ms',
    'ultra-room-64qam': 'OFDM 64QAM (ultra, room), 480 carriers x 6.25 Hz, 17400-20394 Hz, prefix 45 ms',
    'ultra-room-256qam': 'OFDM 256QAM (ultra, room), 480 carriers x 6.25 Hz, 17400-20394 Hz, prefix 45 ms',
    'ultra-room-1024qam': 'OFDM 1024QAM (ultra, room), 480 carriers x 6.25 Hz, 17400-20394 Hz, prefix 45 ms',
    'ultra-room-4096qam': 'OFDM 4096QAM (ultra, room), 480 carriers x 6.25 Hz, 17400-20394 Hz, prefix 45 ms',
    'room-move-16qam': 'OFDM 16QAM (room, for movement), 1364 carriers x 12.5 Hz, 800-18000 Hz, prefix 30 ms, every 2nd cell a pilot; each codeword in its own part of the band',
    'room-move-qpsk': 'OFDM QPSK (room, for movement), 1364 carriers x 12.5 Hz, 800-18000 Hz, prefix 30 ms, every 2nd cell a pilot; each codeword in its own part of the band',
    'room-firm-qpsk': 'OFDM QPSK (room, for movement), 490 carriers x 12.5 Hz, 800-6913 Hz, prefix 30 ms, every 2nd cell a pilot',
    'ultra-move-bpsk': 'OFDM BPSK (ultra, for movement), 120 carriers x 25 Hz, 17400-20375 Hz, prefix 16 ms, every 2nd cell a pilot, no Doppler tone',
    'narrow-bpsk': 'OFDM BPSK (narrow), 88 carriers x 25 Hz, 400-2575 Hz, prefix 8 ms',
    'narrow-qpsk': 'OFDM QPSK (narrow), 88 carriers x 25 Hz, 400-2575 Hz, prefix 8 ms',
    'narrow-16qam': 'OFDM 16QAM (narrow), 88 carriers x 25 Hz, 400-2575 Hz, prefix 8 ms',
    'room-bpsk': 'OFDM BPSK (room), 1128 carriers x 6.25 Hz, 800-8000 Hz, prefix 45 ms',
    'room-qpsk': 'OFDM QPSK (room), 1128 carriers x 6.25 Hz, 800-8000 Hz, prefix 45 ms',
    'air-bpsk': 'OFDM BPSK (air), 3126 carriers x 6.25 Hz, 300-19988 Hz, prefix 45 ms',
    'air-qpsk': 'OFDM QPSK (air), 3126 carriers x 6.25 Hz, 300-19988 Hz, prefix 45 ms',
    'air-16qam': 'OFDM 16QAM (air), 3128 carriers x 6.25 Hz, 300-20000 Hz, prefix 45 ms',
    'air-64qam': 'OFDM 64QAM (air), 3128 carriers x 6.25 Hz, 300-20000 Hz, prefix 45 ms',
    'air-256qam': 'OFDM 256QAM (air), 3128 carriers x 6.25 Hz, 300-20000 Hz, prefix 45 ms',
    'air-1024qam': 'OFDM 1024QAM (air), 3128 carriers x 6.25 Hz, 300-20000 Hz, prefix 45 ms',
    'extreme-4096qam': 'OFDM up to 4096QAM by frequency (extreme), 3120 carriers x 6.25 Hz, 300-19950 Hz, prefix 10 ms, every 16th cell a pilot, one short header for the whole transmission',
    'extreme-16384qam': 'OFDM up to 16384QAM by frequency (extreme), 3120 carriers x 6.25 Hz, 300-19950 Hz, prefix 10 ms, every 12th cell a pilot, one short header for the whole transmission',
    'air-4096qam': 'OFDM 4096QAM (air), 3128 carriers x 6.25 Hz, 300-20000 Hz, prefix 45 ms',
    'ultra-bpsk': 'OFDM BPSK (ultra), 120 carriers x 25 Hz, 17400-20375 Hz, prefix 16 ms',
    'ultra-qpsk': 'OFDM QPSK (ultra), 120 carriers x 25 Hz, 17400-20375 Hz, prefix 16 ms',
    'ultra-16qam': 'OFDM 16QAM (ultra), 120 carriers x 25 Hz, 17400-20375 Hz, prefix 16 ms',
    'ultra-64qam': 'OFDM 64QAM (ultra), 120 carriers x 25 Hz, 17400-20375 Hz, prefix 16 ms',
    'ultra-256qam': 'OFDM 256QAM (ultra), 120 carriers x 25 Hz, 17400-20375 Hz, prefix 16 ms',
    'narrow-64qam': 'OFDM 64QAM (narrow), 88 carriers x 25 Hz, 400-2575 Hz, prefix 8 ms',
    'narrow-256qam': 'OFDM 256QAM (narrow), 88 carriers x 25 Hz, 400-2575 Hz, prefix 8 ms',
    'narrow-1024qam': 'OFDM 1024QAM (narrow), 88 carriers x 25 Hz, 400-2575 Hz, prefix 8 ms',
    'narrow-4096qam': 'OFDM 4096QAM (narrow), 88 carriers x 25 Hz, 400-2575 Hz, prefix 8 ms',
    'ultra-1024qam': 'OFDM 1024QAM (ultra), 120 carriers x 25 Hz, 17400-20375 Hz, prefix 16 ms',
    'ultra-4096qam': 'OFDM 4096QAM (ultra), 120 carriers x 25 Hz, 17400-20375 Hz, prefix 16 ms',
    'air-1024qam-lo64': 'OFDM 1024QAM (air), 3128 carriers x 6.25 Hz, 300-20000 Hz, prefix 45 ms',
    'air-analog': 'ANALOG picture (experimental), line scan over OFDM (air profile, 1564 carriers in 12 bands of rows): noise softens it, a lost band costs lines, never the whole picture',
    'air-jscc-h16-ml': 'NEURAL picture (experimental), DeepJSCC model h16 over OFDM (air profile, 1564 carriers): a network sends the picture as analog values, noise blurs it gradually',
    'air-jscc-c16-ml': 'NEURAL picture (experimental), DeepJSCC model c16 over OFDM (air profile, 1564 carriers): a network sends the picture as analog values, noise blurs it gradually',
}
HINTS = {
    'room-qpsk-x23': 'EXPERIMENTAL (this build only): between QPSK and FSK, slower than QPSK and heard at a much weaker signal, across an echoing room; ~50 bit/s of a file; a block lasts 17 s; a hand may move the phone slowly (walking: FSK); measured in simulation only',
    'room-qpsk-x11': 'EXPERIMENTAL (this build only): between QPSK and FSK, slower than QPSK and heard at a much weaker signal, across an echoing room; ~100 bit/s of a file; a block lasts 9 s; a hand may move the phone slowly (walking: FSK); measured in simulation only',
    'room-qpsk-x6': 'EXPERIMENTAL (this build only): between QPSK and FSK, slower than QPSK and heard at a much weaker signal, across an echoing room; ~200 bit/s of a file; a block lasts 4 s; a hand may move the phone slowly (walking: FSK); measured in simulation only',
    'room-qpsk-x3': 'EXPERIMENTAL (this build only): between QPSK and FSK, slower than QPSK and heard at a much weaker signal, across an echoing room; ~400 bit/s of a file; a block lasts 2 s; a hand may move the phone slowly (walking: FSK); measured in simulation only',
    'ultra-qpsk-x21': 'EXPERIMENTAL (this build only): between QPSK and FSK, slower than QPSK and heard at a much weaker signal, near ultrasound; ~50 bit/s of a file; a block lasts 16 s; the devices must not move (walking: FSK)',
    'ultra-qpsk-x11': 'EXPERIMENTAL (this build only): between QPSK and FSK, slower than QPSK and heard at a much weaker signal, near ultrasound; ~100 bit/s of a file; a block lasts 8 s; the devices must not move (walking: FSK)',
    'ultra-qpsk-x5': 'EXPERIMENTAL (this build only): between QPSK and FSK, slower than QPSK and heard at a much weaker signal, near ultrasound; ~200 bit/s of a file; a block lasts 4 s; the devices must not move (walking: FSK)',
    'ultra-qpsk-x3': 'EXPERIMENTAL (this build only): between QPSK and FSK, slower than QPSK and heard at a much weaker signal, near ultrasound; ~400 bit/s of a file; a block lasts 2 s; the devices must not move (walking: FSK)',
    'extreme-4096qam': "EXPERIMENTAL: ~1.6 times air-4096qam's speed, only with the phone's microphone at the speaker or a cable, both still: hardly any protection, and a room's echo stops it; start receiving before it begins; measured in simulation only",
    'extreme-16384qam': "EXPERIMENTAL: the fastest there is, 8 % faster than extreme-4096qam for 3 dB more: the microphone right at the speaker or a cable, both still, the volume about half; start receiving before it begins; measured in simulation only",
    'air-4096qam': "EXPERIMENTAL: the fastest that bears an echo, needs ~38 dB (~40 with an echo): the phone at the speaker or a cable, both still, half a millimetre is too much; this shape measured in simulation only",
    'air-1024qam-lo64': "EXPERIMENTAL: air-1024qam with the carriers below 2.7 kHz at 64QAM (a speaker's weak low end; E23): as fast as air-1024qam and a little more robust; both still; measured in simulation only",
    'air-bpsk': 'EXPERIMENTAL: 2.7 times the speed of room-bpsk at 1-3 m; keep the phone still; measured in simulation only',
    'air-qpsk': "EXPERIMENTAL (this build only): 2.7 times room-qpsk's speed at 1-3 m; keep the phone still; measured in simulation only",
    'air-16qam': "EXPERIMENTAL (this build only): up to 1-3 m, and the audio cable; keep the phone still; measured in simulation only",
    'air-64qam': "EXPERIMENTAL (this build only): 1.5 times air-16qam's speed, at 1-3 m in a quiet room; keep the phone still; measured in simulation only",
    'air-256qam': "EXPERIMENTAL: 1.4 times air-64qam's speed for 4.5 dB more; about 1 m in a quiet room; keep the phone still; measured in simulation only",
    'air-1024qam': "EXPERIMENTAL: 1.7 times air-64qam's speed for 8 dB more; the phone at the speaker, both still; measured in simulation only",
    'room-move-16qam': 'EXPERIMENTAL: for a phone held in a hand, about 20 % faster than air-qpsk while it moves by a centimetre; for somebody walking take QPSK; measured in simulation only',
    'room-move-qpsk': 'EXPERIMENTAL (this build only): for a phone that moves in a hand: the faster it moves, the more is lost, from the high part of the band down; more repair (30 %) for that; measured in simulation only',
    'room-firm-qpsk': 'EXPERIMENTAL (this build only): for a phone that moves in a hand, or a weak signal: 3 times slower than room-move-qpsk, and hardly anything is lost up to 20 cm/s; measured in simulation only',
    'ultra-move-bpsk': 'EXPERIMENTAL (this build only): near ultrasound, for a phone that moves slowly in a hand (6 cm/s); short texts; measured in simulation only',
    'room-qpsk': 'across a room (1-3 m), robust',
    'room-bpsk': 'the most robust mode in a reverberant room: the only one that decoded at ~2 m',
    'fsk4': 'the most robust of the live-tested modes: FM, SSB and HF down to ~0-4 dB SNR (peak); NOT for disturbed HF (4 ms multipath: use narrow-bpsk; DESIGN E56)',
    'fsk16': 'EXPERIMENTAL: weak radio signals: from ~-6 dB on SSB, -3 on FM, ~0 on HF fading (simulated, DESIGN E60); not tested live yet',
    'fsk64': 'EXPERIMENTAL: very weak signals: from ~-11 dB on SSB, -8 on FM and HF fading (simulated, DESIGN E60); a block lasts 12 s; not tested live yet',
    'fsk256': 'EXPERIMENTAL: the weakest signals: from ~-16 dB on SSB, -12 on FM, -13 on HF fading (simulated, DESIGN E60); a block lasts 36 s, short texts only; not tested live yet',
    'narrow-bpsk': 'HF skywave (SSB, 100-1000+ km): the most robust there, ~6 dB on moderate / poor fading (simulated, DESIGN E6)',
    'narrow-qpsk': "HF / radio, twice narrow-bpsk's speed; ~9-12 dB on HF fading",
    'ultra-room-fsk16': 'EXPERIMENTAL: near ultrasound with a moving phone, also at a walk, and in an echo (not the longest one: ultra-room-fsk64); a short text in 3 s, a block lasts 8 s (simulated, DESIGN E91); not tested live yet',
    'ultra-fsk64': 'EXPERIMENTAL: near ultrasound, weak signals: ~5 dB more robust than ultra-room-fsk16, a short text in 4.6 s (simulated, DESIGN E66); not tested live yet',
    'ultra-fsk256': 'EXPERIMENTAL: near ultrasound, the weakest signals: ~10 dB more robust than ultra-room-fsk16, a short text in 13 s; hold the phone still, it fails on a moving one (simulated, DESIGN E66); not tested live yet',
    'room-fsk64': 'EXPERIMENTAL: speaker -> mic across an echoing room, where fsk64 fails on the echo: uses the echo instead (simulated on measured rooms, DESIGN E74); a block lasts 17 s; not tested live yet',
    'room-fsk256': 'EXPERIMENTAL: the most robust in an echoing room, even through walls (simulated on measured rooms, DESIGN E74); a block lasts 47 s; not tested live yet',
    'ultra-room-fsk64': 'EXPERIMENTAL: near ultrasound through walls and across an echoing room, also with a moving phone: ~6 dB more robust than ultra-fsk64 through three rooms (simulated on measured rooms, DESIGN E77); a block lasts 17 s; not tested live yet',
    'ultra-room-bpsk': "EXPERIMENTAL: ultra-bpsk for a long echo (through several rooms: ~7 dB more robust), the same speed; hold the phone still (simulated on measured rooms, DESIGN E80); not tested live yet",
    'ultra-room-qpsk': "EXPERIMENTAL: ultra-qpsk for a long echo: decodes through several rooms, where ultra-qpsk fails, the same speed (simulated on measured rooms, DESIGN E80); not tested live yet",
    'ultra-room-16qam': "EXPERIMENTAL: ultra-16qam for a room's echo at 2-3 m, the same speed; hold the phone still (simulated on measured rooms, DESIGN E80); not tested live yet",
    'ultra-room-64qam': "EXPERIMENTAL: the fastest near ultrasound in a room at 2-3 m; hold the phone still (simulated on measured rooms); not tested live yet",
    'ultra-room-256qam': "EXPERIMENTAL: near ultrasound, 1.3 times ultra-room-64qam's speed for 4.5 dB more; close, both still; measured in simulation only",
    'ultra-room-1024qam': "EXPERIMENTAL: near ultrasound, 1.7 times ultra-room-64qam's speed for 8 dB more; the phone at the speaker, both still; measured in simulation only",
    'ultra-room-4096qam': "EXPERIMENTAL: the fastest near ultrasound, needs ~30 dB at 19 kHz, passes a room's echo; both still; measured in simulation only",
    'ultra-bpsk': 'EXPERIMENTAL: near ultrasound 17.4-20.4 kHz (inaudible to most adults); most robust of them; speaker -> mic directly, no radio, no Telegram',
    'ultra-qpsk': "EXPERIMENTAL: near ultrasound, twice ultra-bpsk's speed",
    'ultra-16qam': 'EXPERIMENTAL: near ultrasound, close range, hold the phone still',
    'ultra-64qam': 'EXPERIMENTAL: near ultrasound, very close range (not tested live)',
    'ultra-256qam': 'EXPERIMENTAL: near ultrasound, needs ~30 dB at 19 kHz (not tested live)',
    'narrow-64qam': 'EXPERIMENTAL: a clean radio link (narrow-16qam passed every time through two FRS handhelds, 2026-12-07); needs ~19 dB',
    'narrow-256qam': 'EXPERIMENTAL: a very clean radio link or a cable; needs ~21 dB',
    'narrow-1024qam': 'EXPERIMENTAL: a good transceiver through a cable; needs ~27 dB',
    'narrow-4096qam': 'EXPERIMENTAL: a good transceiver through a cable; needs ~33 dB (not tested live)',
    'ultra-1024qam': 'EXPERIMENTAL: near ultrasound, needs ~27 dB at 19 kHz (not tested live)',
    'ultra-4096qam': 'EXPERIMENTAL: near ultrasound, needs ~33 dB at 19 kHz (not tested live)',
}

# Not in the lists, though the core sends and receives them (the author, 2026-12-28; DECISIONS I13): the ultra-room ones
# are faster and pass a room's echo where these lose everything; ultra-move-bpsk is slower than ultra-bpsk and bears less.
NOT_OFFERED = ["ultra-64qam", "ultra-256qam", "ultra-1024qam", "ultra-4096qam", "ultra-move-bpsk"]
# One modem in several settings (the author, 2026-12-28; DECISIONS I12): one row of the list and a switch in Advanced. The row's
# name in a folder by channel and by modulation, then the modems with the setting's title (a key of Strings.kt). The first is the
# usual one, the fastest, which bears a small movement; the others are slower and bear more.
GROUPS = [
    ["QPSK", "Air", [["air-qpsk", "Usual"], ["room-move-qpsk", "Movement"], ["room-qpsk", "Echo"], ["room-firm-qpsk", "Sturdy"]]],
    ["4096QAM", "Air", [["air-4096qam", "Usual"], ["extreme-4096qam", "eXtreme"]]],
    ["16QAM", "Air", [["air-16qam", "Usual"], ["room-move-16qam", "Movement"]]],
    ["BPSK", "Air", [["air-bpsk", "Usual"], ["room-bpsk", "Echo"]]],
    ["16QAM", "Ultra", [["ultra-room-16qam", "Usual"], ["ultra-16qam", "Movement"]]],
    ["QPSK", "Ultra", [["ultra-room-qpsk", "Usual"], ["ultra-qpsk", "Movement"]]],
    ["BPSK", "Ultra", [["ultra-room-bpsk", "Usual"], ["ultra-bpsk", "Movement"]]],
]

# the neural modems' labels (DECISIONS F3): what tells them apart (DESIGN E27, equal airtime)
# V2 = the newer model, V1 = the older (the author, 2026-12-02: h16 / c16 were easy to mix up);
# the modem names stay (they are on air). Both: pictures only, at most 480p (jscc.rs, C2a).
NEURAL = {"air-jscc-h16-ml": "NEURAL V2 (h16), newer: sharper from 15 dB, weaker below 10 dB; up to 480p",
          "air-jscc-c16-ml": "NEURAL V1 (c16), older: more robust below 10 dB, a lower ceiling; up to 480p"}


def info_text(modem: str, f: dict) -> str:
    """The modem's info line in the apps."""
    if modem in NEURAL:
        return (f"{DESCRIPTIONS[modem]}\nDeepJSCC (E27): the picture as analog values from a "
                f"neural network, no FEC or packets: it degrades gradually with noise. {NEURAL[modem]}")
    if f["analog"]:
        return (f"{DESCRIPTIONS[modem]}\nNo FEC, no packets: the quality slider sets "
                "the % of the picture's detail sent (airtime grows with it)")
    return (f"{DESCRIPTIONS[modem]}\nFEC by default: {f['fec']}, "
            f"{f['header']} header, depth {f['depth']}, "
            f"repair {f['repair']:.0%}"
            + (f"\n{HINTS[modem]}" if modem in HINTS else ""))


def table() -> dict:
    facts = {m: phonon_core.modem_facts(m, RANK_BYTES) for m in DIGITAL + ANALOG + list(NEURAL)}
    ranked = sorted((facts[m]["airtime_s"], m) for m in DIGITAL)
    # below 1 kbit/s three decimals: fsk256's 62.5 bit/s would read "0.1" (the apps show it in bit/s)
    kbps = lambda r: f"{r / 1000:.3f}" if r < 1000 else f"{r / 1000:.1f}"
    choices = [[m, f"{m}  ({kbps(facts[m]['bit_rate'])} kbit/s, ~{t:.0f} s/4 kB)"] for t, m in ranked]
    choices += [[m, f"{m}  (ANALOG, experimental; quality = % of detail)"] for m in ANALOG]
    choices += [[m, f"{m}  ({label})"] for m, label in NEURAL.items()]
    modems = {m: {"info": info_text(m, f), "description": DESCRIPTIONS[m],
                  "analog": f["analog"]} for m, f in facts.items()}
    return {"app_version": versions.APP_VERSION, "tx_version": versions.TX_VERSION,
            "rx_version": versions.RX_VERSION,
            "choices": choices, "modems": modems, "not_offered": NOT_OFFERED, "groups": GROUPS}


if __name__ == "__main__":
    OUT.parent.mkdir(parents=True, exist_ok=True)
    # newline="\n": on Windows the default would write CRLF, which the commit hook refuses
    OUT.write_text(json.dumps(table(), indent=1, sort_keys=True) + "\n", encoding="utf-8", newline="\n")
    print(f"wrote {OUT}")
