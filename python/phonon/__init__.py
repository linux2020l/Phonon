"""phonon: the Python tools of Phonon, all on the Rust core (module `phonon_core`, built
from core/phonon-py; DECISIONS I4: Python has no protocol of its own).

    app        - the apps' calls (the same names as Kotlin's Core.kt): the CLI's shell
    pictures   - pixels for app (as Kotlin's Pictures.kt)
    recordings - the transmissions found in a recording (lab tools)
    measure    - BER / packet loss / success measurements and theory curves (sweep.py)
    channel    - channel simulator (FM, SSB, acoustic, cable, ...): only spoils sound
    hwtest     - hardware test files and their check
    probe      - channel probe analysis
    voice      - Opus voice messages (PyAV)
    audio_io   - WAV file read/write
    versions   - TX / RX / app versions
"""

__version__ = "0.1.0"
