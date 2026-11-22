"""imgsound: prototype of the Image Over Sound protocol.

One module per protocol layer (see docs/DESIGN.md, section 3):

    image_codec  - image <-> compressed bytes (WebP)
    framing      - header + payload bytes (magic, length, CRC)
    sync         - preamble: lets the receiver find where the signal starts
    modem_fsk    - bytes <-> audio samples (4-FSK)
    pipeline     - glues the layers together: payload bytes <-> full audio signal
    audio_io     - WAV file read/write
"""

__version__ = "0.1.0"
