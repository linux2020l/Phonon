"""imgsound: prototype of the Image Over Sound protocol.

One module per protocol layer (see docs/DESIGN.md, section 3):

    image_codec  - image <-> compressed bytes (WebP)
    packets      - image bytes <-> self-describing packets with CRC
    fec          - Reed-Solomon codewords + interleaving
    sync         - preamble: start time and frequency offset of the signal
    modem_fsk    - bytes <-> audio samples (4-FSK)
    pipeline     - glues the layers together: payload bytes <-> full audio signal
    audio_io     - WAV file read/write

Test bench (not part of the protocol):

    channel      - channel simulator (FM, SSB, acoustic, cable, ...)
    measure      - BER / packet loss / success measurements and theory curves
"""

__version__ = "0.1.0"
